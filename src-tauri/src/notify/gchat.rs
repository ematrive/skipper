//! Publishing in a Google Chat space through its incoming webhook (no OAuth: the URL carries the
//! key of the space). One webhook per workspace, plus a default one, kept in the vault.
use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::Alert;

/// Vault entry (id `monitor`): JSON `{ "<workspace>": url, "": default }`.
pub const WEBHOOKS: &str = "gchat";

pub fn valid_webhook(url: &str) -> bool {
    url.starts_with("https://chat.googleapis.com/v1/spaces/") && url.contains("key=") && url.contains("token=")
}

pub async fn webhooks() -> Result<BTreeMap<String, String>> {
    Ok(crate::secrets::get(super::SECRETS_ID, WEBHOOKS).await?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

pub async fn set_webhook(group: &str, url: &str) -> Result<()> {
    let url = url.trim();
    if !url.is_empty() && !valid_webhook(url) {
        bail!("non è il webhook di uno spazio di Google Chat (https://chat.googleapis.com/v1/spaces/…?key=…&token=…)");
    }
    let mut all = webhooks().await?;
    if url.is_empty() {
        all.remove(group.trim());
    } else {
        all.insert(group.trim().to_string(), url.to_string());
    }
    crate::secrets::set(super::SECRETS_ID, WEBHOOKS, &serde_json::to_string(&all)?).await
}

/// The space of a workspace: its own webhook, otherwise the default one.
pub fn webhook_for<'a>(all: &'a BTreeMap<String, String>, group: &str) -> Option<&'a str> {
    all.get(group.trim()).or_else(|| all.get("")).map(String::as_str).filter(|u| !u.is_empty())
}

pub fn payload(a: &Alert) -> Value {
    let title = a.title.trim();
    let body = a.body.trim();
    json!({ "text": if body.is_empty() { format!("*{title}*") } else { format!("*{title}*\n{body}") } })
}

pub async fn publish(webhook: &str, a: &Alert) -> Result<()> {
    let res = crate::http::client().post(webhook).timeout(Duration::from_secs(10)).header("Content-Type", "application/json; charset=UTF-8").body(payload(a).to_string()).send().await?;
    let status = res.status();
    if !status.is_success() {
        let body = res.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or(body);
        bail!("Google Chat ha risposto {status}: {}", msg.chars().take(200).collect::<String>());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::AlertKind;
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn payload_and_spaces() {
        let a = Alert::new(AlertKind::Brave, Some("s".into()), "🔥 Initech: sudo senza password attivo", "Fino alle 18:30 · nginx non riparte");
        assert_eq!(payload(&a)["text"], "*🔥 Initech: sudo senza password attivo*\nFino alle 18:30 · nginx non riparte");
        assert_eq!(payload(&Alert::new(AlertKind::Recovered, None, "🟢 Acme: a posto", ""))["text"], "*🟢 Acme: a posto*");
        let all: BTreeMap<String, String> = [("SinLog".to_string(), "https://a".to_string()), (String::new(), "https://def".to_string())].into();
        assert_eq!(webhook_for(&all, "SinLog"), Some("https://a"));
        assert_eq!(webhook_for(&all, "Portale"), Some("https://def"));
        assert_eq!(webhook_for(&BTreeMap::new(), "SinLog"), None);
        assert!(valid_webhook("https://chat.googleapis.com/v1/spaces/AAA/messages?key=k&token=t"));
        assert!(!valid_webhook("https://example.com/v1/spaces/AAA/messages?key=k&token=t"));
    }

    #[tokio::test]
    async fn posts_json() {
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
        let a = Alert::new(AlertKind::Bad, None, "🔴 Acme: problemi", "disco al 95%");
        publish(&format!("http://127.0.0.1:{port}/v1/spaces/X/messages?key=k&token=t"), &a).await.unwrap();
        let req = server.await.unwrap();
        assert!(req.starts_with("POST /v1/spaces/X/messages?key=k&token=t HTTP/1.1"), "{req}");
        let body: Value = serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["text"], "*🔴 Acme: problemi*\ndisco al 95%");
    }
}
