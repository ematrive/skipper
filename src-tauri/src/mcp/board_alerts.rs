//! «Avvisa se…» on the boxes of the personal dashboards: every minute the boxes with an alert
//! that are due run here (`board_run`, also with the window closed, as long as Skipper runs) and
//! their condition is judged. A change is told once: the condition starting to hold (macOS
//! notification, ntfy, Google Chat, the red dot in the app), going back to normal, or the box
//! failing three times in a row. The state of each box is kept in the settings and sent to the
//! interface as `board-alerts`.
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex as StdMutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use super::board_run::{run_alert, ToolCache};
use super::servers::{self, SavedCall};
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::notify::{Alert, AlertKind};

const SETTING: &str = "board_alerts.state";
pub const EVENT: &str = "board-alerts";
/// Failures in a row before the user is told the box does not work.
const BROKEN_AFTER: u32 = 3;
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertState {
    /// The condition holds (the red dot).
    pub active: bool,
    pub message: String,
    /// Since when it holds (unix seconds).
    pub since: i64,
    pub last_run: i64,
    pub last_error: Option<String>,
    pub failures: u32,
    /// The box's dashboard (filled when read, for the pills' red dot).
    pub board: String,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Hit(String),
    Recovered,
    Broken(String),
}

/// The next state of a box after a run (`Ok(Some(message))`: the condition holds).
pub fn step(prev: &AlertState, outcome: Result<Option<String>, String>, now: i64) -> (AlertState, Option<Change>) {
    let mut s = AlertState { last_run: now, ..prev.clone() };
    match outcome {
        Ok(hit) => {
            s.failures = 0;
            s.last_error = None;
            match hit {
                Some(m) => {
                    s.message = m.clone();
                    if prev.active {
                        return (s, None);
                    }
                    s.active = true;
                    s.since = now;
                    (s, Some(Change::Hit(m)))
                }
                None => {
                    s.active = false;
                    s.message.clear();
                    (s, prev.active.then_some(Change::Recovered))
                }
            }
        }
        Err(e) => {
            s.failures = prev.failures + 1;
            s.last_error = Some(e.clone());
            let broken = s.failures == BROKEN_AFTER;
            (s, broken.then_some(Change::Broken(e)))
        }
    }
}

/// The boxes running now (a round and «Controlla ora» do not run the same box twice).
static RUNNING: LazyLock<StdMutex<HashSet<String>>> = LazyLock::new(Default::default);
/// Read-change-write of the states, one at a time.
static SAVING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

