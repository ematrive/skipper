//! Idle SSH sessions leaving the pool (`SshPool::evict_idle`) against dev/ sshd
//! (127.0.0.1:2222, CONNECTOR_IT=1). A file of its own: it counts this process's TCP
//! connections to the sshd, so no other test may open any meanwhile.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};
use connector_lib::term::Terms;
use tauri::ipc::{Channel, InvokeResponseBody};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

/// TCP connections of this process to port 2222 (from `ss`).
fn ssh_conns() -> usize {
    let out = std::process::Command::new("ss").args(["-tnpH", "state", "established", "( dport = :2222 )"]).output().expect("ss");
    let me = format!("pid={},", std::process::id());
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(&me)).count()
}

async fn wait_conns(n: usize) {
    let start = Instant::now();
    while ssh_conns() != n {
        assert!(start.elapsed() < Duration::from_secs(10), "expected {n} SSH connections, found {}", ssh_conns());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn open_terminal_keeps_session_closed_after() {
    if !enabled() {
        return;
    }
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let target = SshTarget { config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }, secret: None, forward_agent: false };
    assert_eq!(ssh_conns(), 0);

    let out = Arc::new(Mutex::new(String::new()));
    let o = out.clone();
    let ch = Channel::new(move |body| {
        let v: serde_json::Value = match body {
            InvokeResponseBody::Json(s) => serde_json::from_str(&s).unwrap(),
            InvokeResponseBody::Raw(b) => serde_json::from_slice(&b).unwrap(),
        };
        if v["type"] == "data" {
            o.lock().unwrap().push_str(&String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(v["b64"].as_str().unwrap()).unwrap()));
        }
        Ok(())
    });
    let terms = Terms::default();
    terms.open(&pool.get(&target).await.unwrap(), "c1", "t1", 80, 24, Some("/tmp"), None, false, ch).await.unwrap();
    wait_conns(1).await;

    // Idle, but the open terminal holds the session: kept, and the terminal still answers.
    assert_eq!(pool.evict_idle(Duration::ZERO), 0);
    terms.write("t1", "echo evict-$((40+2))\n").await.unwrap();
    let start = Instant::now();
    while !out.lock().unwrap().contains("evict-42") {
        assert!(start.elapsed() < Duration::from_secs(10), "terminal did not answer");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Terminal closed: the session is forgotten and its TCP connection really closes.
    terms.close("t1").await;
    let start = Instant::now();
    while pool.evict_idle(Duration::ZERO) == 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "session not released after closing the terminal");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_conns(0).await;
}
