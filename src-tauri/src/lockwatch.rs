//! «Blocca Skipper con Touch ID»: the window is locked at start and when the Mac's screen locks,
//! and unlocked with Touch ID. Only the interface: secrets stay in memory, so the monitor, ntfy,
//! team sync, agents and running jobs go on while the screen is locked. The state lives here, not
//! in the page, so reloading the page does not get around it. Without usable Touch ID (lid closed
//! at the desk) there is no lock: the Mac's own login already stands in front of the window, and
//! typing the Mac's password at every return would be worse than before.
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use serde::Serialize;

use crate::store::Store;

/// Settings key (bool): the lock is on. Default: on where Touch ID exists (macOS).
pub const SETTING: &str = "security.touchLock";
pub const EVENT: &str = "app:locked";

static LOCKED: AtomicBool = AtomicBool::new(false);
static ENABLED: AtomicBool = AtomicBool::new(false);
/// The Mac's screen is locked (whatever the setting): the menu bar widgets pause meanwhile.
static SCREEN_LOCKED: AtomicBool = AtomicBool::new(false);

pub fn screen_locked() -> bool {
    SCREEN_LOCKED.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockState {
    pub locked: bool,
    pub enabled: bool,
    /// Touch ID / the Mac's password can be asked (macOS).
    pub available: bool,
}

pub fn available() -> bool {
    cfg!(target_os = "macos")
}

pub fn state() -> LockState {
    LockState { locked: LOCKED.load(Ordering::SeqCst), enabled: ENABLED.load(Ordering::SeqCst), available: available() }
}

/// At start: reads the setting and locks when it is on.
pub async fn init(store: &Store) {
    let on = available() && store.get_setting::<bool>(SETTING).await.ok().flatten().unwrap_or(true);
    ENABLED.store(on, Ordering::SeqCst);
    LOCKED.store(on && crate::auth::biometry_available(), Ordering::SeqCst);
}

/// The screen locked: lock, when the setting is on and Touch ID can open it again.
pub fn lock() -> bool {
    if ENABLED.load(Ordering::SeqCst) && crate::auth::biometry_available() {
        LOCKED.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Touch ID, then unlocked. Cancelled: stays locked. A Touch ID used to unlock the Mac in the last
/// minute counts (no second request right after unlocking the Mac).
pub async fn unlock() -> Result<LockState> {
    // Touch ID gone meanwhile (lid closed): the Mac's login already guards the window.
    if LOCKED.load(Ordering::SeqCst) && crate::auth::biometry_available() {
        crate::auth::confirm_reuse("sbloccare Skipper".into(), 60.0).await?;
        LOCKED.store(false, Ordering::SeqCst);
    }
    Ok(state())
}

/// Turning the lock off needs Touch ID too (else anyone at the window could switch it off).
pub async fn set_enabled(store: &Store, on: bool) -> Result<LockState> {
    if !on && ENABLED.load(Ordering::SeqCst) {
        crate::auth::confirm("disattivare il blocco di Skipper con Touch ID".into()).await?;
    }
    store.set_setting(SETTING, Some(&on)).await?;
    ENABLED.store(on && available(), Ordering::SeqCst);
    if !on {
        LOCKED.store(false, Ordering::SeqCst);
    }
    Ok(state())
}

/// Watches the screen lock: `com.apple.screenIsLocked` (distributed notification, posted when the
/// screen locks, also before sleep when the Mac asks for the password after sleep). Delivered
/// immediately: AppKit otherwise holds distributed notifications while the app is not active, and
/// the lock would only arrive once the window is already back in front.
#[cfg(target_os = "macos")]
pub fn watch(app: tauri::AppHandle) {
    use objc2::rc::Retained;
    use objc2::runtime::NSObject;
    use objc2::{define_class, msg_send, sel, AllocAnyThread};
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationSuspensionBehavior, NSString};

    static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();
    let _ = APP.set(app);

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ConnectorScreenLockObserver"]
        struct LockObserver;

        impl LockObserver {
            #[unsafe(method(screenLocked:))]
            fn screen_locked(&self, _notification: &NSNotification) {
                use tauri::Emitter;
                SCREEN_LOCKED.store(true, Ordering::SeqCst);
                // The passwords close with the screen, whether the window locks or not.
                crate::passwords::relock();
                if lock()
                    && let Some(app) = APP.get()
                {
                    let _ = app.emit(EVENT, state());
                }
            }

            #[unsafe(method(screenUnlocked:))]
            fn screen_unlocked(&self, _notification: &NSNotification) {
                SCREEN_LOCKED.store(false, Ordering::SeqCst);
                crate::menubar::wake();
            }
        }
    );

    let observer: Retained<LockObserver> = unsafe { msg_send![LockObserver::alloc(), init] };
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str("com.apple.screenIsLocked");
    unsafe { center.addObserver_selector_name_object_suspensionBehavior(&observer, sel!(screenLocked:), Some(&*name), None, NSNotificationSuspensionBehavior::DeliverImmediately) };
    let name = NSString::from_str("com.apple.screenIsUnlocked");
    unsafe { center.addObserver_selector_name_object_suspensionBehavior(&observer, sel!(screenUnlocked:), Some(&*name), None, NSNotificationSuspensionBehavior::DeliverImmediately) };
    // The observer lives as long as the app (the center does not retain it).
    std::mem::forget(observer);
}

#[cfg(not(target_os = "macos"))]
pub fn watch(_app: tauri::AppHandle) {}
