//! Testi in one window at a time (⌘⇧N): like a web page, they move to the window that shows
//! them. Two loaded copies would overwrite each other buffer by buffer, so the backend keeps who
//! has them and refuses the saves of the others.
//!
//! The handoff is ordered: the window that asks (`texts_claim`) waits until the one that has them
//! has saved everything (`texts:release` → its `texts_released`), at most a few seconds, then
//! they are its own (`texts:owner` to every window) and it loads them. No window has them at start:
//! the first one that opens Testi takes them.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::error::{AppError, CmdResult};

pub const OWNER_EVENT: &str = "texts:owner";
pub const RELEASE_EVENT: &str = "texts:release";
/// The longest wait for the window that has Testi to save them before giving them away.
const RELEASE_WAIT: Duration = Duration::from_secs(3);

/// Who has Testi and who is waiting for them.
#[derive(Default)]
pub struct Handoff {
    owner: Option<String>,
    /// The window waiting, and how to wake it when the owner has saved.
    waiting: Option<(String, oneshot::Sender<()>)>,
}

/// What a claim has to do.
pub enum Claim {
    /// Theirs now (nobody had them, they had them already, or the owner is gone).
    Granted,
    /// `from` has them: wait for it to save (or for the timeout), then `finish`.
    Wait { from: String, done: oneshot::Receiver<()> },
}

impl Handoff {
    pub fn owner(&self) -> Option<String> {
        self.owner.clone()
    }

    /// `window` asks for Testi; `alive` says whether a window still exists.
    pub fn claim(&mut self, window: &str, alive: impl Fn(&str) -> bool) -> Claim {
        match self.owner.clone() {
            Some(o) if o != window && alive(&o) => {
                let (tx, rx) = oneshot::channel();
                // A previous claim still waiting gives way to this one.
                self.waiting = Some((window.to_string(), tx));
                Claim::Wait { from: o, done: rx }
            }
            _ => {
                self.owner = Some(window.to_string());
                Claim::Granted
            }
        }
    }

    /// The owner `from` has saved: the waiting window can have Testi.
    pub fn released(&mut self, from: &str) {
        if self.owner.as_deref() == Some(from)
            && let Some((_, tx)) = self.waiting.take()
        {
            let _ = tx.send(());
        }
    }

    /// After the wait: Testi go to `window` (unless another claim took over meanwhile).
    pub fn finish(&mut self, window: &str) -> bool {
        if self.waiting.as_ref().is_some_and(|(w, _)| w != window) {
            return false;
        }
        self.waiting = None;
        self.owner = Some(window.to_string());
        true
    }

    /// Window `window` is gone: if it had Testi, nobody has them.
    pub fn gone(&mut self, window: &str) {
        if self.owner.as_deref() == Some(window) {
            self.owner = None;
        }
    }

    /// Only the window that has Testi writes them (none yet: anybody, as before the windows).
    pub fn may_write(&self, window: &str) -> bool {
        self.owner.as_deref().is_none_or(|o| o == window)
    }
}

static STATE: LazyLock<Mutex<Handoff>> = LazyLock::new(Default::default);

#[derive(Clone, Serialize)]
struct OwnerEvent {
    owner: Option<String>,
}
#[derive(Clone, Serialize)]
struct ReleaseEvent {
    /// The window that has Testi and must save them.
    from: String,
}

/// The window that has Testi now (none: not opened yet).
#[tauri::command]
pub fn texts_owner() -> Option<String> {
    STATE.lock().unwrap().owner()
}

/// The window that shows Testi takes them: the one that has them saves first.
#[tauri::command]
pub async fn texts_claim(app: AppHandle, window: tauri::Window) -> CmdResult<()> {
    let me = window.label().to_string();
    let alive = |l: &str| app.get_window(l).is_some();
    let step = STATE.lock().unwrap().claim(&me, alive);
    if let Claim::Wait { from, done } = step {
        log::info!("Testi: {me} li chiede a {from}");
        let _ = app.emit(RELEASE_EVENT, ReleaseEvent { from: from.clone() });
        if tokio::time::timeout(RELEASE_WAIT, done).await.is_err() {
            log::warn!("Testi: {from} non ha risposto in tempo, passano comunque a {me}");
        }
        if !STATE.lock().unwrap().finish(&me) {
            return Ok(());
        }
    }
    log::info!("Testi: ora nella finestra {me}");
    let _ = app.emit(OWNER_EVENT, OwnerEvent { owner: Some(me) });
    Ok(())
}

