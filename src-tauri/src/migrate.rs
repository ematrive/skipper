//! One-off migration from «one SSH tunnel per connection» (≤ 1.4) to servers with resources.
//!
//! Connections are grouped by customer, SSH server (host, port, user, auth, secret) and
//! production flag: each group becomes a server, the connections its resources (same ids, so
//! query history, saved queries, health samples and favourites keep working). SFTP
//! connections become the server itself (same id, so their file history stays). What
//! belonged to the SSH server of a connection (file history of its «File» tab, terminal quick
//! commands) moves to the server id; the old → new map is kept in `settings` for the UI.
//!
//! Before writing, the local DB is copied next to itself (`connector.db.bak-1.4`); the old
//! per-connection SSH secrets stay in the keychain, so going back to 1.4 = restoring the copy.
use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};

use crate::model::{ConnectionConfig, DbKind, ServerConfig};
use crate::secrets;
use crate::store::Store;

const DONE_KEY: &str = "migration.servers";
/// Old connection id → server id (for the UI: tabs and favourites of File / Terminale / Host).
pub const MAP_KEY: &str = "migration.servers.map";

#[derive(Debug, Default)]
pub struct Plan {
    pub servers: Vec<ServerConfig>,
    /// Resources with `server_id` set (SFTP connections are not among them).
    pub resources: Vec<ConnectionConfig>,
    /// Connection ids that became servers (removed from `connections`).
    pub removed: Vec<String>,
    /// Old connection id → server id.
    pub map: HashMap<String, String>,
    /// Server id → SSH secret to store under it.
    pub secrets: Vec<(String, String)>,
}

