//! Questions from the backend to the main window, with an answer: what is open, the terminals'
//! last lines, the Testi as in the editor. None of it is in the backend (xterm keeps the
//! scrollback, the editor the unsaved text), so the window answers through `ui_answer`.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex as StdMutex};
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::Value;
use tokio::sync::oneshot;

use super::{AgentEvent, Host};

static PENDING: LazyLock<StdMutex<HashMap<String, oneshot::Sender<Value>>>> = LazyLock::new(Default::default);

/// How long the window has to answer.
const WAIT: Duration = Duration::from_secs(5);

/// Asks the main window; its answer, or an error when it has none (`{"error": "…"}`) or is not there.
pub async fn ask<H: Host>(host: &H, kind: &str, args: Value) -> Result<Value> {
    ask_within(host, kind, args, WAIT).await
}

async fn ask_within<H: Host>(host: &H, kind: &str, args: Value, wait: Duration) -> Result<Value> {
    let id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    PENDING.lock().unwrap().insert(id.clone(), tx);
    host.emit(&AgentEvent::UiQuery { id: id.clone(), kind: kind.into(), args });
    let got = tokio::time::timeout(wait, rx).await;
    PENDING.lock().unwrap().remove(&id);
    match got {
        Ok(Ok(v)) => match v.get("error").and_then(Value::as_str) {
            Some(e) => bail!("{e}"),
            None => Ok(v),
        },
        _ => bail!("Skipper non ha risposto: la sua finestra principale non è pronta. Aprila e riprova"),
    }
}

/// The window's answer (`ui_answer`); false when nobody waits for it any more.
pub fn answer(id: &str, value: Value) -> bool {
    match PENDING.lock().unwrap().remove(id) {
        Some(tx) => tx.send(value).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A window that answers every question at once, through `answer`.
    struct Window(Value);
    impl Host for Window {
        fn state(&self) -> &crate::manager::AppState {
            unreachable!()
        }
        fn emit(&self, event: &AgentEvent) {
            if let AgentEvent::UiQuery { id, .. } = event {
                let (id, v) = (id.clone(), self.0.clone());
                tokio::spawn(async move { answer(&id, v) });
            }
        }
    }
    struct Closed;
    impl Host for Closed {
        fn state(&self) -> &crate::manager::AppState {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn answered_errors_and_timeout() {
        assert_eq!(ask(&Window(json!({ "ok": 1 })), "x", json!({})).await.unwrap()["ok"], 1);
        assert_eq!(ask(&Window(json!({ "error": "terminale chiuso" })), "x", json!({})).await.unwrap_err().to_string(), "terminale chiuso");
        let e = ask_within(&Closed, "x", json!({}), Duration::from_millis(50)).await.unwrap_err();
        assert!(e.to_string().contains("non ha risposto"));
        assert!(PENDING.lock().unwrap().is_empty(), "nothing left waiting");
        assert!(!answer("nobody", json!({})));
    }
}
