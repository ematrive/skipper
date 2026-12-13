//! The «Claude» menu bar widget: the limits of the Claude subscription, read from Claude Code's
//! own `/usage` (`claude -p /usage`, no request to the model, Claude Code uses and renews its
//! login itself: Skipper never touches the token), the plan from `claude auth status`, and the
//! state of Anthropic's services from status.claude.com. A thread of its own reads them every few
//! minutes while the widget is on (every minute with its panel open); the sampling thread of the
//! widgets (`menubar`) copies the last reading in each sample.
//!
//! `/usage` is text for people, not a stable format: it is read line by line, what is not
//! recognized is skipped, and when no limit is found the panel shows the text as it is.
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use regex::Regex;
use serde::Serialize;
use tauri::{AppHandle, Manager};

const USAGE_EVERY: Duration = Duration::from_secs(300);
const USAGE_EVERY_OPEN: Duration = Duration::from_secs(60);
const STATUS_EVERY: Duration = Duration::from_secs(300);
const STATUS_EVERY_OPEN: Duration = Duration::from_secs(120);
const ACCOUNT_EVERY: Duration = Duration::from_secs(3600);
/// Claude Code missing or not logged in: tried again less often.
const RETRY_FAULT: Duration = Duration::from_secs(900);
const TIMEOUT: Duration = Duration::from_secs(30);
const STATUS_URL: &str = "https://status.claude.com/api/v2/summary.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WindowKind {
    /// The 5-hour session.
    Session,
    /// The week, all models.
    Week,
    /// The week of one model.
    Model,
    #[default]
    Other,
}

/// One limit: «Current session: 12% used · resets Nov 20, 6:20pm (Europe/Rome)».
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub kind: WindowKind,
    /// As Claude Code writes it.
    pub label: String,
    /// The model, for a model's week.
    pub model: Option<String>,
    pub pct: f64,
    /// When it starts again, as Claude Code writes it.
    pub resets: Option<String>,
    /// The same in Unix milliseconds, when it could be read.
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tip {
    pub pct: u32,
    pub text: String,
}

/// «Last 24h · 1324 requests · 9 sessions» and what follows it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Period {
    /// `24h`, `7d`.
    pub span: String,
    pub requests: Option<u64>,
    pub sessions: Option<u64>,
    pub tips: Vec<Tip>,
    /// «Top skills: /run 1%» → («skills», «/run 1%»).
    pub top: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub windows: Vec<Window>,
    pub activity: Vec<Period>,
    /// The first line («You are currently using your subscription…»).
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub logged_in: bool,
    pub auth_method: Option<String>,
    /// `pro`, `max`, `team`, `enterprise`.
    pub plan: Option<String>,
    pub org: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    pub name: String,
    pub impact: String,
    pub status: String,
    pub url: Option<String>,
}

/// status.claude.com.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// `none`, `minor`, `major`, `critical`.
    pub indicator: String,
    pub description: String,
    /// Only those not `operational`.
    pub components: Vec<Component>,
    pub incidents: Vec<Incident>,
}

