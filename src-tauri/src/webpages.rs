//! «Pagine web»: sites the user keeps at hand (Tasks, ntfy…) shown inside the main window, each
//! in its own native webview placed over an area of the interface (the frontend sends the bounds).
//!
//! Security: the pages are remote origins, so Tauri refuses them every command (no capability
//! lists them under `remote`); on macOS 14+ each page also has its own cookies and storage. The
//! page talks to Skipper only through hooks seen here, in Rust: a few shortcuts reach the app as
//! a `window.open` to `https://connector.invalid/key/<action>`, refused and turned into `web:key`;
//! the site's notifications (the page's `Notification`, imitated) as a hidden frame loading
//! `https://connector.invalid/notify?t=…&b=…`, refused and turned into a notification of the Mac.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, Url, WebviewUrl};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;

const KEY_URL: &str = "https://connector.invalid/key/";
const CRED_URL: &str = "https://connector.invalid/cred?";
/// Where a sign-in popup goes when its page calls `window.close()` (see POPUP_SCRIPT).
const CLOSE_URL: &str = "https://connector.invalid/close";
/// Label prefix of the sign-in popups of page `id`: `webauth-<id>-<n>`.
const POPUP_PREFIX: &str = "webauth-";
static POPUPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// In a sign-in popup, `window.close()` (Google's `/gsi/transform` once the login is sent back to
/// the page) becomes a navigation that Skipper turns into closing the window: wry does not
/// handle WebKit's `webViewDidClose`, so the popup would stay open and blank. On macOS the popup
/// shares the page's user scripts, so the page gets it too: there `window.close()` did nothing
/// and still does (the address is refused by `may_navigate`).
const POPUP_SCRIPT: &str = r#"(() => {
  if (window.top !== window || window.__skipperClose) return;
  window.__skipperClose = true;
  window.close = () => { location.href = "https://connector.invalid/close"; };
})();"#;

/// Site of the saved address of each open page: a login it sends may be for that site too.
static STARTS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Pages in view (shown, not hidden): their notifications don't reach the Mac while the window is active.
/// Destination of each download in progress, by URL: on macOS `Finished` has no path.
static DOWNLOADS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Default::default);
static SHOWN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
/// Name of each open page, for the title of its notifications.
static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
/// The pages introduce themselves as the Safari of this Mac. WKWebView's own user agent has no
/// «Version/… Safari/…», so Google (Gmail, Chat…) takes it for an old, unsupported browser; the
/// engine is the same as Safari's, so its user agent is the honest one. macOS and WebKit versions
/// are frozen in Safari's user agent (10_15_7, 605.1.15), only the Safari version changes.
static USER_AGENT: LazyLock<String> = LazyLock::new(|| {
    let version = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "/Applications/Safari.app/Contents/Info", "CFBundleShortVersionString"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().split('.').take(2).collect::<Vec<_>>().join("."))
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .unwrap_or_else(|| "26.0".into());
    format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} Safari/605.1.15")
});
/// Recent notifications of each page: at most 5 every 10 seconds.
static RECENT: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> = LazyLock::new(Default::default);

