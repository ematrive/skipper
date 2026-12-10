//! The panel a menu bar widget opens (`menubar`): a small window without borders under the
//! widget, with the graphs of the last hour and the details (React, `src/features/menubar`). It
//! replaces the widgets' text menus. The numbers come from the widgets' sampling thread, which
//! samples every second and reads the details (each core, user/system) while the panel is open;
//! the last hour is kept here, a point per sample, whether the panel is open or not.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::menubar::Kind;
use crate::sysmon::{Sample, Wants};

pub const LABEL: &str = "menubar-panel";
/// A new sample, to the panel only.
pub const DATA_EVENT: &str = "menubar:panel";
/// The panel was opened for a widget.
pub const SHOW_EVENT: &str = "menubar:panel-show";
/// Fixed width: a popover, not a part of the interface to divide (no `usePaneSize`).
const WIDTH: f64 = 340.0;
const KEEP_MS: i64 = 3600 * 1000;
/// Space between the panel and the menu bar, and from the edges of the screen (points).
const GAP: f64 = 6.0;

/// One sample in the history; a value is missing when its widget was off.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// Unix milliseconds.
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sys: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mem: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swap: Option<u64>,
    /// 1 normal, 2 warning, 4 critical.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressure: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bat: Option<u8>,
    /// The router's answer (ms), with the network panel open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ping: Option<f64>,
}

impl Point {
    pub fn of(s: &Sample, w: Wants, t: i64) -> Point {
        let mut p = Point { t, ..Default::default() };
        if w.cpu {
            p.cpu = Some(s.cpu);
            p.user = s.cpu_user;
            p.sys = s.cpu_sys;
            p.load = Some(s.load[0]);
        }
        if w.mem {
            p.mem = Some(s.mem_pct());
            p.swap = Some(s.swap_used);
            p.pressure = s.mem_pressure;
        }
        if w.net {
            p.rx = Some(s.net_rx);
            p.tx = Some(s.net_tx);
        }
        p.ping = s.net_detail.as_ref().and_then(|d| d.ping_ms);
        if w.disk {
            p.rd = Some(s.disk_read);
            p.wr = Some(s.disk_write);
        }
        if w.battery {
            p.bat = s.battery.as_ref().map(|b| b.pct);
        }
        p
    }
}

/// Appends a point and drops the ones older than an hour.
fn keep(hist: &mut VecDeque<Point>, p: Point) {
    let from = p.t - KEEP_MS;
    hist.push_back(p);
    while hist.front().is_some_and(|q| q.t < from) {
        hist.pop_front();
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Data<'a> {
    sample: &'a Sample,
    point: &'a Point,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelState {
    pub kind: Option<Kind>,
    pub history: Vec<Point>,
    pub sample: Option<Sample>,
}

struct Panel {
    /// The widget whose panel is open.
    open: Option<Kind>,
    /// The panel was just closed (it lost the focus) for this widget: a click on that widget a
    /// moment later is the one that closed it, not one to open it again.
    closed: Option<(Kind, Instant)>,
    hist: VecDeque<Point>,
    last: Option<Sample>,
}

static PANEL: Mutex<Panel> = Mutex::new(Panel { open: None, closed: None, hist: VecDeque::new(), last: None });

fn panel() -> std::sync::MutexGuard<'static, Panel> {
    PANEL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn open_kind() -> Option<Kind> {
    panel().open
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// From the sampling thread: keeps the sample and, with the panel open, sends it there.
pub fn record(app: &AppHandle, s: &Sample, w: Wants) {
    let point = Point::of(s, w, now_ms());
    let open = {
        let mut p = panel();
        keep(&mut p.hist, point.clone());
        p.last = Some(s.clone());
        p.open.is_some()
    };
    if open {
        let _ = app.emit_to(LABEL, DATA_EVENT, Data { sample: s, point: &point });
    }
}

/// Where the panel goes, in points, like the menus of the menu bar: its left edge on the
/// widget's, or, when it would go past the right edge of the screen, its right edge on the
/// widget's; always inside the screen. `icon` and `screen` are (x, y, width, height) in points.
pub fn place(icon: (f64, f64, f64, f64), width: f64, screen: (f64, f64, f64, f64), gap: f64) -> (f64, f64) {
    let (ix, iy, iw, ih) = icon;
    let (sx, _, sw, _) = screen;
    let right = sx + sw - gap;
    let x = if ix + width <= right { ix } else { ix + iw - width };
    (x.min(right - width).max(sx + gap), iy + ih + gap)
}

/// A screen in points (macOS's one space for all the screens) and its scale.
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
}

/// Where the panel goes on macOS, in points, below the menu bar of the screen the pointer is on
/// (the widget was just clicked). The screen comes from the pointer, not from the widget's rect:
/// that is in pixels of its screen, and with a Retina screen and an external one the same pixels
/// fall on both (the panel opened on the other screen). Once the screen is known, its scale turns
/// the rect into points, to align the panel with the widget's edges.
#[cfg(target_os = "macos")]
fn under_pointer(icon: &tauri::Rect) -> Option<(f64, f64)> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSScreen};
    let mtm = MainThreadMarker::new()?;
    // AppKit: origin at the bottom left of the main screen, y upwards.
    let p = NSEvent::mouseLocation();
    let screens = NSScreen::screens(mtm);
    let main_h = screens.firstObject()?.frame().size.height;
    let s = screens.iter().find(|s| {
        let f = s.frame();
        p.x >= f.origin.x && p.x < f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height
    })?;
    let (f, v) = (s.frame(), s.visibleFrame());
    // Windows are placed from the top left of the main screen, y downwards.
    let bar_bottom = main_h - (v.origin.y + v.size.height);
    let screen = (f.origin.x, main_h - (f.origin.y + f.size.height), f.size.width, f.size.height);
    let scale: f64 = unsafe { objc2::msg_send![&*s, backingScaleFactor] };
    let (ix, _, iw, _) = physical(icon, 1.0);
    let (ix, iw) = (ix / scale.max(1.0), iw / scale.max(1.0));
    // The pointer is on the widget: if the rect says otherwise, the pointer alone.
    let (ix, iw) = if p.x >= ix - 2.0 && p.x <= ix + iw + 2.0 { (ix, iw) } else { (p.x, 0.0) };
    Some(place((ix, bar_bottom, iw, 0.0), WIDTH, screen, GAP))
}

