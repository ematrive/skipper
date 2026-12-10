//! «Qualità della rete» (Impostazioni → Attività in background, off unless switched on): a ping
//! every 10 s to the router and to the Internet (1.1.1.1), one row per minute in the database
//! (the last 24 hours), graded green / yellow / red for the squares of the network panel and for
//! the network widget, which turns yellow or red while the network is slow.
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::manager::AppState;

/// Cloudflare's resolver: answers pings everywhere, nothing is sent but the ping.
pub const INTERNET: &str = "1.1.1.1";
const EVERY: Duration = Duration::from_secs(10);
const ROUTE_EVERY: Duration = Duration::from_secs(60);
/// Minutes kept.
const KEEP: i64 = 24 * 60;
/// Pings of «now» (one minute).
const RECENT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grade {
    Green,
    Yellow,
    Red,
}

/// Where a slowdown comes from: the router (Wi-Fi, home network) or past it (the line).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Local,
    Internet,
}

/// One minute of pings: how many, how many unanswered, the median time (ms) of the answers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Minute {
    /// Unix minutes.
    pub minute: i64,
    pub r_n: u32,
    pub r_lost: u32,
    pub r_ms: Option<f64>,
    pub i_n: u32,
    pub i_lost: u32,
    pub i_ms: Option<f64>,
}

/// Answer times over which a destination is «al limite» and «lento» (ms).
#[derive(Clone, Copy)]
struct Limits {
    yellow: f64,
    red: f64,
}

const ROUTER: Limits = Limits { yellow: 30.0, red: 150.0 };
const LINE: Limits = Limits { yellow: 80.0, red: 300.0 };

/// Green: all answered and fast; yellow: some lost (up to 20%) or slow; red: more lost or very
/// slow. None without pings.
fn grade(n: u32, lost: u32, ms: Option<f64>, l: Limits) -> Option<Grade> {
    if n == 0 {
        return None;
    }
    let loss = lost as f64 / n as f64;
    Some(match ms {
        _ if loss > 0.2 => Grade::Red,
        None => Grade::Red,
        Some(ms) if ms >= l.red => Grade::Red,
        Some(ms) if lost > 0 || ms >= l.yellow => Grade::Yellow,
        Some(_) => Grade::Green,
    })
}

/// The minute's grade, the worse of router and Internet, and the cause when it is not green: the
/// router when it is as bad, the line otherwise. `inet`: the Internet is graded (not when the
/// network blocks pings to it).
pub fn grade_minute(m: &Minute, inet: bool) -> (Option<Grade>, Option<Cause>) {
    let r = grade(m.r_n, m.r_lost, m.r_ms, ROUTER);
    let i = if inet { grade(m.i_n, m.i_lost, m.i_ms, LINE) } else { None };
    let g = r.max(i);
    let cause = match g {
        Some(Grade::Green) | None => None,
        Some(_) if r == g => Some(Cause::Local),
        Some(_) => Some(Cause::Internet),
    };
    (g, cause)
}

fn median(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// Pings (None: no answer) as counts and median.
fn summary(p: &[Option<f64>]) -> (u32, u32, Option<f64>) {
    let ok: Vec<f64> = p.iter().flatten().copied().collect();
    (p.len() as u32, (p.len() - ok.len()) as u32, median(&ok))
}

// ---------- the squares ----------

/// A square: one minute, or half an hour of minutes.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    /// Unix ms.
    pub start: i64,
    pub minutes: u32,
    pub grade: Option<Grade>,
    pub cause: Option<Cause>,
    /// A minute: median times (ms) and share of pings lost (0–1).
    pub r_ms: Option<f64>,
    pub r_loss: Option<f64>,
    pub i_ms: Option<f64>,
    pub i_loss: Option<f64>,
    /// Half an hour: minutes measured, yellow and red.
    pub measured: u32,
    pub yellow: u32,
    pub red: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub enabled: bool,
    /// The last 60 minutes, oldest first.
    pub hour: Vec<Cell>,
    /// The last 24 hours in half hours, oldest first (the last one is going on).
    pub day: Vec<Cell>,
    /// The last red minute (unix ms) and its cause.
    pub last_red: Option<i64>,
    pub last_red_cause: Option<Cause>,
    /// The last minute of pings.
    pub now: Option<Grade>,
    /// The Internet has not answered a single ping for an hour while the router did: the network
    /// blocks pings, the line is not graded.
    pub inet_unmeasurable: bool,
}