/// Shortcuts of Skipper that must work with the focus inside a page (⌘B / ⌘K only outside the
/// site's fields). ⌘R, ⌘[ and ⌘] are done by the page itself (WKWebView has no menu for them).
/// The `press:<modifiers>:<key>` that INIT_SCRIPT sends (its `fwd`), and nothing else: a page could
/// otherwise type any shortcut into Skipper's interface.
fn forwarded_key(key: &str) -> bool {
    let Some((m, k)) = key.strip_prefix("press:").and_then(|r| r.split_once(':')) else { return false };
    if !m.chars().all(|c| "mcas".contains(c)) || m.len() > 4 {
        return false;
    }
    k == "F1"
        || (m == "c" && k == "Tab")
        || (m == "ma" && (k == "ArrowLeft" || k == "ArrowRight"))
        || (m == "m" && (matches!(k, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9") || k == "%2C" || k == "%5C"))
        || (m == "ms" && (k == "%5C" || k == "%7C"))
}

const INIT_SCRIPT: &str = r#"(() => {
  if (window.top !== window) return;
  // Added to the sign-in popups too, whose user scripts may be the page's own (macOS): once.
  if (window.__skipperInit) return;
  window.__skipperInit = true;
  // A field of the site being typed in: ⌘B / ⌘K are the site's (bold, link…).
  const editable = (e) => {
    const t = e.composedPath ? e.composedPath()[0] : e.target;
    return !!t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName || ""));
  };
  window.addEventListener("keydown", (e) => {
    // Skipper's own: ⌃Tab (what is open), ⌘⌥←/→ and ⌘1…⌘9 (tabs on the right), ⌘\ (the other side), ⌘⇧\ (right side away / back), ⌘, (settings), F1 (guide).
    // Handed over as they are: Skipper takes the keyboard and gets the same key.
    const fwd =
      (e.ctrlKey && !e.metaKey && !e.altKey && e.key === "Tab") ||
      (e.metaKey && e.altKey && !e.ctrlKey && !e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) ||
      (e.metaKey && !e.altKey && !e.ctrlKey && !e.shiftKey && /^Digit[1-9]$/.test(e.code)) ||
      (e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey && (e.key === "," || e.key === "\\")) ||
      (e.metaKey && !e.ctrlKey && !e.altKey && e.shiftKey && (e.key === "\\" || e.key === "|")) ||
      e.key === "F1";
    if (fwd) {
      e.preventDefault();
      e.stopImmediatePropagation();
      const m = (e.metaKey ? "m" : "") + (e.ctrlKey ? "c" : "") + (e.altKey ? "a" : "") + (e.shiftKey ? "s" : "");
      window.open("https://connector.invalid/key/press:" + m + ":" + encodeURIComponent(e.key), "_blank");
      return;
    }
    if (!e.metaKey || e.ctrlKey || e.altKey) return;
    const k = e.key.toLowerCase();
    let act = null;
    if (!e.shiftKey && (k === "k" || k === "b") && !editable(e)) act = k;
    else if (!e.shiftKey && (k === "j" || k === "l")) act = k;
    else if (k === "=" || k === "+") act = "zoom-in";
    else if (k === "-") act = "zoom-out";
    else if (k === "0") act = "zoom-reset";
    else if (!e.shiftKey && k === "r") act = "reload";
    else if (!e.shiftKey && k === "[") act = "back";
    else if (!e.shiftKey && k === "]") act = "forward";
    if (!act) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (act === "reload") return location.reload();
    if (act === "back") return history.back();
    if (act === "forward") return history.forward();
    window.open("https://connector.invalid/key/" + act, "_blank");
  }, true);

  // Notifications: WKWebView has none. The site gets one that is always allowed and whose
  // messages reach Skipper through a hidden frame (refused by Skipper, never loaded).
  const ping = (src) => {
    try {
      const f = document.createElement("iframe");
      f.style.display = "none";
      f.src = src;
      (document.body || document.documentElement).appendChild(f);
      setTimeout(() => f.remove(), 1000);
    } catch (_) {}
  };
  const send = (title, body) => ping("https://connector.invalid/notify?t=" + encodeURIComponent(String(title ?? "").slice(0, 200)) + "&b=" + encodeURIComponent(String(body ?? "").slice(0, 500)));
  class ConnectorNotification extends EventTarget {
    constructor(title, opts) {
      super();
      opts = opts || {};
      this.title = String(title ?? "");
      this.body = opts.body || "";
      this.tag = opts.tag || "";
      this.data = opts.data;
      this.icon = opts.icon || "";
      this.onclick = this.onclose = this.onerror = this.onshow = null;
      send(this.title, this.body);
    }
    close() {}
    static get permission() { return "granted"; }
    static get maxActions() { return 0; }
    static requestPermission(cb) {
      if (typeof cb === "function") cb("granted");
      return Promise.resolve("granted");
    }
  }
  try { Object.defineProperty(window, "Notification", { value: ConnectorNotification, configurable: true, writable: true }); } catch (_) {}
  try {
    const perms = navigator.permissions;
    if (perms && perms.query) {
      const query = perms.query.bind(perms);
      perms.query = (d) => (d && d.name === "notifications" ? Promise.resolve({ state: "granted", status: "granted", onchange: null, addEventListener() {}, removeEventListener() {} }) : query(d));
    }
  } catch (_) {}
  // Not an iPhone: sites that see a service worker but no PushManager would otherwise ask to
  // «install the app on the home screen» (ntfy checks navigator.standalone === false).
  try { Object.defineProperty(Navigator.prototype, "standalone", { get: () => undefined, configurable: true }); } catch (_) {}
  // Sites that notify through their service worker (ntfy): its showNotification goes the same way.
  const show = (t, o) => (send(t, o && o.body), Promise.resolve());
  const reg = { scope: location.origin + "/", active: null, installing: null, waiting: null, showNotification: show, getNotifications: () => Promise.resolve([]), update: () => Promise.resolve(), unregister: () => Promise.resolve(true), addEventListener() {}, removeEventListener() {} };
  try {
    const sw = navigator.serviceWorker;
    if (sw) {
      const wrap = (r) => {
        if (!r) return reg;
        try { r.showNotification = show; } catch (_) {}
        return r;
      };
      const get = sw.getRegistration.bind(sw);
      sw.getRegistration = (...a) => get(...a).then(wrap, () => reg);
    } else {
      const fake = { controller: null, ready: Promise.resolve(reg), register: () => Promise.resolve(reg), getRegistration: () => Promise.resolve(reg), getRegistrations: () => Promise.resolve([reg]), startMessages() {}, addEventListener() {}, removeEventListener() {} };
      Object.defineProperty(Navigator.prototype, "serviceWorker", { get: () => fake, configurable: true });
    }
  } catch (_) {}

  // Password: a login form in view is reported (Skipper lights its key), and the login sent is
  // passed to Skipper (window.open, refused), which asks «Salvare la password?». The user of a
  // login in two steps (user first, password on the next screen) is kept for the second step.
  const vis = (e) => !!e && !e.disabled && !!(e.offsetWidth || e.offsetHeight || e.getClientRects().length);
  const pwFields = () => [...document.querySelectorAll("input[type=password]")].filter(vis);
  const isUser = (e) => /^(text|email|tel|)$/i.test(e.getAttribute("type") || "") && vis(e);
  const userFor = (pw) => {
    const all = [...(pw && pw.form ? pw.form : document).querySelectorAll("input")].filter(isUser);
    const named = all.find((e) => /username|email/i.test(e.autocomplete || ""));
    if (named) return named;
    if (!pw) return all.find((e) => /user|mail|login|account|utente/i.test((e.name || "") + " " + (e.id || "") + " " + (e.type || "")));
    return all.filter((e) => e.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING).pop();
  };
  const USER_KEY = "connector:login-user";
  let seen = "";
  const scan = () => {
    const pw = pwFields().length > 0;
    const sig = pw ? "pw" : userFor(null) ? "user" : "";
    // pw=1 password field, 0 only the user (first step), x the form is gone (logged in, in a single-page site).
    if (sig !== seen) ping("https://connector.invalid/login-form?pw=" + (pw ? 1 : sig ? 0 : "x"));
    seen = sig;
  };
  let timer = 0;
  const later = () => {
    if (!timer) timer = setTimeout(() => ((timer = 0), scan()), 400);
  };
  const watch = () => {
    scan();
    try { new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["type", "style", "class", "hidden"] }); } catch (_) {}
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", watch);
  else watch();
  let sentAt = 0;
  const capture = () => {
    const filled = pwFields().filter((e) => e.value);
    if (!filled.length) {
      const u = userFor(null);
      if (u && u.value) try { sessionStorage.setItem(USER_KEY, u.value); } catch (_) {}
      return;
    }
    // Change of password (current, new, repeat) or sign-up (new, repeat): the new one.
    let pw = filled[0];
    if (filled.length >= 3) pw = filled[1];
    else if (filled.length === 2 && filled[0].value !== filled[1].value) pw = filled[1];
    const u = userFor(pw);
    let user = (u && u.value) || "";
    if (!user) try { user = sessionStorage.getItem(USER_KEY) || ""; } catch (_) {}
    const now = Date.now();
    if (now - sentAt < 1500) return;
    sentAt = now;
    window.open("https://connector.invalid/cred?o=" + encodeURIComponent(location.origin) + "&u=" + encodeURIComponent(user.slice(0, 256)) + "&p=" + encodeURIComponent(pw.value.slice(0, 1024)), "_blank");
  };
  document.addEventListener("submit", capture, true);
  document.addEventListener("click", (e) => {
    const b = e.target && e.target.closest ? e.target.closest("button, input[type=submit], input[type=button], [role=button]") : null;
    if (b && !/password|mostra|show|hide|nascondi/i.test((b.getAttribute("aria-label") || "") + " " + (b.title || ""))) capture();
  }, true);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.target && e.target.tagName === "INPUT") capture();
  }, true);
})();"#;

/// The window a page is in (it moves to the window that shows it: windows.rs), else the main one.
fn page_window(app: &AppHandle, id: &str) -> String {
    webview(app, id).map(|w| w.window().label().to_string()).unwrap_or_else(|| crate::windows::MAIN.into())
}

/// A page went to window `window` (created there or moved): the windows know where it is.
#[derive(Clone, Serialize)]
struct MovedEvent {
    id: String,
    window: String,
}
fn moved(app: &AppHandle, id: &str, window: &str) {
    let _ = app.emit("web:moved", MovedEvent { id: id.to_string(), window: window.to_string() });
}

/// Window of each open page (for a window opened later).
#[tauri::command]
pub fn web_owners(app: AppHandle) -> HashMap<String, String> {
    STARTS.lock().unwrap().keys().filter_map(|id| webview(&app, id).map(|w| (id.clone(), w.window().label().to_string()))).collect()
}

/// Whether window `window` holds an open page.
pub fn has_pages(app: &AppHandle, window: &str) -> bool {
    STARTS.lock().unwrap().keys().any(|id| webview(app, id).is_some_and(|w| w.window().label() == window))
}

/// A window is closing (windows.rs): its pages go back to the main window, hidden (a page is a
/// child of its window and would be destroyed with it, losing login and drafts).
pub fn rescue(app: &AppHandle, window: &str) {
    let Some(main) = app.get_window(crate::windows::MAIN) else { return };
    let ids: Vec<String> = STARTS.lock().unwrap().keys().cloned().collect();
    for id in ids {
        if let Some(w) = webview(app, &id).filter(|w| w.window().label() == window) {
            set_shown(&id, false);
            if w.reparent(&main).is_ok() {
                let _ = park(&w);
                moved(app, &id, crate::windows::MAIN);
                log::info!("pagina {id}: tornata alla finestra principale (chiusa {window})");
            }
        }
    }
}

fn label(id: &str) -> String {
    format!("web-{id}")
}

fn webview(app: &AppHandle, id: &str) -> Option<tauri::Webview> {
    app.get_webview(&label(id))
}

/// Theme of Skipper for the pages (true = dark), sent by the interface (src/lib/theme.ts) already
/// resolved, «Sistema» included. None until the interface has sent it.
static DARK: Mutex<Option<bool>> = Mutex::new(None);

