//! «Desktop remoto» resources against dev/ desktop through sshd (VNC desktop:5900 with password
//! «vncpw», xrdp on desktop:3389). `docker compose --profile extra up -d sshd desktop`, then CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use futures::StreamExt;
use tokio_tungstenite::tungstenite::Message;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(kind: DbKind, host: &str, port: u16) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let mut c: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "desk", "name": "desk", "kind": kind, "host": host, "port": port,
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key.to_string_lossy() } },
    }))
    .unwrap();
    c.username = "DOM\\mario".into();
    c
}

fn pool() -> Arc<SshPool> {
    SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew)
}

async fn open(pool: Arc<SshPool>, kind: DbKind, host: &str, port: u16) -> anyhow::Result<OpenConnection> {
    drivers::open(pool, cfg(kind, host, port), ResolvedSecrets { db_password: Some("vncpw".into()), ssh_secret: None }).await
}

/// First frame the bridge sends: the VNC server's greeting.
async fn greeting(url: &str) -> anyhow::Result<String> {
    let u = url.strip_prefix("ws://").unwrap();
    let addr = u.split('/').next().unwrap();
    let tcp = tokio::net::TcpStream::connect(addr).await?;
    let (mut ws, resp) = tokio_tungstenite::client_async(
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url).map(|mut r| {
            r.headers_mut().insert("sec-websocket-protocol", "binary".parse().unwrap());
            r
        })?,
        tcp,
    )
    .await?;
    assert_eq!(resp.headers().get("sec-websocket-protocol").unwrap(), "binary");
    let m = tokio::time::timeout(std::time::Duration::from_secs(10), ws.next()).await?.unwrap()?;
    let Message::Binary(b) = m else { anyhow::bail!("not binary: {m:?}") };
    Ok(String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn vnc_through_the_bridge() {
    if !enabled() {
        return;
    }
    let pool = pool();
    let conn = open(pool.clone(), DbKind::Vnc, "desktop", 0).await.unwrap();
    assert!(conn.server_version.starts_with("VNC (RFB 3."), "{}", conn.server_version);
    let d = conn.desktop().unwrap();
    assert_eq!(d.host, "127.0.0.1");
    let url = d.ws_url().await.unwrap();
    assert_eq!(d.ws_url().await.unwrap(), url, "one bridge per resource");
    assert!(greeting(&url).await.unwrap().starts_with("RFB 003."));
    // Twice: every noVNC connection gets its own session.
    assert!(greeting(&url).await.unwrap().starts_with("RFB 003."));

    // A wrong token is refused.
    let bad = format!("{}x", url);
    assert!(greeting(&bad).await.is_err());

    // Closing the resource stops the bridge.
    conn.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let addr = url.strip_prefix("ws://").unwrap().split('/').next().unwrap().to_string();
    assert!(tokio::net::TcpStream::connect(addr).await.is_err(), "bridge still listening");
}

#[tokio::test]
async fn vnc_errors() {
    if !enabled() {
        return;
    }
    let pool = pool();
    // sshd itself: something answers, but not VNC.
    let e = open(pool.clone(), DbKind::Vnc, "127.0.0.1", 22).await.err().unwrap();
    assert!(format!("{e:#}").contains("non risponde un server VNC"), "{e:#}");
    // Nothing on that port.
    let e = open(pool.clone(), DbKind::Vnc, "desktop", 5999).await.err().unwrap();
    assert!(!format!("{e:#}").is_empty());
}

#[tokio::test]
async fn rdp_negotiation_and_file() {
    if !enabled() {
        return;
    }
    let pool = pool();
    match open(pool.clone(), DbKind::Rdp, "desktop", 0).await {
        Ok(conn) => {
            assert!(conn.server_version.starts_with("Desktop remoto (RDP"), "{}", conn.server_version);
            let d = conn.desktop().unwrap();
            let f = drivers::desktop::rdp_file(&format!("{}:{}", d.host, d.port), &conn.config.username);
            assert!(f.contains(&format!("full address:s:127.0.0.1:{}", d.port)));
            assert!(f.contains("username:s:DOM\\mario"));
        }
        // xrdp of the dev container may lack its certificate: the error must still say what is wrong.
        Err(e) => assert!(format!("{e:#}").contains("desktop remoto") || format!("{e:#}").contains("PC"), "{e:#}"),
    }
    // sshd: not RDP.
    let e = open(pool.clone(), DbKind::Rdp, "127.0.0.1", 22).await.err().unwrap();
    assert!(format!("{e:#}").contains("desktop remoto"), "{e:#}");
}

/// A minimal RDCleanPath client (what IronRDP's web client sends first): X.224 Connection
/// Request asking for TLS | CredSSP, with the bridge token.
async fn rdcleanpath(url: &str, token: &str) -> ironrdp_rdcleanpath::RDCleanPath {
    use futures::SinkExt;
    let addr = url.strip_prefix("ws://").unwrap().split('/').next().unwrap();
    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let (mut ws, _) = tokio_tungstenite::client_async(url, tcp).await.unwrap();
    let x224 = vec![3, 0, 0, 19, 14, 0xe0, 0, 0, 0, 0, 0, 1, 0, 8, 0, 3, 0, 0, 0];
    let req = ironrdp_rdcleanpath::RDCleanPathPdu::new_request(x224, "desktop:3389".into(), token.into(), None).unwrap();
    ws.send(Message::Binary(req.to_der().unwrap().into())).await.unwrap();
    let m = tokio::time::timeout(std::time::Duration::from_secs(15), ws.next()).await.unwrap().unwrap().unwrap();
    let Message::Binary(b) = m else { panic!("not binary: {m:?}") };
    ironrdp_rdcleanpath::RDCleanPathPdu::from_der(&b).unwrap().try_into().unwrap()
}

#[tokio::test]
async fn rdp_bridge_speaks_rdcleanpath() {
    if !enabled() {
        return;
    }
    use ironrdp_rdcleanpath::RDCleanPath;
    let conn = open(pool(), DbKind::Rdp, "desktop", 0).await.unwrap();
    let url = conn.desktop().unwrap().ws_url().await.unwrap();
    let token = url.rsplit('/').next().unwrap().to_string();
    // xrdp with TLS: the X.224 answer (TLS selected) and its certificate.
    match rdcleanpath(&url, &token).await {
        RDCleanPath::Response { x224_connection_response, server_cert_chain, server_addr } => {
            let x = x224_connection_response.as_bytes();
            assert_eq!((x[11], x[15]), (2, 1), "RDP_NEG_RSP with TLS: {x:?}");
            assert!(!server_cert_chain.is_empty());
            assert_eq!(server_addr, "desktop:3389");
        }
        other => panic!("{other:?}"),
    }
    // A wrong proxy token.
    match rdcleanpath(&url, "sbagliato").await {
        RDCleanPath::GeneralErr(e) => assert_eq!(e.http_status_code, Some(403)),
        other => panic!("{other:?}"),
    }
    conn.close().await;
}

/// For the UI smoke test with the real noVNC: SKIPPER_SMOKE_BRIDGE=<file> writes there the bridge's
/// URL to the dev VNC and keeps it open for two minutes.
#[tokio::test]
async fn serve_for_smoke() {
    let Ok(out) = std::env::var("SKIPPER_SMOKE_BRIDGE") else { return };
    let conn = open(pool(), DbKind::Vnc, "desktop", 0).await.unwrap();
    std::fs::write(out, conn.desktop().unwrap().ws_url().await.unwrap()).unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
}

/// Like `serve_for_smoke`, for RDP: SKIPPER_SMOKE_RDP=<file> writes there the session the web
/// client needs (bridge, token, xrdp of the dev container with user mario / rdppw).
#[tokio::test]
async fn serve_rdp_for_smoke() {
    let Ok(out) = std::env::var("SKIPPER_SMOKE_RDP") else { return };
    // SKIPPER_SMOKE_RDP_PORT=3390: FreeRDP's shadow server instead of xrdp.
    let port = std::env::var("SKIPPER_SMOKE_RDP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0);
    let mut c = cfg(DbKind::Rdp, "desktop", port);
    c.username = "mario".into();
    let conn = drivers::open(pool(), c, ResolvedSecrets { db_password: Some("rdppw".into()), ssh_secret: None }).await.unwrap();
    let d = conn.desktop().unwrap();
    let url = d.ws_url().await.unwrap();
    let token = url.rsplit('/').next().unwrap().to_string();
    let s = serde_json::json!({ "proxyUrl": url, "token": token, "destination": format!("{}:{}", d.real, d.real_port), "username": "mario", "domain": "", "password": "rdppw" });
    std::fs::write(&out, s.to_string()).unwrap();
    // What the PC sent through the bridge, every second (<file>.stats).
    for _ in 0..150 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let st = d.stats.lock().unwrap().clone();
        std::fs::write(format!("{out}.stats"), serde_json::to_string(&st).unwrap()).unwrap();
    }
}
