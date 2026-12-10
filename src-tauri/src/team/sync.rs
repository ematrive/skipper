//! Shared server (with its resources) <-> archive file, and the pull/merge that mirrors the archive locally.
use std::collections::HashSet;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::crypto::{self, TeamKey};
use super::repo::{CasResult, Envelope, Expect, Repo};
use crate::error::AppError;
use crate::model::{ConnectionConfig, ServerConfig, ShareInfo, SshAuth, strip_server_fields};
use crate::secrets;
use crate::store::Store;

/// Archive format: one file per server, resources inside (1.x had one file per connection).
pub const FORMAT: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedResource {
    /// As stored (server fields empty).
    pub config: ConnectionConfig,
    #[serde(default)]
    pub db_password: Option<String>,
}

/// Encrypted content of an archive file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub server: ServerConfig,
    /// Only when the SSH server itself uses password auth: key passphrases stay personal.
    #[serde(default)]
    pub ssh_password: Option<String>,
    #[serde(default)]
    pub resources: Vec<SharedResource>,
    /// The server's API collection (absent when published by a version without it: the
    /// local collection is then left alone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<crate::api::share::SharedApi>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// Files that could not be read (kept as they are locally).
    pub errors: Vec<String>,
    /// Servers to reconnect: removed, or changed in how they (or their resources) are reached.
    #[serde(skip)]
    pub reconnect_ids: Vec<String>,
    /// Servers whose API collection changed (the API tool reloads it).
    pub api_changed: Vec<String>,
    /// Passwordless sudo switched on by colleagues (team_sync only).
    pub brave: Vec<super::brave::BraveNotice>,
    /// Investigations changed on this Mac by the sync (new, updated or deleted by colleagues).
    pub investigations: usize,
}

/// The part of a server that is shared: personal SSH auth (key path, agent) is replaced
/// by `Agent`; password auth is kept because it belongs to the server, not to the person.
pub fn to_shared(s: &ServerConfig) -> ServerConfig {
    let mut c = s.clone();
    c.share = None;
    // Brave mode is a choice of this Mac: colleagues switch it on for themselves.
    c.brave = false;
    c.forward_agent = false;
    if let Some(ssh) = c.ssh.as_mut()
        && ssh.auth != SshAuth::Password
    {
        ssh.auth = SshAuth::Agent;
    }
    c
}

fn resource_shared(c: &ConnectionConfig) -> ConnectionConfig {
    let mut c = strip_server_fields(c);
    c.sqlite_path = None;
    c
}

/// Remote server as the local copy, keeping this user's own SSH auth.
pub fn merge_remote(local: Option<&ServerConfig>, mut remote: ServerConfig, info: ShareInfo) -> ServerConfig {
    if let Some(ssh) = remote.ssh.as_mut()
        && ssh.auth != SshAuth::Password
    {
        ssh.auth = local
            .and_then(|l| l.ssh.as_ref())
            .map(|s| s.auth.clone())
            .filter(|a| *a != SshAuth::Password)
            .unwrap_or(SshAuth::Agent);
    }
    remote.brave = local.is_some_and(|l| l.brave);
    remote.forward_agent = local.is_some_and(|l| l.forward_agent);
    remote.share = Some(info);
    remote
}

/// What gets published for a server: its shared part, resources and their passwords.
pub struct Snapshot<'a> {
    pub server: &'a ServerConfig,
    pub ssh_secret: Option<String>,
    /// Flattened or stored resources, with their DB password.
    pub resources: Vec<(ConnectionConfig, Option<String>)>,
    pub api: Option<crate::api::share::SharedApi>,
}

/// Reads a saved server's resources and secrets from the store and keychain.
pub async fn snapshot<'a>(store: &Store, server: &'a ServerConfig) -> Result<Snapshot<'a>> {
    let mut resources = vec![];
    for r in store.resources_of(&server.id).await? {
        if r.kind == crate::model::DbKind::Sqlite {
            continue;
        }
        let pw = secrets::get(&r.id, secrets::DB_PASSWORD).await?;
        resources.push((r, pw));
    }
    let api = Some(crate::api::share::snapshot(store, &server.id).await?);
    Ok(Snapshot { server, ssh_secret: secrets::get(&server.id, secrets::SSH_SECRET).await?, resources, api })
}

