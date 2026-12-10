//! API collections travel with their shared server in the team archive: folders, requests,
//! environments and the secret values of the environments (the archive is encrypted, like
//! the database passwords). History and health checks stay personal.
//!
//! Edits are published a few seconds after the last change. Items changed here and not yet
//! published («dirty») win over the archive when a colleague's version arrives; the rest
//! of the collection follows the archive.
use std::collections::{BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::{delete_items, list_items, save_items, secret_keys, secret_kind, ApiItem};
use crate::error::AppError;
use crate::manager::AppState;
use crate::secrets;
use crate::store::Store;

const DIRTY_KEY: &str = "api.dirty";
/// Servers whose collection has already been exchanged with the archive.
const SEEN_KEY: &str = "api.seen";
/// Quiet time before publishing (typing in a request saves every half second).
const PUBLISH_AFTER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedApi {
    pub items: Vec<ApiItem>,
    /// Environment id → secret variable → value.
    #[serde(default)]
    pub secrets: HashMap<String, HashMap<String, String>>,
}

/// Items changed or deleted here since the last publication, per server.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Dirty {
    #[serde(default)]
    pub changed: BTreeSet<String>,
    #[serde(default)]
    pub deleted: BTreeSet<String>,
}

impl Dirty {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.deleted.is_empty()
    }
}

/// The personal part of a request (health check) is not shared.
fn shared_item(it: &ApiItem) -> ApiItem {
    let mut it = it.clone();
    if let Some(o) = it.data.as_object_mut() {
        o.remove("health");
    }
    it
}

async fn seen(store: &Store) -> Result<BTreeSet<String>> {
    Ok(store.get_setting(SEEN_KEY).await?.unwrap_or_default())
}

async fn set_seen(store: &Store, server_id: &str) -> Result<()> {
    let mut s = seen(store).await?;
    if s.insert(server_id.to_string()) {
        store.set_setting(SEEN_KEY, Some(&s)).await?;
    }
    Ok(())
}

/// What gets published for a server. From now on the archive has this collection, so the
/// next one received replaces it (see `apply_remote`).
pub async fn snapshot(store: &Store, server_id: &str) -> Result<SharedApi> {
    set_seen(store, server_id).await?;
    let items = list_items(store, server_id).await?;
    let mut secrets_map = HashMap::new();
    for env in items.iter().filter(|i| i.kind == "env") {
        let mut values = HashMap::new();
        for k in secret_keys(env) {
            if let Some(v) = secrets::get(&env.id, &secret_kind(&k)).await? {
                values.insert(k, v);
            }
        }
        if !values.is_empty() {
            secrets_map.insert(env.id.clone(), values);
        }
    }
    Ok(SharedApi { items: items.iter().map(shared_item).collect(), secrets: secrets_map })
}

async fn all_dirty(store: &Store) -> Result<HashMap<String, Dirty>> {
    Ok(store.get_setting(DIRTY_KEY).await?.unwrap_or_default())
}

pub async fn dirty(store: &Store, server_id: &str) -> Result<Dirty> {
    Ok(all_dirty(store).await?.remove(server_id).unwrap_or_default())
}

/// Servers with changes not yet published.
pub async fn dirty_servers(store: &Store) -> Result<Vec<String>> {
    Ok(all_dirty(store).await?.into_iter().filter(|(_, d)| !d.is_empty()).map(|(s, _)| s).collect())
}

/// Serializes the read-modify-write of the dirty sets.
static DIRTY_LOCK: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

pub async fn mark(store: &Store, server_id: &str, changed: &[String], deleted: &[String]) -> Result<()> {
    let _l = DIRTY_LOCK.lock().await;
    let mut all = all_dirty(store).await?;
    let d = all.entry(server_id.to_string()).or_default();
    for id in changed {
        d.changed.insert(id.clone());
        d.deleted.remove(id);
    }
    for id in deleted {
        d.changed.remove(id);
        d.deleted.insert(id.clone());
    }
    store.set_setting(DIRTY_KEY, Some(&all)).await
}

/// Forgets what was published (`done`); changes made meanwhile stay.
pub async fn clear(store: &Store, server_id: &str, done: &Dirty) -> Result<()> {
    let _l = DIRTY_LOCK.lock().await;
    let mut all = all_dirty(store).await?;
    if let Some(d) = all.get_mut(server_id) {
        d.changed.retain(|id| !done.changed.contains(id));
        d.deleted.retain(|id| !done.deleted.contains(id));
        if d.is_empty() {
            all.remove(server_id);
        }
    }
    store.set_setting(DIRTY_KEY, Some(&all)).await
}

