//! A client of the user's MCP servers (`servers`) for «Servizi MCP» and «Prova»: streamable
//! HTTP only. `initialize` once per server (the `Mcp-Session-Id` kept and renewed when the
//! server forgets it), then `tools/list` and `tools/call`. Replies come as JSON or as an SSE
//! stream (`text/event-stream`), both accepted.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};

const PROTOCOL: &str = "2025-06-18";
const TIMEOUT: Duration = Duration::from_secs(90);

struct Session {
    /// The configuration it was opened with: another one opens a new session.
    cfg: String,
    id: Option<String>,
    protocol: String,
    next: u64,
}

type Slot = Arc<tokio::sync::Mutex<Option<Session>>>;
static SESSIONS: LazyLock<std::sync::Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);

fn slot(server: &str) -> Slot {
    SESSIONS.lock().unwrap().entry(server.to_string()).or_default().clone()
}

/// Forgets the session of a server (changed or deleted).
pub fn forget(server: &str) {
    SESSIONS.lock().unwrap().remove(server);
}

/// The result of a tool, for the view.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CallOutput {
    pub is_error: bool,
    /// The text parts, one after the other.
    pub text: String,
    pub structured: Option<Value>,
    pub ms: u64,
}

fn endpoint(cfg: &Value) -> Result<(String, Vec<(String, String)>)> {
    match cfg.get("type").and_then(Value::as_str).unwrap_or("http") {
        "http" => {}
        "sse" => bail!("server di tipo SSE (vecchio protocollo): Skipper lo chiama solo dalla chat dell'Assistente"),
        _ => bail!("server avviato con un comando (stdio): Skipper lo chiama solo dalla chat dell'Assistente"),
    }
    let url = cfg.get("url").and_then(Value::as_str).context("manca l'URL del server")?.to_string();
    let headers = cfg.get("headers").and_then(Value::as_object).map(|h| h.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
    if cfg.to_string().contains("${") {
        bail!("la configurazione contiene variabili ${{…}}: sostituiscile con i valori in Modifica");
    }
    Ok((url, headers))
}

/// Splits SSE text into the `data` of each complete event; returns what is left (an event not finished yet).
fn sse_events(buf: &str) -> (Vec<String>, String) {
    let norm = buf.replace("\r\n", "\n");
    let mut out = vec![];
    let mut rest = norm.as_str();
    while let Some(i) = rest.find("\n\n") {
        let ev = &rest[..i];
        let data: Vec<&str> = ev.lines().filter_map(|l| l.strip_prefix("data:")).map(|d| d.strip_prefix(' ').unwrap_or(d)).collect();
        if !data.is_empty() {
            out.push(data.join("\n"));
        }
        rest = &rest[i + 2..];
    }
    (out, rest.to_string())
}

/// Length of the complete events in `b` (up to the last blank line): decoded only whole, so a
/// character split between two chunks stays intact.
fn complete_len(b: &[u8]) -> Option<usize> {
    (0..b.len().saturating_sub(1)).rev().find_map(|i| match (b[i], b[i + 1], b.get(i + 2)) {
        (b'\n', b'\n', _) => Some(i + 2),
        (b'\n', b'\r', Some(b'\n')) => Some(i + 3),
        _ => None,
    })
}

/// The reply to request `id` in a JSON-RPC message (or batch).
fn pick(v: Value, id: u64) -> Option<Value> {
    match v {
        Value::Array(a) => a.into_iter().find_map(|m| pick(m, id)),
        m if m.get("id").and_then(Value::as_u64) == Some(id) && (m.get("result").is_some() || m.get("error").is_some()) => Some(m),
        _ => None,
    }
}

enum Posted {
    Reply(Value),
    Accepted,
    /// The server no longer knows the session.
    Expired,
}

async fn post(url: &str, headers: &[(String, String)], s: Option<&Session>, body: &Value, id: Option<u64>) -> Result<Posted> {
    let mut rq = crate::http::client().post(url).timeout(TIMEOUT).header("content-type", "application/json").header("accept", "application/json, text/event-stream");
    for (k, v) in headers {
        rq = rq.header(k.as_str(), v.as_str());
    }
    if let Some(s) = s {
        rq = rq.header("mcp-protocol-version", s.protocol.as_str());
        if let Some(sid) = &s.id {
            rq = rq.header("mcp-session-id", sid.as_str());
        }
    }
    let resp = rq.body(body.to_string()).send().await.map_err(|e| anyhow!("server MCP non raggiungibile: {e}"))?;
    let status = resp.status();
    if s.is_some_and(|s| s.id.is_some()) && status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Posted::Expired);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        bail!("accesso negato dal server ({}): token mancante, sbagliato o scaduto", status.as_u16());
    }
    if !status.is_success() {
        let t = resp.text().await.unwrap_or_default();
        bail!("il server ha risposto {}{}", status.as_u16(), if t.trim().is_empty() { String::new() } else { format!(": {}", t.trim().chars().take(300).collect::<String>()) });
    }
    let Some(id) = id else { return Ok(Posted::Accepted) };
    if status == reqwest::StatusCode::ACCEPTED {
        bail!("il server non ha risposto alla richiesta");
    }
    let sse = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("text/event-stream"));
    let session = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_string);
    let reply = if sse {
        // The stream may stay open after the reply: read until it comes.
        let mut stream = resp.bytes_stream();
        let mut raw: Vec<u8> = vec![];
        let mut found = None;
        'read: while let Some(chunk) = stream.next().await {
            raw.extend_from_slice(&chunk.map_err(|e| anyhow!("risposta interrotta: {e}"))?);
            let Some(end) = complete_len(&raw) else { continue };
            let text = String::from_utf8_lossy(&raw[..end]).into_owned();
            raw.drain(..end);
            let (events, _) = sse_events(&text);
            for e in events {
                if let Some(m) = serde_json::from_str(&e).ok().and_then(|v| pick(v, id)) {
                    found = Some(m);
                    break 'read;
                }
            }
        }
        found.context("il server ha chiuso la risposta senza rispondere")?
    } else {
        let v: Value = serde_json::from_slice(&resp.bytes().await?).context("risposta del server non valida (non è JSON)")?;
        pick(v, id).context("risposta del server senza il risultato della richiesta")?
    };
    let mut reply = reply;
    if let Some(sid) = session {
        reply["_session"] = json!(sid);
    }
    Ok(Posted::Reply(reply))
}

