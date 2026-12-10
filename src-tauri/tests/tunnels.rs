//! «Tunnel» of a server: fixed local ports forwarded through the dev sshd (127.0.0.1:2222,
//! CONNECTOR_IT=1) to the Redis of the compose network (`redis:6379`).
use std::path::PathBuf;

use connector_lib::manager::AppState;
use connector_lib::model::{ServerConfig, TunnelDef, TunnelKind};
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn server(id: &str, tunnels: Vec<TunnelDef>) -> ServerConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let mut s: ServerConfig = serde_json::from_value(serde_json::json!({
        "id": id, "name": format!("srv {id}"), "group": "test",
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key.to_string_lossy() } },
    }))
    .unwrap();
    s.tunnels = tunnels;
    s
}

fn redis(id: &str, local_port: u16) -> TunnelDef {
    TunnelDef { id: id.into(), label: format!("Redis {id}"), remote_host: "redis".into(), remote_port: 6379, local_port, kind: TunnelKind::Tcp }
}

async fn state(servers: &[ServerConfig]) -> AppState {
    let dir = std::env::temp_dir().join(format!("connector-tunnels-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    for s in servers {
        store.upsert_server(s).await.unwrap();
    }
    AppState::new(store, SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew))
}

async fn ping(port: u16) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(b"PING\r\n").await.unwrap();
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(std::time::Duration::from_secs(10), s.read(&mut buf)).await.unwrap().unwrap();
    String::from_utf8_lossy(&buf[..n]).trim().to_string()
}

/// Redis answered through the tunnel (the dev one wants a password: NOAUTH is an answer too).
fn redis_answered(r: &str) -> bool {
    r == "+PONG" || r.contains("NOAUTH")
}

fn free() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[tokio::test]
async fn fixed_port_tunnels() {
    if !enabled() {
        return;
    }
    let port = free();
    let st = state(&[
        server("a", vec![
            redis("r", port),
            redis("r2", free()),
            TunnelDef { id: "off".into(), label: "sconosciuto".into(), remote_host: "nessuno.invalid".into(), remote_port: 80, local_port: free(), kind: TunnelKind::Http },
            TunnelDef { id: "hole".into(), label: "spento".into(), remote_host: "10.255.255.1".into(), remote_port: 80, local_port: free(), kind: TunnelKind::Http },
        ]),
        server("b", vec![redis("r", port)]),
    ])
    .await;

    let t = st.tunnels.start(&st, "a", "r").await.unwrap();
    assert_eq!(t.local_port, port);
    assert!(redis_answered(&ping(port).await));
    // Starting it again is harmless.
    st.tunnels.start(&st, "a", "r").await.unwrap();
    assert_eq!(st.tunnels.list().len(), 1);
    assert_eq!(st.tunnels.server_ids(), ["a"]);

    // The same port on another server: said by name.
    let e = st.tunnels.start(&st, "b", "r").await.unwrap_err().to_string();
    assert!(e.contains(&port.to_string()) && e.contains("srv a / Redis r"), "{e}");

    // The SSH session drops (network change, sleep): the listener stays, the next connection reconnects.
    st.ssh.close_all().await;
    assert!(redis_answered(&ping(port).await));
    let t = st.tunnels.list().remove(0);
    assert!(t.total >= 2 && t.sent > 0 && t.received > 0, "{t:?}");

    // Switched off: the port is free again, and the connections still open are closed.
    let mut open = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    open.write_all(b"PING\r\n").await.unwrap();
    let mut buf = [0u8; 64];
    assert!(open.read(&mut buf).await.unwrap() > 0);
    st.tunnels.stop("a", "r").await;
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), open.read(&mut buf)).await.expect("connessione chiusa allo spegnimento");
    assert!(n.as_ref().map_or(true, |n| *n == 0), "{n:?}");
    assert!(st.tunnels.list().is_empty());
    std::net::TcpListener::bind(("127.0.0.1", port)).expect("porta liberata");

    // A port taken by another program.
    let busy = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let e = st.tunnels.start(&st, "b", "r").await.unwrap_err().to_string();
    assert!(e.contains("già in uso"), "{e}");
    drop(busy);

    // A device that is off never answers: the start gives up after a while, without holding up
    // the other tunnels meanwhile, and the SSH session keeps working.
    let t0 = std::time::Instant::now();
    let (hole, other) = tokio::join!(st.tunnels.start(&st, "a", "hole"), async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let r = tokio::time::timeout(std::time::Duration::from_secs(8), st.tunnels.start(&st, "a", "r2")).await;
        (r, t0.elapsed())
    });
    let e = hole.unwrap_err().to_string();
    assert!(e.contains("10.255.255.1:80") && e.contains("acceso"), "{e}");
    let (r2, at) = other;
    r2.expect("un altro tunnel non aspetta il device spento").unwrap();
    assert!(at < std::time::Duration::from_secs(10), "{at:?}");
    assert_eq!(st.tunnels.list().len(), 1);
    st.tunnels.stop("a", "r2").await;

    // A device the server cannot reach: error, nothing left on.
    let e = tokio::time::timeout(std::time::Duration::from_secs(60), st.tunnels.start(&st, "a", "off")).await.unwrap().unwrap_err().to_string();
    assert!(e.contains("nessuno.invalid:80"), "{e}");
    assert!(st.tunnels.list().is_empty());

    // Definition changed: the tunnel on goes off; the same one stays.
    st.tunnels.start(&st, "b", "r").await.unwrap();
    st.tunnels.stop_changed("b", &[redis("r", port)]).await;
    assert_eq!(st.tunnels.list().len(), 1);
    st.tunnels.stop_changed("b", &[redis("r", free())]).await;
    assert!(st.tunnels.list().is_empty());

    // A server whose SSH changed or was removed.
    st.tunnels.start(&st, "b", "r").await.unwrap();
    st.close_server("b").await;
    assert!(st.tunnels.list().is_empty());
}