/// The archive's collection for a server, keeping what was changed here and not yet
/// published, and this user's health checks. True when something changed locally.
pub async fn apply_remote(store: &Store, server_id: &str, remote: SharedApi) -> Result<bool> {
    let local = list_items(store, server_id).await?;
    // The first collection received for a server: requests made here before it was shared
    // (or before collections were shared) are kept and published, not deleted.
    if !seen(store).await?.contains(server_id) {
        let only_here: Vec<String> = local.iter().filter(|l| !remote.items.iter().any(|r| r.id == l.id)).map(|l| l.id.clone()).collect();
        if !only_here.is_empty() {
            mark(store, server_id, &only_here, &[]).await?;
        }
        set_seen(store, server_id).await?;
    }
    let d = dirty(store, server_id).await?;
    let mut keep = BTreeSet::new();
    let mut save = Vec::new();
    for mut r in remote.items {
        if d.deleted.contains(&r.id) {
            continue;
        }
        keep.insert(r.id.clone());
        let mine = local.iter().find(|l| l.id == r.id);
        if d.changed.contains(&r.id) && mine.is_some() {
            continue;
        }
        r.server_id = server_id.to_string();
        if let Some(h) = mine.and_then(|m| m.data.get("health")).cloned()
            && let Some(o) = r.data.as_object_mut()
        {
            o.insert("health".into(), h);
        }
        if mine.is_none_or(|m| m.data != r.data || m.kind != r.kind) {
            save.push(r);
        }
    }
    let gone: Vec<String> = local.iter().filter(|l| !keep.contains(&l.id) && !d.changed.contains(&l.id)).map(|l| l.id.clone()).collect();
    let changed = !save.is_empty() || !gone.is_empty();
    if !gone.is_empty() {
        delete_items(store, &gone).await?;
    }
    if !save.is_empty() {
        save_items(store, save).await?;
    }
    for (env_id, values) in remote.secrets {
        if d.changed.contains(&env_id) || d.deleted.contains(&env_id) {
            continue;
        }
        for (k, v) in values {
            let kind = secret_kind(&k);
            if secrets::get(&env_id, &kind).await?.as_deref() != Some(v.as_str()) {
                secrets::set(&env_id, &kind, &v).await?;
            }
        }
    }
    Ok(changed)
}

/// After a local change: remembered, and published soon when the server is shared.
pub async fn changed(app: &AppHandle, state: &AppState, server_id: &str, changed: &[String], deleted: &[String]) -> Result<()> {
    let shared = state.store.find_server(server_id).await?.is_some_and(|s| s.share.is_some());
    if !shared {
        return Ok(());
    }
    mark(&state.store, server_id, changed, deleted).await?;
    schedule(app.clone(), server_id.to_string());
    Ok(())
}

static GENERATION: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

/// Publishes after `PUBLISH_AFTER` without further changes; the UI hears `api:shared` or
/// `api:share-error` (the changes stay and go out with the next sync).
pub fn schedule(app: AppHandle, server_id: String) {
    let generation = {
        let mut g = GENERATION.lock().unwrap();
        let n = g.entry(server_id.clone()).or_default();
        *n += 1;
        *n
    };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PUBLISH_AFTER).await;
        if GENERATION.lock().unwrap().get(&server_id) != Some(&generation) {
            return;
        }
        let state = app.state::<AppState>();
        let r = {
            let _team = state.team_lock.lock().await;
            publish_locked(&state, &server_id).await
        };
        match r {
            Ok(()) => {
                let _ = app.emit("api:shared", &server_id);
            }
            Err(e) => {
                log::warn!("API non pubblicate sul team: {e:#}");
                let _ = app.emit("api:share-error", format!("{e:#}"));
            }
        }
    });
}

fn is_conflict(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<AppError>(), Some(AppError::TeamConflict { .. }))
}