/// Elsewhere (trays of Linux): the widget's rect in points and the screen it is on, the screen
/// where the rect divided by its scale falls inside it, at the top first.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn locate(icon: (f64, f64, f64, f64), screens: &[Screen]) -> Option<((f64, f64, f64, f64), Screen)> {
    let (x, y, w, h) = icon;
    let at = |s: &Screen| (x / s.scale, y / s.scale, w / s.scale, h / s.scale);
    let inside = |s: &Screen| {
        let (lx, ly, _, _) = at(s);
        lx >= s.x && lx < s.x + s.w && ly >= s.y && ly < s.y + s.h
    };
    let near_top = |s: &Screen| {
        let (_, ly, _, _) = at(s);
        ly - s.y < 80.0
    };
    let s = screens.iter().find(|s| inside(s) && near_top(s)).or_else(|| screens.iter().find(|s| inside(s)))?;
    Some((at(s), *s))
}

fn physical(r: &tauri::Rect, scale: f64) -> (f64, f64, f64, f64) {
    let (x, y) = match r.position {
        tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
        tauri::Position::Logical(p) => (p.x * scale, p.y * scale),
    };
    let (w, h) = match r.size {
        tauri::Size::Physical(s) => (s.width as f64, s.height as f64),
        tauri::Size::Logical(s) => (s.width * scale, s.height * scale),
    };
    (x, y, w, h)
}

fn window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Skipper")
        .inner_size(WIDTH, 420.0)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .visible_on_all_workspaces(true)
        .accept_first_mouse(true)
        .shadow(true)
        .build()
        .inspect(|w| {
            #[cfg(target_os = "macos")]
            if let Ok(ns) = w.ns_window() {
                front::watch_esc(app.clone(), ns as usize);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = w;
        })
}

