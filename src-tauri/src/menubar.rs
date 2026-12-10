//! «Barra dei menu»: one menu bar item per widget chosen in Impostazioni (CPU, memoria, rete, disco,
//! batteria), each with a small graph drawn here and/or its value; a click opens its panel with
//! the graphs and the details (`menubar_panel`). Next to Skipper's own icon (`monitor`), which
//! stays as it is. One thread samples (`sysmon`) every 1–5 s while a widget is on and the screen is
//! not locked, every second while a panel is open.
use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::tray::{MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::manager::AppState;
use crate::sysmon::{Sample, Sampler, Wants};

pub const SETTINGS_KEY: &str = "menubar.settings";
pub const OPEN_EVENT: &str = "menubar:open";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cpu,
    Mem,
    Net,
    Disk,
    Bat,
    /// The limits of the Claude subscription (`claudeusage`).
    Claude,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Cpu, Kind::Mem, Kind::Net, Kind::Disk, Kind::Bat, Kind::Claude];
    pub fn id(self) -> &'static str {
        match self {
            Kind::Cpu => "cpu",
            Kind::Mem => "mem",
            Kind::Net => "net",
            Kind::Disk => "disk",
            Kind::Bat => "bat",
            Kind::Claude => "claude",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Kind::Cpu => "CPU",
            Kind::Mem => "Memoria",
            Kind::Net => "Rete",
            Kind::Disk => "Disco",
            Kind::Bat => "Batteria",
            Kind::Claude => "Claude",
        }
    }
    /// Threshold over which (under which, for the battery) the widget turns red.
    fn default_threshold(self) -> Option<u8> {
        match self {
            Kind::Cpu | Kind::Mem | Kind::Disk => Some(90),
            Kind::Bat => Some(20),
            Kind::Claude => Some(80),
            Kind::Net => None,
        }
    }
}

/// What a widget showed before graph, name and value could be chosen one by one: read from old
/// settings only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Both,
    Value,
    Graph,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    pub kind: Kind,
    #[serde(default)]
    pub enabled: bool,
    /// The small graph or icon.
    #[serde(default = "yes")]
    pub graph: bool,
    /// The name in small type («CPU»; for the network the ▲▼ before the numbers).
    #[serde(default = "yes")]
    pub name: bool,
    /// The number.
    #[serde(default = "yes")]
    pub value: bool,
    /// Percent; None: never red.
    #[serde(default)]
    pub threshold: Option<u8>,
    #[serde(default, skip_serializing)]
    pub mode: Option<Mode>,
}

fn yes() -> bool {
    true
}

impl Widget {
    fn new(kind: Kind) -> Self {
        Widget { kind, enabled: false, graph: true, name: true, value: true, threshold: kind.default_threshold(), mode: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenubarSettings {
    /// In the order they appear, left to right.
    #[serde(default)]
    pub widgets: Vec<Widget>,
    #[serde(default = "default_interval")]
    pub interval_s: u64,
    #[serde(default)]
    pub palette: Palette,
    /// «Qualità della rete»: a ping every 10 s to the router and to the Internet (`netquality`),
    /// for the squares of the network panel. Off unless switched on.
    #[serde(default)]
    pub net_quality: bool,
    /// The public address in the network panel (asked to api.ipify.org with the panel open).
    #[serde(default = "yes")]
    pub public_ip: bool,
}

/// The widgets' colors. The text in the image is black or white: on a light or dark menu bar,
/// told by macOS (`Auto`) or chosen when that gets it wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    #[default]
    Auto,
    Light,
    Dark,
    /// Black and white like the system's items (template images).
    Off,
}

fn default_interval() -> u64 {
    2
}

impl Default for MenubarSettings {
    fn default() -> Self {
        Self { widgets: vec![], interval_s: default_interval(), palette: Palette::Auto, net_quality: false, public_ip: true }.normalized()
    }
}

impl MenubarSettings {
    /// Each kind once (missing ones appended, off), an interval of 1, 2 or 5 s, thresholds 1–100.
    pub fn normalized(mut self) -> Self {
        let mut seen = Vec::new();
        self.widgets.retain(|w| {
            let first = !seen.contains(&w.kind);
            seen.push(w.kind);
            first
        });
        for k in Kind::ALL {
            if !seen.contains(&k) {
                self.widgets.push(Widget::new(k));
            }
        }
        for w in &mut self.widgets {
            if let Some(m) = w.mode.take() {
                (w.graph, w.name, w.value) = match m {
                    Mode::Both => (true, true, true),
                    Mode::Value => (false, true, true),
                    Mode::Graph => (true, false, false),
                };
            }
            if !w.graph && !w.name && !w.value {
                w.value = true;
            }
            w.threshold = w.threshold.map(|t| t.clamp(1, 100));
            if w.kind == Kind::Net {
                w.threshold = None;
            }
        }
        self.interval_s = match self.interval_s {
            0 | 1 => 1,
            2..=3 => 2,
            _ => 5,
        };
        self
    }
    /// What the widgets on need, and the open panel's widget with its details.
    fn wants(&self, panel: Option<Kind>) -> Wants {
        let on = |k: Kind| panel == Some(k) || self.widgets.iter().any(|w| w.kind == k && w.enabled);
        Wants { cpu: on(Kind::Cpu), mem: on(Kind::Mem), net: on(Kind::Net), disk: on(Kind::Disk), battery: on(Kind::Bat), detail: panel.is_some(), mem_parts: panel == Some(Kind::Mem), disk_procs: panel == Some(Kind::Disk), net_detail: panel == Some(Kind::Net), public_ip: self.public_ip }
    }
    fn any_on(&self) -> bool {
        self.widgets.iter().any(|w| w.enabled)
    }
    fn widget(&self, k: Kind) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.kind == k)
    }
    /// The Claude widget's reader (`claudeusage`) follows the settings.
    fn configure_claude(&self) {
        let w = self.widget(Kind::Claude);
        crate::claudeusage::configure(w.is_some_and(|w| w.enabled), w.and_then(|w| w.threshold));
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenubarState {
    pub settings: MenubarSettings,
    /// Menu bar widgets exist here (macOS).
    pub available: bool,
    /// What went wrong showing them (a widget not created, colors not available).
    pub problems: Vec<String>,
    /// Where each widget is in the menu bar, as macOS reports it: to tell a hidden one.
    pub placed: Vec<String>,
}

pub fn available() -> bool {
    cfg!(target_os = "macos")
}

// ---------- numbers as text ----------

/// `1234.5` → `1.234,5` style is not needed here: one decimal under 10, none above, Italian comma.
fn num(v: f64) -> String {
    if v < 9.95 { format!("{v:.1}").replace('.', ",") } else { format!("{v:.0}") }
}

/// Memory sizes, 1024-based like Monitoraggio Attività: `11,2 GB`.
pub fn mem_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{} {}", num(v), U[i]) }
}

/// Disk sizes and traffic, 1000-based like the Finder: `212 GB`.
pub fn disk_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{} {}", num(v), U[i]) }
}

pub fn rate(bps: f64) -> String {
    format!("{}/s", disk_size(bps.max(0.0) as u64))
}

/// Digits are as wide as U+2007 (figure space) in the menu bar's font: padding with it keeps the
/// item from changing width at every sample.
fn pad(s: &str, width: usize) -> String {
    let n = s.chars().count();
    format!("{}{s}", "\u{2007}".repeat(width.saturating_sub(n)))
}

/// `1,2M`, ` 80K`, `   0K` in four places, for the title.
pub fn rate_short(bps: f64) -> String {
    let k = bps.max(0.0) / 1000.0;
    let s = if k < 999.5 {
        format!("{k:.0}K")
    } else if k < 9_950.0 {
        format!("{}M", num(k / 1000.0))
    } else if k < 999_500.0 {
        format!("{:.0}M", k / 1000.0)
    } else {
        format!("{}G", num(k / 1_000_000.0))
    };
    pad(&s, 4)
}

fn pct(v: f64) -> String {
    pad(&format!("{:.0}%", v.clamp(0.0, 100.0)), 4)
}

// ---------- what each widget shows ----------

/// The value the widget's color and graph follow, 0–100 (None: no data, e.g. no battery).
fn level(kind: Kind, s: &Sample) -> Option<f64> {
    match kind {
        Kind::Cpu => Some(s.cpu as f64),
        Kind::Mem => Some(s.mem_pct()),
        Kind::Net => None,
        Kind::Disk => s.main_volume().map(|v| if v.total == 0 { 0.0 } else { (v.total - v.avail.min(v.total)) as f64 * 100.0 / v.total as f64 }),
        Kind::Bat => s.battery.as_ref().map(|b| b.pct as f64),
        Kind::Claude => s.claude.as_ref()?.level(),
    }
}

