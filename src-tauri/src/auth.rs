//! Touch ID (or the Mac's password), asked by the backend so a click in the window is not enough:
//! the riskiest steps of brave mode (dangerous commands, switching passwordless sudo on, extending
//! it), sudo with a remembered password, unlocking the window (`lockwatch`).
use anyhow::Result;

/// Asks the person at the Mac to confirm with Touch ID or the Mac's password.
pub async fn confirm(reason: String) -> Result<()> {
    confirm_reuse(reason, 0.0).await
}

/// Like `confirm`, but a Touch ID used in the last `reuse_secs` seconds (to unlock the Mac) counts
/// without asking again (at most 5 minutes, macOS's limit).
#[cfg(target_os = "macos")]
pub async fn confirm_reuse(reason: String, reuse_secs: f64) -> Result<()> {
    use std::sync::Mutex;

    use anyhow::bail;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};

    let (tx, rx) = tokio::sync::oneshot::channel::<std::result::Result<(), String>>();
    {
        let policy = LAPolicy::DeviceOwnerAuthentication;
        let ctx = unsafe { LAContext::new() };
        if reuse_secs > 0.0 {
            unsafe { ctx.setTouchIDAuthenticationAllowableReuseDuration(reuse_secs) };
        }
        if let Err(e) = unsafe { ctx.canEvaluatePolicy_error(policy) } {
            bail!("Touch ID e password del Mac non disponibili: {}", e.localizedDescription());
        }
        // The context must live until the reply (released, it cancels the request).
        let keep = Mutex::new(Some((tx, ctx.clone())));
        let reply = RcBlock::new(move |ok: Bool, err: *mut NSError| {
            let r = if ok.as_bool() { Ok(()) } else { Err(unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_else(|| "annullata".into())) };
            if let Some((tx, _ctx)) = keep.lock().unwrap().take() {
                let _ = tx.send(r);
            }
        });
        unsafe { ctx.evaluatePolicy_localizedReason_reply(policy, &NSString::from_str(&reason), &reply) };
    }
    match rx.await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(m)) => bail!("conferma con Touch ID non riuscita: {m}"),
        Err(_) => bail!("conferma con Touch ID interrotta"),
    }
}

/// Elsewhere there is no Touch ID to ask. Development builds (and the tests, on Linux) go on;
/// a release build refuses, so the steps it protects (passwords, backup with the secrets,
/// passwordless sudo) are not open to a click in the window.
#[cfg(not(target_os = "macos"))]
pub async fn confirm_reuse(reason: String, _reuse_secs: f64) -> Result<()> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    anyhow::bail!("{reason}: serve la conferma con Touch ID, disponibile solo su macOS")
}

/// Touch ID can be used right now (a sensor, enrolled fingers, the lid open or a Magic Keyboard with
/// Touch ID). Without it every request would mean typing the Mac's password.
#[cfg(target_os = "macos")]
pub fn biometry_available() -> bool {
    use objc2_local_authentication::{LAContext, LAPolicy};
    let ctx = unsafe { LAContext::new() };
    unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics) }.is_ok()
}

#[cfg(not(target_os = "macos"))]
pub fn biometry_available() -> bool {
    false
}

static RECENT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> = std::sync::LazyLock::new(Default::default);

/// With Touch ID: asks every time (one touch). Without it (Mac docked with the lid closed): the Mac's
/// password at most once per `window` for `key`, instead of at every action.
pub async fn confirm_or_recent(key: &str, reason: String, window: std::time::Duration) -> Result<()> {
    if biometry_available() {
        return confirm(reason).await;
    }
    if RECENT.lock().unwrap().get(key).is_some_and(|t| t.elapsed() < window) {
        return Ok(());
    }
    confirm(reason).await?;
    RECENT.lock().unwrap().insert(key.to_string(), std::time::Instant::now());
    Ok(())
}

/// The future must be Send to be awaited in the MCP handlers.
#[allow(dead_code)]
fn assert_send() {
    fn is_send<T: Send>(_: T) {}
    is_send(confirm(String::new()));
    is_send(confirm_reuse(String::new(), 1.0));
    is_send(confirm_or_recent("", String::new(), std::time::Duration::ZERO));
}
