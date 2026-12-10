//! Interactive SSH terminal against dev/ sshd (127.0.0.1:2222). CONNECTOR_IT=1.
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

/// Collects the terminal output (decoded) and the end events.
/// The terminal's events, its output so far and how it ended.
type Collected = (Channel<connector_lib::term::TermEvent>, Arc<Mutex<String>>, Arc<Mutex<Vec<String>>>);

fn collector() -> Collected {
    let out = Arc::new(Mutex::new(String::new()));
    let ends = Arc::new(Mutex::new(Vec::new()));
    let (o, e) = (out.clone(), ends.clone());
    let ch = Channel::new(move |body| {
        let v: serde_json::Value = match body {
            InvokeResponseBody::Json(s) => serde_json::from_str(&s).unwrap(),
            InvokeResponseBody::Raw(b) => serde_json::from_slice(&b).unwrap(),
        };
        match v["type"].as_str() {
            Some("data") => {
                let bytes = base64::engine::general_purpose::STANDARD.decode(v["b64"].as_str().unwrap()).unwrap();
                o.lock().unwrap().push_str(&String::from_utf8_lossy(&bytes));
            }
            Some(t) => e.lock().unwrap().push(if v["requested"].as_bool() == Some(true) { format!("{t}:requested") } else { t.to_string() }),
            None => {}
        }
        Ok(())
    });
    (ch, out, ends)
}

async fn wait_for(out: &Arc<Mutex<String>>, needle: &str) -> String {
    let start = Instant::now();
    loop {
        let s = out.lock().unwrap().clone();
        if s.contains(needle) {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timeout waiting for {needle:?}; got:\n{s}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn terminal_shell() {
    if !enabled() {
        return;
    }
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let target = SshTarget {
        config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } },
        secret: None,
        forward_agent: false,
    };
    let session = pool.get(&target).await.unwrap();
    let terms = Terms::default();
    let (ch, out, ends) = collector();
    terms.open(&session, "c1", "t1", 80, 24, Some("/tmp"), None, false, ch).await.unwrap();

    // PID reported through OSC 1337, then the shell starts in /tmp.
    let s = wait_for(&out, "ConnectorPid=").await;
    let pid: u32 = s.split("ConnectorPid=").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap();
    terms.write("t1", "pwd; echo FINE-$((40+2)) CT=$COLORTERM\n").await.unwrap();
    let s = wait_for(&out, "FINE-42 CT=truecolor").await;
    // cedit: defined by Connector, relative path resolved against the shell's folder.
    terms.write("t1", "cedit sub/nuovo.txt /etc/hostname\n").await.unwrap();
    wait_for(&out, "]1337;ConnectorEdit=/tmp/sub/nuovo.txt\x07").await;
    wait_for(&out, "]1337;ConnectorEdit=/etc/hostname\x07").await;
    assert!(s.contains("/tmp"), "{s}");
    let cwd = session.exec(&format!("readlink /proc/{pid}/cwd")).await.unwrap().stdout;
    assert_eq!(cwd.trim(), "/tmp");

    // Resize reaches the pty.
    terms.resize("t1", 120, 40).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    terms.write("t1", "stty size\n").await.unwrap();
    wait_for(&out, "40 120").await;

    // Recording: output without ANSI codes.
    let rec = std::env::temp_dir().join(format!("term-rec-{}.txt", uuid::Uuid::new_v4()));
    terms.record("t1", Some(rec.to_str().unwrap()), "test").unwrap();
    terms.write("t1", "printf '\\033[1;31mROSSO\\033[0m\\n'\n").await.unwrap();
    wait_for(&out, "ROSSO").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    terms.record("t1", None, "").unwrap();
    let saved = std::fs::read_to_string(&rec).unwrap();
    assert!(saved.contains("ROSSO") && !saved.contains("\x1b["), "{saved:?}");

    // exit → Exit event.
    terms.write("t1", "exit\n").await.unwrap();
    let start = Instant::now();
    while ends.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(ends.lock().unwrap().as_slice(), ["exit"]);
    let _ = std::fs::remove_file(rec);
}

#[tokio::test]
async fn terminal_tmux() {
    if !enabled() {
        return;
    }
    use connector_lib::term::{parse_tmux_list, tmux_cwd_command, TMUX_LIST};
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let target = SshTarget {
        config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } },
        secret: None,
        forward_agent: false,
    };
    let session = pool.get(&target).await.unwrap();
    let name = format!("skipper-it-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let terms = Terms::default();

    // New session in /srv: a variable set inside survives closing the terminal.
    let (ch, out, ends1) = collector();
    terms.open(&session, "c1", "x1", 100, 30, Some("/srv"), Some(&name), false, ch).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    terms.write("x1", "SEGRETO=42; cd /srv/app; echo PRONTO-$((1+1))\n").await.unwrap();
    wait_for(&out, "PRONTO-2").await;
    // cedit inside tmux: the function is in the session's environment, the OSC passes through.
    terms.write("x1", "tmux set -g allow-passthrough on; cedit .env\n").await.unwrap();
    wait_for(&out, "]1337;ConnectorEdit=/srv/app/.env\x07").await;
    terms.close("x1").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Closed by the app: if an end event arrives it says so (the UI must not reconnect).
    assert!(ends1.lock().unwrap().iter().all(|e| e == "closed:requested"), "{:?}", ends1.lock().unwrap());

    let list = parse_tmux_list(&session.exec(TMUX_LIST).await.unwrap().stdout);
    assert!(list.installed);
    let s = list.sessions.iter().find(|s| s.name == name).expect("session still alive after closing the terminal");
    assert_eq!(s.attached, 0);
    assert_eq!(session.exec(&tmux_cwd_command(&name)).await.unwrap().stdout.trim(), "/srv/app");

    // Reattach: same shell (the variable is still there).
    let (ch, out, _) = collector();
    terms.open(&session, "c1", "x2", 100, 30, None, Some(&name), false, ch).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    terms.write("x2", "echo DI-NUOVO-$SEGRETO\n").await.unwrap();
    wait_for(&out, "DI-NUOVO-42").await;
    terms.close("x2").await;

    session.exec(&format!("tmux kill-session -t '={name}'")).await.unwrap();
    let list = parse_tmux_list(&session.exec(TMUX_LIST).await.unwrap().stdout);
    assert!(!list.sessions.iter().any(|s| s.name == name));
}