pub fn seal(key: &TeamKey, snap: &Snapshot<'_>, by: &str) -> Result<Envelope> {
    let server = to_shared(snap.server);
    let ssh_password = match server.ssh.as_ref().map(|s| &s.auth) {
        Some(SshAuth::Password) => snap.ssh_secret.clone(),
        _ => None,
    };
    let resources = snap.resources.iter().map(|(c, pw)| SharedResource { config: resource_shared(c), db_password: pw.clone() }).collect();
    let payload = Payload { server, ssh_password, resources, api: snap.api.clone() };
    Ok(Envelope {
        v: FORMAT,
        id: snap.server.id.clone(),
        updated_by: by.to_string(),
        updated_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        payload: crypto::seal(key, snap.server.id.as_bytes(), &serde_json::to_vec(&payload)?)?,
    })
}

pub fn open_envelope(key: &TeamKey, env: &Envelope) -> Result<Payload> {
    if env.v != FORMAT {
        anyhow::bail!("formato {} non supportato da questa versione", env.v);
    }
    let plain = crypto::open(key, env.id.as_bytes(), &env.payload)?;
    let mut p: Payload = serde_json::from_slice(&plain).context("contenuto non valido")?;
    p.server.id = env.id.clone();
    for r in &mut p.resources {
        r.config.server_id = env.id.clone();
    }
    Ok(p)
}

fn conflict(current: Option<Envelope>) -> anyhow::Error {
    let err = match current {
        Some(e) => AppError::TeamConflict {
            message: format!("Il server condiviso è stato modificato da {} ({}) dopo l'ultima sincronizzazione.", e.updated_by, e.updated_at),
            updated_by: Some(e.updated_by),
            updated_at: Some(e.updated_at),
            deleted: false,
        },
        None => AppError::TeamConflict {
            message: "Il server è stato rimosso dal team da un collega dopo l'ultima sincronizzazione.".into(),
            updated_by: None,
            updated_at: None,
            deleted: true,
        },
    };
    anyhow::Error::new(err)
}

/// Writes a shared server to the archive; returns the sync state for the local copy.
pub async fn push(repo: &Repo, key: &TeamKey, by: &str, snap: &Snapshot<'_>, expect: Expect<'_>) -> Result<ShareInfo> {
    let env = seal(key, snap, by)?;
    match repo.write(&snap.server.id, Some(&env), expect).await? {
        CasResult::Done { rev } => Ok(ShareInfo { remote_rev: rev, updated_by: Some(env.updated_by), updated_at: Some(env.updated_at) }),
        CasResult::Conflict(cur) => Err(conflict(cur)),
    }
}

/// Removes a server from the archive (for everybody).
pub async fn unshare(repo: &Repo, id: &str, expect: Expect<'_>) -> Result<()> {
    match repo.write(id, None, expect).await? {
        CasResult::Done { .. } => Ok(()),
        // Already gone: nothing left to remove.
        CasResult::Conflict(None) => Ok(()),
        CasResult::Conflict(cur) => Err(conflict(cur)),
    }
}

/// Expected remote state for a write. `base_rev` is the revision the form was opened on
/// ("" = it was not shared): the local copy may have been refreshed by a sync meanwhile,
/// and using that would silently overwrite the colleague's change. Without it, the local copy.
pub fn expect_for<'a>(base_rev: Option<&'a str>, local: Option<&'a ShareInfo>, force: bool) -> Expect<'a> {
    if force {
        return Expect::Any;
    }
    match base_rev.or_else(|| local.and_then(|s| s.remote_rev.as_deref())) {
        Some(r) if !r.is_empty() => Expect::Rev(r),
        _ => Expect::Absent,
    }
}

/// True when the shared part is the same (only personal fields such as the SSH key changed):
/// nothing to publish.
pub fn same_shared(a: &ServerConfig, b: &ServerConfig) -> bool {
    serde_json::to_value(to_shared(a)).ok() == serde_json::to_value(to_shared(b)).ok()
}