fn result(m: Value) -> Result<Value> {
    if let Some(e) = m.get("error") {
        bail!("errore del server MCP: {}", e.get("message").and_then(Value::as_str).unwrap_or("sconosciuto"));
    }
    Ok(m.get("result").cloned().unwrap_or(Value::Null))
}

async fn open(url: &str, headers: &[(String, String)], cfg: String) -> Result<Session> {
    let init = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "skipper", "version": env!("CARGO_PKG_VERSION") } } });
    let Posted::Reply(m) = post(url, headers, None, &init, Some(0)).await? else { bail!("il server non ha risposto a initialize") };
    let sid = m.get("_session").and_then(Value::as_str).map(str::to_string);
    let r = result(m)?;
    let protocol = r.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL).to_string();
    let s = Session { cfg, id: sid, protocol, next: 1 };
    post(url, headers, Some(&s), &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), None).await?;
    Ok(s)
}

/// One request on the server's session (opened, or opened again once if it expired).
async fn request(server: &str, cfg: &Value, method: &str, params: Value) -> Result<Value> {
    let (url, headers) = endpoint(cfg)?;
    let key = cfg.to_string();
    let slot = slot(server);
    let mut g = slot.lock().await;
    for attempt in 0..2 {
        if g.as_ref().is_none_or(|s| s.cfg != key) {
            *g = Some(open(&url, &headers, key.clone()).await?);
        }
        let s = g.as_mut().expect("session");
        let id = s.next;
        s.next += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        match post(&url, &headers, Some(s), &body, Some(id)).await {
            Ok(Posted::Reply(m)) => return result(m),
            Ok(Posted::Expired) if attempt == 0 => *g = None,
            Ok(_) => bail!("il server non ha risposto"),
            Err(e) => {
                *g = None;
                return Err(e);
            }
        }
    }
    bail!("sessione MCP scaduta di nuovo: riprova")
}