impl Status {
    pub fn serious(&self) -> bool {
        matches!(self.indicator.as_str(), "major" | "critical")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fault {
    /// `missing` (Claude Code not found), `login` (not logged in), `format` (`/usage` changed),
    /// `failed`.
    pub code: &'static str,
    pub message: String,
}

/// What the widget and its panel show.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub usage: Option<Usage>,
    /// When `usage` was read (Unix ms).
    pub fetched: Option<i64>,
    pub fault: Option<Fault>,
    /// The text of `/usage` when it could not be read.
    pub raw: Option<String>,
    pub account: Option<Account>,
    pub status: Option<Status>,
    pub status_at: Option<i64>,
    pub status_error: Option<String>,
    /// A reading is going on.
    pub loading: bool,
}

impl Snapshot {
    pub fn window(&self, k: WindowKind) -> Option<&Window> {
        self.usage.as_ref()?.windows.iter().find(|w| w.kind == k)
    }
    /// What the widget's color follows: the fuller of the session and the week.
    pub fn level(&self) -> Option<f64> {
        let s = self.window(WindowKind::Session).map(|w| w.pct);
        let w = self.window(WindowKind::Week).map(|w| w.pct);
        match (s, w) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }
    pub fn serious_incident(&self) -> bool {
        self.status.as_ref().is_some_and(Status::serious)
    }
}

// ---------- reading /usage ----------

fn re(s: &str) -> Regex {
    Regex::new(s).expect("regex")
}

fn number(s: &str) -> Option<u64> {
    s.replace([',', '.', '\u{a0}', ' '], "").parse().ok()
}

pub fn parse_usage(text: &str, now: NaiveDateTime) -> Usage {
    // After «used» come pieces split by «·» in any number («1h 57m of 5h», «day 3 of 7»,
    // added by Claude Code 2.1): only the one starting with «resets» is kept.
    let limit = re(r"^\s*(.+?):\s*(\d+(?:[.,]\d+)?)\s*%\s*used\b(.*)$");
    let resets_piece = re(r"(?:^|[·•-])\s*resets\s+([^·•]+)");
    let resets_of = |rest: &str| resets_piece.captures(rest).map(|c| c[1].trim().to_string()).filter(|r| !r.is_empty());
    let period = re(r"^\s*Last\s+(\S+)\s*[·•]\s*([\d,.]+)\s+requests?(?:\s*[·•]\s*([\d,.]+)\s+sessions?)?");
    let tip = re(r"^\s+(\d+)%\s+(.+?)\s*$");
    let top = re(r"^\s*Top\s+(\w+):\s*(.+?)\s*$");
    let model = re(r"(?i)^current week \((.+)\)$");
    let mut u = Usage::default();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if u.note.is_none() && u.windows.is_empty() && !line.contains('%') {
            u.note = Some(line.trim().to_string());
            continue;
        }
        if let Some(c) = limit.captures(line) {
            let label = c[1].trim().to_string();
            let low = label.to_lowercase();
            let (kind, m) = if low.contains("session") {
                (WindowKind::Session, None)
            } else if let Some(mc) = model.captures(&label) {
                let name = mc[1].trim().to_string();
                if name.to_lowercase() == "all models" { (WindowKind::Week, None) } else { (WindowKind::Model, Some(name)) }
            } else if low.contains("week") {
                (WindowKind::Week, None)
            } else {
                (WindowKind::Other, None)
            };
            let resets = resets_of(&c[3]);
            let resets_at = resets.as_deref().and_then(|r| reset_time(r, now));
            u.windows.push(Window { kind, label, model: m, pct: c[2].replace(',', ".").parse().unwrap_or(0.0), resets, resets_at });
            continue;
        }
        if let Some(c) = period.captures(line) {
            u.activity.push(Period { span: c[1].to_string(), requests: number(&c[2]), sessions: c.get(3).and_then(|s| number(s.as_str())), ..Default::default() });
            continue;
        }
        let Some(p) = u.activity.last_mut() else { continue };
        if let Some(c) = top.captures(line) {
            p.top.push((c[1].to_string(), c[2].to_string()));
        } else if let Some(c) = tip.captures(line) {
            p.tips.push(Tip { pct: c[1].parse().unwrap_or(0), text: c[2].to_string() });
        }
    }
    u
}

/// «Nov 20, 6:20pm (Europe/Rome)», «6:20pm», «1pm», «in 2h 13m» → Unix ms, in the Mac's time
/// zone (the one Claude Code writes in). A date without a year is the next one to come.
pub fn reset_time(s: &str, now: NaiveDateTime) -> Option<i64> {
    let s = s.trim();
    let rel = re(r"(?i)^in\s+(?:(\d+)\s*d)?\s*(?:(\d+)\s*h)?\s*(?:(\d+)\s*m(?:in)?)?$");
    if let Some(c) = rel.captures(s) {
        let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<i64>().ok()).unwrap_or(0);
        let mins = n(1) * 1440 + n(2) * 60 + n(3);
        if mins == 0 {
            return None;
        }
        let at = now + chrono::Duration::minutes(mins);
        return Local.from_local_datetime(&at).earliest().map(|d| d.timestamp_millis());
    }
    let abs = re(r"(?i)^(?:([a-z]{3})[a-z]*\.?\s+(\d{1,2}),?(?:\s+(\d{4}))?,?\s+(?:at\s+)?)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)?\s*(?:\(.+\))?$");
    let c = abs.captures(s)?;
    let mut h: u32 = c[4].parse().ok()?;
    let m: u32 = c.get(5).map_or(Some(0), |m| m.as_str().parse().ok())?;
    match c.get(6).map(|x| x.as_str().to_lowercase()) {
        Some(ap) if ap == "pm" && h < 12 => h += 12,
        Some(ap) if ap == "am" && h == 12 => h = 0,
        _ => {}
    }
    let time = NaiveTime::from_hms_opt(h, m, 0)?;
    let at = match c.get(1) {
        Some(mon) => {
            const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
            let month = MONTHS.iter().position(|x| *x == mon.as_str().to_lowercase())? as u32 + 1;
            let day: u32 = c[2].parse().ok()?;
            match c.get(3) {
                Some(y) => NaiveDate::from_ymd_opt(y.as_str().parse().ok()?, month, day)?.and_time(time),
                None => {
                    let this = NaiveDate::from_ymd_opt(now.year(), month, day)?.and_time(time);
                    // Already a day behind: next year's (a reset in January read in December).
                    if this < now - chrono::Duration::days(1) { NaiveDate::from_ymd_opt(now.year() + 1, month, day)?.and_time(time) } else { this }
                }
            }
        }
        None => {
            let today = now.date().and_time(time);
            if today < now { today + chrono::Duration::days(1) } else { today }
        }
    };
    Local.from_local_datetime(&at).earliest().map(|d| d.timestamp_millis())
}