/// Pure grouping (testable without keychain): `ssh_secret` gives the stored SSH secret of a connection.
pub fn plan(conns: Vec<ConnectionConfig>, ssh_secret: &HashMap<String, String>, new_id: &mut dyn FnMut() -> String) -> Plan {
    // Key: customer, SSH server (or local), production.
    type Key = (String, Option<String>, bool);
    let key = |c: &ConnectionConfig| -> Key {
        let ssh = c.ssh.as_ref().map(|s| format!("{}@{}:{}#{:?}", s.user.trim(), s.host.trim().to_lowercase(), s.port, s.auth));
        (c.group.trim().to_string(), ssh, c.production)
    };
    let mut by_key: Vec<(Key, Vec<ConnectionConfig>)> = vec![];
    for c in conns {
        let k = key(&c);
        match by_key.iter_mut().find(|(ck, _)| *ck == k) {
            Some((_, v)) => v.push(c),
            None => by_key.push((k, vec![c])),
        }
    }
    // Key passphrase / SSH password: siblings with two different stored secrets become two
    // servers; those with none join the first. With the agent a stored secret is a leftover.
    // (customer, SSH, production, secret) → the resources of one server.
    type Cluster = ((String, Option<String>, bool, String), Vec<ConnectionConfig>);
    let mut clusters: Vec<Cluster> = vec![];
    for ((group, ssh, production), items) in by_key {
        let uses_secret = items[0].ssh.as_ref().is_some_and(|s| !matches!(s.auth, crate::model::SshAuth::Agent));
        let secret_of = |c: &ConnectionConfig| if uses_secret { ssh_secret.get(&c.id).cloned().unwrap_or_default() } else { String::new() };
        let mut subs: Vec<(String, Vec<ConnectionConfig>)> = vec![];
        let mut without = vec![];
        for c in items {
            let sec = secret_of(&c);
            if sec.is_empty() {
                without.push(c);
                continue;
            }
            match subs.iter_mut().find(|(s, _)| *s == sec) {
                Some((_, v)) => v.push(c),
                None => subs.push((sec, vec![c])),
            }
        }
        match subs.first_mut() {
            Some((_, v)) => v.extend(without),
            None => subs.push((String::new(), without)),
        }
        for (sec, v) in subs {
            clusters.push(((group.clone(), ssh.clone(), production, sec), v));
        }
    }
    let per_group = |g: &str, clusters: &[Cluster]| clusters.iter().filter(|((cg, ..), _)| cg == g).count();
    let mut out = Plan::default();
    for ((group, _, production, secret), items) in &clusters {
        // Several SFTP connections on the same server: the first becomes the server, the
        // others keep their id as an alias (their start folder is lost, the server is the same).
        let sftp: Vec<&ConnectionConfig> = items.iter().filter(|c| c.kind == DbKind::Sftp).collect();
        let first = &items[0];
        let id = sftp.first().map(|c| c.id.clone()).unwrap_or_else(&mut *new_id);
        let ssh = first.ssh.clone();
        let name = match (sftp.first(), &ssh) {
            (Some(s), _) => s.name.clone(),
            _ if !group.is_empty() && per_group(group, &clusters) == 1 => group.clone(),
            (_, Some(s)) => format!("{}{}", s.host, if *production { " (produzione)" } else { "" }),
            (_, None) => "Locale".to_string(),
        };
        let resources: Vec<&ConnectionConfig> = items.iter().filter(|c| c.kind != DbKind::Sftp).collect();
        let default_resource = resources.iter().find(|c| !c.kind.is_files() && !c.kind.is_broker() && !c.kind.is_timeseries() && !c.kind.is_desktop() && !c.kind.is_web() && c.kind != DbKind::Redis).or(resources.first()).map(|c| c.id.clone());
        let app_path = items.iter().find_map(|c| c.app_path.clone().filter(|p| !p.trim().is_empty()));
        let server = ServerConfig {
            id: id.clone(),
            name,
            group: group.clone(),
            color: items.iter().find_map(|c| c.color.clone()),
            production: *production,
            tags: sftp.first().map(|c| c.tags.clone()).unwrap_or_default(),
            notes: sftp.iter().map(|c| c.notes.trim()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join("\n\n"),
            ssh: ssh.clone(),
            app_path: app_path.clone(),
            apps: vec![],
            start_path: sftp.first().and_then(|c| c.start_path.clone()),
            default_resource,
            agents: false,
            brave: false,
            forward_agent: false,
            agent_user: None,
            ntfy_topics: vec![],
            netbird_peer: None,
            tunnels: vec![],
            mail_domains: vec![],
            share: None,
        };
        // The server's id may be an SFTP connection's, whose own entry may be empty: always write.
        if ssh.is_some() && !secret.is_empty() && ssh_secret.get(&id) != Some(secret) {
            out.secrets.push((id.clone(), secret.clone()));
        }
        for c in items {
            out.map.insert(c.id.clone(), id.clone());
            if c.kind == DbKind::Sftp {
                out.removed.push(c.id.clone());
                continue;
            }
            let mut r = c.clone();
            r.server_id = id.clone();
            r.share = None;
            // The server's default app path is enough when it is the same.
            if r.app_path == app_path {
                r.app_path = None;
            }
            out.resources.push(r);
        }
        out.servers.push(server);
    }
    out
}

/// Runs the migration once (no-op afterwards or on a fresh install).
pub async fn run(store: &Store, db_path: &Path) -> Result<()> {
    if store.get_setting::<bool>(DONE_KEY).await?.unwrap_or(false) {
        return Ok(());
    }
    let conns: Vec<ConnectionConfig> = store.list_raw().await?.into_iter().filter(|c| c.server_id.is_empty()).collect();
    if conns.is_empty() {
        return store.set_setting(DONE_KEY, Some(&true)).await;
    }
    // Snapshot first: going back to 1.4 = putting this file back.
    let backup = db_path.with_file_name(format!("{}.bak-1.4", db_path.file_name().and_then(|n| n.to_str()).unwrap_or("connector.db")));
    if !backup.exists() {
        sqlx::query("VACUUM INTO ?").bind(backup.to_string_lossy().to_string()).execute(store.pool()).await.context("copia di sicurezza del DB locale")?;
    }
    let mut ssh_secret = HashMap::new();
    for c in conns.iter().filter(|c| c.ssh.is_some()) {
        if let Some(s) = secrets::get(&c.id, secrets::SSH_SECRET).await.unwrap_or(None) {
            ssh_secret.insert(c.id.clone(), s);
        }
    }
    let plan = plan(conns, &ssh_secret, &mut || uuid::Uuid::new_v4().to_string());
    // Keychain additions first (harmless if the DB part fails and runs again).
    for (id, secret) in &plan.secrets {
        secrets::set(id, secrets::SSH_SECRET, secret).await?;
    }
    let mut tx = store.pool().begin().await?;
    for s in &plan.servers {
        sqlx::query("INSERT INTO servers (id, data) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
            .bind(&s.id)
            .bind(serde_json::to_string(s)?)
            .execute(&mut *tx)
            .await?;
    }
    for r in &plan.resources {
        sqlx::query("UPDATE connections SET data = ? WHERE id = ?")
            .bind(serde_json::to_string(&crate::model::strip_server_fields(r))?)
            .bind(&r.id)
            .execute(&mut *tx)
            .await?;
    }
    for id in &plan.removed {
        sqlx::query("DELETE FROM connections WHERE id = ?").bind(id).execute(&mut *tx).await?;
    }
    for (old, server) in &plan.map {
        // «File» of a database connection (`ssh:<id>`) and other SFTP connections on the same
        // server → the server's file system. S3 resources keep their own id as fs id.
        let mut from = vec![format!("{}{old}", crate::files::SSH_PREFIX)];
        if plan.removed.contains(old) && old != server {
            from.push(old.clone());
        }
        for f in from {
            sqlx::query("UPDATE file_history SET fs_id = ? WHERE fs_id = ?").bind(server).bind(&f).execute(&mut *tx).await?;
        }
        sqlx::query("UPDATE quick_commands SET conn_id = ? WHERE conn_id = ?").bind(server).bind(old).execute(&mut *tx).await?;
    }
    let mut previous: HashMap<String, String> = store.get_setting(MAP_KEY).await?.unwrap_or_default();
    previous.extend(plan.map.clone());
    for (k, v) in [(DONE_KEY, serde_json::to_string(&true)?), (MAP_KEY, serde_json::to_string(&previous)?)] {
        sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(k)
            .bind(v)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    log::info!("migrazione: {} server da {} connessioni", plan.servers.len(), plan.map.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SshAuth, SshConfig};

    fn conn(id: &str, kind: &str, group: &str, ssh_host: Option<&str>, production: bool) -> ConnectionConfig {
        let mut c: ConnectionConfig = serde_json::from_value(serde_json::json!({ "name": id, "kind": kind })).unwrap();
        c.id = id.into();
        c.group = group.into();
        c.production = production;
        c.host = "127.0.0.1".into();
        c.ssh = ssh_host.map(|h| SshConfig { host: h.into(), port: 22, user: "dev".into(), auth: SshAuth::Agent });
        c
    }

    fn with_auth(id: &str, group: &str, auth: SshAuth) -> ConnectionConfig {
        let mut c = conn(id, "mysql", group, Some(&group.to_lowercase()), false);
        c.ssh.as_mut().unwrap().auth = auth;
        c
    }
    fn pw(id: &str, group: &str) -> ConnectionConfig {
        with_auth(id, group, SshAuth::Password)
    }
    fn key(id: &str, group: &str) -> ConnectionConfig {
        with_auth(id, group, SshAuth::Key { path: "~/.ssh/id".into() })
    }

    #[test]
    fn groups_by_customer_server_and_production() {
        let mut n = 0;
        let mut next = || {
            n += 1;
            format!("srv{n}")
        };
        let mut sftp = conn("files", "sftp", "Acme", Some("acme-prod"), true);
        sftp.start_path = Some("/var/www".into());
        let conns = vec![
            conn("db1", "mysql", "Acme", Some("acme-prod"), true),
            conn("db2", "mysql", "Acme", Some("ACME-prod"), true),
            conn("redis", "redis", "Acme", Some("acme-prod"), true),
            sftp,
            conn("staging", "mysql", "Acme", Some("acme-prod"), false),
            conn("local", "postgres", "Dev", None, false),
            pw("pw1", "Beta"),
            pw("pw2", "Beta"),
            // Agent auth with a leftover stored secret: still the Acme production server.
            conn("leftover", "mysql", "Acme", Some("acme-prod"), true),
            key("k1", "Gamma"),
            key("k2", "Gamma"),
        ];
        let secrets = HashMap::from([
            ("pw1".to_string(), "a".to_string()),
            ("pw2".to_string(), "b".to_string()),
            ("leftover".to_string(), "old".to_string()),
            ("k2".to_string(), "passphrase".to_string()),
        ]);
        let p = plan(conns, &secrets, &mut next);
        // Acme prod (SFTP id reused), Acme staging, Dev local, Beta ×2 (different passwords), Gamma.
        assert_eq!(p.servers.len(), 6, "{:#?}", p.servers);
        assert_eq!(p.map["leftover"], "files");
        // Key auth: one with the passphrase, one without → one server, with the passphrase.
        assert_eq!(p.map["k1"], p.map["k2"]);
        assert!(p.secrets.contains(&(p.map["k1"].clone(), "passphrase".to_string())));
        let prod = p.servers.iter().find(|s| s.id == "files").unwrap();
        assert!(prod.production);
        assert_eq!(prod.start_path.as_deref(), Some("/var/www"));
        assert_eq!(prod.default_resource.as_deref(), Some("db1"));
        assert_eq!(p.map["db2"], "files");
        assert_eq!(p.map["redis"], "files");
        assert_eq!(p.removed, ["files"]);
        assert!(!p.resources.iter().any(|r| r.id == "files"));
        let staging = &p.map["staging"];
        assert_ne!(staging, "files");
        assert!(p.servers.iter().find(|s| &s.id == staging).unwrap().name.starts_with("acme-prod"));
        let local = p.servers.iter().find(|s| s.id == p.map["local"]).unwrap();
        assert!(local.ssh.is_none());
        assert_eq!(local.name, "Dev");
        assert_ne!(p.map["pw1"], p.map["pw2"]);
        assert_eq!(p.secrets.len(), 3, "{:?}", p.secrets);
    }

    #[tokio::test]
    async fn run_once_with_remaps() {
        let dir = std::env::temp_dir().join(format!("connector migrate {}", uuid::Uuid::new_v4()));
        let path = dir.join("app.db");
        let store = Store::open(&path).await.unwrap();
        let legacy = |c: &ConnectionConfig| serde_json::to_string(c).unwrap();
        let mut s3 = conn("bucket", "s3", "Acme", Some("acme"), false);
        s3.s3 = Some(Default::default());
        let rows = [conn("db", "mysql", "Acme", Some("acme"), false), conn("files", "sftp", "Acme", Some("acme"), false), conn("files2", "sftp", "Acme", Some("acme"), false), s3];
        for c in &rows {
            // As written by 1.4: server fields on the connection, no serverId.
            sqlx::query("INSERT INTO connections (id, data) VALUES (?, ?)").bind(&c.id).bind(legacy(c)).execute(store.pool()).await.unwrap();
        }
        secrets::set("db", secrets::SSH_SECRET, "pp").await.unwrap();
        for (fs, path) in [("ssh:db", "/db"), ("files2", "/f2"), ("bucket", "/b")] {
            store.add_file_version(fs, path, "x").await.unwrap();
        }
        sqlx::query("INSERT INTO quick_commands (id, conn_id, name, command) VALUES ('q', 'db', 'n', 'ls')").execute(store.pool()).await.unwrap();

        run(&store, &path).await.unwrap();
        assert!(dir.join("app.db.bak-1.4").exists(), "backup written");
        let servers = store.list_servers().await.unwrap();
        // SFTP, S3 and DB on the same server (agent auth: the leftover secret does not matter).
        assert_eq!(servers.len(), 1, "{servers:#?}");
        let db = store.get("db").await.unwrap();
        assert_eq!(db.ssh.as_ref().unwrap().host, "acme");
        assert_eq!(db.server_id, "files");
        assert!(store.find("files").await.unwrap().is_none() && store.find_server("files").await.unwrap().is_some());
        assert_eq!(store.get("files").await.unwrap().kind, DbKind::Sftp, "a server resolves as its SFTP pseudo-connection");
        assert_eq!(store.list_file_versions("files", "/db").await.unwrap().len(), 1, "ssh:db → its server");
        assert_eq!(store.list_file_versions("files", "/f2").await.unwrap().len(), 1, "files2 alias → files");
        assert_eq!(store.list_file_versions("bucket", "/b").await.unwrap().len(), 1, "S3 keeps its own history");
        assert_eq!(store.list_quick(Some(&db.server_id)).await.unwrap().len(), 1);
        let map: HashMap<String, String> = store.get_setting(MAP_KEY).await.unwrap().unwrap();
        assert_eq!(map["files2"], "files");

        // Second start: nothing changes.
        let before = serde_json::to_string(&store.list().await.unwrap()).unwrap();
        run(&store, &path).await.unwrap();
        assert_eq!(serde_json::to_string(&store.list().await.unwrap()).unwrap(), before);
        assert_eq!(store.list_servers().await.unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
