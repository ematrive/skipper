//! Publishing on an ntfy server (JSON to the root URL, bearer token of the ntfy user).
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::{Alert, AlertKind};

/// Priority (1–5) and tags (emoji shortcodes) of an alert.
pub fn style(kind: AlertKind) -> (u8, &'static [&'static str]) {
    match kind {
        AlertKind::Bad => (4, &["rotating_light"]),
        AlertKind::Warn => (3, &["warning"]),
        AlertKind::Recovered => (2, &["white_check_mark"]),
        AlertKind::Disk => (3, &["floppy_disk"]),
        AlertKind::Network => (3, &["satellite"]),
        AlertKind::Brave => (4, &["fire"]),
        AlertKind::BraveOff => (3, &["fire_extinguisher"]),
        AlertKind::Maintenance => (2, &["wrench"]),
        AlertKind::Runbook => (3, &["clipboard"]),
        AlertKind::Board => (4, &["bell"]),
        AlertKind::Test => (2, &["test_tube"]),
    }
}

/// Removes a leading emoji (the macOS titles start with one; ntfy shows the tag instead).
fn plain_title(t: &str) -> &str {
    let t = t.trim_start();
    match t.split_once(' ') {
        Some((first, rest)) if !first.chars().any(|c| c.is_alphanumeric()) => rest,
        _ => t,
    }
}

pub fn payload(topic: &str, a: &Alert) -> Value {
    let (priority, tags) = style(a.style.unwrap_or(a.kind));
    json!({ "topic": topic, "title": plain_title(&a.title), "message": if a.body.is_empty() { a.title.clone() } else { a.body.clone() }, "priority": priority, "tags": tags })
}

pub async fn publish(url: &str, token: Option<&str>, topic: &str, a: &Alert) -> Result<()> {
    let url = url.trim().trim_end_matches('/');
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("indirizzo ntfy non valido: {url}");
    }
    let mut req = crate::http::client().post(format!("{url}/")).timeout(Duration::from_secs(10)).header("Content-Type", "application/json").body(payload(topic, a).to_string());
    if let Some(t) = token.filter(|t| !t.is_empty()) {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let res = req.send().await?;
    let status = res.status();
    if !status.is_success() {
        let body = res.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&body).ok().and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from)).unwrap_or(body);
        bail!("ntfy ha risposto {status}: {}", msg.chars().take(200).collect::<String>());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn payload_shape() {
        let a = Alert::new(AlertKind::Bad, Some("s".into()), "🔴 Acme prod: problemi", "disco al 95%");
        let p = payload("acme-prod", &a);
        assert_eq!(p["topic"], "acme-prod");
        assert_eq!(p["title"], "Acme prod: problemi");
        assert_eq!(p["message"], "disco al 95%");
        assert_eq!(p["priority"], 4);
        assert_eq!(p["tags"][0], "rotating_light");
        assert_eq!(plain_title("Senza emoji"), "Senza emoji");
    }

    #[tokio::test]
    async fn posts_json_with_bearer() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let mut got = Vec::new();
            loop {
                let n = s.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let len = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if body.len() >= len {
                        break;
                    }
                }
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
            String::from_utf8(got).unwrap()
        });
        let a = Alert::new(AlertKind::Recovered, None, "🟢 Acme: tornato a posto", "");
        publish(&format!("http://127.0.0.1:{port}"), Some("tk_abc"), "t1", &a).await.unwrap();
        let req = server.await.unwrap();
        assert!(req.starts_with("POST / HTTP/1.1"), "{req}");
        assert!(req.to_lowercase().contains("authorization: bearer tk_abc"), "{req}");
        let body: Value = serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["topic"], "t1");
        assert_eq!(body["message"], "🟢 Acme: tornato a posto");
        assert_eq!(body["priority"], 2);
    }
}