pub fn parse_account(json: &str) -> Option<Account> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(str::to_string);
    Some(Account { logged_in: v.get("loggedIn").and_then(|x| x.as_bool()).unwrap_or(false), auth_method: s("authMethod"), plan: s("subscriptionType"), org: s("orgName") })
}

pub fn parse_status(json: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let st = v.get("status")?;
    let s = |x: &serde_json::Value, k: &str| x.get(k).and_then(|y| y.as_str()).unwrap_or("").to_string();
    let components = v
        .get("components")
        .and_then(|c| c.as_array())
        .map(|a| a.iter().filter(|c| !c.get("group").and_then(|g| g.as_bool()).unwrap_or(false)).filter(|c| s(c, "status") != "operational").map(|c| Component { name: s(c, "name"), status: s(c, "status") }).collect())
        .unwrap_or_default();
    let incidents = v
        .get("incidents")
        .and_then(|c| c.as_array())
        .map(|a| a.iter().filter(|i| !matches!(s(i, "status").as_str(), "resolved" | "postmortem")).map(|i| Incident { name: s(i, "name"), impact: s(i, "impact"), status: s(i, "status"), url: i.get("shortlink").and_then(|u| u.as_str()).map(str::to_string) }).collect())
        .unwrap_or_default();
    Some(Status { indicator: s(st, "indicator"), description: s(st, "description"), components, incidents })
}

/// The answer of `claude -p … --output-format json`: Ok(text) or the fault.
pub fn read_result(stdout: &str, stderr: &str, code: Option<i32>) -> Result<String, Fault> {
    let tail = |s: &str| s.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect::<String>();
    if code == Some(127) {
        return Err(Fault { code: "missing", message: "Claude Code non è installato su questo Mac (comando «claude» non trovato)".into() });
    }
    let v: Option<serde_json::Value> = serde_json::from_str(stdout.trim()).ok();
    let Some(v) = v else {
        let t = if stderr.trim().is_empty() { tail(stdout) } else { tail(stderr) };
        return Err(fault_from(&t));
    };
    let result = v.get("result").and_then(|r| r.as_str()).unwrap_or("").to_string();
    if v.get("is_error").and_then(|e| e.as_bool()).unwrap_or(false) {
        return Err(fault_from(&result));
    }
    Ok(result)
}

fn fault_from(msg: &str) -> Fault {
    let low = msg.to_lowercase();
    if low.contains("log in") || low.contains("login") || low.contains("not logged") || low.contains("/login") {
        Fault { code: "login", message: "Claude Code non è collegato a un account: apri il Terminale, esegui «claude» e fai il login".into() }
    } else if msg.trim().is_empty() {
        Fault { code: "failed", message: "Claude Code non ha risposto".into() }
    } else {
        Fault { code: "failed", message: format!("Claude Code: {}", msg.trim()) }
    }
}

// ---------- the threshold's notifications ----------