/// The appearance of the page's WKWebView, which is what the site sees as `prefers-color-scheme`:
/// the child webviews do not follow the window's theme on their own.
fn apply_theme(w: &tauri::Webview, dark: bool) {
    #[cfg(target_os = "macos")]
    {
        let _ = w.with_webview(move |pv| unsafe {
            use objc2::runtime::AnyObject;
            use objc2::{class, msg_send};
            use objc2_foundation::NSString;
            let view = pv.inner() as *mut AnyObject;
            let name = NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
            let appearance: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: &*name];
            if !view.is_null() && !appearance.is_null() {
                let _: () = msg_send![view, setAppearance: appearance];
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (w, dark);
}

/// The theme of Skipper changed: every open page follows it, and so will the next ones.
#[tauri::command]
pub fn web_set_theme(app: AppHandle, dark: bool) {
    *DARK.lock().unwrap() = Some(dark);
    for (l, w) in app.webviews() {
        if l.starts_with("web-") {
            apply_theme(&w, dark);
        }
    }
}

#[derive(Clone, Serialize)]
struct KeyEvent {
    id: String,
    key: String,
}

/// «Affianca»: a click in a page makes its side the active one (`web:key` "focus"). Watched by
/// Skipper itself, with an AppKit monitor of the app's clicks: the page's scripts could not tell
/// it reliably (a window.open in mousedown, a hidden frame: refused depending on the site).
#[cfg(target_os = "macos")]
mod clicks {
    use std::collections::HashMap;
    use std::ptr::NonNull;
    use std::sync::{LazyLock, Mutex};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSEventMask, NSView};
    use tauri::{AppHandle, Emitter};

    use super::KeyEvent;

    /// The native view of a page, touched only on the main thread (with_webview,
    /// run_on_main_thread, the event monitor).
    struct MainOnly(Retained<NSView>);
    unsafe impl Send for MainOnly {}

    static VIEWS: LazyLock<Mutex<HashMap<String, MainOnly>>> = LazyLock::new(Default::default);

    /// Page `id` was created: its view is watched (a new one replaces the old).
    pub fn track(w: &tauri::Webview, id: &str) {
        let id = id.to_string();
        let _ = w.with_webview(move |pv| {
            if let Some(v) = unsafe { Retained::retain(pv.inner() as *mut NSView) } {
                VIEWS.lock().unwrap().insert(id, MainOnly(v));
            }
        });
    }

    /// Page `id` is closed: its view is released (on the main thread).
    pub fn untrack(app: &AppHandle, id: &str) {
        let id = id.to_string();
        let _ = app.run_on_main_thread(move || drop(VIEWS.lock().unwrap().remove(&id)));
    }

    /// The page under a click: in the clicked window, visible, the point inside its bounds.
    fn hit(e: &NSEvent, mtm: MainThreadMarker) -> Option<String> {
        let win = e.window(mtm)?;
        let p = e.locationInWindow();
        let views = VIEWS.lock().unwrap();
        views
            .iter()
            .find(|(_, v)| {
                let v = &v.0;
                if !v.window().is_some_and(|w| std::ptr::eq(&*w, &*win)) || v.isHiddenOrHasHiddenAncestor() {
                    return false;
                }
                let q = v.convertPoint_fromView(p, None);
                let b = v.bounds();
                q.x >= b.origin.x && q.y >= b.origin.y && q.x < b.origin.x + b.size.width && q.y < b.origin.y + b.size.height
            })
            .map(|(id, _)| id.clone())
    }

    /// Installs the monitor, once, for the whole life of the app. The click goes on unchanged.
    pub fn watch(app: AppHandle) {
        let main = app.clone();
        let _ = main.run_on_main_thread(move || {
            let block = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
                if let Some(mtm) = MainThreadMarker::new()
                    && let Some(id) = hit(unsafe { ev.as_ref() }, mtm)
                {
                    let _ = app.emit("web:key", KeyEvent { id, key: "focus".into() });
                }
                ev.as_ptr()
            });
            let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, &block) };
            std::mem::forget(monitor);
        });
    }
}

/// «Affianca»: clicks in the pages make their side the active one (macOS only).
pub fn watch_clicks(app: AppHandle) {
    #[cfg(target_os = "macos")]
    clicks::watch(app);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[derive(Clone, Serialize)]
struct TitleEvent {
    id: String,
    title: String,
}

#[derive(Clone, Serialize)]
struct LoadedEvent {
    id: String,
    url: String,
    loading: bool,
}

#[derive(Clone, Serialize)]
struct DownloadDone {
    id: String,
    url: String,
    path: String,
    /// started, done, failed
    state: &'static str,
}

#[derive(Clone, Serialize)]
struct NotifyEvent {
    id: String,
    title: String,
    body: String,
}

/// Title and text of a notification sent by the page (`…/notify?t=…&b=…`), cut to a sane length.
fn notify_params(u: &Url) -> Option<(String, String)> {
    if u.host_str() != Some("connector.invalid") || u.path() != "/notify" {
        return None;
    }
    let (mut t, mut b) = (String::new(), String::new());
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "t" => t = v.chars().take(200).collect(),
            "b" => b = v.chars().take(500).collect(),
            _ => {}
        }
    }
    Some((t.trim().to_string(), b.trim().to_string()))
}

/// A login form in view (`…/login-form?pw=1|0|x`): Some(true) with a password field, Some(false)
/// only the user (first step of two), None when the form went away.
fn login_form_params(u: &Url) -> Option<Option<bool>> {
    if u.host_str() != Some("connector.invalid") || u.path() != "/login-form" {
        return None;
    }
    let pw = u.query_pairs().find(|(k, _)| k == "pw").map(|(_, v)| v.into_owned()).unwrap_or_default();
    Some(match pw.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    })
}

/// A login sent by the page (`…/cred?o=<origin>&u=<user>&p=<password>`): the origin the page
/// says it is on, the user and the password, cut to a sane length. None without a password.
fn cred_params(u: &Url) -> Option<(Url, String, String)> {
    if u.host_str() != Some("connector.invalid") || u.path() != "/cred" {
        return None;
    }
    let (mut o, mut user, mut pw) = (None, String::new(), String::new());
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "o" => o = Url::parse(&v).ok().filter(|o| matches!(o.scheme(), "http" | "https") && o.host_str().is_some()),
            "u" => user = v.chars().take(256).collect::<String>().trim().to_string(),
            "p" => pw = v.chars().take(1024).collect(),
            _ => {}
        }
    }
    (!pw.is_empty()).then_some(())?;
    Some((o?, user, pw))
}

/// A login sent by page `id`, checked against where the page really is: the origin it claims
/// must be of the site it is on, or of its saved address (the page may have moved on already).
async fn page_login(app: AppHandle, id: String, claimed: Url, user: String, pw: String) {
    let site_claimed = site(&claimed);
    let here = login_webview(&app, &id).and_then(|w| w.url().ok()).map(|u| site(&u));
    let start = STARTS.lock().unwrap().get(&id).cloned();
    let on_site = here.as_deref() == Some(site_claimed.as_str());
    if !on_site && start.as_deref() != Some(site_claimed.as_str()) {
        log::debug!("password della pagina {id} ignorata: dice di essere su {site_claimed}, è su {here:?}");
        return;
    }
    if let Err(e) = crate::passwords::captured(&app, &id, claimed.origin().ascii_serialization(), user, pw, on_site).await {
        log::warn!("password della pagina {id} non registrata: {e:#}");
    }
}

/// A notification of page `id`: to the interface (red dot) and, unless the page is in view in
/// the active window, to the Mac.
fn page_notified(app: &AppHandle, id: &str, title: String, body: String) {
    {
        let mut recent = RECENT.lock().unwrap();
        let list = recent.entry(id.to_string()).or_default();
        list.retain(|t| t.elapsed() < Duration::from_secs(10));
        if list.len() >= 5 {
            log::debug!("notifica della pagina {id} scartata: troppe in 10 s");
            return;
        }
        list.push(Instant::now());
    }
    let name = NAMES.lock().unwrap().get(id).cloned().unwrap_or_default();
    // In view: shown, in its window, and that window in front.
    let in_view = SHOWN.lock().unwrap().contains(id) && webview(app, id).is_some_and(|w| w.window().is_visible().unwrap_or(false) && w.window().is_focused().unwrap_or(false));
    log::debug!("notifica della pagina {id}: {}", if in_view { "pagina in vista, niente notifica del Mac" } else { "notifica del Mac" });
    if !in_view {
        let head = match (name.is_empty(), title.is_empty()) {
            (true, _) => title.clone(),
            (false, true) => name.clone(),
            (false, false) if title.eq_ignore_ascii_case(&name) => title.clone(),
            (false, false) => format!("{name}: {title}"),
        };
        crate::monitor::notify(app, &head, &body);
    }
    let _ = app.emit("web:notify", NotifyEvent { id: id.to_string(), title, body });
}