pub async fn states(state: &AppState) -> HashMap<String, AlertState> {
    let mut all: HashMap<String, AlertState> = state.store.get_setting(SETTING).await.ok().flatten().unwrap_or_default();
    let boxes = servers::saved_list(&state.store).await;
    all.retain(|id, s| match boxes.iter().find(|b| &b.id == id) {
        Some(b) if b.alert.is_some() => {
            s.board = b.board.clone();
            // A suspended alert shows nothing.
            s.active &= b.alert.as_ref().is_some_and(|a| a.enabled);
            true
        }
        _ => false,
    });
    all
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn alert_of(change: &Change, b: &SavedCall, board: &str) -> Alert {
    let title = |icon: &str| format!("{icon} {board} · {}", b.title);
    let text = b.alert.as_ref().map(|a| a.text.as_str()).unwrap_or("");
    let a = match change {
        Change::Hit(m) => Alert::new(AlertKind::Board, None, title("🔔"), m.clone()),
        Change::Recovered => Alert::new(AlertKind::Recovered, None, title("🟢"), format!("Tornato a posto: {text}")),
        Change::Broken(e) => Alert::new(AlertKind::Board, None, title("⚠️"), format!("L'avviso non riesce a controllare il box: {e}")).with_style(AlertKind::Warn),
    };
    a.with_board(&b.board)
}

/// The box marked as running until dropped (also when the run is cancelled half-way).
struct Running(String);
impl Running {
    fn take(id: &str) -> Option<Running> {
        RUNNING.lock().unwrap().insert(id.to_string()).then(|| Running(id.to_string()))
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.lock().unwrap().remove(&self.0);
    }
}

/// Forgets a box's state (its alert was replaced: the new one starts from nothing).
pub async fn forget(state: &AppState, box_id: &str) {
    let _g = SAVING.lock().await;
    let mut all = states(state).await;
    if all.remove(box_id).is_some() {
        let _ = state.store.set_setting(SETTING, Some(&all)).await;
    }
}

/// Runs one box and records the outcome; tells the change, if any. `None` when it is already running.
async fn run_one(state: &AppState, app: Option<&AppHandle>, b: &SavedCall, cache: &mut ToolCache) -> Option<(AlertState, Value)> {
    let running = Running::take(&b.id)?;
    let out = tokio::time::timeout(RUN_TIMEOUT, run_alert(state, b, cache)).await;
    drop(running);
    let (value, outcome) = match out {
        Ok(Ok((v, hit))) => (v, Ok(hit)),
        Ok(Err(e)) => (Value::Null, Err(format!("{e:#}"))),
        Err(_) => (Value::Null, Err(format!("il box non ha finito in {} s", RUN_TIMEOUT.as_secs()))),
    };
    let (next, change, all) = {
        let _g = SAVING.lock().await;
        let mut all = states(state).await;
        let (mut next, change) = step(&all.get(&b.id).cloned().unwrap_or_default(), outcome, now());
        next.board = b.board.clone();
        all.insert(b.id.clone(), next.clone());
        if let Err(e) = state.store.set_setting(SETTING, Some(&all)).await {
            log::warn!("avvisi delle dashboard: {e:#}");
        }
        (next, change, states(state).await)
    };
    if let Some(app) = app {
        let _ = app.emit(EVENT, &all);
        if let Some(c) = change {
            let board = super::boards::list(&state.store).await.into_iter().find(|x| x.id == b.board).map(|x| x.name).unwrap_or_else(|| "Dashboard".into());
            crate::notify::dispatch(app, vec![alert_of(&c, b, &board)], state.monitor.settings().notify);
        }
    }
    Some((next, value))
}

/// The boxes with an alert switched on whose time has come.
fn due(boxes: &[SavedCall], st: &HashMap<String, AlertState>, now: i64) -> Vec<SavedCall> {
    boxes
        .iter()
        .filter(|b| !b.board.is_empty() && b.alert.as_ref().is_some_and(|a| a.enabled))
        .filter(|b| st.get(&b.id).is_none_or(|s| now - s.last_run >= b.alert.as_ref().unwrap().every_min as i64 * 60 - 5))
        .cloned()
        .collect()
}

async fn round(app: &AppHandle) {
    let state = app.state::<AppState>();
    // Network down (seen by the monitor): no checks, no «non riesce a controllare» for every box.
    if state.monitor.outage() {
        return;
    }
    let boxes = servers::saved_list(&state.store).await;
    let st = states(&state).await;
    let mut cache = ToolCache::default();
    for b in due(&boxes, &st, now()) {
        run_one(&state, Some(app), &b, &mut cache).await;
    }
}

/// The background loop (from the app's setup).
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            round(&app).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

/// «Controlla ora» (and the chat after saving an alert): the box run now; its state and value.
pub async fn check_now(state: &AppState, app: Option<&AppHandle>, box_id: &str) -> Result<(AlertState, Value)> {
    let b = servers::saved_list(&state.store).await.into_iter().find(|c| c.id == box_id).ok_or_else(|| anyhow!("box non trovato"))?;
    if b.alert.is_none() {
        return Err(anyhow!("il box non ha un avviso"));
    }
    run_one(state, app, &b, &mut ToolCache::default()).await.ok_or_else(|| anyhow!("il box sta già girando: riprova tra poco"))
}

#[tauri::command]
pub async fn board_alerts_state(state: State<'_, AppState>) -> CmdResult<HashMap<String, AlertState>> {
    Ok(states(&state).await)
}

#[tauri::command]
pub async fn board_alert_check(app: AppHandle, state: State<'_, AppState>, box_id: String) -> CmdResult<AlertState> {
    Ok(check_now(&state, Some(&app), &box_id).await?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_told_once() {
        let s0 = AlertState::default();
        let (s1, c) = step(&s0, Ok(None), 10);
        assert_eq!((s1.active, c), (false, None));
        let (s2, c) = step(&s1, Ok(Some("Solo 3 ordini".into())), 20);
        assert_eq!(c, Some(Change::Hit("Solo 3 ordini".into())));
        assert!(s2.active && s2.since == 20);
        // Still holding, another message: no new alert, the text follows.
        let (s3, c) = step(&s2, Ok(Some("Solo 2 ordini".into())), 30);
        assert_eq!(c, None);
        assert_eq!((s3.message.as_str(), s3.since), ("Solo 2 ordini", 20));
        // A failure keeps the state; the third in a row is told, not the fourth.
        let (s4, c) = step(&s3, Err("rete".into()), 40);
        assert!(s4.active && c.is_none() && s4.failures == 1);
        let (s5, _) = step(&s4, Err("rete".into()), 50);
        let (s6, c) = step(&s5, Err("rete".into()), 60);
        assert_eq!(c, Some(Change::Broken("rete".into())));
        let (s7, c) = step(&s6, Err("rete".into()), 70);
        assert_eq!((s7.failures, c), (4, None));
        let (s8, c) = step(&s7, Ok(None), 80);
        assert_eq!(c, Some(Change::Recovered));
        assert!(!s8.active && s8.failures == 0 && s8.last_error.is_none() && s8.last_run == 80);
    }

    #[test]
    fn due_boxes() {
        let mk = |id: &str, board: &str, every: u32, enabled: bool| -> SavedCall {
            serde_json::from_value(serde_json::json!({ "id": id, "board": board, "title": "t", "tool": "x", "recipe": { "calls": [], "render": "kpi" }, "alert": { "text": "a", "check": "return 1", "everyMin": every, "enabled": enabled } })).unwrap()
        };
        let boxes = vec![mk("a", "b", 15, true), mk("b", "b", 5, true), mk("c", "b", 5, false), mk("d", "", 5, true)];
        let st = HashMap::from([("a".to_string(), AlertState { last_run: 1000, ..Default::default() }), ("b".to_string(), AlertState { last_run: 1000, ..Default::default() })]);
        let ids = |v: Vec<SavedCall>| v.into_iter().map(|b| b.id).collect::<Vec<_>>();
        assert_eq!(ids(due(&boxes, &st, 1000 + 5 * 60)), vec!["b"]);
        assert_eq!(ids(due(&boxes, &st, 1000 + 15 * 60)), vec!["a", "b"]);
        assert_eq!(ids(due(&boxes, &HashMap::new(), 0)), vec!["a", "b"], "never run: now");
    }
}