/// No answer from the Internet in the last hour (at least 30 minutes measured), the router
/// answering: pings are blocked on the way, not a line down for an hour with the router fine.
pub fn internet_blocked(minutes: &[Minute], now_min: i64) -> bool {
    let last: Vec<&Minute> = minutes.iter().filter(|m| m.minute >= now_min - 60 && m.minute < now_min && m.i_n > 0).collect();
    last.len() >= 30 && last.iter().all(|m| m.i_lost == m.i_n && m.r_n > m.r_lost)
}

fn loss(n: u32, lost: u32) -> Option<f64> {
    (n > 0).then(|| lost as f64 / n as f64)
}

/// The squares from the minutes kept. `now_min`: the minute going on (not in the hour row yet).
pub fn build(minutes: &[Minute], now_min: i64, enabled: bool, now: Option<Grade>) -> Quality {
    let inet_unmeasurable = internet_blocked(minutes, now_min);
    let inet = !inet_unmeasurable;
    let by: HashMap<i64, &Minute> = minutes.iter().map(|m| (m.minute, m)).collect();
    let hour = (now_min - 60..now_min)
        .map(|min| {
            let mut c = Cell { start: min * 60_000, minutes: 1, ..Default::default() };
            if let Some(m) = by.get(&min) {
                (c.grade, c.cause) = grade_minute(m, inet);
                (c.r_ms, c.r_loss, c.i_ms, c.i_loss) = (m.r_ms, loss(m.r_n, m.r_lost), m.i_ms, loss(m.i_n, m.i_lost));
                c.measured = 1;
            }
            c
        })
        .collect();
    let slot = now_min - now_min.rem_euclid(30);
    let day = (0..48)
        .rev()
        .map(|k| {
            let s = slot - k * 30;
            let mut c = Cell { start: s * 60_000, minutes: 30, ..Default::default() };
            let (mut local, mut line) = (0, 0);
            for m in (s..s + 30).filter_map(|x| by.get(&x)) {
                let (g, cause) = grade_minute(m, inet);
                if g.is_none() {
                    continue;
                }
                c.measured += 1;
                match g {
                    Some(Grade::Red) => c.red += 1,
                    Some(Grade::Yellow) => c.yellow += 1,
                    _ => {}
                }
                match cause {
                    Some(Cause::Local) => local += 1,
                    Some(Cause::Internet) => line += 1,
                    None => {}
                }
            }
            // One slow minute in half an hour is a hiccup: yellow; two are a slowdown: red.
            c.grade = match (c.measured, c.red, c.yellow) {
                (0, _, _) => None,
                (_, r, _) if r >= 2 => Some(Grade::Red),
                (_, r, y) if r >= 1 || y >= 3 => Some(Grade::Yellow),
                _ => Some(Grade::Green),
            };
            if c.grade.is_some_and(|g| g != Grade::Green) {
                c.cause = Some(if local >= line { Cause::Local } else { Cause::Internet });
            }
            c
        })
        .collect();
    let last = minutes.iter().filter(|m| m.minute >= now_min - KEEP).filter(|m| matches!(grade_minute(m, inet), (Some(Grade::Red), _))).max_by_key(|m| m.minute);
    Quality {
        enabled,
        hour,
        day,
        last_red: last.map(|m| m.minute * 60_000),
        last_red_cause: last.and_then(|m| grade_minute(m, inet).1),
        now,
        inet_unmeasurable,
    }
}

// ---------- the thread ----------