fn set_shown(id: &str, shown: bool) {
    let mut s = SHOWN.lock().unwrap();
    if shown {
        s.insert(id.to_string());
    } else {
        s.remove(id);
    }
}

/// Where a page may go: web addresses and the blank/inline documents sites use in frames, never
/// the app's own origin (for Tauri it would be "local", the origin that may call commands).
fn may_navigate(u: &Url) -> bool {
    match u.scheme() {
        "about" | "blob" | "data" => true,
        "http" | "https" => u.host_str() != Some("connector.invalid") && !(u.host_str() == Some("localhost") && u.port() == Some(1420)) && u.host_str() != Some("tauri.localhost"),
        _ => false,
    }
}

/// The interface takes the keyboard back (the page keeps it after a click inside it).
fn focus_app(app: &AppHandle, window: &str) {
    if let Some(m) = app.get_webview(window) {
        let _ = m.set_focus();
    }
}

/// Only http(s) pages: anything else (file://, tauri://, the app's own address) is refused.
fn page_url(url: &str) -> Result<Url, AppError> {
    let u = Url::parse(url.trim()).map_err(|_| AppError::other("indirizzo non valido: deve iniziare con https:// o http://"))?;
    if !matches!(u.scheme(), "https" | "http") || u.host_str().is_none() {
        return Err(AppError::other("indirizzo non valido: deve iniziare con https:// o http://"));
    }
    // In development the interface is served from localhost:1420: a page there would be "local" for Tauri.
    if u.host_str() == Some("localhost") && u.port() == Some(1420) {
        return Err(AppError::other("questo indirizzo è quello di Skipper stesso"));
    }
    Ok(u)
}

/// A file name in ~/Downloads not taken yet («nome (2).pdf»…).
fn free_download_path(name: &str) -> PathBuf {
    let dir = Path::new(&crate::localenv::home()).join("Downloads");
    let name = if name.trim().is_empty() { "download" } else { name };
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (2..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|c| !c.exists()).unwrap_or(first)
}

/// Shows page `id` in the given area of the window (logical pixels), creating it the first time.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn web_show(app: AppHandle, window: tauri::Window, id: String, url: String, name: Option<String>, x: f64, y: f64, width: f64, height: f64, zoom: Option<f64>, view_height: Option<f64>) -> CmdResult<()> {
    if let Some(n) = name {
        NAMES.lock().unwrap().insert(id.clone(), n);
    }
    // The interface's coordinates start where its content starts. Skipper's webview covers the
    // whole window, title bar included, and macOS pushes its content below the title bar: the
    // page is shifted by the webview's position plus that gap (webview height − visible height).
    // The page goes to the window that shows it (another window of Skipper, ⌘⇧N).
    let scale = window.scale_factor().unwrap_or(1.0);
    let (ox, oy) = app
        .get_webview(window.label())
        .and_then(|m| m.bounds().ok())
        .map(|b| {
            let p = b.position.to_logical::<f64>(scale);
            let h = b.size.to_logical::<f64>(scale).height;
            let gap = view_height.map(|v| (h - v).clamp(0.0, 80.0)).unwrap_or(0.0);
            (p.x, p.y + gap)
        })
        .unwrap_or((0.0, 0.0));
    let (x, y) = (x + ox, y + oy);
    let (pos, size) = (LogicalPosition::new(x, y), LogicalSize::new(width.max(1.0), height.max(1.0)));
    if let Some(w) = webview(&app, &id) {
        if w.window().label() != window.label() {
            w.reparent(&window).map_err(anyhow::Error::from)?;
            moved(&app, &id, window.label());
            log::info!("pagina {id}: spostata nella finestra {}", window.label());
        }
        w.set_position(pos).map_err(anyhow::Error::from)?;
        w.set_size(size).map_err(anyhow::Error::from)?;
        w.show().map_err(anyhow::Error::from)?;
        set_shown(&id, true);
        return Ok(());
    }
    create(&app, &window, &id, &url, pos, size, zoom)?;
    moved(&app, &id, window.label());
    set_shown(&id, true);
    Ok(())
}

/// Opens page `id` hidden, without showing it: started with Skipper, it can notify.
#[tauri::command]
pub async fn web_preload(app: AppHandle, id: String, url: String, name: Option<String>, zoom: Option<f64>) -> CmdResult<()> {
    if let Some(n) = name {
        NAMES.lock().unwrap().insert(id.clone(), n);
    }
    if webview(&app, &id).is_some() {
        return Ok(());
    }
    // Out of the window while it is hidden: no flash over the interface.
    let main = app.get_window(crate::windows::MAIN).ok_or_else(|| AppError::other("finestra principale non trovata"))?;
    let w = create(&app, &main, &id, &url, LogicalPosition::new(-20000.0, 0.0), LogicalSize::new(1280.0, 800.0), zoom)?;
    moved(&app, &id, crate::windows::MAIN);
    park(&w)?;
    Ok(())
}

/// Hides a page and moves it out of the window: on macOS a hidden webview left over the
/// interface still takes the files dragged from the Finder, and File no longer gets them.
/// `web_show` puts it back in place.
fn park(w: &tauri::Webview) -> Result<(), AppError> {
    w.hide().map_err(anyhow::Error::from)?;
    w.set_position(LogicalPosition::new(-20000.0, 0.0)).map_err(anyhow::Error::from)?;
    Ok(())
}

/// The site of an address, as browsers mean it for cookies: the domain bought by its owner
/// (`mail.google.com` → `google.com`, `www.bbc.co.uk` → `bbc.co.uk`, an IP stays as it is).
/// Heuristic without the public suffix list: two labels, three when the second-to-last is a
/// short generic one under a country code (co.uk, com.au…).
pub(crate) fn site(u: &Url) -> String {
    let host = u.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host;
    }
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let keep = if n >= 3 && labels[n - 1].len() == 2 && matches!(labels[n - 2], "co" | "com" | "net" | "org" | "gov" | "edu" | "ac" | "or" | "ne" | "go") { 3 } else { 2 };
    labels[n.saturating_sub(keep)..].join(".")
}

/// A new window from page `cur` that must open in the page itself: the site's sign-in page
/// (`accounts.google.com` from `workspace.google.com`…), which Google opens in a new tab. In the
/// browser the login would land in the browser's cookies and the page would stay logged out.
/// Other links of the same site (Gmail's `google.com/url?q=…`, a Google document) still go to
/// the browser, so the page doesn't leave the site it shows.
fn sign_in_here(cur: &Url, to: &Url) -> bool {
    to.scheme() == "https" && login_host(to) && site(cur) == site(to)
}

/// The host of an address is a sign-in service (`accounts.google.com`, `login.microsoftonline.com`…).
fn login_host(u: &Url) -> bool {
    let host = u.host_str().unwrap_or("");
    ["accounts.", "login.", "signin.", "auth.", "sso.", "id.", "appleid."].iter().any(|p| host.starts_with(p))
}