pub fn alarm(w: &Widget, s: &Sample) -> bool {
    // The network: red while it is slow (Qualità della rete), it has no threshold.
    if w.kind == Kind::Net {
        return s.net_grade == Some(crate::netquality::Grade::Red);
    }
    // Claude: red also while Anthropic's services are seriously down, threshold or not.
    if w.kind == Kind::Claude && s.claude.as_ref().is_some_and(|c| c.serious_incident()) {
        return true;
    }
    let (Some(t), Some(v)) = (w.threshold, level(w.kind, s)) else { return false };
    match w.kind {
        Kind::Bat => s.battery.as_ref().is_some_and(|b| !b.on_ac) && v <= t as f64,
        _ => v >= t as f64,
    }
}

/// The text next to the icon, only without a font to write it in the image.
pub fn title(w: &Widget, s: &Sample) -> Option<String> {
    if font().is_some() { None } else { title_text(w, s) }
}

/// The value as the item's title (None with neither name nor value).
fn title_text(w: &Widget, s: &Sample) -> Option<String> {
    if !w.value {
        return w.name.then(|| w.kind.label().to_string());
    }
    let value_only = w.name;
    let v = match w.kind {
        Kind::Cpu => format!("{}{}", if value_only { "CPU " } else { "" }, pct(s.cpu as f64)),
        Kind::Mem => format!("{}{}", if value_only { "RAM " } else { "" }, pct(s.mem_pct())),
        Kind::Net => format!("↓{} ↑{}", rate_short(s.net_rx), rate_short(s.net_tx)),
        Kind::Disk => {
            let free = s.main_volume().map(|v| disk_size(v.avail).replace(' ', "")).unwrap_or_else(|| "–".into());
            format!("{}{}", if value_only { "Disco " } else { "" }, pad(&free, 5))
        }
        Kind::Bat => {
            let b = s.battery.as_ref()?;
            format!("{}{}{}", if value_only { "Batt. " } else { "" }, pct(b.pct as f64), if b.charging() { "⚡" } else { "" })
        }
        Kind::Claude => {
            use crate::claudeusage::WindowKind;
            let c = s.claude.as_ref();
            let p = |k| c.and_then(|c| c.window(k)).map(|w| pct(w.pct)).unwrap_or_else(|| pad("–", 4));
            let waiting = match crate::claude_sessions::waiting_permission() {
                0 => String::new(),
                n => format!(" · {n} in attesa"),
            };
            format!("{}5h {} · 7g {}{waiting}", if value_only { "Claude " } else { "" }, p(WindowKind::Session), p(WindowKind::Week))
        }
    };
    Some(v)
}

/// NetBird hands out addresses in 100.64.0.0/10.
pub(crate) fn is_netbird(ip: &str) -> bool {
    let mut it = ip.split('.').map(|p| p.parse::<u8>().unwrap_or(0));
    matches!((it.next(), it.next()), (Some(100), Some(b)) if (64..128).contains(&b))
}

// ---------- icons ----------
//
// Each widget is one image, text included: a small graph and the value in small type on two lines
// (a label over the value, or upload over download), much narrower than the item's title in the
// menu bar's font. The text uses the system font, read from disk; without one the value goes back
// in the title.

/// Height in pixels: macOS shows tray icons 18 points high, so 36 is sharp on Retina.
pub const H: u32 = 36;
const SS: u32 = 3;

type Rgb = [u8; 3];
const RED: Rgb = [255, 59, 48];
const GREEN: Rgb = [52, 199, 89];
const ORANGE: Rgb = [255, 149, 0];
const BLUE: Rgb = [10, 132, 255];
const BLACK: Rgb = [0, 0, 0];
const WHITE: Rgb = [255, 255, 255];

/// How the icons are painted. `colors`: Some(dark bar) to paint in color with white or black text;
/// None for template images (black, painted by macOS like its own items on a light or dark bar).
/// `per_bar`: in color on screens whose bars differ (one light, one dark): both versions, and macOS
/// draws on each bar the one for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    pub colors: Option<bool>,
    pub per_bar: bool,
}

/// The ink of the text and frames, and whether graphs get their own colors.
#[derive(Clone, Copy)]
struct Pen {
    ink: Rgb,
    colored: bool,
}

impl Pen {
    /// A graph color, in the shade that reads on this bar; the ink in black and white.
    fn tint(self, c: Rgb) -> Rgb {
        if self.colored { shade(c, self.ink == WHITE) } else { self.ink }
    }
}

/// The colors are named by their system value; on the bar they are drawn lighter when it is dark
/// (the full ones sink into a dark or tinted bar) and deeper when it is light.
fn shade(c: Rgb, dark_bar: bool) -> Rgb {
    let (dark, light) = match c {
        GREEN => ([95, 230, 125], [30, 155, 60]),
        ORANGE => ([255, 185, 70], [220, 115, 0]),
        RED => ([255, 115, 105], [215, 35, 30]),
        BLUE => ([125, 195, 255], [0, 100, 225]),
        _ => (c, c),
    };
    if dark_bar { dark } else { light }
}

/// Green, orange, red as a value (0–1) grows.
fn level_color(v: f64) -> Rgb {
    if v < 0.6 {
        GREEN
    } else if v < 0.85 {
        ORANGE
    } else {
        RED
    }
}

pub struct Icon {
    pub w: u32,
    pub rgba: Vec<u8>,
    /// A template image: macOS paints it in the bar's color.
    pub template: bool,
}

struct Canvas {
    w: u32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: u32) -> Self {
        Self { w, px: vec![[0.0; 4]; (w * H) as usize] }
    }

    fn blend(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        if x < 0 || y < 0 || x as u32 >= self.w || y as u32 >= H || a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y as u32 * self.w + x as u32) as usize];
        let a = a.min(1.0);
        let out = a + p[3] * (1.0 - a);
        for i in 0..3 {
            p[i] = (c[i] as f32 * a + p[i] * p[3] * (1.0 - a)) / out;
        }
        p[3] = out;
    }

    /// Supersampled coverage (0–1) of `cover(x, y)` at each pixel from `x0` to `x1`.
    fn each(&mut self, x0: f32, x1: f32, cover: &impl Fn(f32, f32) -> f32, mut f: impl FnMut(&mut Self, i32, i32, f32)) {
        let (a, b) = (x0.floor().max(0.0) as i32, (x1.ceil() as i32).min(self.w as i32));
        for py in 0..H as i32 {
            for px in a..b {
                let mut sum = 0.0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                        let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                        sum += cover(x, y).clamp(0.0, 1.0);
                    }
                }
                let v = sum / (SS * SS) as f32;
                if v > 0.0 {
                    f(self, px, py, v);
                }
            }
        }
    }

    /// Paints `cover(x, y)` (0–1 opacity at a point, in pixels) between `x0` and `x1`.
    fn shape(&mut self, x0: f32, x1: f32, c: Rgb, a: f32, cover: impl Fn(f32, f32) -> f32) {
        self.each(x0, x1, &cover, |cv, x, y, v| cv.blend(x, y, c, a * v));
    }

    /// Cuts `cover` out of what is painted (the bolt in the battery).
    fn erase(&mut self, x0: f32, x1: f32, cover: impl Fn(f32, f32) -> f32) {
        self.each(x0, x1, &cover, |cv, x, y, v| {
            let i = (y as u32 * cv.w + x as u32) as usize;
            cv.px[i][3] *= 1.0 - v;
        });
    }

    /// `s` starting at `x` with its baseline at `base`, `size` pixels per em.
    fn text(&mut self, f: &FontVec, s: &str, size: f32, (x, base): (f32, f32), c: Rgb, a: f32) {
        let scale = px_scale(f, size);
        let sf = f.as_scaled(scale);
        let mut pen = x;
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(o) = f.outline_glyph(id.with_scale_and_position(scale, point(pen, base))) {
                let b = o.px_bounds();
                o.draw(|gx, gy, v| self.blend(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c, a * v));
            }
            pen += sf.h_advance(id);
        }
    }

    fn finish(self, template: bool) -> Icon {
        let rgba = self.px.iter().flat_map(|p| [p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, (p[3] * 255.0).round() as u8]).collect();
        Icon { w: self.w, rgba, template }
    }
}

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont, point};

/// The system font (San Francisco, else Helvetica), read once and a little bolder than regular
/// when it can, like the menu bar's text. None: the value goes in the title.
fn font() -> Option<&'static FontVec> {
    static F: OnceLock<Option<FontVec>> = OnceLock::new();
    const PATHS: [&str; 6] = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/SFNSText.ttf",
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "/System/Library/Fonts/Helvetica.ttc",
        // Tests on Linux.
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    F.get_or_init(|| {
        PATHS.iter().find_map(|p| {
            let mut f = FontVec::try_from_vec_and_index(std::fs::read(p).ok()?, 0).ok()?;
            f.set_variation(b"wght", 510.0);
            "0123456789%,KMGTCPURADISOB".chars().all(|c| f.glyph_id(c).0 != 0).then_some(f)
        })
    })
    .as_ref()
}

/// The scale for `size` pixels per em (ab_glyph's scale is the line height).
fn px_scale(f: &FontVec, size: f32) -> PxScale {
    let upem = f.units_per_em().unwrap_or(1000.0);
    PxScale::from(size * f.height_unscaled() / upem)
}