/// Fields that decide how a resource is reached: other changes keep open sessions alive.
fn reach(c: &ConnectionConfig) -> serde_json::Value {
    serde_json::json!([c.kind, c.host, c.port, c.username, c.database, c.redis_db, c.sqlite_path, c.s3, c.mqtt, c.influx])
}

/// Stores a secret; true if it changed.
async fn store_secret(id: &str, kind: &str, value: Option<&str>) -> Result<bool> {
    let value = value.filter(|v| !v.is_empty());
    if secrets::get(id, kind).await?.as_deref() == value {
        return Ok(false);
    }
    match value {
        Some(v) => secrets::set(id, kind, v).await?,
        None => secrets::delete(id, kind).await?,
    }
    Ok(true)
}

/// Removes a server, its resources and their secrets from this computer.
pub async fn forget_server(store: &Store, id: &str) -> Result<()> {
    for r in store.list_raw().await?.into_iter().filter(|r| r.server_id == id) {
        store.delete(&r.id).await?;
        secrets::delete(&r.id, secrets::DB_PASSWORD).await?;
    }
    store.delete_server(id).await?;
    secrets::delete(id, secrets::SSH_SECRET).await?;
    // Personal, never in the team archive: the sudo password remembered on this Mac.
    secrets::delete(id, crate::sinlog::units::SUDO_SECRET).await?;
    crate::api::forget_server(store, id).await?;
    super::investigations::forget_server(store, id).await?;
    Ok(())
}