/// On the main thread: opens the panel of `kind`, under the widget when its place is known.
fn show(app: &AppHandle, kind: Kind, icon: Option<&tauri::Rect>) {
    let w = match window(app) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("barra dei menu: pannello non aperto: {e}");
            panel().open = None;
            return;
        }
    };
    // Everything in points: macOS places windows in points, the same on every screen.
    #[cfg(target_os = "macos")]
    let placed = icon.and_then(under_pointer);
    #[cfg(not(target_os = "macos"))]
    let placed = icon.and_then(|r| {
        let screens: Vec<Screen> = app
            .available_monitors()
            .ok()?
            .iter()
            .map(|m| {
                let scale = m.scale_factor();
                let (p, z) = (m.position(), m.size());
                Screen { x: p.x as f64 / scale, y: p.y as f64 / scale, w: z.width as f64 / scale, h: z.height as f64 / scale, scale }
            })
            .collect();
        let (icon, screen) = locate(physical(r, 1.0), &screens)?;
        Some(place(icon, WIDTH, (screen.x, screen.y, screen.w, screen.h), GAP))
    });
    match placed {
        Some((x, y)) => {
            let _ = w.set_position(tauri::LogicalPosition::new(x, y));
        }
        None => {
            let _ = w.center();
        }
    }
    let _ = app.emit_to(LABEL, SHOW_EVENT, kind);
    // Before taking the focus, which makes Skipper the active app.
    let was = app_active();
    WAS_ACTIVE.store(was, Ordering::Relaxed);
    // Reopened while it was fading out (see `close`).
    HIDING.store(false, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    front::over_full_screen(&w);
    #[cfg(target_os = "macos")]
    front::fade(&w, 1.0);
    #[cfg(target_os = "macos")]
    if was {
        front::forget();
    } else {
        front::remember();
    }
    let _ = w.show();
    // A non-activating panel takes the keyboard without activating Skipper: activating it would make
    // macOS leave a full-screen Space (the screen dims, the panel stays behind).
    #[cfg(target_os = "macos")]
    {
        front::make_panel(&w);
        front::make_key(&w);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = w.set_focus();
}

/// Skipper was the active app when the panel opened: closing it, Skipper stays in front.
/// Otherwise the panel made it active (to take the keyboard), and closing it gives the turn back
/// to the app that was in front: hiding the panel of the active app makes its main window come
/// forward (second click on the widget, Esc). Only deactivating Skipper was not enough.
static WAS_ACTIVE: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
mod front {
    use std::cell::RefCell;
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSApplication, NSApplicationActivationOptions, NSEvent, NSEventMask, NSRunningApplication, NSWorkspace};
    use tauri::AppHandle;

    thread_local! {
        /// The app in front when the panel opened (main thread only).
        static PREV: RefCell<Option<Retained<NSRunningApplication>>> = const { RefCell::new(None) };
    }

    pub fn active() -> bool {
        MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
    }

    /// Before the panel takes the focus: the app in front, unless it is Skipper.
    pub fn remember() {
        let prev = NSWorkspace::sharedWorkspace().frontmostApplication().filter(|a| **a != *NSRunningApplication::currentApplication());
        PREV.with(|p| *p.borrow_mut() = prev);
    }

    /// After the panel is hidden: that app in front again.
    pub fn restore() {
        let Some(prev) = PREV.with(|p| p.borrow_mut().take()) else { return };
        if prev.isTerminated() {
            return;
        }
        prev.activateWithOptions(NSApplicationActivationOptions(0));
    }

    /// The panel's opacity: 0 to hide it without giving up the key window.
    pub fn fade(w: &tauri::WebviewWindow, alpha: f64) {
        if let Ok(p) = w.ns_window() {
            let win = p as *mut objc2::runtime::AnyObject;
            if !win.is_null() {
                unsafe {
                    let _: () = objc2::msg_send![&*win, setAlphaValue: alpha];
                }
            }
        }
    }

    pub fn forget() {
        PREV.with(|p| *p.borrow_mut() = None);
    }

    /// The panel's window becomes a non-activating NSPanel, as the menu bar apps do: it takes the keyboard without activating Skipper, so macOS does not leave
    /// a full-screen Space. Done once: the class of the window is switched to a subclass of NSPanel
    /// that can become key.
    pub fn make_panel(w: &tauri::WebviewWindow) {
        use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
        use objc2::{ClassType, sel};
        use objc2_app_kit::{NSPanel, NSWindow, NSWindowStyleMask};
        use std::sync::OnceLock;
        static CLASS: OnceLock<usize> = OnceLock::new();
        static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Ok(p) = w.ns_window() else { return };
        if p.is_null() {
            return;
        }
        extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
            Bool::YES
        }
        extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
            Bool::NO
        }
        let cls = *CLASS.get_or_init(|| {
            let Some(mut b) = ClassBuilder::new(c"SkipperMenubarPanel", NSPanel::class()) else {
                return AnyClass::get(c"SkipperMenubarPanel").map_or(0, |c| c as *const AnyClass as usize);
            };
            unsafe {
                b.add_method(sel!(canBecomeKeyWindow), yes as extern "C-unwind" fn(_, _) -> _);
                b.add_method(sel!(canBecomeMainWindow), no as extern "C-unwind" fn(_, _) -> _);
            }
            b.register() as *const AnyClass as usize
        });
        if cls == 0 {
            return;
        }
        unsafe { objc2::ffi::object_setClass(p as *mut AnyObject, cls as *const AnyClass) };
        let win = unsafe { &*(p as *const NSWindow) };
        win.setStyleMask(win.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        // A panel hides when its app is not active, which here is always.
        win.setHidesOnDeactivate(false);
    }

    /// Key and in front without activating Skipper (with `make_panel`).
    pub fn make_key(w: &tauri::WebviewWindow) {
        use objc2_app_kit::NSWindow;
        let Ok(p) = w.ns_window() else { return };
        if !p.is_null() {
            unsafe { &*(p as *const NSWindow) }.makeKeyAndOrderFront(None);
        }
    }

    /// Over an app in full screen too (the green button): on every Space, full-screen ones
    /// included (`visible_on_all_workspaces` alone leaves it out of them), at the level of menus
    /// (`always_on_top` stays under a full-screen window). Set at every opening.
    pub fn over_full_screen(w: &tauri::WebviewWindow) {
        use objc2_app_kit::{NSPopUpMenuWindowLevel, NSWindow, NSWindowCollectionBehavior};
        let Ok(p) = w.ns_window() else { return };
        if p.is_null() {
            return;
        }
        let win = unsafe { &*(p as *const NSWindow) };
        win.setCollectionBehavior(win.collectionBehavior() | NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
        win.setLevel(NSPopUpMenuWindowLevel);
    }

    /// Esc in the panel closes it. Read here, before the page: the page does not always have the
    /// keyboard. Installed once, with the panel's window.
    pub fn watch_esc(app: AppHandle, window: usize) {
        let block = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
            let e = unsafe { ev.as_ref() };
            let ours = MainThreadMarker::new().and_then(|mtm| e.window(mtm)).is_some_and(|w| Retained::as_ptr(&w) as usize == window);
            if ours && e.keyCode() == 53 && super::open_kind().is_some() {
                super::close(&app);
                return std::ptr::null_mut();
            }
            ev.as_ptr()
        });
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };
        std::mem::forget(monitor);
    }
}