fn text_width(f: &FontVec, s: &str, size: f32) -> f32 {
    let sf = f.as_scaled(px_scale(f, size));
    s.chars().map(|c| sf.h_advance(f.glyph_id(c))).sum()
}

/// Sizes in pixels (half in points): the label, the value under it, the two rates.
const LABEL: f32 = 13.0;
const VALUE: f32 = 18.0;
const RATE: f32 = 16.0;
/// The unit after a number (%, GB, K), smaller than it.
const UNIT: f32 = 12.0;
const GAP: f32 = 3.0;

/// Signed distance to a rounded rectangle (center, half size, radius): < 0 inside.
fn rbox(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (x - cx).abs() - hw + r;
    let qy = (y - cy).abs() - hh + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// Inside a polygon (even-odd).
fn in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

const COLS: usize = 8;
/// Half the width of the outlines: thin, but in the full ink (greys don't read on the bar).
const STROKE: f32 = 0.6;

fn graph_width(k: Kind) -> f32 {
    match k {
        Kind::Cpu => 20.0,
        Kind::Net => 22.0,
        Kind::Mem => 18.0,
        Kind::Disk => 24.0,
        Kind::Bat => 34.0,
        Kind::Claude => 32.0,
    }
}

fn frame(cv: &mut Canvas, x0: f32, pen: Pen) {
    cv.shape(x0, x0 + 20.0, pen.ink, 1.0, |x, y| if rbox(x, y, x0 + 10.0, 18.0, 9.0, 16.5, 3.5).abs() <= STROKE { 1.0 } else { 0.0 });
}

/// The last values (0–1) as bars, newest on the right.
fn history(cv: &mut Canvas, x0: f32, hist: &VecDeque<f64>, pen: Pen) {
    frame(cv, x0, pen);
    let vals: Vec<f64> = hist.iter().rev().take(COLS).rev().copied().collect();
    let skip = COLS - vals.len();
    for (i, v) in vals.into_iter().enumerate() {
        let v = v.clamp(0.0, 1.0);
        let x = x0 + 2.0 + 2.0 * (skip + i) as f32;
        let top = 32.5 - v as f32 * 29.0;
        cv.shape(x, x + 2.0, pen.tint(level_color(v)), 1.0, |px, py| if (x..x + 2.0).contains(&px) && (top..=32.5).contains(&py) { 1.0 } else { 0.0 });
    }
}

/// Inside `pts` by at least `d` pixels.
fn inset(x: f32, y: f32, pts: &[(f32, f32)], d: f32) -> bool {
    [(0.0, 0.0), (d, 0.0), (-d, 0.0), (0.0, d), (0.0, -d), (d * 0.7, d * 0.7), (-d * 0.7, d * 0.7), (d * 0.7, -d * 0.7), (-d * 0.7, -d * 0.7)].iter().all(|(dx, dy)| in_poly(x + dx, y + dy, pts))
}

/// Over this many bytes per second an arrow of the network lights up.
const NET_ACTIVE: f64 = 5_000.0;

/// ▲ upload (red) and ▼ download (blue) side by side: filled while data moves, outlined when
/// still.
/// Out red and in blue; while the network is slow (Qualità della rete) both orange or both red.
fn net_arrows(cv: &mut Canvas, x0: f32, rx: f64, tx: f64, pen: Pen, grade: Option<crate::netquality::Grade>) {
    use crate::netquality::Grade;
    let (up_c, down_c) = match grade {
        Some(Grade::Red) => (RED, RED),
        Some(Grade::Yellow) => (ORANGE, ORANGE),
        _ => (RED, BLUE),
    };
    let up = |x: f32| vec![(x + 5.0, 3.5), (x + 10.0, 14.5), (x + 7.5, 14.5), (x + 7.5, 32.5), (x + 2.5, 32.5), (x + 2.5, 14.5), (x, 14.5)];
    let down = |x: f32| vec![(x + 2.5, 3.5), (x + 7.5, 3.5), (x + 7.5, 21.5), (x + 10.0, 21.5), (x + 5.0, 32.5), (x, 21.5), (x + 2.5, 21.5)];
    for (pts, rate, c) in [(up(x0), tx, up_c), (down(x0 + 12.0), rx, down_c)] {
        if rate >= NET_ACTIVE {
            cv.shape(x0, x0 + 22.0, pen.tint(c), 1.0, |x, y| if in_poly(x, y, &pts) { 1.0 } else { 0.0 });
        } else {
            cv.shape(x0, x0 + 22.0, pen.ink, 1.0, |x, y| if in_poly(x, y, &pts) && !inset(x, y, &pts, 2.0 * STROKE) { 1.0 } else { 0.0 });
        }
    }
}

/// A memory chip, pins on the sides, filled from the bottom.
fn chip(cv: &mut Canvas, x0: f32, v: f64, c: Rgb, pen: Pen) {
    let v = (v / 100.0).clamp(0.0, 1.0) as f32;
    let cx = x0 + 9.0;
    cv.shape(x0, x0 + 18.0, pen.ink, 1.0, |x, y| {
        let body = rbox(x, y, cx, 18.0, 5.5, 14.5, 2.0);
        let pin = [10.0, 18.0, 26.0].iter().any(|py| (y - py).abs() <= 1.0) && body > 0.0 && (x0 + 0.5..x0 + 17.5).contains(&x);
        if body.abs() <= STROKE || pin { 1.0 } else { 0.0 }
    });
    cv.shape(x0, x0 + 18.0, pen.tint(c), 1.0, |x, y| if rbox(x, y, cx, 18.0, 3.4, 12.4, 1.0) < 0.0 && y >= 30.4 - v * 24.8 { 1.0 } else { 0.0 });
}

/// A ring with the used part filled, clockwise from the top.
fn pie(cv: &mut Canvas, x0: f32, v: f64, c: Rgb, pen: Pen) {
    let v = (v / 100.0).clamp(0.0, 1.0) as f32;
    let (cx, cy, r) = (x0 + 12.0, 18.0f32, 11.0f32);
    cv.shape(x0, x0 + 24.0, pen.ink, 1.0, |x, y| if ((x - cx).hypot(y - cy) - r).abs() <= STROKE { 1.0 } else { 0.0 });
    cv.shape(x0, x0 + 24.0, pen.tint(c), 1.0, |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        // 0 at the top, growing clockwise.
        let a = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
        if dx.hypot(dy) < r - 2.3 && a <= v { 1.0 } else { 0.0 }
    });
}

/// Two pills one over the other, filled from the left, green, orange or red by their own level:
/// above the 5-hour session, below the week.
fn claude_pills(cv: &mut Canvas, x0: f32, session: Option<f64>, week: Option<f64>, pen: Pen) {
    for (v, top) in [(session, 7.0f32), (week, 20.0f32)] {
        let cy = top + 4.5;
        cv.shape(x0, x0 + 32.0, pen.ink, 1.0, |x, y| if rbox(x, y, x0 + 16.0, cy, 15.0, 4.5, 4.5).abs() <= STROKE { 1.0 } else { 0.0 });
        let Some(v) = v else { continue };
        let f = (v / 100.0).clamp(0.0, 1.0) as f32;
        if f <= 0.005 {
            continue;
        }
        let fw = (26.0 * f).max(5.0);
        let c = pen.tint(level_color(f as f64));
        cv.shape(x0, x0 + 32.0, c, 1.0, |x, y| if rbox(x, y, x0 + 3.0 + fw / 2.0, cy, fw / 2.0, 2.5, 2.5) < 0.0 { 1.0 } else { 0.0 });
    }
}

fn battery(cv: &mut Canvas, x0: f32, v: f64, charging: bool, c: Rgb, pen: Pen) {
    let v = (v / 100.0).clamp(0.0, 1.0) as f32;
    cv.shape(x0, x0 + 34.0, pen.ink, 1.0, |x, y| {
        let body = rbox(x, y, x0 + 15.0, 18.0, 14.0, 8.5, 3.5);
        if body.abs() <= STROKE || (body > 0.9 && rbox(x, y, x0 + 31.5, 18.0, 1.6, 3.5, 1.2) < 0.0) { 1.0 } else { 0.0 }
    });
    cv.shape(x0, x0 + 34.0, pen.tint(c), 1.0, |x, y| if (x0 + 4.0..=x0 + 4.0 + v * 22.0).contains(&x) && (12.5..=23.5).contains(&y) { 1.0 } else { 0.0 });
    if charging {
        let b = [(x0 + 17.0, 10.0), (x0 + 9.5, 19.5), (x0 + 15.0, 19.5), (x0 + 13.0, 26.0), (x0 + 20.5, 16.5), (x0 + 15.0, 16.5)];
        // A bolt in the ink, with a clear edge so it reads on the fill.
        cv.erase(x0, x0 + 34.0, |x, y| if [(0.0, 0.0), (1.3, 0.0), (-1.3, 0.0), (0.0, 1.3), (0.0, -1.3)].iter().any(|(dx, dy)| in_poly(x + dx, y + dy, &b)) { 1.0 } else { 0.0 });
        cv.shape(x0, x0 + 34.0, pen.ink, 1.0, |x, y| if in_poly(x, y, &b) { 1.0 } else { 0.0 });
    }
}