/// Mirrors the archive into the local store. Only called after a successful pull, so a
/// server that cannot be reached never deletes anything locally.
pub async fn sync(store: &Store, repo: &Repo, key: &TeamKey) -> Result<SyncReport> {
    let (meta, entries) = repo.pull().await?;
    if !crypto::verify(&meta, key) {
        anyhow::bail!("la passphrase salvata non apre più l'archivio del team (è stato ricreato?): scollega il team e ricollegalo");
    }
    let locals = store.list_servers().await?;
    let raw = store.list_raw().await?;
    let mut report = SyncReport::default();
    let mut seen = HashSet::new();
    for e in entries {
        let id = e.envelope.id.clone();
        seen.insert(id.clone());
        let local = locals.iter().find(|c| c.id == id);
        if local.and_then(|c| c.share.as_ref()).and_then(|s| s.remote_rev.as_deref()) == Some(e.rev.as_str()) {
            continue;
        }
        let payload = match open_envelope(key, &e.envelope) {
            Ok(p) => p,
            Err(err) => {
                report.errors.push(format!("{id}: {err:#}"));
                continue;
            }
        };
        let info = ShareInfo { remote_rev: Some(e.rev), updated_by: Some(e.envelope.updated_by), updated_at: Some(e.envelope.updated_at) };
        let merged = merge_remote(local, payload.server, info);
        let mut reconnect = local.is_some_and(|l| l.ssh.as_ref().map(|s| (&s.host, s.port, &s.user)) != merged.ssh.as_ref().map(|s| (&s.host, s.port, &s.user)));
        if merged.ssh.as_ref().is_some_and(|s| s.auth == SshAuth::Password) {
            reconnect |= store_secret(&id, secrets::SSH_SECRET, payload.ssh_password.as_deref()).await?;
        }
        store.upsert_server(&merged).await?;
        let mut keep = HashSet::new();
        for r in payload.resources {
            keep.insert(r.config.id.clone());
            let before = raw.iter().find(|c| c.id == r.config.id);
            let mut cfg = r.config;
            // SQLite files are personal: keep the local path.
            cfg.sqlite_path = before.and_then(|b| b.sqlite_path.clone());
            reconnect |= before.is_some_and(|b| reach(b) != reach(&cfg));
            reconnect |= store_secret(&cfg.id, secrets::DB_PASSWORD, r.db_password.as_deref()).await?;
            store.upsert(&cfg).await?;
        }
        // SQLite files are never shared: they stay as they are.
        for gone in raw.iter().filter(|c| c.server_id == id && c.kind != crate::model::DbKind::Sqlite && !keep.contains(&c.id)) {
            store.delete(&gone.id).await?;
            secrets::delete(&gone.id, secrets::DB_PASSWORD).await?;
            reconnect = true;
        }
        if let Some(api) = payload.api
            && crate::api::share::apply_remote(store, &id, api).await?
        {
            report.api_changed.push(id.clone());
        }
        if reconnect {
            report.reconnect_ids.push(id);
        }
        if local.is_some() { &mut report.updated } else { &mut report.added }.push(merged.name);
    }
    for c in locals.iter().filter(|c| c.share.is_some() && !seen.contains(&c.id)) {
        forget_server(store, &c.id).await?;
        report.reconnect_ids.push(c.id.clone());
        report.removed.push(c.name.clone());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SshConfig;
    use crate::team::crypto::{KdfParams, new_meta};
    use crate::team::repo::Transport;

    fn server(id: &str, auth: SshAuth) -> ServerConfig {
        ServerConfig {
            id: id.into(),
            name: "globex".into(),
            group: "Globex".into(),
            ssh: Some(SshConfig { host: "sinlog-globex".into(), port: 22, user: "dev".into(), auth }),
            ..Default::default()
        }
    }

    fn db(id: &str, server: &str) -> ConnectionConfig {
        let mut c: ConnectionConfig = serde_json::from_str(r#"{"name":"sinlog","kind":"mysql"}"#).unwrap();
        c.id = id.into();
        c.server_id = server.into();
        c.host = "127.0.0.1".into();
        c
    }

    fn snap<'a>(s: &'a ServerConfig, ssh: Option<&str>, resources: Vec<(ConnectionConfig, &str)>) -> Snapshot<'a> {
        Snapshot { server: s, ssh_secret: ssh.map(Into::into), resources: resources.into_iter().map(|(c, p)| (c, Some(p.to_string()))).collect(), api: None }
    }

    #[test]
    fn personal_fields_stay_local() {
        let (_, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        let mine = server("a", SshAuth::Key { path: "~/.ssh/id_work".into() });
        let env = seal(&key, &snap(&mine, Some("key passphrase"), vec![(db("r", "a"), "db")]), "anna").unwrap();
        let plain = String::from_utf8(crypto::open(&key, b"a", &env.payload).unwrap()).unwrap();
        assert!(!plain.contains("id_work") && !plain.contains("key passphrase"), "{plain}");
        let p = open_envelope(&key, &env).unwrap();
        assert_eq!(p.server.ssh.as_ref().unwrap().auth, SshAuth::Agent);
        assert_eq!(p.resources[0].db_password.as_deref(), Some("db"));
        assert_eq!(p.resources[0].config.server_id, "a");

        // A colleague with their own key keeps it; a new colleague gets the agent.
        let theirs = server("a", SshAuth::Key { path: "~/.ssh/id_marco".into() });
        let m = merge_remote(Some(&theirs), p.server.clone(), ShareInfo::default());
        assert_eq!(m.ssh.unwrap().auth, SshAuth::Key { path: "~/.ssh/id_marco".into() });
        assert_eq!(merge_remote(None, p.server, ShareInfo::default()).ssh.unwrap().auth, SshAuth::Agent);

        // Password auth belongs to the server: shared with its password.
        let pw_server = server("a", SshAuth::Password);
        let env = seal(&key, &snap(&pw_server, Some("sshpw"), vec![]), "anna").unwrap();
        let p = open_envelope(&key, &env).unwrap();
        assert_eq!(p.ssh_password.as_deref(), Some("sshpw"));
        let m = merge_remote(Some(&theirs), p.server, ShareInfo::default());
        assert_eq!(m.ssh.unwrap().auth, SshAuth::Password);
    }

    #[tokio::test]
    async fn api_collection_travels_with_the_server() {
        use crate::api::{self, ApiItem};
        let base = std::env::temp_dir().join(format!("connector team api {}", uuid::Uuid::new_v4()));
        let repo = Repo::new(Transport::Local, base.join("archive").to_str().unwrap());
        let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        repo.init(&meta).await.unwrap();
        let anna = Store::open(&base.join("anna.db")).await.unwrap();
        let marco = Store::open(&base.join("marco.db")).await.unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let env_id = uuid::Uuid::new_v4().to_string();
        let it = |iid: &str, kind: &str, data: serde_json::Value| ApiItem { id: iid.into(), server_id: id.clone(), kind: kind.into(), data, updated_at: String::new() };
        api::save_items(&anna, vec![
            it("f1", "folder", serde_json::json!({ "name": "Ordini", "parentId": null, "sort": 1 })),
            it("r1", "request", serde_json::json!({ "name": "Elenco", "parentId": "f1", "method": "GET", "url": "{{base_url}}/ordini", "health": { "enabled": true } })),
            it(&env_id, "env", serde_json::json!({ "name": "Prod", "vars": [{ "key": "token", "secret": true, "enabled": true }] })),
        ]).await.unwrap();
        secrets::set(&env_id, "var:token", "segreto").await.unwrap();
        let mut s = server(&id, SshAuth::Agent);
        anna.upsert_server(&s).await.unwrap();
        let snap = snapshot(&anna, &s).await.unwrap();
        s.share = Some(push(&repo, &key, "anna", &snap, Expect::Absent).await.unwrap());

        let r = sync(&marco, &repo, &key).await.unwrap();
        assert_eq!(r.api_changed, std::slice::from_ref(&id));
        let items = api::list_items(&marco, &id).await.unwrap();
        assert_eq!(items.len(), 3);
        let req = items.iter().find(|i| i.id == "r1").unwrap();
        assert!(req.data.get("health").is_none(), "health checks are personal");
        assert_eq!(secrets::get(&env_id, "var:token").await.unwrap().as_deref(), Some("segreto"));

        // An archive written by a version without API collections leaves Marco's alone.
        let mut old = snapshot(&anna, &s).await.unwrap();
        old.api = None;
        push(&repo, &key, "vecchio", &old, expect_for(None, s.share.as_ref(), false)).await.unwrap();
        let r = sync(&marco, &repo, &key).await.unwrap();
        assert!(r.api_changed.is_empty());
        assert_eq!(api::list_items(&marco, &id).await.unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn two_clients() {
        let base = std::env::temp_dir().join(format!("connector team sync {}", uuid::Uuid::new_v4()));
        let repo = Repo::new(Transport::Local, base.join("archive").to_str().unwrap());
        let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        repo.init(&meta).await.unwrap();
        let anna = Store::open(&base.join("anna.db")).await.unwrap();
        let marco = Store::open(&base.join("marco.db")).await.unwrap();

        // Anna shares a server with one database.
        let id = uuid::Uuid::new_v4().to_string();
        let rid = uuid::Uuid::new_v4().to_string();
        let mut s = server(&id, SshAuth::Key { path: "~/.ssh/id_anna".into() });
        s.share = Some(push(&repo, &key, "anna", &snap(&s, None, vec![(db(&rid, &id), "dbpw")]), Expect::Absent).await.unwrap());
        anna.upsert_server(&s).await.unwrap();
        anna.upsert(&db(&rid, &id)).await.unwrap();

        // Marco receives it, with the password in his keychain and the agent as SSH auth.
        let r = sync(&marco, &repo, &key).await.unwrap();
        assert_eq!((r.added.len(), r.updated.len(), r.removed.len()), (1, 0, 0));
        let m = marco.get_server(&id).await.unwrap();
        assert_eq!(m.ssh.as_ref().unwrap().auth, SshAuth::Agent);
        assert_eq!(m.share.as_ref().unwrap().updated_by.as_deref(), Some("anna"));
        let res = marco.get(&rid).await.unwrap();
        assert_eq!(res.ssh.as_ref().unwrap().host, "sinlog-globex", "flattened with the server");
        assert!(res.share.is_some());
        assert_eq!(secrets::get(&rid, secrets::DB_PASSWORD).await.unwrap().as_deref(), Some("dbpw"));
        // Nothing changed: nothing to do.
        let r = sync(&marco, &repo, &key).await.unwrap();
        assert!(r.added.is_empty() && r.updated.is_empty() && r.removed.is_empty());

        // Marco switches to his key (local only) and renames it (shared).
        let mut m2 = m.clone();
        m2.ssh.as_mut().unwrap().auth = SshAuth::Key { path: "~/.ssh/id_marco".into() };
        m2.name = "Globex prod".into();
        assert!(!same_shared(&m, &m2));
        let mut only_key = m.clone();
        only_key.ssh.as_mut().unwrap().auth = SshAuth::Key { path: "~/.ssh/id_marco".into() };
        assert!(same_shared(&m, &only_key), "a personal change is not published");
        m2.share = Some(push(&repo, &key, "marco", &snap(&m2, None, vec![(db(&rid, &id), "dbpw")]), expect_for(None, m.share.as_ref(), false)).await.unwrap());
        marco.upsert_server(&m2).await.unwrap();

        // Anna saves an older copy: conflict, naming Marco.
        let err = push(&repo, &key, "anna", &snap(&s, None, vec![]), expect_for(None, s.share.as_ref(), false)).await.unwrap_err();
        assert!(matches!(AppError::from(err), AppError::TeamConflict { updated_by: Some(ref b), .. } if b == "marco"));
        // Her sync brings the rename and keeps her own key; a rename keeps sessions open.
        let opened_at = s.share.as_ref().unwrap().remote_rev.clone();
        let r = sync(&anna, &repo, &key).await.unwrap();
        assert_eq!(r.updated, ["Globex prod"]);
        assert!(r.reconnect_ids.is_empty(), "rename only: no reconnect");
        // A form opened before that sync still conflicts, although the local copy is now fresh.
        let fresh = anna.get_server(&id).await.unwrap().share;
        let err = push(&repo, &key, "anna", &snap(&s, None, vec![]), expect_for(opened_at.as_deref(), fresh.as_ref(), false)).await.unwrap_err();
        assert!(matches!(AppError::from(err), AppError::TeamConflict { .. }));
        let a = anna.get_server(&id).await.unwrap();
        assert_eq!(a.ssh.clone().unwrap().auth, SshAuth::Key { path: "~/.ssh/id_anna".into() });

        // A resource removed from the shared server goes away on the next sync.
        let snapshot = snapshot(&marco, &m2).await.unwrap();
        assert_eq!(snapshot.resources.len(), 1);
        let rev = push(&repo, &key, "marco", &snap(&m2, None, vec![]), expect_for(None, m2.share.as_ref(), false)).await.unwrap();
        let r = sync(&anna, &repo, &key).await.unwrap();
        assert_eq!(r.reconnect_ids, std::slice::from_ref(&id));
        assert!(anna.find(&rid).await.unwrap().is_none());

        // Removed from the team: Marco's copy goes away on his next sync.
        unshare(&repo, &id, expect_for(None, Some(&rev), false)).await.unwrap();
        let r = sync(&marco, &repo, &key).await.unwrap();
        assert_eq!(r.removed, ["Globex prod"]);
        assert!(marco.find_server(&id).await.unwrap().is_none());
        assert!(marco.find(&rid).await.unwrap().is_none());
        assert_eq!(secrets::get(&rid, secrets::DB_PASSWORD).await.unwrap(), None);

        // An archive that cannot be read never deletes local copies.
        marco.upsert_server(&m2).await.unwrap();
        let broken = Repo::new(Transport::Local, base.join("missing").to_str().unwrap());
        assert!(sync(&marco, &broken, &key).await.is_err());
        assert!(marco.find_server(&id).await.unwrap().is_some());
        // Wrong key: refused before touching anything.
        let (_, other) = new_meta("altra passphrase", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        assert!(sync(&marco, &repo, &other).await.is_err());
        assert!(marco.find_server(&id).await.unwrap().is_some());
        let _ = std::fs::remove_dir_all(base);
    }
}
