//! Same command on several SSH servers against dev/ sshd (127.0.0.1:2222). CONNECTOR_IT=1.
use std::path::PathBuf;

use connector_lib::manager::AppState;
use connector_lib::model::ServerConfig;
use connector_lib::sinlog::multicmd::multi_exec;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;

fn conn(id: &str, port: u16, key: &str) -> ServerConfig {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": format!("srv {id}"), "group": "test", "appPath": "/srv/app/",
        "ssh": { "host": "127.0.0.1", "port": port, "user": "dev", "auth": { "type": "key", "path": key } }
    }))
    .unwrap()
}

#[tokio::test]
async fn same_command_on_many_servers() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let key = key.to_string_lossy();
    let dir = std::env::temp_dir().join(format!("connector-mc-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    for c in [conn("ok1", 2222, &key), conn("ok2", 2222, &key), conn("down", 2299, &key)] {
        store.upsert_server(&c).await.unwrap();
    }
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = AppState::new(store, pool);

    let r = multi_exec(&state, vec!["ok1".into(), "down".into(), "ok2".into()], "echo hi {app}; echo oops >&2; exit 3".into(), 20).await;
    assert_eq!(r.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["ok1", "down", "ok2"], "order of the request");
    assert_eq!(r[0].command, "echo hi /srv/app; echo oops >&2; exit 3");
    assert_eq!(r[0].stdout.trim(), "hi /srv/app");
    assert_eq!(r[0].stderr.trim(), "oops");
    assert_eq!(r[0].exit_code, Some(3));
    assert_eq!(r[0].name, "test / srv ok1");
    assert!(r[1].error.is_some(), "unreachable server: {:?}", r[1]);
    assert_eq!(r[2].exit_code, Some(3));

    // A command that never ends is cut at the timeout.
    let r = multi_exec(&state, vec!["ok1".into()], "sleep 30".into(), 5).await;
    assert!(r[0].error.as_deref().unwrap_or("").contains("interrotto"), "{:?}", r[0]);
    std::fs::remove_dir_all(&dir).ok();
}
