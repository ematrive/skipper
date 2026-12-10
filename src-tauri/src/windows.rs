//! More windows of Skipper (⌘⇧N, «Nuova finestra»): each one the whole app, labelled `main-N`
//! (the first one is `main`). The backend is one for all of them (connections, terminals, jobs);
//! the main window keeps the background checks; web pages (webpages.rs) and Testi (texts_owner.rs)
//! move to the window that shows them; a new window starts from the Home.
//!
//! A window that closes takes its terminals and SQL sessions with it (its page is gone without
//! unmounting anything): they are recorded here by window when opened.
//!
//! Each other window has an id of its own (not its label, reused by the next window): its session
//! is saved under it in the interface. The windows open (id, label, place) are kept in
//! `windows.json` while they open, move and close by hand, so that «Come alla chiusura» reopens
//! them at the next start (`window_restore`, asked by the main window).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, LogicalPosition, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::error::CmdResult;
use crate::manager::AppState;

pub const MAIN: &str = "main";
const PREFIX: &str = "main-";
/// The main window was closed while others were open: hidden instead, gone for the user.
static MAIN_CLOSED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Owned {
    terms: HashSet<String>,
    /// (connection id, SQL session id)
    sessions: HashSet<(String, String)>,
}
static OWNED: LazyLock<Mutex<HashMap<String, Owned>>> = LazyLock::new(Default::default);

/// Another window as saved: its id (the key of its session), label and place (logical pixels).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static LAST_WRITE: Mutex<Option<Instant>> = Mutex::new(None);
static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static RESTORED: AtomicBool = AtomicBool::new(false);
/// Skipper is quitting: the windows that close now come back at the next start.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// ⌘Q, «Esci» from the menu bar: from now on closes are not «by hand».
pub fn quitting() {
    if !QUITTING.swap(true, Ordering::Relaxed) {
        log::info!("Skipper si chiude: finestre da riaprire {}", ENTRIES.lock().unwrap().len());
    }
}

/// At startup: where the list is kept, and the windows open at the last exit (not reopened yet).
pub fn init(data_dir: &std::path::Path) {
    let path = data_dir.join("windows.json");
    let list: Vec<Entry> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    log::info!("finestre della volta scorsa: {}", list.len());
    *ENTRIES.lock().unwrap() = list;
    *FILE.lock().unwrap() = Some(path);
}

fn persist() {
    let Some(path) = FILE.lock().unwrap().clone() else { return };
    let list = ENTRIES.lock().unwrap().clone();
    if let Err(e) = std::fs::write(&path, serde_json::to_vec_pretty(&list).unwrap_or_default()) {
        log::warn!("elenco delle finestre non salvato: {e}");
    }
    *LAST_WRITE.lock().unwrap() = Some(Instant::now());
}

/// A window moved or resized: its place, written at most once a second (dragging sends many).
pub fn placed(window: &tauri::Window) {
    if !window.label().starts_with(PREFIX) {
        return;
    }
    let Ok(scale) = window.scale_factor() else { return };
    let (Ok(p), Ok(sz)) = (window.outer_position(), window.inner_size()) else { return };
    let (p, sz) = (p.to_logical::<f64>(scale), sz.to_logical::<f64>(scale));
    {
        let mut list = ENTRIES.lock().unwrap();
        let Some(e) = list.iter_mut().find(|e| e.label == window.label()) else { return };
        (e.x, e.y, e.w, e.h) = (p.x, p.y, sz.width, sz.height);
    }
    let recent = LAST_WRITE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(1));
    if !recent {
        persist();
    }
}

/// Closed by hand (not by quitting Skipper): out of the list, it does not come back at the next start.
pub fn user_closed(label: &str) {
    if !label.starts_with(PREFIX) || QUITTING.load(Ordering::Relaxed) {
        return;
    }
    let before = ENTRIES.lock().unwrap().len();
    ENTRIES.lock().unwrap().retain(|e| e.label != label);
    if ENTRIES.lock().unwrap().len() != before {
        log::info!("finestra {label} chiusa a mano: non verrà riaperta");
        persist();
    }
}