static ENABLED: AtomicBool = AtomicBool::new(false);
static INET_BLOCKED: AtomicBool = AtomicBool::new(false);
/// The pinging thread, woken when switched on (it sleeps while off).
static THREAD: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();

struct Live {
    /// The last 24 hours of minutes.
    minutes: VecDeque<Minute>,
    /// The last pings (router, Internet) and when the last was made.
    recent: VecDeque<(Option<f64>, Option<f64>)>,
    at: Option<Instant>,
}

static LIVE: Mutex<Live> = Mutex::new(Live { minutes: VecDeque::new(), recent: VecDeque::new(), at: None });

fn live() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Switched on or off in Impostazioni.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if let Some(t) = THREAD.get() {
        t.unpark();
    }
    if !on {
        let mut l = live();
        l.recent.clear();
        l.at = None;
    }
}

/// The grade of the last minute of pings, for the widget; None when off or not measured lately.
pub fn now() -> Option<Grade> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let l = live();
    if l.at.is_none_or(|t| t.elapsed() > EVERY * 3) || l.recent.is_empty() {
        return None;
    }
    let r: Vec<Option<f64>> = l.recent.iter().map(|p| p.0).collect();
    let i: Vec<Option<f64>> = l.recent.iter().map(|p| p.1).collect();
    let ((r_n, r_lost, r_ms), (i_n, i_lost, i_ms)) = (summary(&r), summary(&i));
    grade_minute(&Minute { minute: 0, r_n, r_lost, r_ms, i_n, i_lost, i_ms }, !INET_BLOCKED.load(Ordering::Relaxed)).0
}

fn now_min() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 60).unwrap_or(0)
}

/// For the panel.
pub fn quality() -> Quality {
    let minutes: Vec<Minute> = live().minutes.iter().cloned().collect();
    build(&minutes, now_min(), ENABLED.load(Ordering::Relaxed), now())
}

/// Reads the last day from the database and starts the thread (it pings only when switched on).
pub fn start(app: &AppHandle) {
    let state = app.state::<AppState>();
    match tauri::async_runtime::block_on(load(state.store.pool(), now_min() - KEEP)) {
        Ok(m) => live().minutes = m.into(),
        Err(e) => log::warn!("qualità della rete: storico non letto: {e}"),
    }
    let app = app.clone();
    if let Ok(h) = std::thread::Builder::new().name("netquality".into()).spawn(move || run(app)) {
        let _ = THREAD.set(h.thread().clone());
    }
}