/// The tools of a server (every page).
pub async fn tools(server: &str, cfg: &Value) -> Result<Vec<Value>> {
    let mut out = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let params = match &cursor {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let r = request(server, cfg, "tools/list", params).await?;
        out.extend(r.get("tools").and_then(Value::as_array).cloned().unwrap_or_default());
        cursor = r.get("nextCursor").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}

/// Calls a tool.
pub async fn call(server: &str, cfg: &Value, tool: &str, args: Value) -> Result<CallOutput> {
    let t0 = Instant::now();
    let args = if args.is_null() { json!({}) } else { args };
    let r = request(server, cfg, "tools/call", json!({ "name": tool, "arguments": args })).await?;
    let text = r
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| match c.get("type").and_then(Value::as_str) {
            Some("text") => c.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            Some("resource") => c.get("resource").and_then(|r| r.get("text")).and_then(Value::as_str).unwrap_or("[risorsa]").to_string(),
            Some(k) => format!("[{k}]"),
            None => String::new(),
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(CallOutput {
        is_error: r.get("isError").and_then(Value::as_bool).unwrap_or(false),
        text,
        structured: r.get("structuredContent").filter(|v| !v.is_null()).cloned(),
        ms: t0.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse() {
        let (ev, rest) = sse_events("event: message\r\ndata: {\"a\":1}\r\n\r\n: ping\n\ndata: {\"b\"\ndata: :2}\n\ndata: {\"c\"");
        assert_eq!(ev, vec!["{\"a\":1}".to_string(), "{\"b\"\n:2}".to_string()]);
        assert_eq!(rest, "data: {\"c\"");
        assert_eq!(pick(json!([{ "method": "x" }, { "id": 3, "result": {} }]), 3), Some(json!({ "id": 3, "result": {} })));
        assert_eq!(pick(json!({ "id": 3, "method": "ping" }), 3), None, "a request of the server, not the reply");
        // «à» split between two chunks: nothing is decoded until the event is whole.
        let ev = "data: {\"t\":\"già\"}\n\n".as_bytes();
        let cut = ev.iter().position(|&b| b == 0xC3).unwrap() + 1;
        assert_eq!(complete_len(&ev[..cut]), None);
        assert_eq!(complete_len(ev), Some(ev.len()));
        assert_eq!(complete_len(b"data: x\r\n\r\ndata: y"), Some(11));
    }

    #[test]
    fn only_http() {
        assert!(endpoint(&json!({ "type": "stdio", "command": "x" })).is_err());
        assert!(endpoint(&json!({ "type": "http", "url": "https://x", "headers": { "Authorization": "Bearer ${T}" } })).is_err());
        let (u, h) = endpoint(&json!({ "type": "http", "url": "https://x", "headers": { "Authorization": "Bearer t" } })).unwrap();
        assert_eq!((u.as_str(), h), ("https://x", vec![("Authorization".to_string(), "Bearer t".to_string())]));
    }

    /// Against Skipper's own MCP endpoint (the Assistente's session): handshake, list, call, wrong token.
    #[tokio::test]
    async fn against_skippers_endpoint() {
        let dir = std::env::temp_dir().join(format!("connector-mcp-client-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let host = Arc::new(crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask)));
        let (a, url) = host.agents.assistant_start(host.clone()).await.unwrap();
        let cfg = json!({ "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {}", a.token) } });
        let list = tools("t1", &cfg).await.unwrap();
        assert!(list.iter().any(|t| t["name"] == "notes_search"), "{list:?}");
        let out = call("t1", &cfg, "notes_search", json!({ "query": "niente" })).await.unwrap();
        assert!(!out.is_error && out.text.contains("\"notes\""), "{out:?}");
        let bad = json!({ "type": "http", "url": url, "headers": { "Authorization": "Bearer sbagliato" } });
        assert!(tools("t2", &bad).await.unwrap_err().to_string().contains("accesso negato"));
        host.agents.assistant_end(&a.id);
        let _ = std::fs::remove_dir_all(dir);
    }
}