/// For each limit over `threshold` a notification once per period (told by its reset), and one
/// when a limit that was notified starts again. `seen`: label → reset of the period notified.
pub fn alerts(seen: &mut HashMap<String, String>, windows: &[Window], threshold: Option<u8>) -> Vec<(String, String)> {
    let mut out = vec![];
    let Some(t) = threshold else { return out };
    for w in windows.iter().filter(|w| matches!(w.kind, WindowKind::Session | WindowKind::Week)) {
        let name = if w.kind == WindowKind::Session { "Sessione" } else { "Settimana" };
        let key = w.resets.clone().unwrap_or_default();
        if w.pct >= t as f64 {
            if seen.get(&w.label) != Some(&key) {
                let body = match w.resets_at.map(hhmm).or(w.resets.clone()) {
                    Some(r) => format!("{name} al {:.0}%: si azzera {r}", w.pct),
                    None => format!("{name} al {:.0}%", w.pct),
                };
                out.push((format!("Claude: {} quasi esaurita", name.to_lowercase()), body));
                seen.insert(w.label.clone(), key);
            }
        } else if seen.get(&w.label).is_some_and(|k| *k != key) {
            seen.remove(&w.label);
            out.push((format!("Claude: {} ripristinata", name.to_lowercase()), format!("{name} al {:.0}%", w.pct)));
        }
    }
    out
}

fn hhmm(ms: i64) -> String {
    let Some(d) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let now = Local::now();
    if d.date_naive() == now.date_naive() {
        format!("alle {}", d.format("%H:%M"))
    } else {
        const DAYS: [&str; 7] = ["lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato", "domenica"];
        format!("{} {} alle {}", DAYS[d.weekday().num_days_from_monday() as usize], d.day(), d.format("%H:%M"))
    }
}

// ---------- the thread ----------

#[derive(Default)]
struct Cfg {
    enabled: bool,
    threshold: Option<u8>,
}

static CFG: Mutex<Cfg> = Mutex::new(Cfg { enabled: false, threshold: None });
static SNAP: Mutex<Option<Snapshot>> = Mutex::new(None);
static KICK: AtomicBool = AtomicBool::new(false);

fn snap() -> std::sync::MutexGuard<'static, Option<Snapshot>> {
    SNAP.lock().unwrap_or_else(|e| e.into_inner())
}

/// From the widgets' settings.
pub fn configure(enabled: bool, threshold: Option<u8>) {
    let mut c = CFG.lock().unwrap_or_else(|e| e.into_inner());
    if enabled && !c.enabled {
        KICK.store(true, Ordering::Relaxed);
    }
    c.enabled = enabled;
    c.threshold = threshold;
}

/// The last reading (None before the first).
pub fn now() -> Option<Snapshot> {
    snap().clone()
}