/// A number and its unit, drawn smaller: `23` `%`, `212` `GB`, `1,2` `M`.
type Value = (String, &'static str);

/// What a widget writes: a label over its value, or upload over download.
enum Text {
    /// `widest`: the widest number it can show, so the width doesn't change with the value.
    Stack { label: &'static str, value: Value, widest: &'static [Value2] },
    Rates(Value, Value),
}

type Value2 = (&'static str, &'static str);

/// `1,2` `M`, `80` `K`: a rate in bytes per second, in at most three digits.
fn rate_value(bps: f64) -> Value {
    let s = rate_short(bps);
    let s = s.trim_start_matches('\u{2007}');
    let unit = match s.chars().last() {
        Some('M') => "M",
        Some('G') => "G",
        _ => "K",
    };
    (s[..s.len() - 1].to_string(), unit)
}

fn widget_text(w: &Widget, s: &Sample) -> Option<Text> {
    const PCT: &[Value2] = &[("100", "%")];
    let pct = |v: f64| (format!("{:.0}", v.clamp(0.0, 100.0)), "%");
    Some(match w.kind {
        Kind::Cpu => Text::Stack { label: "CPU", value: pct(s.cpu as f64), widest: PCT },
        Kind::Mem => Text::Stack { label: "RAM", value: pct(s.mem_pct()), widest: PCT },
        Kind::Net => Text::Rates(rate_value(s.net_tx), rate_value(s.net_rx)),
        Kind::Disk => {
            let free = s.main_volume().map(|v| disk_size(v.avail)).unwrap_or_else(|| "– GB".into());
            let (n, u) = free.split_once(' ').unwrap_or((&free, ""));
            // `212` `G` like the rates: the menu has the full size.
            let unit = ["B", "K", "M", "G", "T"].into_iter().find(|x| u.starts_with(x)).unwrap_or("");
            Text::Stack { label: "DISCO", value: (n.to_string(), unit), widest: &[("888", "G"), ("8,8", "T")] }
        }
        Kind::Bat => Text::Stack { label: "BATT", value: pct(s.battery.as_ref()?.pct as f64), widest: PCT },
        Kind::Claude => Text::Stack { label: claude_label(), value: level(Kind::Claude, s).map(pct).unwrap_or(("–".into(), "")), widest: PCT },
    })
}

/// «CLAUDE», or how many Claude Code sessions wait for a permission («2 ATTESA»).
fn claude_label() -> &'static str {
    const WAITING: [&str; 9] = ["CLAUDE", "1 ATTESA", "2 ATTESA", "3 ATTESA", "4 ATTESA", "5 ATTESA", "6 ATTESA", "7 ATTESA", "8 ATTESA"];
    WAITING.get(crate::claude_sessions::waiting_permission()).copied().unwrap_or("9+ ATTESA")
}

fn value_width(f: &FontVec, n: &str, u: &str, size: f32) -> f32 {
    text_width(f, n, size) + text_width(f, u, UNIT)
}

/// Which parts of the text a widget shows.
#[derive(Clone, Copy)]
struct Parts {
    name: bool,
    value: bool,
}

/// Width of the triangles before the rates.
const ARROWS: f32 = 8.0;
/// A name alone, a little bigger than over a value.
const NAME: f32 = 15.0;

fn text_block_width(f: &FontVec, t: &Text, p: Parts) -> f32 {
    let widest = |w: &[Value2], size: f32| w.iter().map(|(n, u)| value_width(f, n, u, size)).fold(0.0, f32::max);
    match t {
        Text::Stack { label, widest: w, .. } => match (p.name, p.value) {
            (true, true) => widest(w, VALUE).max(text_width(f, label, LABEL)),
            (false, true) => widest(w, VALUE),
            _ => text_width(f, label, NAME),
        },
        Text::Rates(..) => {
            let nums = if p.value { widest(&[("888", "K"), ("8,8", "M")], RATE) } else { 0.0 };
            if p.name { ARROWS + nums } else { nums }
        }
    }
}

/// `n` then its unit, smaller, ending at `right`.
fn draw_value(cv: &mut Canvas, f: &FontVec, (n, u): &Value, size: f32, right: f32, base: f32, c: Rgb) {
    let x = right - value_width(f, n, u, size);
    cv.text(f, n, size, (x, base), c, 1.0);
    cv.text(f, u, UNIT, (x + text_width(f, n, size), base), c, 1.0);
}

/// `t` in the block from `x`, `width` wide.
fn draw_text(cv: &mut Canvas, f: &FontVec, (x, width): (f32, f32), t: &Text, p: Parts, pen: Pen, red: bool) {
    let vc = if red && pen.colored { pen.tint(RED) } else { pen.ink };
    match t {
        Text::Stack { label, value, .. } => match (p.name, p.value) {
            (true, true) => {
                // Centered over the value.
                cv.text(f, label, LABEL, (x + (width - text_width(f, label, LABEL)) / 2.0, 12.0), pen.ink, 1.0);
                draw_value(cv, f, value, VALUE, x + width, 32.5, vc);
            }
            // One line, centered on the height.
            (false, true) => draw_value(cv, f, value, VALUE, x + width, 24.5, vc),
            _ => cv.text(f, label, NAME, (x + (width - text_width(f, label, NAME)) / 2.0, 23.5), pen.ink, 1.0),
        },
        Text::Rates(up, down) => {
            // ▲ upload over ▼ download, the values right-aligned.
            if p.name {
                let (up_c, down_c) = (pen.tint(RED), pen.tint(BLUE));
                cv.shape(x, x + 7.0, up_c, 1.0, |px, py| if in_poly(px, py, &[(x + 0.5, 14.0), (x + 6.5, 14.0), (x + 3.5, 8.5)]) { 1.0 } else { 0.0 });
                cv.shape(x, x + 7.0, down_c, 1.0, |px, py| if in_poly(px, py, &[(x + 0.5, 25.5), (x + 6.5, 25.5), (x + 3.5, 31.0)]) { 1.0 } else { 0.0 });
            }
            if p.value {
                draw_value(cv, f, up, RATE, x + width, 15.0, pen.ink);
                draw_value(cv, f, down, RATE, x + width, 32.5, pen.ink);
            }
        }
    }
}

/// The image of a widget (None without graph and without a font: then only the title shows).
pub fn icon(w: &Widget, s: &Sample, hist: &History, look: Look) -> Option<Icon> {
    let font = font();
    // Claude Code sessions waiting for a permission: the label says so even when the name is off.
    let waiting = w.kind == Kind::Claude && crate::claude_sessions::waiting_permission() > 0;
    let parts = Parts { name: w.name || waiting, value: w.value };
    let text = if parts.name || w.value { font.zip(widget_text(w, s)) } else { None };
    let graph = w.graph;
    if !graph && text.is_none() {
        return None;
    }
    let red = alarm(w, s);
    // Without colors the image is a template, except over the threshold: all red then.
    let (pen, template) = match look.colors {
        Some(dark) => (Pen { ink: if dark { WHITE } else { BLACK }, colored: true }, false),
        None if red => (Pen { ink: RED, colored: false }, false),
        None => (Pen { ink: BLACK, colored: false }, true),
    };
    let gw = if graph { graph_width(w.kind) } else { 0.0 };
    let tw = text.as_ref().map(|(f, t)| text_block_width(f, t, parts)).unwrap_or(0.0);
    let gap = if graph && text.is_some() { GAP } else { 0.0 };
    let mut cv = Canvas::new((gw + gap + tw).ceil() as u32 + 2);
    let x = 1.0;
    if graph {
        match w.kind {
            Kind::Cpu => history(&mut cv, x, &hist.cpu, pen),
            Kind::Mem => {
                let c = match s.mem_pressure {
                    Some(4) => RED,
                    Some(2) => ORANGE,
                    Some(_) => GREEN,
                    None => level_color(s.mem_pct() / 100.0),
                };
                chip(&mut cv, x, s.mem_pct(), if red { RED } else { c }, pen)
            }
            Kind::Net => net_arrows(&mut cv, x, s.net_rx, s.net_tx, pen, s.net_grade),
            Kind::Disk => pie(&mut cv, x, level(Kind::Disk, s).unwrap_or(0.0), if red { RED } else { BLUE }, pen),
            Kind::Bat => {
                let b = s.battery.as_ref();
                let v = b.map(|b| b.pct as f64).unwrap_or(0.0);
                let c = if red { RED } else if v <= 35.0 && !b.is_some_and(|b| b.on_ac) { ORANGE } else { GREEN };
                battery(&mut cv, x, v, b.is_some_and(|b| b.charging()), c, pen)
            }
            Kind::Claude => {
                use crate::claudeusage::WindowKind;
                let c = s.claude.as_ref();
                let p = |k| c.and_then(|c| c.window(k)).map(|w| w.pct);
                claude_pills(&mut cv, x, p(WindowKind::Session), p(WindowKind::Week), pen)
            }
        }
    }
    if let Some((f, t)) = &text {
        draw_text(&mut cv, f, (x + gw + gap, tw), t, parts, pen, red);
    }
    Some(cv.finish(template))
}