#[cfg(target_os = "macos")]
fn app_active() -> bool {
    front::active()
}

#[cfg(not(target_os = "macos"))]
fn app_active() -> bool {
    true
}

/// On the main thread: a click on a widget opens its panel, or closes it when it is open.
pub fn clicked(app: &AppHandle, kind: Kind, icon: &tauri::Rect) {
    {
        let mut p = panel();
        if p.open == Some(kind) {
            drop(p);
            close(app);
            return;
        }
        if p.closed.is_some_and(|(k, at)| k == kind && at.elapsed() < Duration::from_millis(400)) {
            p.closed = None;
            return;
        }
        p.open = Some(kind);
    }
    show(app, kind, Some(icon));
    crate::menubar::wake();
}

/// Opens a widget's panel in the middle of the screen (Impostazioni: also where there is no menu
/// bar, to see it).
pub fn preview(app: &AppHandle, kind: Kind) {
    panel().open = Some(kind);
    let a = app.clone();
    let _ = app.run_on_main_thread(move || show(&a, kind, None));
    crate::menubar::wake();
}

/// Closes the panel and gives the turn back to the app that was in front (second click on the
/// widget, Esc, a click elsewhere).
pub fn close(app: &AppHandle) {
    let give_back = !WAS_ACTIVE.load(Ordering::Relaxed) && app_active();
    #[cfg(target_os = "macos")]
    if give_back {
        // Hiding the panel while Skipper is active brings its main window forward for a
        // moment (a flash) before the other app comes back. So: the panel turns transparent
        // (still the key window, nothing else comes forward), the other app is activated, and
        // the panel is hidden once Skipper is no longer active (it loses the focus), or after
        // a moment if that never comes.
        mark_closed();
        if let Some(w) = app.get_webview_window(LABEL) {
            front::fade(&w, 0.0);
        }
        HIDING.store(true, Ordering::Relaxed);
        front::restore();
        let a = app.clone();
        let _ = std::thread::Builder::new().name("menubar-panel".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            let b = a.clone();
            let _ = a.run_on_main_thread(move || finish_hiding(&b));
        });
        return;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = give_back;
    hide(app);
}

/// The panel is transparent, waiting for Skipper to stop being the active app (see `close`).
static HIDING: AtomicBool = AtomicBool::new(false);

fn finish_hiding(app: &AppHandle) {
    if HIDING.swap(false, Ordering::Relaxed)
        && let Some(w) = app.get_webview_window(LABEL)
    {
        let _ = w.hide();
        #[cfg(target_os = "macos")]
        front::fade(&w, 1.0);
    }
}

fn mark_closed() {
    // Its thread stops here too: with the widgets off the sampling stops and would not tell it.
    crate::netprobe::want(false, true);
    let mut p = panel();
    if let Some(k) = p.open.take() {
        p.closed = Some((k, Instant::now()));
    }
}