/// A new window that is a sign-in with another service («Continua con Google», Microsoft,
/// Apple, GitHub): it opens as a popup of Skipper, with the page's cookies and `window.opener`,
/// because it sends the login back to the page that opened it. In the browser it stayed blank
/// (`accounts.google.com/gsi/transform`) and the page never got it.
fn auth_popup(u: &Url) -> bool {
    let path = u.path().to_ascii_lowercase();
    u.scheme() == "https" && (login_host(u) || ["oauth", "authorize", "/gsi/", "saml"].iter().any(|p| path.contains(p)))
}

/// Opens a sign-in popup of page `id` (WebKit loads its address), sharing its webview configuration (macOS: same
/// cookies, `window.opener` works).
fn open_auth_popup(app: &AppHandle, id: &str, features: tauri::webview::NewWindowFeatures) -> tauri::Result<tauri::WebviewWindow> {
    let n = POPUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = format!("{POPUP_PREFIX}{id}-{n}");
    let name = NAMES.lock().unwrap().get(id).cloned().unwrap_or_default();
    let (close_app, close_label, page_id) = (app.clone(), label.clone(), id.to_string());
    let (cred_app, cred_id) = (app.clone(), id.to_string());
    // Empty: WebKit loads the request itself into the webview handed back (`Create`). Loading `u`
    // here too was a second navigation, started by the app, that cut the popup off its opener:
    // `/gsi/transform` stayed blank and the login never reached the page.
    tauri::WebviewWindowBuilder::new(app, &label, WebviewUrl::External("about:blank".parse().expect("about:blank")))
        .title(if name.is_empty() { "Accesso".to_string() } else { format!("Accesso – {name}") })
        .inner_size(500.0, 650.0)
        .center()
        .window_features(features)
        .user_agent(&USER_AGENT)
        .initialization_script(INIT_SCRIPT)
        .initialization_script(POPUP_SCRIPT)
        .on_navigation(move |u| {
            // The sign-in form of the popup lights the key of its page (passwords: login_webview).
            if let Some(form) = login_form_params(u) {
                let (app, id) = (close_app.clone(), page_id.clone());
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::passwords::form_seen(&app, &id, form).await {
                        log::debug!("modulo di accesso del popup della pagina {id}: {e:#}");
                    }
                });
                return false;
            }
            if notify_params(u).is_some() {
                return false;
            }
            if u.as_str().starts_with(CLOSE_URL) {
                let (app, label) = (close_app.clone(), close_label.clone());
                // Off the handler: closing the webview from inside its own navigation callback.
                tauri::async_runtime::spawn(async move {
                    if let Some(w) = app.get_webview_window(&label) {
                        log::debug!("popup di accesso {label}: chiuso dalla pagina");
                        let _ = w.close();
                    }
                });
                return false;
            }
            let ok = may_navigate(u);
            log::debug!("popup di accesso {close_label}: navigazione {} verso {}", if ok { "consentita" } else { "rifiutata" }, crate::diaglog::url(u));
            ok
        })
        // The login sent goes to the page («Salvare la password?» in its toolbar); keys of the
        // page's script, links: nothing opens from the popup.
        .on_new_window(move |u, _| {
            if u.as_str().starts_with(CRED_URL)
                && let Some((o, user, pw)) = cred_params(&u)
            {
                tauri::async_runtime::spawn(page_login(cred_app.clone(), cred_id.clone(), o, user, pw));
            }
            NewWindowResponse::Deny
        })
        .build()
}

/// The page that opened a sign-in popup closes it (`popup.close()`, Google's sign-in once the
/// login is back): WebKit asks the UI delegate `webViewDidClose:`, which wry's delegate does not
/// have, so the popup stayed open and blank. The method is added to wry's delegate class and
/// closes only Skipper's sign-in popups (the pages are not opened by a script: WebKit never asks
/// for them).
#[cfg(target_os = "macos")]
mod popup_close {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::sel;
    use tauri::{AppHandle, Manager};

    static APP: OnceLock<AppHandle> = OnceLock::new();

    unsafe extern "C-unwind" fn did_close(_this: *mut AnyObject, _cmd: Sel, webview: *mut AnyObject) {
        let Some(app) = APP.get() else { return };
        if webview.is_null() {
            return;
        }
        let window: *mut AnyObject = unsafe { msg_send![webview, window] };
        for (label, w) in app.webview_windows() {
            if super::is_auth_popup(&label) && w.ns_window().is_ok_and(|p| p.cast::<AnyObject>() == window) {
                log::debug!("popup di accesso {label}: chiuso dalla pagina che l'ha aperto");
                // Not from inside WebKit's own callback.
                tauri::async_runtime::spawn(async move {
                    let _ = w.close();
                });
            }
        }
    }

    static INSTALLED: AtomicBool = AtomicBool::new(false);

    /// Once, from the first web page, before any popup exists: WebKit asks a delegate which
    /// methods it has when it is set, and remembers (added afterwards, the first popup never got
    /// `webViewDidClose:`). The class is taken from the page's own delegate, because objc2 names
    /// it with module and version (`wry::…::WryWebViewUIDelegate0.57.3`).
    pub fn install(app: &AppHandle, page: &tauri::Webview) {
        let _ = APP.set(app.clone());
        if INSTALLED.load(Ordering::Relaxed) {
            return;
        }
        let r = page.with_webview(|pw| {
            if INSTALLED.swap(true, Ordering::Relaxed) {
                return;
            }
            let wk = pw.inner().cast::<AnyObject>();
            let delegate: *mut AnyObject = unsafe { msg_send![wk, UIDelegate] };
            let Some(delegate) = (unsafe { delegate.as_ref() }) else {
                INSTALLED.store(false, Ordering::Relaxed);
                log::warn!("pagina web senza delegato: i popup di accesso non si chiuderanno da soli");
                return;
            };
            let class: &AnyClass = delegate.class();
            let f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) = did_close;
            // SAFETY: the signature matches `v@:@` (void, self, _cmd, WKWebView*).
            let imp: Imp = unsafe { std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject), Imp>(f) };
            let added = unsafe { objc2::ffi::class_addMethod((class as *const AnyClass).cast_mut(), sel!(webViewDidClose:), imp, c"v@:@".as_ptr()) };
            if added.as_bool() {
                log::debug!("webViewDidClose: aggiunto a {}", class.name().to_string_lossy());
            } else {
                log::warn!("webViewDidClose: non aggiunto a {} (c'è già?)", class.name().to_string_lossy());
            }
        });
        if let Err(e) = r {
            log::warn!("delegato della pagina web non raggiungibile ({e}): i popup di accesso non si chiuderanno da soli");
        }
    }
}

/// A sign-in popup of a page (`webauth-<id>-<n>`).
pub fn is_auth_popup(label: &str) -> bool {
    label.starts_with(POPUP_PREFIX)
}

/// Where page `id` signs in: its latest sign-in popup still open, else the page itself. Passwords
/// are offered for, filled in and checked against this one.
pub fn login_webview(app: &AppHandle, id: &str) -> Option<tauri::Webview> {
    let prefix = format!("{POPUP_PREFIX}{id}-");
    let popup = app.webview_windows().into_keys().filter_map(|l| l.strip_prefix(&prefix).and_then(|n| n.parse::<u32>().ok()).map(|n| (n, l))).max().map(|(_, l)| l);
    popup.and_then(|l| app.get_webview(&l)).or_else(|| webview(app, id))
}

/// Closes the sign-in popups of page `id` (the page is closed or deleted).
fn close_auth_popups(app: &AppHandle, id: &str) {
    let prefix = format!("{POPUP_PREFIX}{id}-");
    for (label, w) in app.webview_windows() {
        if label.starts_with(&prefix) {
            let _ = w.close();
        }
    }
}

/// Cookies and storage of a page: one store per site, so the pages of the same site share the
/// login (Gmail and Google Chat), while different sites stay separate from each other and from
/// Skipper (macOS 14+).
fn store_id(u: &Url) -> [u8; 16] {
    use sha2::Digest;
    let h = sha2::Sha256::digest(format!("connector-web-store:{}", site(u)).as_bytes());
    let mut id = [0u8; 16];
    id.copy_from_slice(&h[..16]);
    id
}