/// The ids of the other windows that exist or will be reopened (the interface drops the sessions of the others).
#[tauri::command]
pub fn window_ids() -> Vec<String> {
    ENTRIES.lock().unwrap().iter().map(|e| e.id.clone()).collect()
}

/// «Come alla chiusura» (`reopen`): the windows open at the last exit come back, each with its
/// session; otherwise (Home, a chosen layout) they are forgotten. Asked once by the main window
/// (the startup choice lives in the interface).
#[tauri::command]
pub async fn window_restore(app: AppHandle, reopen: bool) -> CmdResult<usize> {
    if RESTORED.swap(true, Ordering::Relaxed) {
        return Ok(0);
    }
    if !reopen {
        let open: HashSet<String> = app.windows().into_keys().collect();
        ENTRIES.lock().unwrap().retain(|e| open.contains(&e.label));
        persist();
        return Ok(0);
    }
    let list = ENTRIES.lock().unwrap().clone();
    let mut n = 0;
    for e in list {
        match open(&app, Some(e.clone())) {
            Ok(()) => n += 1,
            Err(err) => {
                log::warn!("finestra {} non riaperta: {err}", e.label);
                ENTRIES.lock().unwrap().retain(|x| x.id != e.id);
            }
        }
    }
    persist();
    Ok(n)
}

/// A window of the app (not the menu bar panel).
pub fn is_app_window(label: &str) -> bool {
    label == MAIN || label.starts_with(PREFIX)
}

fn app_windows(app: &AppHandle) -> Vec<tauri::Window> {
    app.windows().into_values().filter(|w| is_app_window(w.label())).collect()
}

/// Whether a window of the app is visible and focused (notifications only when none is).
pub fn any_focused(app: &AppHandle) -> bool {
    app_windows(app).iter().any(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
}

/// Opens a new window: the first free `main-N`, a little lower and to the right of the one in front.
pub fn new_window(app: &AppHandle) -> tauri::Result<()> {
    open(app, None)
}

/// A window: new (a fresh id, cascaded) or reopened (`saved`: its id, label if free, place).
/// The interface reads its id and whether it is reopened from `window.__SKIPPER_WINDOW__`.
fn open(app: &AppHandle, saved: Option<Entry>) -> tauri::Result<()> {
    let taken: HashSet<String> = app.windows().into_keys().collect();
    let label = saved.as_ref().map(|e| e.label.clone()).filter(|l| l.starts_with(PREFIX) && !taken.contains(l)).unwrap_or_else(|| {
        let n = (2..).find(|n| !taken.contains(&format!("{PREFIX}{n}"))).unwrap_or(2);
        format!("{PREFIX}{n}")
    });
    let n = label.trim_start_matches(PREFIX).to_string();
    let id = saved.as_ref().map(|e| e.id.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    let script = format!("window.__SKIPPER_WINDOW__ = {};", serde_json::json!({ "id": id, "restored": saved.is_some() }));
    let mut b = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into())).title(format!("Skipper ({n})")).initialization_script(&script);
    let place = match &saved {
        Some(e) => (e.x, e.y, e.w, e.h),
        None => {
            let front = app_windows(app).into_iter().find(|w| w.is_focused().unwrap_or(false)).or_else(|| app.get_window(MAIN));
            let p: Option<LogicalPosition<f64>> = front.and_then(|w| {
                let scale = w.scale_factor().ok()?;
                w.outer_position().ok().map(|p| p.to_logical::<f64>(scale))
            });
            p.map(|p| (p.x + 30.0, p.y + 30.0, 1400.0, 900.0)).unwrap_or((100.0, 100.0, 1400.0, 900.0))
        }
    };
    b = b.inner_size(place.2.max(480.0), place.3.max(360.0)).position(place.0, place.1);
    b.build()?;
    {
        let mut list = ENTRIES.lock().unwrap();
        list.retain(|e| e.id != id && e.label != label);
        list.push(Entry { id: id.clone(), label: label.clone(), x: place.0, y: place.1, w: place.2, h: place.3 });
    }
    persist();
    log::info!("finestra {label} {} (id {id})", if saved.is_some() { "riaperta" } else { "aperta" });
    Ok(())
}

