//! Node-RED's `/comms` websocket, the channel of its editor: what the debug nodes print, the
//! errors of the nodes (debug messages with a level), the nodes' status and the deploys.
//! Listened to while the resource is open in Skipper (`AppState::open_connection`, not for the
//! tests or the monitor), so that the agents can see what the flows do (`nodered_debug`) and the
//! deploys made from the editor leave a copy (`crate::nodered::watch`).
//!
//! Frames are arrays of `{topic, data}` (a single object in old versions). With adminAuth the
//! first message is `{"auth": token}` and the subscriptions count only after `{"auth":"ok"}`.
//! `notification/runtime-deploy` is retained: it comes right after subscribing, with the
//! revision of now.
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use futures::future::BoxFuture;
use futures::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use super::nodered::NodeRedHandle;

/// Debug messages kept per resource.
pub const MAX_DEBUG: usize = 500;
/// Characters kept of one message.
const MAX_MSG: usize = 4000;
/// Node-RED sends a heartbeat every 15 s: silence for longer means the channel is dead.
const SILENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugMsg {
    /// Order of arrival (to tell what came after a given moment, whatever the clocks say).
    pub seq: u64,
    /// Milliseconds since the epoch.
    pub at: i64,
    /// 0 a debug node, 20 an error, 30 a warning (Node-RED's log levels).
    pub level: u64,
    /// The node that printed it, its flow (tab or subflow), name and type.
    pub id: String,
    pub flow: String,
    pub name: String,
    pub kind: String,
    /// What a debug node shows (`payload`, `msg`…).
    pub property: String,
    pub msg: String,
    pub format: String,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveState {
    pub connected: bool,
    /// Listening since (ms): nothing before is known.
    pub since: Option<i64>,
    /// Why the channel is down.
    pub error: Option<String>,
    pub rev: Option<String>,
    pub debug: VecDeque<DebugMsg>,
    /// Node id → its status (`fill`, `shape`, `text`); nodes without one are absent.
    pub status: BTreeMap<String, Value>,
    /// Last `seq` given.
    pub seq: u64,
    /// What the capture nodes of a flow test received (debug nodes named `CAPTURE…`): whole
    /// messages, kept apart from `debug` (not cut, not shown to the agents) until taken.
    #[serde(skip)]
    pub captures: BTreeMap<String, Vec<(u64, Value)>>,
}

/// Name prefix of the debug nodes a flow test adds to catch messages (`crate::nodered_test`).
pub const CAPTURE: &str = "__skipper_cap";
/// Messages kept per capture node.
const MAX_CAPTURE: usize = 200;

/// The state shared with the listening task, which holds it weakly: dropping the handle stops it.
#[derive(Default)]
pub struct Live {
    pub state: Mutex<LiveState>,
    task: Mutex<Option<tokio::task::AbortHandle>>,
}

impl Live {
    pub fn snapshot(&self) -> LiveState {
        self.state.lock().unwrap().clone()
    }
    pub fn listening(&self) -> bool {
        self.task.lock().unwrap().is_some()
    }
    /// Takes what the capture nodes `ids` received, after `seq`.
    pub fn take_captures(&self, ids: &[String]) -> BTreeMap<String, Vec<(u64, Value)>> {
        let mut st = self.state.lock().unwrap();
        ids.iter().filter_map(|id| st.captures.remove(id).map(|v| (id.clone(), v))).collect()
    }
    pub fn seq(&self) -> u64 {
        self.state.lock().unwrap().seq
    }
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Called for each deploy (the revision), in order; `first`: the one retained, right after the
/// channel (re)connected (it may be old, or have happened while nobody listened).
pub type OnDeploy = Arc<dyn Fn(String, bool) -> BoxFuture<'static, ()> + Send + Sync>;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn text(v: &Value) -> String {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    };
    if s.chars().count() > MAX_MSG {
        format!("{}…", s.chars().take(MAX_MSG).collect::<String>())
    } else {
        s
    }
}

/// Applies one frame to the state; the revision when it announces a deploy.
pub fn apply(st: &mut LiveState, frame: &Value, now: i64) -> Option<String> {
    let items: Vec<&Value> = match frame {
        Value::Array(a) => a.iter().collect(),
        v => vec![v],
    };
    let mut deploy = None;
    for it in items {
        let topic = it["topic"].as_str().unwrap_or("");
        let data = &it["data"];
        if topic == "debug" {
            let s = |k: &str| data[k].as_str().unwrap_or("").to_string();
            st.seq += 1;
            if data["name"].as_str().is_some_and(|n| n.starts_with(CAPTURE)) && data["level"].is_null() {
                // The whole msg (`complete: "true"`), as Node-RED encodes objects: JSON text.
                let m = &data["msg"];
                let mut v = match m.as_str() {
                    Some(t) if s("format").starts_with("Object") || s("format").starts_with("array") => serde_json::from_str(t).unwrap_or_else(|_| m.clone()),
                    _ => m.clone(),
                };
                if let Some(o) = v.as_object_mut() {
                    o.remove("_msgid");
                }
                let list = st.captures.entry(s("id")).or_default();
                if list.len() < MAX_CAPTURE {
                    list.push((st.seq, v));
                }
                continue;
            }
            st.debug.push_back(DebugMsg {
                seq: st.seq,
                at: data["timestamp"].as_i64().unwrap_or(now),
                level: data["level"].as_u64().unwrap_or(0),
                id: s("id"),
                flow: s("z"),
                name: s("name"),
                kind: s("type"),
                property: s("property"),
                msg: text(&data["msg"]),
                format: s("format"),
            });
            while st.debug.len() > MAX_DEBUG {
                st.debug.pop_front();
            }
        } else if let Some(id) = topic.strip_prefix("status/") {
            let empty = data.as_object().is_none_or(|o| o.values().all(|v| v.is_null() || v.as_str() == Some("")));
            if empty {
                st.status.remove(id);
            } else {
                st.status.insert(id.to_string(), data.clone());
            }
        } else if let Some(r) = data["revision"].as_str().filter(|_| topic == "notification/runtime-deploy") {
            st.rev = Some(r.to_string());
            deploy = Some(r.to_string());
        }
    }
    deploy
}

/// The next JSON message; None when the channel closes.
async fn next<S: AsyncRead + AsyncWrite + Unpin>(rx: &mut futures::stream::SplitStream<WebSocketStream<S>>) -> Result<Option<Value>> {
    loop {
        let m = tokio::time::timeout(SILENCE, rx.next()).await.map_err(|_| anyhow!("Node-RED non manda più niente da un minuto"))?;
        match m {
            None | Some(Ok(Message::Close(_))) => return Ok(None),
            Some(Err(e)) => return Err(e.into()),
            Some(Ok(Message::Text(t))) => return Ok(Some(serde_json::from_str(&t).unwrap_or(Value::Null))),
            Some(Ok(_)) => {}
        }
    }
}

impl NodeRedHandle {
    /// Starts listening (again, if it was); stopped by `close` or when the handle goes.
    pub fn listen(&self, on_deploy: OnDeploy) {
        self.live.stop();
        let api = self.detached();
        let weak = Arc::downgrade(&self.live);
        let task = tokio::spawn(async move {
            loop {
                let r = api.comms(&weak, &on_deploy).await;
                let Some(live) = weak.upgrade() else { return };
                {
                    let mut st = live.state.lock().unwrap();
                    st.connected = false;
                    st.error = Some(match r {
                        Ok(()) => "canale chiuso da Node-RED".into(),
                        Err(e) => format!("{e:#}"),
                    });
                }
                drop(live);
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });
        *self.live.task.lock().unwrap() = Some(task.abort_handle());
    }

    async fn comms(&self, weak: &Weak<Live>, on_deploy: &OnDeploy) -> Result<()> {
        let mut url = self.base.join("comms")?;
        let tls = url.scheme() == "https";
        url.set_scheme(if tls { "wss" } else { "ws" }).map_err(|_| anyhow!("indirizzo di /comms non valido"))?;
        let host = url.host_str().unwrap_or("127.0.0.1").trim_matches(['[', ']']).to_string();
        let port = url.port_or_known_default().unwrap_or(1880);
        let tcp = tokio::time::timeout(Duration::from_secs(15), tokio::net::TcpStream::connect((host.as_str(), port))).await.map_err(|_| anyhow!("Node-RED non risponde"))??;
        let req = url.as_str().into_client_request()?;
        if tls {
            let cfg = self.tls_config()?;
            let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|_| anyhow!("«{host}» non è un nome host valido per TLS"))?;
            let stream = tokio_rustls::TlsConnector::from(cfg).connect(name, tcp).await?;
            let (ws, _) = tokio_tungstenite::client_async(req, stream).await?;
            self.session(ws, weak, on_deploy).await
        } else {
            let (ws, _) = tokio_tungstenite::client_async(req, tcp).await?;
            self.session(ws, weak, on_deploy).await
        }
    }

    /// Through the tunnel the certificate cannot match 127.0.0.1 (the SSH channel protects it);
    /// without SSH it is checked.
    fn tls_config(&self) -> Result<Arc<rustls::ClientConfig>> {
        use super::mqtt::{provider, AcceptAny};
        let provider = provider();
        let b = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions()?;
        let cfg = if self.tunneled {
            b.dangerous().with_custom_certificate_verifier(Arc::new(AcceptAny(provider))).with_no_client_auth()
        } else {
            let mut roots = rustls::RootCertStore::empty();
            for c in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(c);
            }
            b.with_root_certificates(roots).with_no_client_auth()
        };
        Ok(Arc::new(cfg))
    }

    async fn session<S: AsyncRead + AsyncWrite + Unpin>(&self, ws: WebSocketStream<S>, weak: &Weak<Live>, on_deploy: &OnDeploy) -> Result<()> {
        let (mut tx, mut rx) = ws.split();
        if self.auth {
            let token = self.token().await?;
            tx.send(Message::Text(json!({ "auth": token }).to_string().into())).await?;
            loop {
                let Some(v) = next(&mut rx).await? else { bail!("canale chiuso durante l'accesso") };
                match v.get("auth").and_then(|a| a.as_str()) {
                    Some("ok") => break,
                    Some(_) => {
                        // Expired or revoked: a new token at the next attempt.
                        self.forget_token().await;
                        bail!("Node-RED ha rifiutato il token del canale degli eventi");
                    }
                    None => {}
                }
            }
        }
        for topic in ["debug", "status/#", "notification/runtime-deploy"] {
            tx.send(Message::Text(json!({ "subscribe": topic }).to_string().into())).await?;
        }
        {
            let Some(live) = weak.upgrade() else { return Ok(()) };
            let mut st = live.state.lock().unwrap();
            st.connected = true;
            st.error = None;
            st.since.get_or_insert_with(now_ms);
        }
        let mut first = true;
        while let Some(v) = next(&mut rx).await? {
            let deploy = {
                let Some(live) = weak.upgrade() else { return Ok(()) };
                let mut st = live.state.lock().unwrap();
                apply(&mut st, &v, now_ms())
            };
            if let Some(rev) = deploy {
                on_deploy(rev, first).await;
                first = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let mut st = LiveState::default();
        // As Node-RED 5.0 sends them (an inject → function with node.error and a status → debug).
        let f: Value = serde_json::from_str(
            r#"[{"topic":"status/f1","data":{"text":"boom","fill":"red"}},
                {"topic":"debug","data":{"level":20,"id":"f1","type":"function","msg":"bad thing","z":"t1","name":"fn","path":"t1","timestamp":1796310134284,"format":"string[9]"}},
                {"topic":"debug","data":{"id":"d1","z":"t1","path":"t1","name":"out","property":"payload","msg":"{\"a\":1}","format":"Object"}}]"#,
        )
        .unwrap();
        assert_eq!(apply(&mut st, &f, 5), None);
        assert_eq!(st.debug.len(), 2);
        assert_eq!((st.debug[0].level, st.debug[0].at, st.debug[0].msg.as_str()), (20, 1796310134284, "bad thing"));
        assert_eq!((st.debug[1].level, st.debug[1].at, st.debug[1].property.as_str(), st.debug[1].flow.as_str()), (0, 5, "payload", "t1"));
        assert_eq!(st.status["f1"]["fill"], "red");
        // A status cleared, a deploy (single object, as old versions send).
        apply(&mut st, &json!([{ "topic": "status/f1", "data": {} }]), 6);
        assert!(st.status.is_empty());
        assert_eq!(apply(&mut st, &json!({ "topic": "notification/runtime-deploy", "data": { "revision": "abc" } }), 7), Some("abc".into()));
        assert_eq!(st.rev.as_deref(), Some("abc"));
        // The oldest messages go.
        for i in 0..MAX_DEBUG + 3 {
            apply(&mut st, &json!([{ "topic": "debug", "data": { "id": "d", "msg": i } }]), 8);
        }
        assert_eq!(st.debug.len(), MAX_DEBUG);
        assert_eq!(st.debug.back().unwrap().msg, (MAX_DEBUG + 2).to_string());
        // A test's capture node: whole message, apart, without _msgid.
        let before = st.debug.len();
        apply(&mut st, &json!([{ "topic": "debug", "data": { "id": "c1", "z": "t9", "name": format!("{CAPTURE}:0"), "msg": "{\"_msgid\":\"x\",\"payload\":{\"a\":[1,2]},\"topic\":\"t\"}", "format": "Object" } }]), 9);
        assert_eq!(st.debug.len(), before);
        assert_eq!(st.captures["c1"][0].1, json!({ "payload": { "a": [1, 2] }, "topic": "t" }));
        assert!(st.captures["c1"][0].0 > st.debug.back().unwrap().seq);
    }
}