#[derive(Default, Clone)]
pub struct History {
    cpu: VecDeque<f64>,
}

impl History {
    const LEN: usize = COLS;
    fn push(&mut self, s: &Sample) {
        self.cpu.push_back(s.cpu as f64 / 100.0);
        while self.cpu.len() > Self::LEN {
            self.cpu.pop_front();
        }
    }
}

// ---------- the trays ----------

enum Msg {
    Settings(MenubarSettings),
    Wake,
}

static TX: OnceLock<Sender<Msg>> = OnceLock::new();

/// Something changed outside (the screen was unlocked): sample now.
pub fn wake() {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Msg::Wake);
    }
}

struct Live {
    kind: Kind,
    tray: TrayIcon,
    title: Option<String>,
    /// Pixels and template, to set the image only when it changed.
    icon: Option<(Vec<u8>, bool)>,
}

fn tray_id(k: Kind) -> String {
    format!("mb:{}", k.id())
}

fn create(app: &AppHandle, w: &Widget, s: &Sample, hist: &History, look: Look) -> tauri::Result<Live> {
    let kind = w.kind;
    let mut b = TrayIconBuilder::with_id(tray_id(kind)).show_menu_on_left_click(false).tooltip(format!("Skipper — {}", kind.label())).on_tray_icon_event(move |tray, ev| {
        // Either button: the panel, as a menu would open.
        if let TrayIconEvent::Click { rect, button_state: MouseButtonState::Up, .. } = ev {
            crate::menubar_panel::clicked(tray.app_handle(), kind, &rect);
        }
    });
    let ic = icon(w, s, hist, look);
    if let Some(ic) = &ic {
        b = b.icon(tauri::image::Image::new_owned(ic.rgba.clone(), ic.w, H)).icon_as_template(ic.template);
    }
    let t = title(w, s);
    if let Some(t) = &t {
        b = b.title(t);
    }
    let tray = b.build(app)?;
    let mut live = Live { kind, tray, title: t, icon: ic.map(|i| (i.rgba, i.template)) };
    if look.per_bar {
        live.icon = None;
        update(&mut live, w, s, hist, look);
    }
    Ok(live)
}

fn update(live: &mut Live, w: &Widget, s: &Sample, hist: &History, look: Look) {
    let t = title(w, s);
    if t != live.title {
        let _ = live.tray.set_title(t.as_deref());
        live.title = t;
    }
    if look.per_bar {
        // Both inks: the key is both images, set again only when one changed.
        let light = icon(w, s, hist, Look { colors: Some(false), per_bar: false });
        let dark = icon(w, s, hist, Look { colors: Some(true), per_bar: false });
        let key = light.as_ref().zip(dark.as_ref()).map(|(l, d)| ([l.rgba.as_slice(), d.rgba.as_slice()].concat(), l.template || d.template));
        if key != live.icon {
            match (light, dark) {
                (Some(l), Some(d)) if !l.template && !d.template => {
                    // The plain image first (tray-icon sizes the item on it), then the one per bar.
                    let _ = live.tray.set_icon_with_as_template(Some(tauri::image::Image::new_owned(l.rgba.clone(), l.w, H)), false);
                    set_per_bar(&live.tray, &l, &d);
                }
                (Some(l), _) => {
                    let _ = live.tray.set_icon_with_as_template(Some(tauri::image::Image::new_owned(l.rgba, l.w, H)), l.template);
                }
                _ => {
                    let _ = live.tray.set_icon(None);
                }
            }
            live.icon = key;
        }
        return;
    }
    let ic = icon(w, s, hist, look);
    let key = ic.as_ref().map(|i| (i.rgba.clone(), i.template));
    if key != live.icon {
        if let Some(ic) = ic {
            // Both at once: one after the other makes the item flicker.
            let _ = live.tray.set_icon_with_as_template(Some(tauri::image::Image::new_owned(ic.rgba, ic.w, H)), ic.template);
        } else {
            let _ = live.tray.set_icon(None);
        }
        live.icon = key;
    }
}

/// The image of an item when the screens' bars differ: an NSImage drawn at each use, so each bar
/// (one window per item and screen) draws the version with its ink: black text on a light bar,
/// white on a dark one. Colors stay, unlike a template image.
#[cfg(target_os = "macos")]
fn set_per_bar(tray: &TrayIcon, light: &Icon, dark: &Icon) {
    let (Some(lp), Some(dp)) = (png_of(light), png_of(dark)) else { return };
    let w = light.w;
    let _ = tray.with_inner_tray_icon(move |t| {
        use objc2::runtime::Bool;
        use objc2::{AllocAnyThread, MainThreadMarker};
        use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSImage};
        use objc2_foundation::{NSArray, NSData, NSRect, NSSize};
        let Some(mtm) = MainThreadMarker::new() else { return };
        let (Some(l), Some(d)) = (NSImage::initWithData(NSImage::alloc(), &NSData::from_vec(lp)), NSImage::initWithData(NSImage::alloc(), &NSData::from_vec(dp))) else { return };
        // As tray-icon sizes it: 18 points high.
        let size = NSSize::new(w as f64 * 18.0 / H as f64, 18.0);
        l.setSize(size);
        d.setSize(size);
        let handler = block2::RcBlock::new(move |rect: NSRect| -> Bool {
            let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
            let dark_bar = NSAppearance::currentDrawingAppearance().bestMatchFromAppearancesWithNames(&names).is_some_and(|b| &*b == unsafe { NSAppearanceNameDarkAqua });
            if dark_bar { d.drawInRect(rect) } else { l.drawInRect(rect) }
            Bool::YES
        });
        let img = NSImage::imageWithSize_flipped_drawingHandler(size, false, &handler);
        img.setTemplate(false);
        if let Some(item) = t.ns_status_item()
            && let Some(button) = item.button(mtm)
        {
            button.setImage(Some(&img));
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn set_per_bar(_tray: &TrayIcon, _light: &Icon, _dark: &Icon) {}

/// The icon as PNG, for NSImage.
#[cfg(target_os = "macos")]
fn png_of(ic: &Icon) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, ic.w, H);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&ic.rgba).ok()?;
    }
    Some(out)
}

/// The widgets to show now: on, and with something to show (no battery on a Mac mini).
fn visible(settings: &MenubarSettings, s: &Sample) -> Vec<Widget> {
    settings.widgets.iter().filter(|w| w.enabled && (w.kind != Kind::Bat || s.battery.is_some())).cloned().collect()
}

/// The live trays and the widgets they were made for. Touched only on the main thread: on macOS a
/// tray is an `Rc` that removes its status item when dropped, so creating, updating and dropping
/// all happen there.
struct Bar {
    live: Vec<Live>,
    /// The widgets asked for, created or not: a failed one is not retried at every sample.
    kinds: Vec<Kind>,
    /// What is shown, to draw it again when the menu bar turns light or dark.
    last: Option<(Sample, History, MenubarSettings)>,
    look: Look,
}

static BAR: Mutex<Bar> = Mutex::new(Bar { live: Vec::new(), kinds: Vec::new(), last: None, look: Look { colors: None, per_bar: false } });
/// Widgets that could not be created, for Impostazioni.
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Colors are on but the menu bar's appearance could not be read: black and white.
static NO_COLORS: AtomicBool = AtomicBool::new(false);
/// Position and size of each widget, refreshed at each sample.
static PLACED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn placed() -> Vec<String> {
    PLACED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn describe(kind: Kind, r: Option<tauri::Rect>) -> String {
    let Some(r) = r else { return format!("{}: posizione non disponibile", kind.label()) };
    let (x, y) = match r.position {
        tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
        tauri::Position::Logical(p) => (p.x, p.y),
    };
    let w = match r.size {
        tauri::Size::Physical(s) => s.width as f64,
        tauri::Size::Logical(s) => s.width,
    };
    format!("{}: x {x:.0}, y {y:.0}, largo {w:.0}", kind.label())
}

fn problems() -> Vec<String> {
    let mut out = FAILED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if NO_COLORS.load(Ordering::Relaxed) {
        out.push("Colori non disponibili: non riesco a leggere se la barra dei menu è chiara o scura, i widget restano in bianco e nero. Scegli «Barra chiara» o «Barra scura».".into());
    }
    out
}

fn remove_all(app: &AppHandle, trays: &mut Vec<Live>) {
    for l in trays.drain(..) {
        let _ = app.remove_tray_by_id(tray_id(l.kind).as_str());
    }
}

/// The menu bars, as macOS shows them: every screen has its own, light or dark by what is under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Bars {
    /// All dark (true) or all light.
    Same(bool),
    /// One light and one dark: a colored image would be unreadable on one of them.
    Mixed,
    /// Not readable.
    Unknown,
}

