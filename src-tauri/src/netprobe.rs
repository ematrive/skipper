//! The extra numbers of the network panel (`menubar_panel`, «Rete»), read only while it is open,
//! by a thread of their own so the widgets' sampling never waits on a command or the Internet:
//! the apps using the network (`nettop`, macOS), the router and how fast it answers (`route`,
//! `ping`), the public address (asked to api.ipify.org at most every 5 minutes; nothing else is
//! sent).
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;

/// An app using the network (bytes per second).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetApp {
    pub name: String,
    pub rx: f64,
    pub tx: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetDetail {
    /// The router (default gateway) and the interface to it.
    pub gateway: Option<String>,
    pub iface: Option<String>,
    /// The router's last answer (ms); None: none yet, or `ping_lost`.
    pub ping_ms: Option<f64>,
    /// The last ping got no answer.
    pub ping_lost: bool,
    pub public_ip: Option<String>,
    /// The public address could not be read (no Internet, the service did not answer).
    pub public_ip_failed: bool,
    /// Switched off in Impostazioni → Attività in background: not asked.
    pub public_ip_off: bool,
    /// The apps using the network the most, heaviest first.
    pub top_net: Vec<NetApp>,
    /// The apps can be read here (macOS).
    pub apps_available: bool,
    /// Two readings of the apps were made: `top_net` is real (empty: nobody is using the network).
    pub apps_ready: bool,
}

const EVERY: Duration = Duration::from_secs(2);
const ROUTE_EVERY: Duration = Duration::from_secs(30);
const IP_EVERY: Duration = Duration::from_secs(300);
const TOP: usize = 5;

static ON: AtomicBool = AtomicBool::new(false);
/// The public address may be asked.
static PUBLIC_IP: AtomicBool = AtomicBool::new(true);
/// The running thread's number: a thread whose number is not the last one stops.
static GEN: AtomicU64 = AtomicU64::new(0);
static DATA: Mutex<Option<NetDetail>> = Mutex::new(None);
/// The public address and when it was read: kept across panels, read again after 5 minutes.
static IP: Mutex<Option<(Instant, Option<String>)>> = Mutex::new(None);

fn data() -> std::sync::MutexGuard<'static, Option<NetDetail>> {
    DATA.lock().unwrap_or_else(|e| e.into_inner())
}

/// The network panel is open (true) or closed: the thread starts or stops. `public_ip`: the
/// public address may be asked.
pub fn want(on: bool, public_ip: bool) {
    PUBLIC_IP.store(public_ip, Ordering::Relaxed);
    if !on {
        ON.store(false, Ordering::Relaxed);
        return;
    }
    if ON.swap(true, Ordering::Relaxed) {
        return;
    }
    let generation = GEN.fetch_add(1, Ordering::Relaxed) + 1;
    *data() = Some(NetDetail { apps_available: cfg!(target_os = "macos"), ..Default::default() });
    let _ = std::thread::Builder::new().name("netprobe".into()).spawn(move || run(generation));
}

pub fn snapshot() -> Option<NetDetail> {
    data().clone()
}

fn running(generation: u64) -> bool {
    ON.load(Ordering::Relaxed) && GEN.load(Ordering::Relaxed) == generation
}

fn update(f: impl FnOnce(&mut NetDetail)) {
    if let Some(d) = data().as_mut() {
        f(d);
    }
}