/// The window that had Testi has saved them all.
#[tauri::command]
pub fn texts_released(window: tauri::Window) {
    STATE.lock().unwrap().released(window.label());
}

/// Before a save: only from the window that has Testi.
pub fn check_write(window: &str) -> CmdResult<()> {
    if STATE.lock().unwrap().may_write(window) {
        Ok(())
    } else {
        Err(AppError::other("i Testi sono aperti in un'altra finestra di Skipper"))
    }
}

/// Whether window `window` has Testi (closing it, they are saved first).
pub fn owns(window: &str) -> bool {
    STATE.lock().unwrap().owner().as_deref() == Some(window)
}

/// Closing window `window` that has Testi: it saves them (at most a few seconds), then nobody has them.
pub async fn release_for_close(app: &AppHandle, window: &str) {
    let (tx, rx) = oneshot::channel();
    STATE.lock().unwrap().waiting = Some((format!("{window}#closing"), tx));
    let _ = app.emit(RELEASE_EVENT, ReleaseEvent { from: window.to_string() });
    let _ = tokio::time::timeout(RELEASE_WAIT, rx).await;
    let mut st = STATE.lock().unwrap();
    st.waiting = None;
    st.gone(window);
    drop(st);
    let _ = app.emit(OWNER_EVENT, OwnerEvent { owner: None });
}

/// A window gone (closed without asking, or crashed): it no longer has Testi.
pub fn window_gone(app: &AppHandle, window: &str) {
    let had = owns(window);
    STATE.lock().unwrap().gone(window);
    if had {
        let _ = app.emit(OWNER_EVENT, OwnerEvent { owner: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_claim_is_granted_and_writes_are_checked() {
        let mut h = Handoff::default();
        assert!(h.may_write("main"));
        assert!(matches!(h.claim("main", |_| true), Claim::Granted));
        assert_eq!(h.owner().as_deref(), Some("main"));
        assert!(h.may_write("main"));
        assert!(!h.may_write("main-2"));
        // Asking again for what one has: nothing to wait for.
        assert!(matches!(h.claim("main", |_| true), Claim::Granted));
    }

    #[test]
    fn handoff_waits_for_the_owner_to_save() {
        let mut h = Handoff::default();
        h.claim("main", |_| true);
        let Claim::Wait { from, mut done } = h.claim("main-2", |_| true) else { panic!("should wait") };
        assert_eq!(from, "main");
        // Still the owner's until it has saved: the new window can't write yet.
        assert!(h.may_write("main") && !h.may_write("main-2"));
        // Somebody else saying «saved» does not count.
        h.released("main-2");
        assert!(done.try_recv().is_err());
        h.released("main");
        assert!(done.try_recv().is_ok());
        assert!(h.finish("main-2"));
        assert_eq!(h.owner().as_deref(), Some("main-2"));
        assert!(!h.may_write("main"));
    }

    #[test]
    fn a_gone_owner_gives_them_at_once_and_a_later_claim_wins() {
        let mut h = Handoff::default();
        h.claim("main-3", |_| true);
        assert!(matches!(h.claim("main", |l| l != "main-3"), Claim::Granted));
        assert_eq!(h.owner().as_deref(), Some("main"));
        // Two windows asking: the last one gets them, the first one's finish does nothing.
        let Claim::Wait { .. } = h.claim("main-2", |_| true) else { panic!() };
        let Claim::Wait { .. } = h.claim("main-4", |_| true) else { panic!() };
        assert!(!h.finish("main-2"));
        assert!(h.finish("main-4"));
        assert_eq!(h.owner().as_deref(), Some("main-4"));
        h.gone("main-4");
        assert_eq!(h.owner(), None);
    }
}