/// Idle sessions leave the pool only when nothing uses them: an open tunnel connection keeps
/// its session; once closed the session is forgotten and the next connection reconnects.
#[tokio::test]
async fn idle_session_eviction() {
    if !enabled() {
        return;
    }
    use connector_lib::model::{SshAuth, SshConfig};
    use connector_lib::ssh::{SshTarget, Tunnel};
    use std::time::Duration;
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let target = SshTarget { config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }, secret: None, forward_agent: false };
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let tunnel = Tunnel::open_on(pool.clone(), target, "redis".into(), 6379, 0, None, false).await.unwrap();

    let mut open = TcpStream::connect(("127.0.0.1", tunnel.local_port)).await.unwrap();
    open.write_all(b"PING\r\n").await.unwrap();
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(10), open.read(&mut buf)).await.unwrap().unwrap();
    assert!(redis_answered(String::from_utf8_lossy(&buf[..n]).trim()));

    // Recently used, then in use by the open connection: kept.
    assert_eq!(pool.evict_idle(Duration::from_secs(600)), 0);
    assert_eq!(pool.evict_idle(Duration::ZERO), 0);
    drop(open);
    let mut evicted = 0;
    for _ in 0..50 {
        evicted = pool.evict_idle(Duration::ZERO);
        if evicted > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(evicted, 1);
    assert!(redis_answered(&ping(tunnel.local_port).await), "a new connection reconnects");
}

/// A tunnel a browser reaches (HTTP, Node-RED): the first request passes only with a `Host` of
/// this computer (DNS rebinding), anything else passes as before.
#[tokio::test]
async fn web_tunnel_checks_the_host() {
    if !enabled() {
        return;
    }
    use connector_lib::model::{SshAuth, SshConfig};
    use connector_lib::ssh::{SshTarget, Tunnel};
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let target = SshTarget { config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }, secret: None, forward_agent: false };
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let ask = |port: u16, host: &'static str| async move {
        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = vec![];
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), c.read_to_end(&mut out)).await;
        String::from_utf8_lossy(&out).lines().next().unwrap_or("").to_string()
    };
    let web = Tunnel::open_on(pool.clone(), target.clone(), "nodered".into(), 1880, 0, None, true).await.unwrap();
    let ok = ask(web.local_port, "127.0.0.1").await;
    assert!(ok.starts_with("HTTP/1.1 ") && !ok.contains(" 421 "), "{ok}");
    assert!(!ask(web.local_port, "localhost:1880").await.contains(" 421 "));
    assert!(ask(web.local_port, "evil.example").await.contains(" 421 "));
    // Redis through a web tunnel: not HTTP, as before.
    let redis = Tunnel::open_on(pool.clone(), target.clone(), "redis".into(), 6379, 0, None, true).await.unwrap();
    let mut c = TcpStream::connect(("127.0.0.1", redis.local_port)).await.unwrap();
    c.write_all(b"PING\r\n").await.unwrap();
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(std::time::Duration::from_secs(10), c.read(&mut buf)).await.unwrap().unwrap();
    assert!(redis_answered(String::from_utf8_lossy(&buf[..n]).trim()));
    // Without the check (the drivers' random ports): any Host.
    let plain = Tunnel::open_on(pool, target, "nodered".into(), 1880, 0, None, false).await.unwrap();
    assert!(!ask(plain.local_port, "evil.example").await.contains(" 421 "));
}