fn run(generation: u64) {
    let mut route_at: Option<Instant> = None;
    // When the last sample was taken and the bytes (in, out) of each process then.
    type Sample = (Instant, HashMap<u32, (u64, u64)>);
    let mut prev: Option<Sample> = None;
    while running(generation) {
        let start = Instant::now();
        if route_at.is_none_or(|t| start.duration_since(t) >= ROUTE_EVERY) {
            route_at = Some(start);
            let (gw, iface) = default_route().unwrap_or_default();
            update(|d| (d.gateway, d.iface) = (gw, iface));
        }
        if let Some(gw) = snapshot().and_then(|d| d.gateway) {
            let ms = ping(&gw);
            update(|d| (d.ping_ms, d.ping_lost) = (ms, ms.is_none()));
        }
        if cfg!(target_os = "macos")
            && let Some(procs) = read_nettop()
        {
            let now = Instant::now();
            let cur: HashMap<u32, (u64, u64)> = procs.iter().map(|p| (p.pid, (p.rx, p.tx))).collect();
            if let Some((at, before)) = &prev {
                let top = rates(before, &procs, now.duration_since(*at).as_secs_f64(), app_of);
                update(|d| (d.top_net, d.apps_ready) = (top, true));
            }
            prev = Some((now, cur));
        }
        public_ip();
        // The next round, checking now and then whether the panel closed.
        while running(generation) && start.elapsed() < EVERY {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

// ---------- the apps ----------

#[derive(Debug, Clone, PartialEq)]
pub struct ProcBytes {
    /// As nettop writes it: cut at 15 characters.
    pub name: String,
    pub pid: u32,
    pub rx: u64,
    pub tx: u64,
}

/// `nettop -P -L 1 -x -J bytes_in,bytes_out`: a header (`,bytes_in,bytes_out,`), then
/// `name.pid,in,out,` per process, bytes since it started.
pub fn parse_nettop_procs(text: &str) -> Vec<ProcBytes> {
    text.lines()
        .filter(|l| !l.starts_with(','))
        .filter_map(|l| {
            let mut f = l.rsplitn(4, ',');
            // `…,in,out,`: the last field is empty.
            let _ = f.next()?;
            let tx = f.next()?.trim().parse().ok()?;
            let rx = f.next()?.trim().parse().ok()?;
            let (name, pid) = f.next()?.rsplit_once('.')?;
            Some(ProcBytes { name: name.to_string(), pid: pid.parse().ok()?, rx, tx })
        })
        .collect()
}

/// Rates per app between two readings: only processes in both (a new one would count all its
/// traffic since it started), grouped by app, the heaviest first.
pub fn rates(before: &HashMap<u32, (u64, u64)>, now: &[ProcBytes], secs: f64, name_of: impl Fn(u32, &str) -> String) -> Vec<NetApp> {
    if secs <= 0.0 {
        return vec![];
    }
    let mut by: HashMap<String, (u64, u64)> = HashMap::new();
    for p in now {
        let Some((rx0, tx0)) = before.get(&p.pid) else { continue };
        let (rx, tx) = (p.rx.saturating_sub(*rx0), p.tx.saturating_sub(*tx0));
        if rx + tx == 0 {
            continue;
        }
        let e = by.entry(name_of(p.pid, &p.name)).or_default();
        e.0 += rx;
        e.1 += tx;
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| (b.1.0 + b.1.1).cmp(&(a.1.0 + a.1.1)).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().take(TOP).map(|(name, (rx, tx))| NetApp { name, rx: rx as f64 / secs, tx: tx as f64 / secs }).collect()
}

fn read_nettop() -> Option<Vec<ProcBytes>> {
    let out = Command::new("/usr/bin/nettop").args(["-P", "-L", "1", "-x", "-J", "bytes_in,bytes_out"]).output().ok()?;
    out.status.success().then(|| parse_nettop_procs(&String::from_utf8_lossy(&out.stdout)))
}

/// The app of a process from its executable (Chrome's helpers under Google Chrome), or nettop's name.
#[cfg(target_os = "macos")]
fn app_of(pid: u32, name: &str) -> String {
    let mut buf = vec![0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid as libc::c_int, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32) };
    if n <= 0 {
        return name.to_string();
    }
    let path = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
    crate::sysmon::app_name(Some(std::path::Path::new(&path)), name)
}

#[cfg(not(target_os = "macos"))]
fn app_of(_pid: u32, name: &str) -> String {
    name.to_string()
}

// ---------- the router ----------

/// macOS `route -n get default`: the `gateway:` and `interface:` lines.
pub fn parse_route(text: &str) -> Option<(Option<String>, Option<String>)> {
    let field = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string())).filter(|v| !v.is_empty());
    let gw = field("gateway:");
    gw.is_some().then(|| (gw, field("interface:")))
}

/// Linux `ip route show default`: `default via 192.168.1.1 dev wlp2s0 proto dhcp …`.
pub fn parse_ip_route(text: &str) -> Option<(Option<String>, Option<String>)> {
    let line = text.lines().find(|l| l.starts_with("default"))?;
    let words: Vec<&str> = line.split_whitespace().collect();
    let after = |k: &str| words.iter().position(|w| *w == k).and_then(|i| words.get(i + 1)).map(|s| s.to_string());
    let gw = after("via");
    gw.is_some().then(|| (gw, after("dev")))
}

pub(crate) fn default_route() -> Option<(Option<String>, Option<String>)> {
    if cfg!(target_os = "macos") {
        let out = Command::new("/sbin/route").args(["-n", "get", "default"]).output().ok()?;
        parse_route(&String::from_utf8_lossy(&out.stdout))
    } else {
        let out = Command::new("ip").args(["route", "show", "default"]).output().ok()?;
        parse_ip_route(&String::from_utf8_lossy(&out.stdout))
    }
}

/// `… icmp_seq=0 ttl=64 time=3.456 ms` (macOS and Linux).
pub fn parse_ping(text: &str) -> Option<f64> {
    let rest = text.split("time=").nth(1)?;
    rest.split(|c: char| c.is_whitespace() || c == 'm').next()?.parse().ok()
}

pub(crate) fn ping(host: &str) -> Option<f64> {
    // An address only: never a name or an option from a strange route output.
    host.parse::<std::net::IpAddr>().ok()?;
    let out = if cfg!(target_os = "macos") {
        // -t: give up after 1 second.
        Command::new("/sbin/ping").args(["-n", "-c", "1", "-t", "1", host]).output().ok()?
    } else {
        Command::new("ping").args(["-n", "-c", "1", "-W", "1", host]).output().ok()?
    };
    parse_ping(&String::from_utf8_lossy(&out.stdout))
}

// ---------- the public address ----------

fn public_ip() {
    if !PUBLIC_IP.load(Ordering::Relaxed) {
        update(|d| (d.public_ip, d.public_ip_failed, d.public_ip_off) = (None, false, true));
        return;
    }
    let stale = IP.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|(t, _)| t.elapsed() >= IP_EVERY);
    if stale {
        let ip = fetch_public_ip();
        *IP.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), ip));
    }
    let ip = IP.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|(_, ip)| ip.clone());
    update(|d| (d.public_ip_failed, d.public_ip, d.public_ip_off) = (ip.is_none(), ip, false));
}