/// «Aggiorna» in the panel.
pub fn refresh() {
    KICK.store(true, Ordering::Relaxed);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn update(f: impl FnOnce(&mut Snapshot)) {
    let mut s = snap();
    f(s.get_or_insert_with(Snapshot::default));
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("claudeusage".into()).spawn(move || run(app));
}

fn panel_open() -> bool {
    crate::menubar_panel::open_kind() == Some(crate::menubar::Kind::Claude)
}

fn run(app: AppHandle) {
    let dir = app.path().app_data_dir().map(|d| d.join("claude-usage")).unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&dir);
    let mut seen: HashMap<String, String> = HashMap::new();
    let (mut usage_at, mut status_at, mut account_at): (Option<Instant>, Option<Instant>, Option<Instant>) = (None, None, None);
    let mut usage_wait = USAGE_EVERY;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let open = panel_open();
        let (enabled, threshold) = {
            let c = CFG.lock().unwrap_or_else(|e| e.into_inner());
            (c.enabled, c.threshold)
        };
        if !(enabled || open) || crate::lockwatch::screen_locked() {
            continue;
        }
        if KICK.swap(false, Ordering::Relaxed) {
            (usage_at, status_at, account_at) = (None, None, None);
        }
        let due = |at: Option<Instant>, every: Duration| at.is_none_or(|t| t.elapsed() >= every);
        if due(status_at, if open { STATUS_EVERY_OPEN } else { STATUS_EVERY }) {
            status_at = Some(Instant::now());
            let r = tauri::async_runtime::block_on(fetch_status());
            update(|s| match r {
                Ok(st) => {
                    s.status = Some(st);
                    s.status_at = Some(now_ms());
                    s.status_error = None;
                }
                Err(e) => s.status_error = Some(e),
            });
        }
        let every = if open { USAGE_EVERY_OPEN.min(usage_wait) } else { usage_wait };
        if !due(usage_at, every) {
            continue;
        }
        usage_at = Some(Instant::now());
        update(|s| s.loading = true);
        if due(account_at, ACCOUNT_EVERY) {
            account_at = Some(Instant::now());
            if let Ok(out) = tauri::async_runtime::block_on(claude(&dir, &["auth", "status"]))
                && let Some(a) = parse_account(&out.0)
            {
                update(|s| s.account = Some(a));
            }
        }
        let logged_out = now().and_then(|s| s.account).is_some_and(|a| !a.logged_in);
        let res = if logged_out {
            Err(Fault { code: "login", message: "Claude Code non è collegato a un account: apri il Terminale, esegui «claude» e fai il login".into() })
        } else {
            match tauri::async_runtime::block_on(claude(&dir, &["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--setting-sources", "", "--tools", ""])) {
                Ok((out, err, code)) => read_result(&out, &err, code),
                Err(e) => Err(e),
            }
        };
        let mut notes = vec![];
        match res {
            Ok(text) => {
                let u = parse_usage(&text, Local::now().naive_local());
                if u.windows.is_empty() {
                    usage_wait = USAGE_EVERY;
                    update(|s| {
                        s.fault = Some(Fault { code: "format", message: "Non trovo i limiti nella risposta di /usage: forse è cambiato il formato di Claude Code".into() });
                        s.raw = Some(text);
                        s.fetched = Some(now_ms());
                    });
                } else {
                    usage_wait = USAGE_EVERY;
                    notes = alerts(&mut seen, &u.windows, threshold);
                    update(|s| {
                        s.usage = Some(u);
                        s.fault = None;
                        s.raw = None;
                        s.fetched = Some(now_ms());
                    });
                }
            }
            Err(f) => {
                usage_wait = if matches!(f.code, "missing" | "login") { RETRY_FAULT } else { USAGE_EVERY };
                if f.code == "login" {
                    // Logged in again: the account is read again at the next try.
                    account_at = None;
                }
                update(|s| s.fault = Some(f));
            }
        }
        update(|s| s.loading = false);
        for (title, body) in notes {
            crate::monitor::notify(&app, &title, &body);
        }
        crate::menubar::wake();
    }
}

/// Runs `claude` with the PATH of the login shell (as the Assistente does), in a folder of its
/// own; (stdout, stderr, exit code).
async fn claude(dir: &std::path::Path, args: &[&str]) -> Result<(String, String, Option<i32>), Fault> {
    let child = tokio::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("exec claude \"$@\"")
        .arg("claude")
        .args(args)
        .current_dir(dir)
        .env("PATH", crate::localenv::agent_path().await)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(TIMEOUT, child).await {
        Err(_) => Err(Fault { code: "failed", message: "Claude Code non ha risposto entro 30 secondi".into() }),
        Ok(Err(e)) => Err(Fault { code: "failed", message: format!("Claude Code non si avvia: {e}") }),
        Ok(Ok(o)) => Ok((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.code())),
    }
}

