//! Server timeline: production log, monitor changes and the app's commits over SSH.
//! Needs CONNECTOR_IT=1 and `docker compose up -d --wait sshd` in dev/.
use std::path::PathBuf;

use connector_lib::manager::AppState;
use connector_lib::model::ServerConfig;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::{HealthSample, Store};

#[tokio::test(flavor = "multi_thread")]
async fn timeline_merges_sources() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-tl-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let app = format!("/tmp/tl-app-{}", uuid::Uuid::new_v4().simple());
    let srv: ServerConfig = serde_json::from_value(serde_json::json!({
        "id": "srvt", "name": "Acme prod", "group": "t", "appPath": app,
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key.to_string_lossy() } }
    }))
    .unwrap();
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = AppState::new(store, pool);
    let (_, target) = state.ssh_target("srvt").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    let o = ssh.exec(&format!("mkdir -p {app} && cd {app} && git init -q && echo a > a && git add -A && git -c user.email=t@t -c user.name=Rilascio commit -qm 'Versione 2.4'")).await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");

    state.store.add_prod_log("srvt", "Acme prod", "Brave", "sudo senza password revocato (Revoca ora)", None).await.unwrap();
    state.store.add_prod_log("srvt", "Acme prod", "SQL", "UPDATE x SET y = 1", Some("errore finto")).await.unwrap();
    state.store.add_prod_log("altro", "Altro", "SQL", "non di questo server", None).await.unwrap();
    let now = chrono::Utc::now().timestamp();
    let s = |ts: i64, level: &str| HealthSample { ts, level: level.into(), latency_ms: None, disk_pct: None, load_per_cpu: None, mem_avail_pct: None, redis_mem_pct: None, jobs_pending: None, failed_24h: None };
    for (ts, l) in [(now - 3000, "ok"), (now - 2000, "bad"), (now - 1000, "ok")] {
        state.store.add_health_sample("srvt", &s(ts, l)).await.unwrap();
    }

    let to = chrono::Utc::now() + chrono::Duration::seconds(5);
    let t = connector_lib::sinlog::timeline::build(&state, "srvt", to - chrono::Duration::hours(2), to, true).await.unwrap();
    assert!(t.notes.is_empty(), "{:?}", t.notes);
    let kinds: Vec<&str> = t.events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"brave") && kinds.contains(&"change") && kinds.contains(&"deploy"), "{kinds:?}");
    assert_eq!(t.events.iter().filter(|e| e.kind == "health").count(), 2, "{:?}", t.events);
    assert!(!t.events.iter().any(|e| e.detail.contains("non di questo server")));
    assert!(t.events.iter().any(|e| e.title.contains("Versione 2.4") && e.detail.contains("Rilascio")));
    assert!(t.events.iter().any(|e| e.kind == "change" && e.level.as_deref() == Some("bad") && e.detail.contains("errore finto")));
    // Newest first.
    assert!(t.events.windows(2).all(|w| w[0].at >= w[1].at));
    let _ = ssh.exec(&format!("rm -rf {app}")).await;
}