/// How to paint for these bars, and whether the bar could not be read (black and white then).
fn look_for(bars: Bars) -> (Look, bool) {
    match bars {
        Bars::Same(dark) => (Look { colors: Some(dark), per_bar: false }, false),
        // In color with both inks: each bar gets its own (see `set_per_bar`).
        Bars::Mixed => (Look { colors: Some(false), per_bar: true }, false),
        Bars::Unknown => (Look { colors: None, per_bar: false }, true),
    }
}

/// The appearance of every menu bar (one status bar window per item and screen). On the main thread.
#[cfg(target_os = "macos")]
fn bars() -> Bars {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
    use objc2_foundation::{NSArray, NSString, NSUserDefaults};
    let Some(mtm) = MainThreadMarker::new() else { return Bars::Unknown };
    let app = NSApplication::sharedApplication(mtm);
    if app.appearance().is_some() {
        // Skipper's theme is forced (light or dark rather than «Sistema»): its windows, perhaps
        // the status items' too, follow it and not the bar, which follows the system's mode.
        let style = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle"));
        return Bars::Same(style.is_some_and(|s| s.to_string() == "Dark"));
    }
    // The windows of the status items, Skipper's own icon included: with two screens, each item
    // has a window on each bar.
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    let mut seen: Option<bool> = None;
    for w in app.windows().iter() {
        if w.class().name().to_bytes() != b"NSStatusBarWindow" {
            continue;
        }
        let Some(best) = w.effectiveAppearance().bestMatchFromAppearancesWithNames(&names) else { continue };
        let dark = &*best == unsafe { NSAppearanceNameDarkAqua };
        match seen {
            Some(d) if d != dark => return Bars::Mixed,
            _ => seen = Some(dark),
        }
    }
    seen.map_or(Bars::Unknown, Bars::Same)
}


#[cfg(not(target_os = "macos"))]
fn bars() -> Bars {
    Bars::Unknown
}

/// On the main thread: the trays follow the settings and show this sample.
fn show(app: &AppHandle, settings: &MenubarSettings, s: Option<(&Sample, &History)>) {
    let mut bar = BAR.lock().unwrap_or_else(|e| e.into_inner());
    let Some((s, hist)) = s else {
        remove_all(app, &mut bar.live);
        bar.kinds.clear();
        bar.last = None;
        NO_COLORS.store(false, Ordering::Relaxed);
        PLACED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return;
    };
    let want = visible(settings, s);
    let (look, unknown) = match settings.palette {
        Palette::Auto => look_for(bars()),
        Palette::Light => (Look { colors: Some(false), per_bar: false }, false),
        Palette::Dark => (Look { colors: Some(true), per_bar: false }, false),
        Palette::Off => (Look::default(), false),
    };
    bar.look = look;
    bar.last = Some((s.clone(), hist.clone(), settings.clone()));
    NO_COLORS.store(unknown && !bar.live.is_empty(), Ordering::Relaxed);
    let kinds: Vec<Kind> = want.iter().map(|w| w.kind).collect();
    if bar.kinds != kinds {
        remove_all(app, &mut bar.live);
        let mut failed = vec![];
        // macOS puts a new item to the left of the existing ones: created right to left.
        for w in want.iter().rev() {
            match create(app, w, s, hist, look) {
                Ok(l) => bar.live.insert(0, l),
                Err(e) => {
                    log::warn!("barra dei menu: {} non creato: {e}", w.kind.label());
                    failed.push(format!("{}: non creato ({e})", w.kind.label()));
                }
            }
        }
        *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = failed;
        bar.kinds = kinds;
    } else {
        for live in &mut bar.live {
            if let Some(w) = want.iter().find(|w| w.kind == live.kind) {
                update(live, w, s, hist, look);
            }
        }
    }
    // Here, on the main thread: `rect` from elsewhere would wait for it while it waits for BAR.
    *PLACED.lock().unwrap_or_else(|e| e.into_inner()) = bar.live.iter().map(|l| describe(l.kind, l.tray.rect().ok().flatten())).collect();
}

fn on_main(app: &AppHandle, settings: &MenubarSettings, s: Option<(Sample, History)>) {
    // Elsewhere the thread runs only for the panels (Impostazioni → Barra dei menu, «Prova»).
    if !available() {
        return;
    }
    let (a, st) = (app.clone(), settings.clone());
    let _ = app.run_on_main_thread(move || show(&a, &st, s.as_ref().map(|(s, h)| (s, h))));
}

/// On the main thread: the menu bar turned light or dark (it follows what is under it, so it
/// changes switching window or page): the widgets are drawn again with the last numbers.
fn recolor(app: &AppHandle) {
    let bar = BAR.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, _, st)) = &bar.last else { return };
    if st.palette != Palette::Auto || look_for(bars()).0 == bar.look {
        return;
    }
    let Some((s, h, st)) = bar.last.clone() else { return };
    drop(bar);
    show(app, &st, Some((&s, &h)));
}

/// How often the menu bar's appearance is checked: it changes at once with the windows under it.
const RECOLOR: Duration = Duration::from_millis(300);

fn run(app: AppHandle, rx: mpsc::Receiver<Msg>, mut settings: MenubarSettings) {
    let Some(mut sampler) = Sampler::new() else {
        log::warn!("barra dei menu: lettura del sistema non disponibile");
        return;
    };
    // Read the font here rather than on the main thread at the first drawing.
    let _ = font();
    let mut hist = History::default();
    let mut last: Option<Sample> = None;
    // Two samples in a row at start, so the first rates and CPU numbers are real.
    let mut quick = true;
    // When the next sample is due; in between, with automatic colors, the bar's appearance is
    // checked every RECOLOR.
    let mut due = Instant::now() + Duration::from_millis(500);
    loop {
        let locked = crate::lockwatch::screen_locked();
        let watch = settings.any_on() && !locked && settings.palette == Palette::Auto && last.is_some();
        let left = due.saturating_duration_since(Instant::now());
        match rx.recv_timeout(if watch { left.min(RECOLOR) } else { left }) {
            Ok(Msg::Settings(s)) => {
                // Shown again at once with the last numbers: `show` recreates the trays when the
                // widgets on or their order changed, and updates the rest in place.
                let was_on = settings.any_on();
                settings = s;
                if !settings.any_on() {
                    on_main(&app, &settings, None);
                    due = Instant::now() + Duration::from_secs(3600);
                } else if !was_on {
                    quick = true;
                    due = Instant::now();
                } else if let Some(last) = &last {
                    on_main(&app, &settings, Some((last.clone(), hist.clone())));
                }
                continue;
            }
            Ok(Msg::Wake) => due = Instant::now(),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let now = Instant::now();
        if now < due {
            if watch {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || recolor(&a));
            }
            continue;
        }
        let panel = crate::menubar_panel::open_kind();
        if !settings.any_on() && panel.is_none() {
            due = now + Duration::from_secs(3600);
            continue;
        }
        if crate::lockwatch::screen_locked() {
            due = now + Duration::from_secs(10);
            continue;
        }
        let wants = settings.wants(panel);
        let mut s = sampler.sample(wants);
        s.net_grade = if settings.net_quality { crate::netquality::now() } else { None };
        if panel == Some(Kind::Claude) || settings.widget(Kind::Claude).is_some_and(|w| w.enabled) {
            s.claude = crate::claudeusage::now();
        }
        hist.push(&s);
        if quick {
            quick = false;
            due = now + Duration::from_millis(500);
            continue;
        }
        on_main(&app, &settings, Some((s.clone(), hist.clone())));
        crate::menubar_panel::record(&app, &s, wants);
        last = Some(s);
        // An open panel follows the numbers every second.
        due = now + Duration::from_secs(if panel.is_some() { 1 } else { settings.interval_s });
    }
}

/// Reads the settings and starts the sampling thread. Without a menu bar (not macOS) it samples
/// only for a panel opened from Impostazioni.
pub fn start(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings: MenubarSettings = tauri::async_runtime::block_on(state.store.get_setting(SETTINGS_KEY)).ok().flatten().unwrap_or_default();
    let settings = settings.normalized();
    crate::netquality::set_enabled(settings.net_quality);
    settings.configure_claude();
    let (tx, rx) = mpsc::channel();
    if TX.set(tx).is_err() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new().name("menubar".into()).spawn(move || run(app, rx, settings));
}

pub async fn get(store: &crate::store::Store) -> MenubarState {
    let settings: MenubarSettings = store.get_setting(SETTINGS_KEY).await.ok().flatten().unwrap_or_default();
    MenubarState { settings: settings.normalized(), available: available(), problems: problems(), placed: placed() }
}