/// Creates the native webview of page `id` with all its hooks.
fn create(app: &AppHandle, window: &tauri::Window, id: &str, url: &str, pos: LogicalPosition<f64>, size: LogicalSize<f64>, zoom: Option<f64>) -> Result<tauri::Webview, AppError> {
    let (id, app) = (id.to_string(), app.clone());
    let start = page_url(url)?;
    let store = store_id(&start);
    STARTS.lock().unwrap().insert(id.to_string(), site(&start));
    let (key_app, title_app, load_app, dl_app, nav_app) = (app.clone(), app.clone(), app.clone(), app.clone(), app.clone());
    let (key_id, title_id, load_id, dl_id, nav_id) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let mut builder = WebviewBuilder::new(label(&id), WebviewUrl::External(start))
        .initialization_script(INIT_SCRIPT)
        .user_agent(&USER_AGENT)
        // Files dragged from the Finder go to the site (Gmail, Tasks attach them), as in Safari:
        // Tauri's handler would take the drop for itself and nobody would get it.
        .disable_drag_drop_handler()
        .on_navigation(move |u| {
            if let Some((t, b)) = notify_params(u) {
                page_notified(&nav_app, &nav_id, t, b);
                return false;
            }
            if let Some(form) = login_form_params(u) {
                let (app, id) = (nav_app.clone(), nav_id.clone());
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::passwords::form_seen(&app, &id, form).await {
                        log::debug!("modulo di accesso della pagina {id}: {e:#}");
                    }
                });
                return false;
            }
            let ok = may_navigate(u);
            log::debug!("pagina {nav_id}: navigazione {} verso {}", if ok { "consentita" } else { "rifiutata" }, crate::diaglog::url(u));
            ok
        })
        // New windows: a Skipper shortcut, else the link opens in the browser.
        .on_new_window(move |u, features| {
            if u.as_str().starts_with(CRED_URL) {
                // Never logged: the address holds the password.
                if let Some((o, user, pw)) = cred_params(&u) {
                    tauri::async_runtime::spawn(page_login(key_app.clone(), key_id.clone(), o, user, pw));
                }
            } else if let Some(key) = u.as_str().strip_prefix(KEY_URL) {
                // The page's own scripts can open this address too: only the keys INIT_SCRIPT hands over.
                if key.starts_with("press:") && !forwarded_key(key) {
                    log::debug!("pagina {key_id}: tasto non inoltrato: {key}");
                    return NewWindowResponse::Deny;
                }
                // ⌘K / ⌘J open something of Skipper: it needs the keyboard.
                if matches!(key, "k" | "j") || key.starts_with("press:") {
                    focus_app(&key_app, &page_window(&key_app, &key_id));
                }
                let _ = key_app.emit("web:key", KeyEvent { id: key_id.clone(), key: key.to_string() });
            } else if !matches!(u.scheme(), "http" | "https" | "mailto") {
                log::debug!("pagina {key_id}: nuova finestra rifiutata: {}", crate::diaglog::url(&u));
            } else if auth_popup(&u) {
                // Built here, on the main thread, as Tauri asks for `Create`.
                match open_auth_popup(&key_app, &key_id, features) {
                    Ok(window) => {
                        log::debug!("pagina {key_id}: accesso aperto in un popup: {}", crate::diaglog::url(&u));
                        // Closed: the key of the page no longer offers the sign-in's passwords.
                        let (app, id) = (key_app.clone(), key_id.clone());
                        window.on_window_event(move |e| {
                            if let tauri::WindowEvent::Destroyed = e {
                                let (app, id) = (app.clone(), id.clone());
                                tauri::async_runtime::spawn(async move {
                                    let _ = crate::passwords::form_seen(&app, &id, None).await;
                                });
                            }
                        });
                        return NewWindowResponse::Create { window };
                    }
                    Err(e) => {
                        log::warn!("pagina {key_id}: popup di accesso non aperto ({e}), lo apro nel browser");
                        use tauri_plugin_opener::OpenerExt;
                        let _ = key_app.opener().open_url(u.as_str(), None::<&str>);
                    }
                }
            } else {
                // Off this handler (it runs on the main thread, where reading the page's address
                // would re-enter the event loop): the site's sign-in stays in the page, the rest
                // goes to the browser.
                let (app, id) = (key_app.clone(), key_id.clone());
                tauri::async_runtime::spawn(async move {
                    match webview(&app, &id).filter(|w| w.url().is_ok_and(|cur| sign_in_here(&cur, &u))) {
                        Some(w) => {
                            log::debug!("pagina {id}: nuova finestra aperta nella pagina (accesso al sito): {}", crate::diaglog::url(&u));
                            drop(w.navigate(u))
                        }
                        None => {
                            log::debug!("pagina {id}: nuova finestra aperta nel browser: {}", crate::diaglog::url(&u));
                            use tauri_plugin_opener::OpenerExt;
                            let _ = app.opener().open_url(u.as_str(), None::<&str>);
                        }
                    }
                });
            }
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |_, title| {
            let _ = title_app.emit("web:title", TitleEvent { id: title_id.clone(), title });
        })
        .on_page_load(move |_, p| {
            log::debug!("pagina {load_id}: caricamento {} {}", if matches!(p.event(), PageLoadEvent::Started) { "iniziato" } else { "finito" }, crate::diaglog::url(p.url()));
            let _ = load_app.emit("web:loaded", LoadedEvent { id: load_id.clone(), url: p.url().to_string(), loading: matches!(p.event(), PageLoadEvent::Started) });
        })
        .on_download(move |_, ev| {
            match ev {
                DownloadEvent::Requested { url, destination } => {
                    let suggested = destination.file_name().and_then(|n| n.to_str()).map(str::to_string);
                    let from_url = url.path_segments().and_then(|mut s| s.next_back()).map(str::to_string);
                    *destination = free_download_path(&suggested.or(from_url).unwrap_or_default());
                    DOWNLOADS.lock().unwrap().insert(url.to_string(), destination.clone());
                    log::info!("pagina {dl_id}: download iniziato da {} in {}", crate::diaglog::url(&url), destination.display());
                    let _ = dl_app.emit("web:download", DownloadDone { id: dl_id.clone(), url: url.to_string(), path: destination.to_string_lossy().into_owned(), state: "started" });
                }
                DownloadEvent::Finished { url, path, success } => {
                    let known = DOWNLOADS.lock().unwrap().remove(url.as_str());
                    let path = known.or(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                    if success {
                        log::info!("pagina {dl_id}: download finito: {path}");
                    } else {
                        log::warn!("pagina {dl_id}: download non riuscito da {} (WebKit non dice il motivo)", crate::diaglog::url(&url));
                    }
                    let _ = dl_app.emit("web:download", DownloadDone { id: dl_id.clone(), url: url.to_string(), path, state: if success { "done" } else { "failed" } });
                }
                _ => {}
            }
            true
        });
    builder = builder.data_store_identifier(store);
    let w = window.add_child(builder, pos, size).map_err(anyhow::Error::from)?;
    log::info!("pagina {id} aperta: {}", crate::diaglog::url_str(url));
    #[cfg(target_os = "macos")]
    clicks::track(&w, &id);
    // Before any sign-in popup: WebKit reads which methods a delegate has when it is set.
    #[cfg(target_os = "macos")]
    popup_close::install(&app, &w);
    if let Some(dark) = *DARK.lock().unwrap() {
        apply_theme(&w, dark);
    }
    if let Some(z) = zoom.filter(|z| (*z - 1.0).abs() > 0.01) {
        let _ = w.set_zoom(z);
    }
    Ok(w)
}

#[tauri::command]
pub async fn web_hide(app: AppHandle, window: tauri::Window, id: String) -> CmdResult<()> {
    // Only by the window that has it: another one (the page moved there) leaves it alone.
    let Some(w) = webview(&app, &id).filter(|w| w.window().label() == window.label()) else { return Ok(()) };
    set_shown(&id, false);
    park(&w)?;
    focus_app(&app, window.label());
    Ok(())
}

/// Closes page `id` (frees its memory; cookies stay, so the login is kept).
#[tauri::command]
pub async fn web_close(app: AppHandle, id: String) -> CmdResult<()> {
    set_shown(&id, false);
    crate::passwords::forget_page(&id);
    #[cfg(target_os = "macos")]
    clicks::untrack(&app, &id);
    close_auth_popups(&app, &id);
    if let Some(w) = webview(&app, &id) {
        log::info!("pagina {id} chiusa");
        w.close().map_err(anyhow::Error::from)?;
    }
    Ok(())
}

/// `action`: back, forward, reload, home (the saved address), zoom (with `zoom`), focus (the keyboard into the page).
#[tauri::command]
pub async fn web_action(app: AppHandle, id: String, action: String, url: Option<String>, zoom: Option<f64>) -> CmdResult<()> {
    let Some(w) = webview(&app, &id) else { return Ok(()) };
    let r = match action.as_str() {
        "back" => w.eval("history.back()"),
        "forward" => w.eval("history.forward()"),
        "reload" => w.reload(),
        "home" => w.navigate(page_url(url.as_deref().unwrap_or_default())?),
        "zoom" => w.set_zoom(zoom.unwrap_or(1.0)),
        "focus" => w.set_focus(),
        _ => return Err(AppError::other(format!("azione sconosciuta: {action}"))),
    };
    r.map_err(anyhow::Error::from)?;
    Ok(())
}

/// The address the page is on now.
#[tauri::command]
pub async fn web_url(app: AppHandle, id: String) -> CmdResult<Option<String>> {
    Ok(webview(&app, &id).and_then(|w| w.url().ok()).map(|u| u.to_string()))
}

// ---------- Saved pages ----------

#[tauri::command]
pub async fn web_page_list(state: State<'_, AppState>) -> CmdResult<Vec<serde_json::Value>> {
    Ok(state.store.list_web_pages().await?)
}

/// Saves a page (name, url, optional server); returns it with its id.
#[tauri::command]
pub async fn web_page_save(state: State<'_, AppState>, mut page: serde_json::Value) -> CmdResult<serde_json::Value> {
    let name = page.get("name").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    if name.is_empty() {
        return Err(AppError::other("il nome della pagina è obbligatorio"));
    }
    let url = page_url(page.get("url").and_then(|v| v.as_str()).unwrap_or(""))?;
    page["url"] = serde_json::Value::String(url.to_string());
    let id = match page.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        Some(id) => id.to_string(),
        None => uuid::Uuid::new_v4().to_string(),
    };
    page["id"] = serde_json::Value::String(id.clone());
    state.store.save_web_page(&id, &page).await?;
    Ok(page)
}