#[tauri::command]
pub async fn window_new(app: AppHandle) -> CmdResult<()> {
    new_window(&app).map_err(anyhow::Error::from)?;
    Ok(())
}

/// A terminal opened by `window` (closed with it).
pub fn own_term(window: &str, term_id: &str) {
    if window != MAIN {
        OWNED.lock().unwrap().entry(window.to_string()).or_default().terms.insert(term_id.to_string());
    }
}

/// A SQL session used by `window` (closed with it).
pub fn own_session(window: &str, conn_id: &str, session_id: &str) {
    if window != MAIN {
        OWNED.lock().unwrap().entry(window.to_string()).or_default().sessions.insert((conn_id.to_string(), session_id.to_string()));
    }
}

/// Close of another window (`main-N`) with web pages or Testi in it: Testi are saved and the pages
/// go back to the main window first (off the main thread), then the window closes. `true`: the
/// close is prevented meanwhile.
pub fn close_secondary(app: &AppHandle, window: &tauri::Window) -> bool {
    let texts = crate::texts_owner::owns(window.label());
    if !window.label().starts_with(PREFIX) || !(texts || crate::webpages::has_pages(app, window.label())) {
        return false;
    }
    let (app, window) = (app.clone(), window.clone());
    tauri::async_runtime::spawn(async move {
        if texts {
            crate::texts_owner::release_for_close(&app, window.label()).await;
        }
        crate::webpages::rescue(&app, window.label());
        let _ = window.destroy();
    });
    true
}

/// Close of a window asked by the user. The main one, with other windows open, is hidden (its
/// web pages and the session stay alive) and `true` is returned: the close is prevented.
pub fn close_requested(app: &AppHandle, window: &tauri::Window) -> bool {
    if window.label() != MAIN || app_windows(app).len() < 2 {
        return false;
    }
    MAIN_CLOSED.store(true, Ordering::Relaxed);
    let _ = window.hide();
    true
}

/// A window is gone: its terminals and SQL sessions are closed; the last one closed with the main
/// one closed before (and not kept in the menu bar) quits the app, as closing the main one would.
pub fn destroyed(app: &AppHandle, label: &str) {
    if !label.starts_with(PREFIX) {
        return;
    }
    crate::texts_owner::window_gone(app, label);
    let owned = OWNED.lock().unwrap().remove(label).unwrap_or_default();
    if !owned.terms.is_empty() || !owned.sessions.is_empty() {
        log::info!("finestra {label} chiusa: chiudo {} terminali e {} sessioni SQL", owned.terms.len(), owned.sessions.len());
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = app2.state::<AppState>();
            for t in &owned.terms {
                state.terms.close(t).await;
                // A serial port of «Seriale» (same registry, `serial_open`).
                state.serial.close(t);
            }
            for (conn, session) in &owned.sessions {
                if let Some(c) = state.open.read().await.get(conn).cloned() {
                    c.close_session(session).await;
                }
            }
        });
    }
    let others = app_windows(app).iter().filter(|w| w.label().starts_with(PREFIX) && w.label() != label).count();
    if others == 0 && MAIN_CLOSED.load(Ordering::Relaxed) && !app.state::<AppState>().monitor.keep_in_tray() {
        app.exit(0);
    }
}

/// The main window shown again (Dock, menu bar): no longer «closed».
pub fn main_shown() {
    MAIN_CLOSED.store(false, Ordering::Relaxed);
}