/// The ssh-agent of this machine reaches the server only through a connection with the
/// forwarding on (sshd then keeps it for the whole connection: the app uses that one only for
/// the terminal and the Git panel), never through the ordinary one.
#[tokio::test]
async fn agent_forwarding() {
    if !enabled() || std::env::var_os("SSH_AUTH_SOCK").is_none() {
        return;
    }
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let config = SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } };
    // ssh-add when installed (0 = keys, 1 = empty agent: both answer), else the socket exists.
    let cmd = "echo \"sock=${SSH_AUTH_SOCK:-}\"; if command -v ssh-add >/dev/null; then ssh-add -l >/dev/null 2>&1; r=$?; [ $r -le 1 ] && echo agent=ok; elif [ -S \"${SSH_AUTH_SOCK:-/nonexistent}\" ]; then echo agent=ok; fi";
    let on = pool.get(&SshTarget { config: config.clone(), secret: None, forward_agent: true }).await.unwrap();
    let out = on.exec_input_agent(cmd, None).await.unwrap();
    assert!(!out.stdout.contains("sock=\n"), "no agent socket: {out:?}");
    assert!(out.stdout.contains("agent=ok"), "{out:?}");
    // Forwarding off: no agent even when asked.
    let off = pool.get(&SshTarget { config, secret: None, forward_agent: false }).await.unwrap();
    let out = off.exec_input_agent(cmd, None).await.unwrap();
    assert!(out.stdout.contains("sock=\n"), "{out:?}");
}