// ---------- Favicon ----------

/// The site's icons declared in its page, best first (a scalable or plain icon, then the
/// Apple one), and `/favicon.ico` last. Monochrome mask icons are left out.
fn icon_candidates(html: &str, base: &Url) -> Vec<Url> {
    static LINK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<link\b[^>]*>").unwrap());
    static ATTR: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?is)\b(rel|href|type)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap());
    let mut found: Vec<(u8, Url)> = Vec::new();
    for tag in LINK.find_iter(html) {
        let (mut rel, mut href, mut ty) = (String::new(), String::new(), String::new());
        for c in ATTR.captures_iter(tag.as_str()) {
            let v = c.get(2).or(c.get(3)).or(c.get(4)).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
            match c[1].to_ascii_lowercase().as_str() {
                "rel" => rel = v.to_ascii_lowercase(),
                "href" => href = v,
                _ => ty = v.to_ascii_lowercase(),
            }
        }
        let words: Vec<&str> = rel.split_ascii_whitespace().collect();
        let rank = if words.contains(&"icon") {
            if ty.contains("svg") || href.to_ascii_lowercase().ends_with(".svg") { 0 } else { 1 }
        } else if words.iter().any(|w| w.starts_with("apple-touch-icon")) {
            2
        } else {
            continue;
        };
        if href.is_empty() || href.starts_with("data:") && !href.starts_with("data:image/") {
            continue;
        }
        if let Ok(u) = base.join(&href)
            && matches!(u.scheme(), "http" | "https" | "data")
        {
            found.push((rank, u));
        }
    }
    found.sort_by_key(|(r, _)| *r);
    let mut out: Vec<Url> = Vec::new();
    for (_, u) in found {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    if let Ok(u) = base.join("/favicon.ico")
        && !out.contains(&u)
    {
        out.push(u);
    }
    out
}

/// Kind of image of an icon, from what the server says or else from its name; None if it is not one.
fn icon_mime(content_type: &str, url: &Url) -> Option<String> {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if ct.starts_with("image/") {
        return Some(ct);
    }
    if !ct.is_empty() && ct != "application/octet-stream" && ct != "binary/octet-stream" {
        return None;
    }
    let path = url.path().to_ascii_lowercase();
    [(".svg", "image/svg+xml"), (".ico", "image/x-icon"), (".png", "image/png"), (".jpg", "image/jpeg"), (".gif", "image/gif"), (".webp", "image/webp")]
        .iter()
        .find(|(ext, _)| path.ends_with(ext))
        .map(|(_, m)| m.to_string())
}

/// The site's icon as a `data:` address, or None.
async fn fetch_icon(url: &Url) -> Option<String> {
    use base64::Engine;
    let client = crate::http::client();
    let mut base = url.clone();
    let mut html = String::new();
    if let Ok(resp) = client.get(url.clone()).timeout(Duration::from_secs(8)).send().await {
        base = resp.url().clone();
        if let Ok(bytes) = resp.bytes().await {
            html = String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]).into_owned();
        }
    }
    for cand in icon_candidates(&html, &base) {
        if cand.scheme() == "data" {
            return Some(cand.to_string());
        }
        let Ok(resp) = client.get(cand.clone()).timeout(Duration::from_secs(8)).send().await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let ct = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let Some(mime) = icon_mime(&ct, &cand) else { continue };
        let Ok(bytes) = resp.bytes().await else { continue };
        if bytes.is_empty() || bytes.len() > 200 * 1024 {
            continue;
        }
        return Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
    }
    None
}

/// Finds and saves the icon of page `id`; returns it (None: the site has none we can read).
#[tauri::command]
pub async fn web_page_icon(state: State<'_, AppState>, id: String) -> CmdResult<Option<String>> {
    let find = |pages: Vec<serde_json::Value>| pages.into_iter().find(|p| p.get("id").and_then(|v| v.as_str()) == Some(id.as_str()));
    let Some(page) = find(state.store.list_web_pages().await?) else {
        return Ok(None);
    };
    let url = page_url(page.get("url").and_then(|v| v.as_str()).unwrap_or(""))?;
    // Not found (no network, site down): nothing saved, it is looked for again next time.
    let Some(icon) = fetch_icon(&url).await else {
        return Ok(None);
    };
    // Read again: the page may have been edited (zoom, name) while the icon was downloaded.
    let Some(mut page) = find(state.store.list_web_pages().await?) else {
        return Ok(None);
    };
    if page.get("url").and_then(|v| v.as_str()) != Some(url.as_str()) {
        return Ok(None);
    }
    page["icon"] = serde_json::Value::String(icon.clone());
    state.store.save_web_page(&id, &page).await?;
    Ok(Some(icon))
}