fn fetch_public_ip() -> Option<String> {
    let text = tauri::async_runtime::block_on(async {
        crate::http::client().get("https://api.ipify.org").timeout(Duration::from_secs(5)).send().await.ok()?.error_for_status().ok()?.text().await.ok()
    })?;
    let ip = text.trim();
    ip.parse::<std::net::IpAddr>().ok().map(|_| ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROCS: &str = include_str!("../tests/fixtures/netwatch/nettop-procs.csv");
    const ROUTE: &str = include_str!("../tests/fixtures/netwatch/route-default.txt");

    #[test]
    fn nettop_processes() {
        let p = parse_nettop_procs(PROCS);
        assert_eq!(p.len(), 29);
        assert_eq!(p[0], ProcBytes { name: "launchd".into(), pid: 1, rx: 0, tx: 0 });
        let chrome = p.iter().find(|x| x.pid == 63214).unwrap();
        assert_eq!((chrome.name.as_str(), chrome.rx, chrome.tx), ("Google Chrome H", 53500779, 641712));
        // A name with dots: the pid is after the last one.
        assert!(p.iter().any(|x| x.name == "com.apple.WebKi" && x.pid == 4279));
    }

    #[test]
    fn rates_per_app() {
        let before = parse_nettop_procs(PROCS);
        let before: HashMap<u32, (u64, u64)> = before.iter().map(|p| (p.pid, (p.rx, p.tx))).collect();
        let now = vec![
            // Two processes of the same app: added up.
            ProcBytes { name: "phpstorm".into(), pid: 64165, rx: 380732988 + 2_000_000, tx: 2496227 },
            ProcBytes { name: "phpstorm".into(), pid: 66247, rx: 206991741 + 1_000_000, tx: 127622380 + 400_000 },
            ProcBytes { name: "Mail".into(), pid: 63192, rx: 2283449 + 10_000, tx: 53830 },
            // Idle, and a new process (no reading before): left out.
            ProcBytes { name: "launchd".into(), pid: 1, rx: 0, tx: 0 },
            ProcBytes { name: "curl".into(), pid: 99999, rx: 5_000_000, tx: 1000 },
        ];
        let v = rates(&before, &now, 2.0, |_, n| n.to_string());
        assert_eq!(v, vec![NetApp { name: "phpstorm".into(), rx: 1_500_000.0, tx: 200_000.0 }, NetApp { name: "Mail".into(), rx: 5_000.0, tx: 0.0 }]);
        // A process restarted with the same pid (counters back to 0): no negative rate.
        let restarted = vec![ProcBytes { name: "netbird".into(), pid: 547, rx: 100, tx: 100 }];
        assert!(rates(&before, &restarted, 2.0, |_, n| n.to_string()).is_empty());
    }

    #[test]
    fn router() {
        assert_eq!(parse_route(ROUTE), Some((Some("192.168.0.1".into()), Some("en0".into()))));
        assert_eq!(parse_route("route: writing to routing socket: not in table\n"), None);
        assert_eq!(parse_ip_route("default via 192.168.1.1 dev wlp2s0 proto dhcp src 192.168.1.20 metric 600\n"), Some((Some("192.168.1.1".into()), Some("wlp2s0".into()))));
        assert_eq!(parse_ip_route(""), None);
    }

    #[test]
    fn ping_time() {
        let mac = "PING 192.168.0.1 (192.168.0.1): 56 data bytes\n64 bytes from 192.168.0.1: icmp_seq=0 ttl=64 time=3.456 ms\n\n--- 192.168.0.1 ping statistics ---\n";
        assert_eq!(parse_ping(mac), Some(3.456));
        let linux = "64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=1.08 ms\n";
        assert_eq!(parse_ping(linux), Some(1.08));
        assert_eq!(parse_ping("Request timeout for icmp_seq 0\n"), None);
    }
}