pub async fn set(store: &crate::store::Store, settings: MenubarSettings) -> anyhow::Result<MenubarState> {
    let settings = settings.normalized();
    store.set_setting(SETTINGS_KEY, Some(&settings)).await?;
    crate::netquality::set_enabled(settings.net_quality);
    settings.configure_claude();
    if let Some(tx) = TX.get() {
        let _ = tx.send(Msg::Settings(settings.clone()));
    }
    Ok(MenubarState { settings, available: available(), problems: problems(), placed: placed() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysmon::{Battery, Iface, Volume};

    fn sample() -> Sample {
        Sample {
            cpu: 23.4,
            cores: 10,
            load: [2.1, 2.35, 2.4],
            mem_total: 16 << 30,
            mem_used: 11 << 30,
            mem_pressure: Some(1),
            swap_total: 2 << 30,
            swap_used: 1 << 29,
            net_rx: 1_234_000.0,
            net_tx: 80_000.0,
            ifaces: vec![Iface { name: "en0".into(), ipv4: vec!["192.168.1.20".into()] }, Iface { name: "utun4".into(), ipv4: vec!["100.92.3.4".into()] }],
            volumes: vec![Volume { name: "Macintosh HD".into(), mount: "/".into(), total: 494_000_000_000, avail: 212_000_000_000 }],
            top_cpu: vec![("Google Chrome".into(), 45.2)],
            top_mem: vec![("Google Chrome".into(), 3 << 30)],
            battery: Some(Battery { pct: 15, state: "discharging".into(), on_ac: false, remaining: Some("0:42".into()) }),
            ..Default::default()
        }
    }

    /// A widget on, as the old modes showed it.
    fn w(kind: Kind, mode: Mode) -> Widget {
        let (graph, name, value) = match mode {
            Mode::Both => (true, true, true),
            Mode::Value => (false, true, true),
            Mode::Graph => (true, false, false),
        };
        Widget { enabled: true, graph, name, value, ..Widget::new(kind) }
    }

    #[test]
    fn normalize_settings() {
        let s = MenubarSettings { widgets: vec![w(Kind::Net, Mode::Value), w(Kind::Net, Mode::Graph), Widget { enabled: true, threshold: Some(0), graph: false, name: false, value: false, ..Widget::new(Kind::Cpu) }], interval_s: 3, palette: Palette::Off, net_quality: false, public_ip: true }.normalized();
        assert_eq!(s.widgets.iter().map(|w| w.kind).collect::<Vec<_>>(), vec![Kind::Net, Kind::Cpu, Kind::Mem, Kind::Disk, Kind::Bat, Kind::Claude]);
        assert_eq!((s.widgets[0].graph, s.widgets[0].name, s.widgets[0].value), (false, true, true));
        // Nothing to show: the value.
        assert_eq!((s.widgets[1].graph, s.widgets[1].name, s.widgets[1].value), (false, false, true));
        assert_eq!(s.widgets[1].threshold, Some(1));
        assert_eq!(s.interval_s, 2);
        assert!(MenubarSettings::default().widgets.iter().all(|w| !w.enabled));
        // Old or partial JSON still loads.
        let s: MenubarSettings = serde_json::from_str(r#"{"widgets":[{"kind":"mem","enabled":true}]}"#).unwrap();
        let s = s.normalized();
        assert_eq!(s.widgets[0], Widget { enabled: true, threshold: None, ..Widget::new(Kind::Mem) });
        // The old «mode» becomes the three switches, and is not written back.
        let old: MenubarSettings = serde_json::from_str(r#"{"widgets":[{"kind":"cpu","enabled":true,"mode":"graph"}]}"#).unwrap();
        let old = old.normalized();
        assert_eq!((old.widgets[0].graph, old.widgets[0].name, old.widgets[0].value), (true, false, false));
        assert!(!serde_json::to_string(&old).unwrap().contains("mode"));
        assert_eq!(s.palette, Palette::Auto);
    }

    #[test]
    fn numbers() {
        assert_eq!(mem_size(11 << 30), "11 GB");
        assert_eq!(mem_size(3 << 29), "1,5 GB");
        assert_eq!(disk_size(212_000_000_000), "212 GB");
        assert_eq!(rate(1_234_000.0), "1,2 MB/s");
        assert_eq!(rate_short(80_000.0), "\u{2007}80K");
        assert_eq!(rate_short(1_234_000.0), "1,2M");
        assert_eq!(rate_short(23_000_000.0), "\u{2007}23M");
        assert_eq!(rate_short(0.0), "\u{2007}\u{2007}0K");
        assert_eq!(pct(5.0), "\u{2007}\u{2007}5%");
    }

    #[test]
    fn titles() {
        let s = sample();
        assert_eq!(title_text(&Widget { name: false, ..w(Kind::Cpu, Mode::Both) }, &s).unwrap(), "\u{2007}23%");
        assert_eq!(title_text(&w(Kind::Cpu, Mode::Value), &s).unwrap(), "CPU \u{2007}23%");
        assert_eq!(title_text(&w(Kind::Cpu, Mode::Graph), &s), None);
        assert_eq!(title_text(&w(Kind::Net, Mode::Both), &s).unwrap(), "↓1,2M ↑\u{2007}80K");
        assert_eq!(title_text(&w(Kind::Disk, Mode::Both), &s).unwrap(), "Disco 212GB");
        assert_eq!(title_text(&w(Kind::Bat, Mode::Both), &Sample { battery: None, ..s }), None);
    }

    #[test]
    fn alarms() {
        let s = sample();
        assert!(!alarm(&w(Kind::Cpu, Mode::Both), &s));
        assert!(alarm(&Widget { threshold: Some(20), ..w(Kind::Cpu, Mode::Both) }, &s));
        assert!(alarm(&w(Kind::Bat, Mode::Both), &s));
        let mut plugged = s.clone();
        plugged.battery.as_mut().unwrap().on_ac = true;
        assert!(!alarm(&w(Kind::Bat, Mode::Both), &plugged));
        assert!(!alarm(&Widget { threshold: None, ..w(Kind::Mem, Mode::Both) }, &s));
    }

    #[test]
    fn claude_widget() {
        use crate::claudeusage::{Snapshot, Status, Usage, Window, WindowKind};
        let win = |kind, pct| Window { kind, label: format!("{kind:?}"), pct, ..Default::default() };
        let snap = Snapshot { usage: Some(Usage { windows: vec![win(WindowKind::Session, 85.0), win(WindowKind::Week, 30.0)], ..Default::default() }), ..Default::default() };
        let s = Sample { claude: Some(snap.clone()), ..sample() };
        let cw = w(Kind::Claude, Mode::Both);
        assert_eq!(level(Kind::Claude, &s), Some(85.0));
        assert!(alarm(&cw, &s));
        assert!(!alarm(&Widget { threshold: None, ..cw.clone() }, &s));
        assert_eq!(title_text(&Widget { name: false, ..cw.clone() }, &s).unwrap(), "5h \u{2007}85% · 7g \u{2007}30%");
        // A serious outage: red even without a threshold.
        let down = Sample { claude: Some(Snapshot { status: Some(Status { indicator: "major".into(), ..Default::default() }), ..snap }), ..sample() };
        assert!(alarm(&Widget { threshold: None, ..cw.clone() }, &down));
        // No reading yet: outlines and a dash, no alarm.
        let none = sample();
        assert!(!alarm(&cw, &none));
        assert!(icon(&w(Kind::Claude, Mode::Value), &none, &hist(&none), DARK).is_some());
        let ic = icon(&w(Kind::Claude, Mode::Graph), &s, &hist(&s), DARK).unwrap();
        assert_eq!(ic.w, 34);
        let px = |x: u32, y: u32| &ic.rgba[((y * ic.w + x) * 4) as usize..][..4];
        assert_eq!(&px(1 + 24, 11)[..3], &shade(RED, true));
        assert_eq!(&px(1 + 6, 24)[..3], &shade(GREEN, true));
        assert_eq!(px(1 + 20, 24)[3], 0);
    }

    #[test]
    fn netbird_range() {
        assert!(is_netbird("100.64.0.1") && is_netbird("100.127.9.9"));
        assert!(!is_netbird("100.128.0.1") && !is_netbird("10.0.0.1"));
    }

    fn alpha(ic: &Icon, x: u32, y: u32) -> u8 {
        ic.rgba[((y * ic.w + x) * 4 + 3) as usize]
    }

    fn hist(s: &Sample) -> History {
        let mut h = History::default();
        for (i, v) in [0.0, 50.0, 70.0, 95.0, 100.0].into_iter().enumerate() {
            h.push(&Sample { cpu: v, net_rx: 400_000.0 * i as f64, net_tx: 90_000.0, ..s.clone() });
        }
        h
    }

    const TEMPLATE: Look = Look { colors: None, per_bar: false };
    const DARK: Look = Look { colors: Some(true), per_bar: false };

    #[test]
    fn slow_network_colors_the_widget() {
        use crate::netquality::Grade;
        let net = w(Kind::Net, Mode::Graph);
        let s = sample();
        let h = hist(&s);
        let calm = icon(&net, &s, &h, DARK).unwrap();
        let yellow = Sample { net_grade: Some(Grade::Yellow), ..s.clone() };
        let red = Sample { net_grade: Some(Grade::Red), ..s.clone() };
        assert!(!alarm(&net, &yellow) && alarm(&net, &red) && !alarm(&net, &s));
        // Both arrows change color: not the same image.
        assert_ne!(icon(&net, &yellow, &h, DARK).unwrap().rgba, calm.rgba);
        assert_ne!(icon(&net, &red, &h, DARK).unwrap().rgba, calm.rgba);
        // Black and white: red only when slow, a template otherwise.
        assert!(icon(&net, &s, &h, TEMPLATE).unwrap().template);
        assert!(!icon(&net, &red, &h, TEMPLATE).unwrap().template);
    }

    #[test]
    fn graphs() {
        let s = sample();
        let h = hist(&s);
        let ic = icon(&w(Kind::Cpu, Mode::Graph), &s, &h, TEMPLATE).unwrap();
        assert_eq!((ic.w, ic.rgba.len(), ic.template), (22, (22 * H * 4) as usize, true));
        // Newest bar (100%) full, the one at 0% empty at mid height, before the history: nothing.
        let col = |i: u32| 1 + 2 + 2 * i;
        assert!(alpha(&ic, col(7), 18) > 200);
        assert_eq!(alpha(&ic, col(3), 18), 0);
        assert_eq!(alpha(&ic, col(2), 18), 0);
        assert_eq!(&ic.rgba[((18 * ic.w + col(7)) * 4) as usize..][..3], &BLACK);
        // In color: the bars by level, the text white on a dark bar.
        let ic = icon(&w(Kind::Cpu, Mode::Graph), &s, &h, DARK).unwrap();
        assert!(!ic.template);
        assert_eq!(&ic.rgba[((30 * ic.w + col(7)) * 4) as usize..][..3], &shade(RED, true));
        assert_eq!(&ic.rgba[((30 * ic.w + col(4)) * 4) as usize..][..3], &shade(GREEN, true));
        // Deeper on a light bar.
        let light = icon(&w(Kind::Cpu, Mode::Graph), &s, &h, Look { colors: Some(false), per_bar: false }).unwrap();
        assert_eq!(&light.rgba[((30 * light.w + col(4)) * 4) as usize..][..3], &shade(GREEN, false));
        // Over the threshold without colors: all red, not a template.
        let red = icon(&w(Kind::Bat, Mode::Graph), &s, &h, TEMPLATE).unwrap();
        assert!(!red.template && red.rgba.chunks(4).filter(|p| p[3] > 0).all(|p| p[..3] == RED));
        for k in Kind::ALL {
            let ic = icon(&w(k, Mode::Graph), &s, &h, TEMPLATE).unwrap();
            assert_eq!(ic.rgba.len(), (ic.w * H * 4) as usize);
            assert!(ic.rgba.chunks(4).any(|p| p[3] > 0));
        }
        // Network: arrows outlined when still, filled while data moves.
        let still = Sample { net_rx: 0.0, net_tx: 0.0, ..s.clone() };
        let a = icon(&w(Kind::Net, Mode::Graph), &still, &h, TEMPLATE).unwrap();
        assert_eq!(alpha(&a, 1 + 5, 24), 0);
        assert!(alpha(&a, 1 + 3, 24) > 150);
        let a = icon(&w(Kind::Net, Mode::Graph), &s, &h, DARK).unwrap();
        let (r, b) = (shade(RED, true), shade(BLUE, true));
        assert_eq!(&a.rgba[((24 * a.w + 1 + 5) * 4) as usize..][..4], &[r[0], r[1], r[2], 255]);
        assert_eq!(&a.rgba[((12 * a.w + 1 + 12 + 5) * 4) as usize..][..4], &[b[0], b[1], b[2], 255]);
        // Pie: full at 12 o'clock + a bit for 57% used, empty at 9 o'clock.
        let ic = icon(&w(Kind::Disk, Mode::Graph), &s, &h, TEMPLATE).unwrap();
        assert!(alpha(&ic, 15, 11) > 200);
        assert_eq!(alpha(&ic, 8, 18), 0);
    }

    /// With text in the image, each widget is narrower than graph + title used to be (about 50
    /// points: 18 for the graph, the title in the 13-point menu font and the spacing): at most 38,
    /// with DejaVu; San Francisco on the Mac is narrower.
    #[test]
    fn compact_widths() {
        if font().is_none() {
            return;
        }
        let s = sample();
        let h = hist(&s);
        for k in Kind::ALL {
            let both = icon(&w(k, Mode::Both), &s, &h, DARK).unwrap();
            let value = icon(&w(k, Mode::Value), &s, &h, DARK).unwrap();
            // The battery is as wide as the system's own with the percentage.
            assert!(both.w <= match k { Kind::Bat => 86, Kind::Claude => 92, _ => 76 }, "{k:?} {}", both.w);
            assert!(value.w < both.w, "{k:?}");
            // The width depends on the widest value, not this one: it doesn't jump.
            let other = Sample { cpu: 100.0, net_rx: 9_000_000.0, mem_used: s.mem_total, ..s.clone() };
            assert_eq!(icon(&w(k, Mode::Both), &other, &h, DARK).unwrap().w, both.w, "{k:?}");
        }
        assert_eq!(title(&w(Kind::Cpu, Mode::Both), &s), None);
        // Each part can go: name only, value only, graph and name.
        let cpu = |g, n, v| icon(&Widget { graph: g, name: n, value: v, ..w(Kind::Cpu, Mode::Both) }, &s, &h, DARK).unwrap().w;
        assert!(cpu(false, false, true) <= cpu(false, true, true));
        assert!(cpu(false, true, false) < cpu(true, true, false));
        assert!(cpu(true, false, true) <= cpu(true, true, true));
    }

    /// The text is in the full ink: greys don't read on a tinted menu bar.
    #[test]
    fn no_greys() {
        if font().is_none() {
            return;
        }
        let s = sample();
        let h = hist(&s);
        let ic = icon(&w(Kind::Cpu, Mode::Value), &s, &h, DARK).unwrap();
        // The name «CPU» on the first line, the value on the second: both reach full white.
        let max = |y0: u32, y1: u32| (y0..y1).flat_map(|y| (0..ic.w).map(move |x| (x, y))).map(|(x, y)| alpha(&ic, x, y)).max().unwrap();
        assert!(max(2, 13) >= 250);
        assert!(max(19, 34) >= 250);
    }

    #[test]
    fn mixed_bars_keep_colors() {
        // Two screens, one light and one dark bar: in color, one version per bar.
        assert_eq!(look_for(Bars::Mixed), (Look { colors: Some(false), per_bar: true }, false));
        assert_eq!(look_for(Bars::Same(true)), (Look { colors: Some(true), per_bar: false }, false));
        assert_eq!(look_for(Bars::Unknown), (Look { colors: None, per_bar: false }, true));
    }

    /// `MENUBAR_DUMP=dir cargo test dump_icons` writes every widget as raw RGBA on a light and a dark
    /// bar, to look at them.
    #[test]
    fn dump_icons() {
        let Ok(dir) = std::env::var("MENUBAR_DUMP") else { return };
        let mut s = sample();
        s.battery.as_mut().unwrap().state = "charging".into();
        s.battery.as_mut().unwrap().pct = 64;
        let h = hist(&s);
        for (name, look, bg) in [("light", Look { colors: Some(false), per_bar: false }, [214u8, 232, 250]), ("dark", DARK, [40, 40, 46]), ("tmpl", TEMPLATE, [214, 232, 250]), ("blue", DARK, [110, 160, 210]), ("slate", DARK, [88, 104, 130])] {
            let mut row: Vec<Icon> = vec![];
            for mode in [Mode::Both, Mode::Value, Mode::Graph] {
                for k in Kind::ALL {
                    row.push(icon(&w(k, mode), &s, &h, look).unwrap());
                }
            }
            let total: u32 = row.iter().map(|i| i.w + 12).sum();
            let mut out = vec![0u8; (total * H * 3) as usize];
            let mut x0 = 0;
            for ic in &row {
                for y in 0..H {
                    for x in 0..ic.w + 12 {
                        let o = ((y * total + x0 + x) * 3) as usize;
                        let mut c = bg.map(|v| v as f32);
                        if x < ic.w {
                            let p = &ic.rgba[((y * ic.w + x) * 4) as usize..][..4];
                            let a = p[3] as f32 / 255.0;
                            for i in 0..3 {
                                c[i] = p[i] as f32 * a + c[i] * (1.0 - a);
                            }
                        }
                        out[o..o + 3].copy_from_slice(&c.map(|v| v as u8));
                    }
                }
                x0 += ic.w + 12;
            }
            std::fs::write(format!("{dir}/{name}-{total}x{H}.rgb"), out).unwrap();
        }
    }
}
