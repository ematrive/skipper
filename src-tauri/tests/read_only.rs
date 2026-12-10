//! Resources marked «sola lettura» refuse changes (no database needed).
use connector_lib::manager::AppState;
use connector_lib::model::{ConnectionConfig, ServerConfig};
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;

#[tokio::test]
async fn read_only_resources_refuse_changes() {
    let dir = std::env::temp_dir().join(format!("connector-ro-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let srv: ServerConfig = serde_json::from_value(serde_json::json!({ "id": "s", "name": "replica", "group": "g" })).unwrap();
    store.upsert_server(&srv).await.unwrap();
    for (id, ro) in [("rep", true), ("main", false)] {
        let mut c: ConnectionConfig = serde_json::from_value(serde_json::json!({ "id": id, "serverId": "s", "name": format!("db {id}"), "kind": "mysql" })).unwrap();
        c.read_only = ro;
        store.upsert(&c).await.unwrap();
    }
    // Older stored resources have no field: writable.
    assert!(!serde_json::from_value::<ConnectionConfig>(serde_json::json!({ "name": "x", "kind": "mysql" })).unwrap().read_only);
    let state = AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew));
    let e = connector_lib::commands::writable(&state, "rep").await.unwrap_err();
    let msg = serde_json::to_string(&e).unwrap();
    assert!(msg.contains("sola lettura") && msg.contains("db rep"), "{msg}");
    connector_lib::commands::writable(&state, "main").await.unwrap();
    // Servers and unknown ids (File, Terminale) are not resources: not blocked here.
    connector_lib::commands::writable(&state, "s").await.unwrap();
    assert!(state.store.get("rep").await.unwrap().read_only, "kept by the store");
}