/// Closes the panel only («Apri…», which brings Skipper forward anyway).
fn hide(app: &AppHandle) {
    mark_closed();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

/// The panel lost the focus (a click elsewhere): it closes, like a menu.
pub fn focus_lost(app: &AppHandle) {
    if HIDING.load(Ordering::Relaxed) {
        finish_hiding(app);
    } else if panel().open.is_some() {
        close(app);
    }
}

pub fn state() -> PanelState {
    let p = panel();
    PanelState { kind: p.open, history: p.hist.iter().cloned().collect(), sample: p.last.clone() }
}

/// The panel's height follows its content (points), up to the screen (the page limits it).
pub fn resize(app: &AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.set_size(tauri::LogicalSize::new(WIDTH, height.clamp(120.0, 2000.0)));
    }
}

/// «Apri CPU e memoria per app…» and the like: closes the panel and goes there in Skipper.
pub fn goto(app: &AppHandle, target: &str) {
    hide(app);
    if matches!(target, "procs" | "disk" | "host" | "conns" | "settings" | "background") {
        crate::monitor::show_main(app);
        let _ = app.emit(crate::menubar::OPEN_EVENT, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placed_under_the_widget_inside_the_screen() {
        // Widget in the middle of the bar (points): left edges together.
        assert_eq!(place((500.0, 0.0, 30.0, 24.0), 340.0, (0.0, 0.0, 1512.0, 982.0), 6.0), (500.0, 30.0));
        // Near the right edge: right edges together (1180 + 50 - 340).
        assert_eq!(place((1180.0, 0.0, 50.0, 24.0), 340.0, (0.0, 0.0, 1512.0, 982.0), 6.0), (890.0, 30.0));
        // At the very right: inside the screen.
        assert_eq!(place((1490.0, 0.0, 30.0, 24.0), 340.0, (0.0, 0.0, 1512.0, 982.0), 6.0), (1166.0, 30.0));
        // Second screen on the left (negative x), widget at its left edge.
        assert_eq!(place((-1918.0, 0.0, 40.0, 24.0), 340.0, (-1920.0, 0.0, 1920.0, 1080.0), 6.0), (-1914.0, 30.0));
    }

    #[test]
    fn widget_found_on_its_screen() {
        // MacBook (Retina, 2×) as main screen, external 1× monitor on its right.
        let mac = Screen { x: 0.0, y: 0.0, w: 1512.0, h: 982.0, scale: 2.0 };
        let ext = Screen { x: 1512.0, y: 0.0, w: 2560.0, h: 1440.0, scale: 1.0 };
        let both = [mac, ext];
        // Far on the external screen: at 2× it would be outside the MacBook, so 1× it is.
        assert_eq!(locate((3800.0, 0.0, 30.0, 24.0), &both), Some(((3800.0, 0.0, 30.0, 24.0), ext)));
        assert_eq!(locate((2000.0, 0.0, 60.0, 48.0), &[mac]), Some(((1000.0, 0.0, 30.0, 24.0), mac)));
        // Pixels that fit both readings (2512: 1256 points on the MacBook or 2512 on the external
        // screen) can't be told apart: why macOS uses the pointer instead.
        assert!(locate((2512.0, 0.0, 30.0, 24.0), &both).is_some());
        // External screen above the MacBook (negative y).
        let above = Screen { x: 0.0, y: -1440.0, w: 2560.0, h: 1440.0, scale: 1.0 };
        assert_eq!(locate((800.0, -1440.0, 30.0, 24.0), &[mac, above]).map(|(_, s)| s), Some(above));
    }

    #[test]
    fn history_keeps_an_hour() {
        let mut h = VecDeque::new();
        for i in 0..5 {
            keep(&mut h, Point { t: i * 1000 * 1000, ..Default::default() });
        }
        // 0, 1000, 2000, 3000, 4000 seconds: only 1000 s and later are within the hour of 4000.
        assert_eq!(h.iter().map(|p| p.t / 1000).collect::<Vec<_>>(), vec![1000, 2000, 3000, 4000]);
    }

    #[test]
    fn point_only_with_widgets_on() {
        let s = Sample { cpu: 40.0, cpu_user: Some(30.0), net_rx: 10.0, ..Default::default() };
        let p = Point::of(&s, Wants { cpu: true, ..Default::default() }, 5);
        assert_eq!((p.cpu, p.user, p.rx), (Some(40.0), Some(30.0), None));
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("rx"), "{json}");
    }
}