fn run(app: AppHandle) {
    // The pings of the minute going on.
    let mut acc: (i64, Vec<Option<f64>>, Vec<Option<f64>>) = (0, vec![], vec![]);
    let mut route: Option<(Instant, Option<String>)> = None;
    loop {
        let start = Instant::now();
        let minute = now_min();
        // A minute over (or the pings stopped): its row.
        if !acc.1.is_empty() && (acc.0 != minute || !ENABLED.load(Ordering::Relaxed)) {
            let (r_n, r_lost, r_ms) = summary(&acc.1);
            let (i_n, i_lost, i_ms) = summary(&acc.2);
            save(&app, Minute { minute: acc.0, r_n, r_lost, r_ms, i_n, i_lost, i_ms });
            acc = (minute, vec![], vec![]);
        }
        if !ENABLED.load(Ordering::Relaxed) {
            // Until `set_enabled` wakes it.
            std::thread::park_timeout(Duration::from_secs(300));
            continue;
        }
        if crate::lockwatch::screen_locked() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if route.as_ref().is_none_or(|(t, _)| t.elapsed() >= ROUTE_EVERY) {
            route = Some((Instant::now(), crate::netprobe::default_route().and_then(|(gw, _)| gw)));
        }
        // No router: no network, a lost ping.
        let r = route.as_ref().and_then(|(_, gw)| gw.as_deref()).and_then(crate::netprobe::ping);
        let i = crate::netprobe::ping(INTERNET);
        if acc.0 != minute {
            acc = (minute, vec![], vec![]);
        }
        acc.1.push(r);
        acc.2.push(i);
        {
            let mut l = live();
            l.recent.push_back((r, i));
            while l.recent.len() > RECENT {
                l.recent.pop_front();
            }
            l.at = Some(Instant::now());
        }
        while ENABLED.load(Ordering::Relaxed) && start.elapsed() < EVERY {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn save(app: &AppHandle, m: Minute) {
    let from = m.minute - KEEP;
    {
        let mut l = live();
        l.minutes.retain(|x| x.minute != m.minute && x.minute >= from);
        l.minutes.push_back(m.clone());
        let all: Vec<Minute> = l.minutes.iter().cloned().collect();
        INET_BLOCKED.store(internet_blocked(&all, m.minute + 1), Ordering::Relaxed);
    }
    let state = app.state::<AppState>();
    if let Err(e) = tauri::async_runtime::block_on(write(state.store.pool(), &m, from)) {
        log::warn!("qualità della rete: minuto non salvato: {e}");
    }
}

async fn write(pool: &sqlx::SqlitePool, m: &Minute, from: i64) -> anyhow::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO netquality (minute, r_n, r_lost, r_ms, i_n, i_lost, i_ms) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(m.minute)
        .bind(m.r_n as i64)
        .bind(m.r_lost as i64)
        .bind(m.r_ms)
        .bind(m.i_n as i64)
        .bind(m.i_lost as i64)
        .bind(m.i_ms)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM netquality WHERE minute < ?").bind(from).execute(pool).await?;
    Ok(())
}

async fn load(pool: &sqlx::SqlitePool, from: i64) -> anyhow::Result<Vec<Minute>> {
    type Row = (i64, i64, i64, Option<f64>, i64, i64, Option<f64>);
    let rows: Vec<Row> = sqlx::query_as("SELECT minute, r_n, r_lost, r_ms, i_n, i_lost, i_ms FROM netquality WHERE minute >= ? ORDER BY minute").bind(from).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(minute, r_n, r_lost, r_ms, i_n, i_lost, i_ms)| Minute { minute, r_n: r_n as u32, r_lost: r_lost as u32, r_ms, i_n: i_n as u32, i_lost: i_lost as u32, i_ms }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(minute: i64, r: (u32, u32, Option<f64>), i: (u32, u32, Option<f64>)) -> Minute {
        Minute { minute, r_n: r.0, r_lost: r.1, r_ms: r.2, i_n: i.0, i_lost: i.1, i_ms: i.2 }
    }
    const OK_R: (u32, u32, Option<f64>) = (6, 0, Some(4.0));
    const OK_I: (u32, u32, Option<f64>) = (6, 0, Some(20.0));

    #[test]
    fn grades() {
        assert_eq!(grade_minute(&m(0, OK_R, OK_I), true), (Some(Grade::Green), None));
        // Slow line, router fine: the line.
        assert_eq!(grade_minute(&m(0, OK_R, (6, 0, Some(120.0))), true), (Some(Grade::Yellow), Some(Cause::Internet)));
        assert_eq!(grade_minute(&m(0, OK_R, (6, 0, Some(400.0))), true), (Some(Grade::Red), Some(Cause::Internet)));
        // One ping lost of six: yellow; two: red (over 20%).
        assert_eq!(grade_minute(&m(0, (6, 1, Some(4.0)), OK_I), true), (Some(Grade::Yellow), Some(Cause::Local)));
        assert_eq!(grade_minute(&m(0, (6, 2, Some(4.0)), OK_I), true), (Some(Grade::Red), Some(Cause::Local)));
        // Both bad: the router is the cause (the line is behind it).
        assert_eq!(grade_minute(&m(0, (6, 6, None), (6, 6, None)), true), (Some(Grade::Red), Some(Cause::Local)));
        // Internet not graded: only the router.
        assert_eq!(grade_minute(&m(0, OK_R, (6, 6, None)), false), (Some(Grade::Green), None));
        assert_eq!(grade_minute(&m(0, (0, 0, None), (0, 0, None)), true), (None, None));
        assert_eq!(median(&[5.0, 1.0, 3.0, 100.0]), Some(4.0));
    }

    #[test]
    fn squares() {
        // 20 minutes into a half hour (1_000_020 = 33334 × 30).
        let now = 1_000_040;
        let mut minutes = vec![];
        for k in 1..=90 {
            minutes.push(m(now - k, OK_R, OK_I));
        }
        // Two red minutes 5 and 6 minutes ago, one yellow 40 minutes ago; a gap 10 minutes ago.
        minutes.retain(|x| x.minute != now - 10);
        for x in minutes.iter_mut() {
            if x.minute == now - 5 || x.minute == now - 6 {
                x.i_ms = Some(500.0);
            }
            if x.minute == now - 40 {
                x.r_lost = 1;
            }
        }
        let q = build(&minutes, now, true, Some(Grade::Green));
        assert_eq!(q.hour.len(), 60);
        assert_eq!(q.hour[59].start, (now - 1) * 60_000);
        assert_eq!(q.hour[59 - 4].grade, Some(Grade::Red));
        assert_eq!(q.hour[59 - 4].cause, Some(Cause::Internet));
        assert_eq!(q.hour[59 - 9].grade, None);
        assert_eq!(q.hour[59 - 39].grade, Some(Grade::Yellow));
        assert_eq!(q.last_red, Some((now - 5) * 60_000));
        assert_eq!(q.last_red_cause, Some(Cause::Internet));
        // Half hours: the current one (20 minutes in) holds the two red minutes.
        assert_eq!(q.day.len(), 48);
        let cur = q.day[47].clone();
        assert_eq!(cur.start, (now - 20) * 60_000);
        assert_eq!((cur.grade, cur.red, cur.measured), (Some(Grade::Red), 2, 19));
        // The one before holds the yellow minute (40 minutes ago): green (one yellow is fine).
        assert_eq!((q.day[46].grade, q.day[46].yellow), (Some(Grade::Green), 1));
        // Before that, 50–80 minutes ago: green; earlier, nothing measured.
        assert_eq!(q.day[45].grade, Some(Grade::Green));
        assert_eq!(q.day[40].grade, None);
    }

    #[test]
    fn pings_blocked_on_the_way() {
        let now = 5000;
        let blocked: Vec<Minute> = (1..=40).map(|k| m(now - k, OK_R, (6, 6, None))).collect();
        assert!(internet_blocked(&blocked, now));
        let q = build(&blocked, now, true, None);
        assert!(q.inet_unmeasurable);
        assert_eq!(q.hour[59].grade, Some(Grade::Green));
        // Only 20 minutes: too soon to tell, the line counts as down.
        assert!(!internet_blocked(&blocked[..20], now));
        // The router not answering either: a real outage.
        let down: Vec<Minute> = (1..=40).map(|k| m(now - k, (6, 6, None), (6, 6, None))).collect();
        assert!(!internet_blocked(&down, now));
    }

    #[tokio::test]
    async fn kept_in_the_database() {
        let dir = std::env::temp_dir().join(format!("connector-netquality-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("app.db")).await.unwrap();
        let pool = store.pool();
        write(pool, &m(100, OK_R, (6, 1, Some(30.5))), 0).await.unwrap();
        write(pool, &m(200, (6, 6, None), OK_I), 0).await.unwrap();
        // The same minute again replaces it.
        write(pool, &m(200, OK_R, OK_I), 0).await.unwrap();
        assert_eq!(load(pool, 0).await.unwrap(), vec![m(100, OK_R, (6, 1, Some(30.5))), m(200, OK_R, OK_I)]);
        // Writing prunes what is older than the day.
        write(pool, &m(2000, OK_R, OK_I), 150).await.unwrap();
        assert_eq!(load(pool, 0).await.unwrap().iter().map(|x| x.minute).collect::<Vec<_>>(), vec![200, 2000]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