async fn fetch_status() -> Result<Status, String> {
    let text = crate::http::client().get(STATUS_URL).timeout(Duration::from_secs(10)).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    parse_status(&text).ok_or_else(|| "risposta non riconosciuta".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "You are currently using your subscription to power your Claude Code usage

Current session: 12% used · resets Nov 20, 6:20pm (Europe/Rome)
Current week (all models): 3% used · resets Nov 27, 1pm (Europe/Rome)
Current week (Fable): 0% used · resets Nov 27, 1pm (Europe/Rome)

What's contributing to your usage?
Approximate · sessions on this machine only · shares overlap

Last 24h · 1324 requests · 9 sessions
  85%  Start fresh when you switch tasks · run /clear
  68%  Check which models your subagents use · share covers whole sessions, not only subagents
  Top skills: /artifact-capabilities 4%
  Top subagents: Explore 1%

Last 7d · 7,952 requests · 56 sessions
  79%  Check which models your subagents use · share covers whole sessions, not only subagents
  Top skills: /run 1%, /artifact-capabilities 1%
";

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }

    fn local_ms(t: NaiveDateTime) -> i64 {
        Local.from_local_datetime(&t).earliest().unwrap().timestamp_millis()
    }

    #[test]
    fn reads_usage() {
        let now = at(2026, 11, 20, 15, 0);
        let u = parse_usage(SAMPLE, now);
        assert_eq!(u.note.as_deref(), Some("You are currently using your subscription to power your Claude Code usage"));
        assert_eq!(u.windows.len(), 3);
        assert_eq!((u.windows[0].kind, u.windows[0].pct), (WindowKind::Session, 12.0));
        assert_eq!(u.windows[0].resets.as_deref(), Some("Nov 20, 6:20pm (Europe/Rome)"));
        assert_eq!(u.windows[0].resets_at, Some(local_ms(at(2026, 11, 20, 18, 20))));
        assert_eq!((u.windows[1].kind, u.windows[1].pct, u.windows[1].model.as_deref()), (WindowKind::Week, 3.0, None));
        assert_eq!(u.windows[1].resets_at, Some(local_ms(at(2026, 11, 27, 13, 0))));
        assert_eq!((u.windows[2].kind, u.windows[2].model.as_deref()), (WindowKind::Model, Some("Fable")));
        assert_eq!(u.activity.len(), 2);
        assert_eq!((u.activity[0].span.as_str(), u.activity[0].requests, u.activity[0].sessions), ("24h", Some(1324), Some(9)));
        assert_eq!(u.activity[0].tips[0], Tip { pct: 85, text: "Start fresh when you switch tasks · run /clear".into() });
        assert_eq!(u.activity[0].top, vec![("skills".into(), "/artifact-capabilities 4%".into()), ("subagents".into(), "Explore 1%".into())]);
        assert_eq!(u.activity[1].requests, Some(7952));
        let s = Snapshot { usage: Some(u), ..Default::default() };
        assert_eq!(s.level(), Some(12.0));
    }

    #[test]
    fn reads_usage_with_progress() {
        // Claude Code 2.1.346: how far into the window, between «used» and «resets».
        let now = at(2026, 12, 13, 14, 43);
        let u = parse_usage("Current session: 2% used · 1h 57m of 5h · resets Dec 13, 4:40pm (Europe/Rome)\nCurrent week (all models): 8% used · day 3 of 7 · resets Dec 18, 1pm (Europe/Rome)\nCurrent week (Fable): 0% used · resets Dec 18, 1pm (Europe/Rome)\n", now);
        assert_eq!(u.windows.len(), 3);
        assert_eq!((u.windows[0].kind, u.windows[0].pct), (WindowKind::Session, 2.0));
        assert_eq!(u.windows[0].resets.as_deref(), Some("Dec 13, 4:40pm (Europe/Rome)"));
        assert_eq!(u.windows[0].resets_at, Some(local_ms(at(2026, 12, 13, 16, 40))));
        assert_eq!((u.windows[1].kind, u.windows[1].pct), (WindowKind::Week, 8.0));
        assert_eq!(u.windows[1].resets_at, Some(local_ms(at(2026, 12, 18, 13, 0))));
        assert_eq!((u.windows[2].kind, u.windows[2].model.as_deref()), (WindowKind::Model, Some("Fable")));
    }

    #[test]
    fn reads_variants() {
        let now = at(2026, 12, 30, 10, 0);
        let u = parse_usage("Current session: 0% used\nCurrent week (Opus): 40.5% used · resets Jan 2, 9am\nSomething new: here\n", now);
        assert_eq!(u.windows[0].resets, None);
        assert_eq!((u.windows[1].kind, u.windows[1].pct), (WindowKind::Model, 40.5));
        // Into the next year.
        assert_eq!(u.windows[1].resets_at, Some(local_ms(at(2027, 1, 2, 9, 0))));
        assert!(parse_usage("Usage not available", now).windows.is_empty());
        assert!(parse_usage("", now).windows.is_empty());
    }

    #[test]
    fn reset_times() {
        let now = at(2026, 11, 20, 15, 0);
        assert_eq!(reset_time("6:20pm", now), Some(local_ms(at(2026, 11, 20, 18, 20))));
        // Earlier than now: tomorrow.
        assert_eq!(reset_time("1pm", now), Some(local_ms(at(2026, 11, 21, 13, 0))));
        assert_eq!(reset_time("12am", now), Some(local_ms(at(2026, 11, 21, 0, 0))));
        assert_eq!(reset_time("Nov 27, 12pm (Europe/Rome)", now), Some(local_ms(at(2026, 11, 27, 12, 0))));
        assert_eq!(reset_time("in 2h 13m", now), Some(local_ms(at(2026, 11, 20, 17, 13))));
        assert_eq!(reset_time("soon", now), None);
    }

    #[test]
    fn reads_results() {
        assert_eq!(read_result(r#"{"is_error":false,"result":"Current session: 1% used"}"#, "", Some(0)).unwrap(), "Current session: 1% used");
        assert_eq!(read_result("", "", Some(127)).unwrap_err().code, "missing");
        assert_eq!(read_result(r#"{"is_error":true,"result":"Not logged in · Please run /login"}"#, "", Some(1)).unwrap_err().code, "login");
        assert_eq!(read_result("", "boom\n", Some(1)).unwrap_err().message, "Claude Code: boom");
        let a = parse_account(r#"{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"team","orgName":"Acme","email":"x@y"}"#).unwrap();
        assert_eq!((a.logged_in, a.plan.as_deref(), a.org.as_deref()), (true, Some("team"), Some("Acme")));
        assert!(!parse_account(r#"{"loggedIn":false}"#).unwrap().logged_in);
    }

    #[test]
    fn reads_status() {
        let s = parse_status(r#"{"status":{"indicator":"major","description":"Partial outage"},"components":[{"name":"claude.ai","status":"operational"},{"name":"Claude Code","status":"partial_outage"},{"name":"Group","status":"major_outage","group":true}],"incidents":[{"name":"Errors on Opus","impact":"major","status":"investigating","shortlink":"https://stspg.io/x"},{"name":"Old","impact":"minor","status":"resolved"}]}"#).unwrap();
        assert!(s.serious());
        assert_eq!(s.components, vec![Component { name: "Claude Code".into(), status: "partial_outage".into() }]);
        assert_eq!(s.incidents.len(), 1);
        assert_eq!(s.incidents[0].url.as_deref(), Some("https://stspg.io/x"));
        assert!(!parse_status(r#"{"status":{"indicator":"none","description":"All Systems Operational"}}"#).unwrap().serious());
    }

    #[test]
    fn threshold_notifies_once_per_period() {
        let w = |pct: f64, resets: &str| vec![Window { kind: WindowKind::Session, label: "Current session".into(), pct, resets: Some(resets.into()), ..Default::default() }];
        let mut seen = HashMap::new();
        assert!(alerts(&mut seen, &w(50.0, "6pm"), Some(80)).is_empty());
        assert_eq!(alerts(&mut seen, &w(85.0, "6pm"), Some(80)).len(), 1);
        // Same period: no repeat.
        assert!(alerts(&mut seen, &w(95.0, "6pm"), Some(80)).is_empty());
        // Still under the threshold in the same period: nothing.
        assert!(alerts(&mut seen, &w(70.0, "6pm"), Some(80)).is_empty());
        // A new period: «ripristinata» once.
        let n = alerts(&mut seen, &w(2.0, "11pm"), Some(80));
        assert_eq!(n.len(), 1);
        assert!(n[0].0.contains("ripristinata"));
        assert!(alerts(&mut seen, &w(3.0, "11pm"), Some(80)).is_empty());
        // No threshold: never.
        assert!(alerts(&mut HashMap::new(), &w(99.0, "6pm"), None).is_empty());
        // The model's week is not notified.
        let m = vec![Window { kind: WindowKind::Model, label: "Current week (Fable)".into(), pct: 99.0, ..Default::default() }];
        assert!(alerts(&mut HashMap::new(), &m, Some(80)).is_empty());
    }

    /// `cargo test real_usage -- --ignored`: the real `claude -p /usage` of this machine.
    #[test]
    #[ignore]
    fn real_usage() {
        let dir = std::env::temp_dir();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (out, err, code) = rt.block_on(claude(&dir, &["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--setting-sources", "", "--tools", ""])).unwrap();
        let text = read_result(&out, &err, code).unwrap();
        let u = parse_usage(&text, Local::now().naive_local());
        println!("{u:#?}");
        assert!(u.windows.iter().any(|w| w.kind == WindowKind::Session));
        assert!(u.windows.iter().any(|w| w.kind == WindowKind::Week));
        let st = rt.block_on(fetch_status()).unwrap();
        println!("{st:#?}");
    }
}
