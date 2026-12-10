//! Live host charts against the dev sshd. Needs CONNECTOR_IT=1 and `docker compose up -d --wait sshd` in dev/.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use connector_lib::model::{SshAuth, SshConfig};
use connector_lib::sinlog::live;
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};
use tokio_util::sync::CancellationToken;

#[tokio::test(flavor = "multi_thread")]
async fn live_points() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let target = SshTarget {
        config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } },
        secret: None,
        forward_agent: false,
    };
    let points: Arc<Mutex<Vec<live::LivePoint>>> = Default::default();
    let cancel = CancellationToken::new();
    let (p2, c2) = (points.clone(), cancel.clone());
    let runner = connector_lib::sinlog::runner::Runner::Ssh(pool.get(&target).await.unwrap());
    let task = tokio::spawn(live::stream(runner, cancel.clone(), move |p| {
        let mut v = p2.lock().unwrap();
        v.push(p);
        if v.len() >= 2 {
            c2.cancel();
        }
        true
    }));
    tokio::time::timeout(Duration::from_secs(30), task).await.expect("no points in 30 s").unwrap().unwrap();
    let v = points.lock().unwrap();
    assert!(v.len() >= 2, "{v:?}");
    assert!(v.iter().all(|p| (0.0..=100.0).contains(&p.cpu) && p.mem_used_pct > 0.0 && p.mem_used_pct < 100.0), "{v:?}");
    assert!(v[1].t > v[0].t);
}
