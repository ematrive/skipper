//! API tool: requests sent directly and through the SSH tunnel (dev/ sshd on 127.0.0.1:2222,
//! CONNECTOR_IT=1) to a small HTTP server started here.
use std::path::PathBuf;

use connector_lib::api::{self, ApiRequest, Auth, Body, Pair, Via};
use connector_lib::manager::AppState;
use connector_lib::model::ServerConfig;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// HTTP/1.1 server: `/redirect` → 302 to `/echo`; anything else echoes method, path, Host,
/// Authorization and body as JSON.
async fn http_server(bind: &str) -> u16 {
    let l = TcpListener::bind(format!("{bind}:0")).await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else { continue };
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    let n = s.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
                let len: usize = header("content-length").parse().unwrap_or(0);
                while buf.len() < head_end + len {
                    let n = s.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let mut first = head.lines().next().unwrap_or("").split(' ');
                let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
                let resp = if path.split('?').next() == Some("/redirect") {
                    "HTTP/1.1 302 Found\r\nLocation: /echo?from=redirect\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let body = serde_json::json!({
                        "method": method, "path": path, "host": header("host"), "auth": header("authorization"),
                        "ctype": header("content-type"), "body": String::from_utf8_lossy(&buf[head_end..]),
                    })
                    .to_string();
                    format!("HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                };
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    port
}

fn server(id: &str, ssh: bool) -> ServerConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    let mut v = serde_json::json!({ "id": id, "name": format!("srv {id}"), "group": "test" });
    if ssh {
        v["ssh"] = serde_json::json!({ "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key.to_string_lossy() } });
    }
    serde_json::from_value(v).unwrap()
}

async fn state(servers: &[ServerConfig]) -> AppState {
    let dir = std::env::temp_dir().join(format!("connector-api-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    for s in servers {
        store.upsert_server(s).await.unwrap();
    }
    AppState::new(store, SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew))
}

fn post(url: String) -> ApiRequest {
    ApiRequest {
        method: "POST".into(),
        url,
        params: vec![Pair { key: "q".into(), value: "a b".into(), enabled: true, file: false }],
        body: Body::Json { text: r#"{"x":1}"#.into() },
        auth: Auth::Bearer { token: "tok".into(), prefix: String::new() },
        follow_redirects: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn direct_with_redirect() {
    let port = http_server("127.0.0.1").await;
    let st = state(&[server("local1", false)]).await;
    // POST to the echo: body, auth and parameters arrive.
    let r = api::send(&st, "local1", &post(format!("127.0.0.1:{port}/echo"))).await.unwrap();
    assert_eq!(r.status, 201);
    assert_eq!(r.via, "direct");
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["method"], "POST");
    assert_eq!(v["path"], "/echo?q=a+b");
    assert_eq!(v["auth"], "Bearer tok");
    assert_eq!(v["ctype"], "application/json");
    assert_eq!(v["body"], r#"{"x":1}"#);
    // 302 after a POST: followed as GET without body.
    let r = api::send(&st, "local1", &post(format!("http://127.0.0.1:{port}/redirect"))).await.unwrap();
    assert_eq!(r.redirects.len(), 1);
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["method"], "GET");
    assert_eq!(v["path"], "/echo?from=redirect");
    assert_eq!(v["body"], "");
    // Not followed when asked.
    let r = api::send(&st, "local1", &ApiRequest { follow_redirects: false, ..post(format!("http://127.0.0.1:{port}/redirect")) }).await.unwrap();
    assert_eq!(r.status, 302);
    // A server without SSH cannot send «tramite il server».
    let e = api::send(&st, "local1", &ApiRequest { via: Via::Server, ..post(format!("http://127.0.0.1:{port}/echo")) }).await.unwrap_err();
    assert!(e.to_string().contains("SSH"), "{e}");
}

#[tokio::test]
async fn through_the_server() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    // The sshd container reaches this machine through its default gateway.
    let port = http_server("0.0.0.0").await;
    let st = state(&[server("ssh1", true)]).await;
    let (_, target) = st.ssh_target("ssh1").await.unwrap();
    let out = st.ssh.get(&target).await.unwrap().exec("ip route 2>/dev/null | awk '/default/ {print $3}' || route -n | awk '/^0.0.0.0/ {print $2}'").await.unwrap();
    let gw = out.stdout.trim().lines().next().unwrap_or("").to_string();
    assert!(!gw.is_empty(), "gateway of the container: {out:?}");
    let r = api::send(&st, "ssh1", &post(format!("http://{gw}:{port}/echo"))).await.unwrap();
    assert_eq!(r.via, "server");
    assert_eq!(r.status, 201);
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    // The Host header is the one written, not the local end of the tunnel.
    assert_eq!(v["host"], format!("{gw}:{port}"));
    assert_eq!(v["body"], r#"{"x":1}"#);
    // Redirect followed through the tunnel too.
    let r = api::send(&st, "ssh1", &post(format!("http://{gw}:{port}/redirect"))).await.unwrap();
    assert_eq!(r.redirects.len(), 1);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["path"], "/echo?from=redirect");
}