#[tauri::command]
pub async fn web_page_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    crate::passwords::forget_page(&id);
    #[cfg(target_os = "macos")]
    clicks::untrack(&app, &id);
    close_auth_popups(&app, &id);
    if let Some(w) = webview(&app, &id) {
        let _ = w.close();
    }
    Ok(state.store.delete_web_page(&id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_forwarded_keys() {
        for k in ["press::F1", "press:ms:F1", "press:c:Tab", "press:ma:ArrowLeft", "press:ma:ArrowRight", "press:m:1", "press:m:9", "press:m:%2C", "press:m:%5C", "press:ms:%5C", "press:ms:%7C"] {
            assert!(forwarded_key(k), "{k}");
        }
        for k in ["press:m:Enter", "press::Enter", "press:m:k", "press:m:0", "press:mc:Tab", "press:m:Backspace", "press:x:F1", "press:F1", "k", "press:m:%2C:x"] {
            assert!(!forwarded_key(k), "{k}");
        }
    }

    #[test]
    fn site_of_address() {
        let s = |u: &str| site(&Url::parse(u).unwrap());
        assert_eq!(s("https://mail.google.com/mail/u/0/"), "google.com");
        assert_eq!(s("https://chat.google.com"), "google.com");
        assert_eq!(s("https://www.bbc.co.uk/news"), "bbc.co.uk");
        assert_eq!(s("https://ntfy.example.com"), "example.com");
        assert_eq!(s("http://192.168.1.10:8080/"), "192.168.1.10");
        assert_eq!(s("http://localhost:3000/"), "localhost");
        let here = |a: &str, b: &str| sign_in_here(&Url::parse(a).unwrap(), &Url::parse(b).unwrap());
        assert!(here("https://workspace.google.com/intl/it/gmail/", "https://accounts.google.com/AccountChooser/signinchooser?continue=x"));
        assert!(!here("https://mail.google.com/mail/u/0/", "https://www.google.com/url?q=https://example.com"));
        assert!(!here("https://mail.google.com/mail/u/0/", "https://docs.google.com/document/d/1"));
        assert!(!here("https://ntfy.example.com/", "https://accounts.google.com/"));
        let popup = |u: &str| auth_popup(&Url::parse(u).unwrap());
        assert!(popup("https://accounts.google.com/gsi/select?client_id=x&ux_mode=popup"));
        assert!(popup("https://accounts.google.com/o/oauth2/v2/auth?client_id=x"));
        assert!(popup("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=x"));
        assert!(popup("https://appleid.apple.com/auth/authorize?client_id=x"));
        assert!(popup("https://github.com/login/oauth/authorize?client_id=x"));
        assert!(!popup("https://www.google.com/url?q=https://example.com"));
        assert!(!popup("https://docs.google.com/document/d/1"));
        assert!(!popup("http://accounts.example.com/"));
        assert_eq!(store_id(&Url::parse("https://mail.google.com").unwrap()), store_id(&Url::parse("https://chat.google.com").unwrap()));
        assert_ne!(store_id(&Url::parse("https://mail.google.com").unwrap()), store_id(&Url::parse("https://ntfy.example.com").unwrap()));
    }

    #[test]
    fn login_messages() {
        let c = |s: &str| cred_params(&Url::parse(s).unwrap());
        let (o, u, p) = c("https://connector.invalid/cred?o=https%3A%2F%2Fportale.it&u=%20mario%20&p=a%26b%3Dc%20").unwrap();
        assert_eq!((o.as_str(), u.as_str(), p.as_str()), ("https://portale.it/", "mario", "a&b=c "));
        assert!(c("https://connector.invalid/cred?o=https%3A%2F%2Fportale.it&u=mario&p=").is_none());
        assert!(c("https://connector.invalid/cred?o=javascript%3Aalert(1)&u=x&p=y").is_none());
        assert!(c("https://connector.invalid/cred?u=x&p=y").is_none());
        assert!(c("https://example.com/cred?o=https%3A%2F%2Fa.it&u=x&p=y").is_none());
        let long = "x".repeat(5000);
        let (_, u, p) = c(&format!("https://connector.invalid/cred?o=https%3A%2F%2Fa.it&u={long}&p={long}")).unwrap();
        assert_eq!((u.len(), p.len()), (256, 1024));
        assert_eq!(login_form_params(&Url::parse("https://connector.invalid/login-form?pw=1").unwrap()), Some(Some(true)));
        assert_eq!(login_form_params(&Url::parse("https://connector.invalid/login-form?pw=0").unwrap()), Some(Some(false)));
        assert_eq!(login_form_params(&Url::parse("https://connector.invalid/login-form?pw=x").unwrap()), Some(None));
        assert_eq!(login_form_params(&Url::parse("https://connector.invalid/notify?t=x").unwrap()), None);
    }

    #[test]
    fn only_web_addresses() {
        assert!(page_url("https://tasks.example.com/").is_ok());
        assert!(page_url(" http://ntfy.example.com ").is_ok());
        assert!(page_url("file:///etc/passwd").is_err());
        assert!(page_url("tauri://localhost/").is_err());
        assert!(page_url("http://localhost:1420/").is_err());
        assert!(page_url("tasks.example.com").is_err());
    }

    #[test]
    fn pages_stay_on_the_web() {
        let ok = |s: &str| may_navigate(&Url::parse(s).unwrap());
        assert!(ok("https://tasks.example.com/login"));
        assert!(ok("about:blank"));
        assert!(!ok("tauri://localhost/"));
        assert!(!ok("http://localhost:1420/"));
        assert!(!ok("http://tauri.localhost/"));
        assert!(!ok("ipc://localhost/web_page_list"));
        assert!(!ok("file:///etc/passwd"));
        assert!(!ok("https://connector.invalid/key/k"));
        assert!(!ok("https://connector.invalid/notify?t=a"));
    }

    #[test]
    fn notifications_from_the_page() {
        let n = |s: &str| notify_params(&Url::parse(s).unwrap());
        assert_eq!(n("https://connector.invalid/notify?t=Claude%20Code&b=richiede%20attenzione"), Some(("Claude Code".into(), "richiede attenzione".into())));
        assert_eq!(n("https://connector.invalid/notify"), Some((String::new(), String::new())));
        assert_eq!(n("https://connector.invalid/key/k"), None);
        assert_eq!(n("https://example.com/notify?t=x"), None);
        let long = format!("https://connector.invalid/notify?t={}", "a".repeat(1000));
        assert_eq!(n(&long).unwrap().0.len(), 200);
    }

    #[test]
    fn site_icons() {
        let base = Url::parse("https://ntfy.example.com/app/").unwrap();
        let html = r##"<head><link rel="apple-touch-icon" href="/static/images/apple-touch-icon.png" sizes="180x180" />
            <link rel="mask-icon" href="/static/images/ntfy-mask.svg" color="#317f6f" />
            <link rel="icon" type="image/png" href="/static/images/favicon.ico" />
            <link rel=stylesheet href=/x.css></head>"##;
        let c: Vec<String> = icon_candidates(html, &base).iter().map(|u| u.to_string()).collect();
        assert_eq!(c, ["https://ntfy.example.com/static/images/favicon.ico", "https://ntfy.example.com/static/images/apple-touch-icon.png", "https://ntfy.example.com/favicon.ico"]);
        let svg = icon_candidates(r#"<link rel='shortcut icon' href='i.png'><link href="/favicon.svg" rel="icon" type="image/svg+xml" />"#, &base);
        assert_eq!(svg[0].as_str(), "https://ntfy.example.com/favicon.svg");
        assert_eq!(svg[1].as_str(), "https://ntfy.example.com/app/i.png");
        assert_eq!(icon_candidates("", &base).iter().map(|u| u.to_string()).collect::<Vec<_>>(), ["https://ntfy.example.com/favicon.ico"]);
        let u = Url::parse("https://x.it/favicon.ico").unwrap();
        assert_eq!(icon_mime("", &u).as_deref(), Some("image/x-icon"));
        assert_eq!(icon_mime("image/svg+xml; charset=utf-8", &u).as_deref(), Some("image/svg+xml"));
        assert_eq!(icon_mime("text/html", &u), None);
    }
}