/// Publishes a shared server whose collection changed here. On a conflict (a colleague
/// published meanwhile) syncs first, which keeps the local changes, then retries once.
/// Callers hold `team_lock`.
pub async fn publish_locked(state: &AppState, server_id: &str) -> Result<()> {
    let before = dirty(&state.store, server_id).await?;
    if before.is_empty() {
        return Ok(());
    }
    let Some(mut server) = state.store.find_server(server_id).await? else {
        return clear(&state.store, server_id, &before).await;
    };
    if server.share.is_none() {
        return clear(&state.store, server_id, &before).await;
    }
    let (repo, key, team) = crate::team::open(state).await?;
    for attempt in 0..2 {
        let snap = crate::team::sync::snapshot(&state.store, &server).await?;
        let expect = crate::team::sync::expect_for(None, server.share.as_ref(), false);
        match crate::team::sync::push(&repo, &key, &team.display_name, &snap, expect).await {
            Ok(info) => {
                server.share = Some(info);
                state.store.upsert_server(&server).await?;
                return clear(&state.store, server_id, &before).await;
            }
            Err(e) if attempt == 0 && is_conflict(&e) => {
                crate::team::sync_locked(state, &repo, &key).await?;
                match state.store.find_server(server_id).await? {
                    Some(s) if s.share.is_some() => server = s,
                    // Removed from the team by a colleague meanwhile.
                    _ => return Ok(()),
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(id: &str, kind: &str, data: serde_json::Value) -> ApiItem {
        ApiItem { id: id.into(), server_id: "s".into(), kind: kind.into(), data, updated_at: String::new() }
    }

    #[tokio::test]
    async fn remote_merge_keeps_local_changes() {
        let dir = std::env::temp_dir().join(format!("connector-api-share-{}", uuid::Uuid::new_v4()));
        let store = Store::open(&dir.join("a.db")).await.unwrap();
        save_items(
            &store,
            vec![
                item("a", "request", json!({ "name": "A locale", "health": { "enabled": true } })),
                item("b", "request", json!({ "name": "B" })),
                item("c", "request", json!({ "name": "C da togliere" })),
                item("new", "request", json!({ "name": "Nuova, non pubblicata" })),
                item("e", "env", json!({ "name": "Prod", "vars": [{ "key": "token", "secret": true }] })),
            ],
        )
        .await
        .unwrap();
        // Already exchanged with the archive (the first time is a union: see below).
        set_seen(&store, "s").await.unwrap();
        mark(&store, "s", &["new".into(), "b".into()], &["gone".into()]).await.unwrap();
        let remote = SharedApi {
            items: vec![
                item("a", "request", json!({ "name": "A dal collega" })),
                item("b", "request", json!({ "name": "B dal collega" })),
                item("gone", "request", json!({ "name": "cancellata qui" })),
                item("d", "folder", json!({ "name": "D nuova" })),
                item("e", "env", json!({ "name": "Prod", "vars": [{ "key": "token", "secret": true }] })),
            ],
            secrets: [("e".to_string(), [("token".to_string(), "t1".to_string())].into())].into(),
        };
        assert!(apply_remote(&store, "s", remote).await.unwrap());
        let names: BTreeSet<String> = list_items(&store, "s").await.unwrap().iter().map(|i| i.data["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["A dal collega", "B", "D nuova", "Nuova, non pubblicata", "Prod"].into_iter().map(String::from).collect());
        // The health check stays personal.
        let a = super::super::get_item(&store, "a").await.unwrap().unwrap();
        assert_eq!(a.data["health"]["enabled"], true);
        assert_eq!(secrets::get("e", "var:token").await.unwrap().as_deref(), Some("t1"));
        // Published snapshot: no health, secrets included.
        let snap = snapshot(&store, "s").await.unwrap();
        assert!(snap.items.iter().all(|i| i.data.get("health").is_none()));
        assert_eq!(snap.secrets["e"]["token"], "t1");
        // Clearing forgets only what was published.
        let done = dirty(&store, "s").await.unwrap();
        mark(&store, "s", &["later".into()], &[]).await.unwrap();
        clear(&store, "s", &done).await.unwrap();
        assert_eq!(dirty(&store, "s").await.unwrap().changed, ["later".to_string()].into());
    }

    #[tokio::test]
    async fn first_collection_received_is_a_union() {
        let dir = std::env::temp_dir().join(format!("connector-api-first-{}", uuid::Uuid::new_v4()));
        let store = Store::open(&dir.join("m.db")).await.unwrap();
        // Requests made here while collections were local only.
        save_items(&store, vec![item("mine", "request", json!({ "name": "Mia" }))]).await.unwrap();
        let remote = SharedApi { items: vec![item("theirs", "request", json!({ "name": "Del collega" }))], secrets: HashMap::new() };
        apply_remote(&store, "s", remote.clone()).await.unwrap();
        assert_eq!(list_items(&store, "s").await.unwrap().len(), 2, "nothing of mine deleted");
        assert!(dirty(&store, "s").await.unwrap().changed.contains("mine"), "mine goes to the archive");
        // Once published, the archive is the reference: a later version without it removes it.
        clear(&store, "s", &dirty(&store, "s").await.unwrap()).await.unwrap();
        apply_remote(&store, "s", remote).await.unwrap();
        assert_eq!(list_items(&store, "s").await.unwrap().len(), 1);
    }
}
