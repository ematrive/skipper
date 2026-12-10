//! «Connessioni» of Questo Mac: the network connections of each app, in and out, like Little
//! Snitch's monitor but read only. Read with `nettop` (one reading per call, no root: it already
//! sees the system's processes), with the direction from the listening sockets, the speed from the
//! bytes between two readings, the app from the pid and the host from a reverse DNS lookup (the
//! system's resolver, nothing else). Each destination goes in `netconn` (30 days): the history, the
//! «new» ones and the optional alerts for a host never contacted by an app after 24 hours of
//! learning. Blocking is not here (pf, later).
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tauri::{AppHandle, Manager};

use crate::manager::AppState;

pub const SETTINGS_KEY: &str = "netwatch.settings";
/// Hours of learning before the alerts start: what the apps do every day is known by then.
const LEARN_S: i64 = 24 * 3600;
/// History kept.
const KEEP_S: i64 = 30 * 24 * 3600;
/// Notifications at most per reading, and per app; the others in one summary.
const MAX_ALERTS: usize = 4;
const MAX_PER_APP: usize = 2;
/// macOS gives ports from here up to the apps that don't ask for one.
const EPHEMERAL: u16 = 49152;

// ---------- nettop ----------

/// An address of nettop: `*` (any) is None.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Addr {
    pub ip: Option<String>,
    pub port: Option<u16>,
}

impl Addr {
    fn text(&self) -> String {
        format!("{}:{}", self.ip.as_deref().unwrap_or("*"), self.port.map(|p| p.to_string()).unwrap_or_else(|| "*".into()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sock {
    /// `tcp4`, `udp6`, `quic4`…
    pub proto: String,
    pub local: Addr,
    pub remote: Addr,
    pub iface: String,
    /// TCP: `Listen`, `Established`…; UDP: the link type (`WiFi`, `Loop`).
    pub state: String,
    pub bytes_in: u64,
    pub bytes_out: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    /// As nettop writes it: cut at about 15 characters.
    pub name: String,
    pub pid: u32,
    pub socks: Vec<Sock>,
}

/// IPv4 `ip:port`, IPv6 `addr.port`; `*` for any.
pub fn parse_addr(s: &str, v6: bool) -> Addr {
    let (ip, port) = if v6 { s.rsplit_once('.') } else { s.rsplit_once(':') }.unwrap_or((s, "*"));
    Addr { ip: (ip != "*" && !ip.is_empty()).then(|| ip.to_string()), port: port.parse().ok() }
}

/// `tcp4 L<->R` → (`tcp4`, `L<->R`).
fn sock_head(s: &str) -> Option<(&str, &str)> {
    let (p, rest) = s.split_once(' ')?;
    (matches!(p, "tcp4" | "tcp6" | "udp4" | "udp6" | "quic4" | "quic6") && rest.contains("<->")).then_some((p, rest))
}

/// `nettop -L 1 -x -n -m tcp|udp`: a row per process (`Nome.pid`) followed by its sockets.
pub fn parse_nettop(out: &str) -> Vec<Proc> {
    let mut procs: Vec<Proc> = vec![];
    for line in out.lines() {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 6 || f[0] == "time" {
            continue;
        }
        if let Some((proto, rest)) = sock_head(f[1]) {
            let (Some(p), Some((l, r))) = (procs.last_mut(), rest.split_once("<->")) else { continue };
            let v6 = proto.ends_with('6');
            p.socks.push(Sock {
                proto: proto.to_string(),
                local: parse_addr(l, v6),
                remote: parse_addr(r, v6),
                iface: f[2].to_string(),
                state: f[3].to_string(),
                bytes_in: f[4].parse().unwrap_or(0),
                bytes_out: f[5].parse().unwrap_or(0),
            });
        } else if let Some((name, pid)) = f[1].rsplit_once('.')
            && let Ok(pid) = pid.parse()
        {
            procs.push(Proc { name: name.to_string(), pid, socks: vec![] });
        }
    }
    procs
}

// ---------- what a socket is ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    /// Opened by the app.
    Out,
    /// Accepted by the app on a port it listens on.
    In,
    /// A port open for connections (TCP) or bound to receive (UDP).
    Listen,
}

impl Dir {
    fn id(self) -> &'static str {
        match self {
            Dir::Out => "out",
            Dir::In => "in",
            Dir::Listen => "listen",
        }
    }
}

/// The TCP ports some process listens on. Of every process: a server may accept in a child
/// (sshd, nginx, php-fpm) that has no listening socket of its own.
pub fn listening(procs: &[Proc]) -> HashSet<u16> {
    procs.iter().flat_map(|p| &p.socks).filter(|s| s.state == "Listen" && s.proto.starts_with("tcp")).filter_map(|s| s.local.port).collect()
}

/// The direction of each socket worth showing (UDP sockets bound to nothing are dropped).
pub fn classify<'a>(p: &'a Proc, listening: &HashSet<u16>) -> Vec<(&'a Sock, Dir)> {
    p.socks
        .iter()
        .filter_map(|s| {
            let tcp = s.proto.starts_with("tcp");
            let dir = if tcp && s.state == "Listen" {
                Dir::Listen
            } else if s.remote.ip.is_none() {
                // UDP: bound to a port, or not bound at all (dropped).
                s.local.port?;
                Dir::Listen
            } else if tcp && s.local.port.is_some_and(|p| listening.contains(&p)) {
                Dir::In
            } else {
                Dir::Out
            };
            Some((s, dir))
        })
        .collect()
}

fn ip_of(s: &str) -> Option<IpAddr> {
    s.split('%').next()?.parse().ok()
}

pub fn is_loopback(ip: Option<&str>, iface: &str) -> bool {
    iface == "lo0" || ip.and_then(ip_of).is_some_and(|a| a.is_loopback())
}

/// Not worth a reverse lookup or an alert: this Mac, the LAN, NetBird.
fn is_local(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || crate::menubar::is_netbird(&a.to_string()),
        IpAddr::V6(a) => a.is_loopback() || a.is_unspecified() || (a.segments()[0] & 0xffc0) == 0xfe80 || (a.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// `fra16s50-in-f14.1e100.net` → `1e100.net`: the same service behind many addresses.
pub fn domain(host: &str) -> String {
    let h = host.trim_end_matches('.');
    let l: Vec<&str> = h.split('.').collect();
    if l.len() <= 2 {
        return h.to_string();
    }
    let n = l.len();
    let take = if l[n - 1].len() == 2 && ["co", "com", "org", "net", "gov", "ac", "edu"].contains(&l[n - 2]) { 3 } else { 2 };
    l[n - take..].join(".")
}

// ---------- reverse DNS ----------

/// Reverse lookups in one thread, cached (None: no name). Through the system's resolver.
struct Dns {
    cache: Mutex<HashMap<IpAddr, Option<String>>>,
    pending: Mutex<HashSet<IpAddr>>,
    tx: Mutex<Option<Sender<IpAddr>>>,
}

fn dns() -> &'static Dns {
    static D: OnceLock<Dns> = OnceLock::new();
    D.get_or_init(|| Dns { cache: Mutex::new(HashMap::new()), pending: Mutex::new(HashSet::new()), tx: Mutex::new(None) })
}

/// Some(name or None) once looked up; None while waiting (asked now).
fn host_of(ip: IpAddr) -> Option<Option<String>> {
    if ip.is_loopback() || ip.is_unspecified() {
        return Some(None);
    }
    let d = dns();
    if let Some(h) = d.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&ip) {
        return Some(h.clone());
    }
    if !d.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(ip) {
        return None;
    }
    let mut tx = d.tx.lock().unwrap_or_else(|e| e.into_inner());
    if tx.is_none() {
        let (t, rx) = mpsc::channel::<IpAddr>();
        let _ = std::thread::Builder::new().name("netwatch-dns".into()).spawn(move || {
            for ip in rx {
                let name = reverse(ip);
                let d = dns();
                let mut c = d.cache.lock().unwrap_or_else(|e| e.into_inner());
                if c.len() > 5000 {
                    c.clear();
                }
                c.insert(ip, name);
                d.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&ip);
            }
        });
        *tx = Some(t);
    }
    if let Some(t) = tx.as_ref() {
        let _ = t.send(ip);
    }
    None
}

/// The name of an address (getnameinfo with NI_NAMEREQD), None without one.
#[cfg(unix)]
pub fn reverse(ip: IpAddr) -> Option<String> {
    use std::mem::{size_of, zeroed};
    let mut host = [0 as libc::c_char; 1025];
    // SAFETY: zeroed sockaddr structs filled with the address; getnameinfo writes at most
    // `host.len()` bytes, NUL included.
    let rc = unsafe {
        match ip {
            IpAddr::V4(a) => {
                let mut sa: libc::sockaddr_in = zeroed();
                sa.sin_family = libc::AF_INET as _;
                sa.sin_addr = libc::in_addr { s_addr: u32::from_ne_bytes(a.octets()) };
                #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
                {
                    sa.sin_len = size_of::<libc::sockaddr_in>() as u8;
                }
                libc::getnameinfo(&sa as *const _ as *const libc::sockaddr, size_of::<libc::sockaddr_in>() as libc::socklen_t, host.as_mut_ptr(), host.len() as _, std::ptr::null_mut(), 0, libc::NI_NAMEREQD)
            }
            IpAddr::V6(a) => {
                let mut sa: libc::sockaddr_in6 = zeroed();
                sa.sin6_family = libc::AF_INET6 as _;
                sa.sin6_addr = libc::in6_addr { s6_addr: a.octets() };
                #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
                {
                    sa.sin6_len = size_of::<libc::sockaddr_in6>() as u8;
                }
                libc::getnameinfo(&sa as *const _ as *const libc::sockaddr, size_of::<libc::sockaddr_in6>() as libc::socklen_t, host.as_mut_ptr(), host.len() as _, std::ptr::null_mut(), 0, libc::NI_NAMEREQD)
            }
        }
    };
    if rc != 0 {
        return None;
    }
    // SAFETY: getnameinfo succeeded, so `host` holds a NUL-terminated string.
    let s = unsafe { std::ffi::CStr::from_ptr(host.as_ptr()) }.to_string_lossy().into_owned();
    (!s.is_empty() && s.parse::<IpAddr>().is_err()).then_some(s)
}

#[cfg(not(unix))]
pub fn reverse(_ip: IpAddr) -> Option<String> {
    None
}

// ---------- readings ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conn {
    pub app: String,
    pub pid: u32,
    /// `TCP`, `UDP`, `QUIC`.
    pub proto: String,
    /// IPv6 (the same port is often open twice, IPv4 and IPv6).
    pub v6: bool,
    /// Tells apart sockets otherwise identical (the same port bound on two interfaces).
    pub n: u32,
    pub dir: Dir,
    pub local_ip: Option<String>,
    pub local_port: Option<u16>,
    pub remote_ip: Option<String>,
    pub remote_port: Option<u16>,
    /// The remote address's name, once looked up.
    pub host: Option<String>,
    pub iface: String,
    pub state: String,
    pub bytes_in: u64,
    pub bytes_out: u64,
    /// Bytes per second since the last reading.
    pub rx: f64,
    pub tx: f64,
    pub loopback: bool,
    pub netbird: bool,
    /// When this app first had this destination (history), unix seconds.
    pub first_seen: Option<i64>,
    /// The app's `.app` (or executable): what the application firewall blocks.
    pub exe: Option<String>,
    /// Open toward an address a block applied should stop: the block is not working (the rule
    /// id).
    pub leak: Option<String>,
    #[serde(skip)]
    d_in: u64,
    #[serde(skip)]
    d_out: u64,
    /// The name lookup is done (or not needed): the connection can go in the history.
    #[serde(skip)]
    named: bool,
}

/// One socket across readings: pid, protocol, local and remote address, interface, and which
/// of the identical ones.
type Key = (u32, String, String, String, String, u32);

#[derive(Default)]
struct Reader {
    prev: HashMap<Key, (u64, u64)>,
    at: Option<Instant>,
    names: HashMap<u32, (String, Option<String>)>,
}

static READER: Mutex<Option<Reader>> = Mutex::new(None);

/// The name of the app a process belongs to: its `.app` bundle (Helpers included), else its
/// executable; nettop's cut name if the path can't be read. With the path of the bundle (the
/// outermost) or of the executable, for the application firewall.
fn app_of(pid: u32, short: &str) -> (String, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the buffer is as long as declared; proc_pidpath writes at most that.
        let n = unsafe { libc::proc_pidpath(pid as libc::c_int, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32) };
        if n > 0 {
            let exe = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
            let path = std::path::PathBuf::from(&exe);
            let app = crate::sysmon::app_name(Some(&path), "");
            if !app.is_empty() {
                return (app, Some(bundle_of(&exe)));
            }
            if let Some(f) = path.file_name() {
                return (f.to_string_lossy().into_owned(), Some(exe));
            }
        }
    }
    let _ = pid;
    (short.to_string(), None)
}

/// `/Applications/Foo.app/Contents/…/Bar.app/Contents/MacOS/Bar` → `/Applications/Foo.app`.
pub fn bundle_of(exe: &str) -> String {
    match exe.find(".app/") {
        Some(i) => exe[..i + 4].to_string(),
        None => exe.to_string(),
    }
}

/// The connections in these readings of nettop, with speeds against the reader's last ones.
fn connections(r: &mut Reader, procs: &[Proc], now: Instant) -> Vec<Conn> {
    let dt = r.at.map(|t| now.duration_since(t).as_secs_f64()).filter(|d| *d > 0.2);
    let mut prev = std::mem::take(&mut r.prev);
    let mut out = vec![];
    let pids: HashSet<u32> = procs.iter().map(|p| p.pid).collect();
    r.names.retain(|pid, _| pids.contains(pid));
    let ports = listening(procs);
    for p in procs {
        let (app, exe) = r.names.entry(p.pid).or_insert_with(|| app_of(p.pid, &p.name)).clone();
        let mut twins: HashMap<(String, String, String, String), u32> = HashMap::new();
        for (s, dir) in classify(p, &ports) {
            let n = twins.entry((s.proto.clone(), s.local.text(), s.remote.text(), s.iface.clone())).or_insert(0);
            *n += 1;
            let n = *n - 1;
            let key: Key = (p.pid, s.proto.clone(), s.local.text(), s.remote.text(), s.iface.clone(), n);
            let (d_in, d_out) = match prev.remove(&key) {
                Some((i, o)) => (s.bytes_in.saturating_sub(i), s.bytes_out.saturating_sub(o)),
                // New since the last reading: all its bytes are new (none at the first reading).
                None if r.at.is_some() => (s.bytes_in, s.bytes_out),
                None => (0, 0),
            };
            r.prev.insert(key, (s.bytes_in, s.bytes_out));
            let remote_ip = s.remote.ip.clone();
            let loopback = is_loopback(remote_ip.as_deref().or(s.local.ip.as_deref()), &s.iface);
            let (host, named) = match remote_ip.as_deref().and_then(ip_of) {
                Some(ip) if !loopback => match host_of(ip) {
                    Some(h) => (h, true),
                    None => (None, false),
                },
                _ => (None, true),
            };
            let netbird = [&remote_ip, &s.local.ip].into_iter().flatten().any(|ip| crate::menubar::is_netbird(ip));
            let proto = s.proto.trim_end_matches(['4', '6']).to_uppercase();
            out.push(Conn {
                app: app.clone(),
                pid: p.pid,
                v6: s.proto.ends_with('6'),
                n,
                state: if proto == "TCP" { s.state.clone() } else { String::new() },
                proto,
                dir,
                local_ip: s.local.ip.clone(),
                local_port: s.local.port,
                remote_ip,
                remote_port: s.remote.port,
                host,
                iface: s.iface.clone(),
                bytes_in: s.bytes_in,
                bytes_out: s.bytes_out,
                rx: dt.map(|d| d_in as f64 / d).unwrap_or(0.0),
                tx: dt.map(|d| d_out as f64 / d).unwrap_or(0.0),
                loopback,
                netbird,
                first_seen: None,
                exe: exe.clone(),
                leak: None,
                d_in,
                d_out,
                named,
            });
        }
    }
    r.at = Some(now);
    out
}

/// Runs nettop for TCP and UDP (QUIC included).
#[cfg(target_os = "macos")]
fn run_nettop() -> Result<Vec<Proc>> {
    let mut procs = vec![];
    for m in ["tcp", "udp"] {
        let out = std::process::Command::new("/usr/bin/nettop").args(["-L", "1", "-x", "-n", "-m", m]).output()?;
        if !out.status.success() {
            anyhow::bail!("nettop non riuscito: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        procs.extend(parse_nettop(&String::from_utf8_lossy(&out.stdout)));
    }
    // The same process in both: its sockets together.
    let mut by_pid: Vec<Proc> = vec![];
    for p in procs {
        match by_pid.iter_mut().find(|q| q.pid == p.pid) {
            Some(q) => q.socks.extend(p.socks),
            None => by_pid.push(p),
        }
    }
    Ok(by_pid)
}

#[cfg(not(target_os = "macos"))]
fn run_nettop() -> Result<Vec<Proc>> {
    anyhow::bail!("Le connessioni si leggono solo su macOS")
}

fn read_now() -> Result<Vec<Conn>> {
    let procs = run_nettop()?;
    let mut g = READER.lock().unwrap_or_else(|e| e.into_inner());
    Ok(connections(g.get_or_insert_with(Reader::default), &procs, Instant::now()))
}

// ---------- settings ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetwatchSettings {
    /// Notify a host never contacted by an app, or a new listening port.
    #[serde(default)]
    pub alerts: bool,
    /// Since when the alerts learn (unix seconds): they notify from 24 hours later.
    #[serde(default)]
    pub learn_since: Option<i64>,
    /// Apps without alerts.
    #[serde(default)]
    pub muted: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetwatchState {
    pub settings: NetwatchSettings,
    /// The connections can be read here (macOS).
    pub available: bool,
    /// While learning: when the alerts start (unix seconds).
    pub learning_until: Option<i64>,
    /// The oldest destination in the history: «nuova» means something only a day after it.
    pub history_since: Option<i64>,
}

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

static SETTINGS: Mutex<Option<NetwatchSettings>> = Mutex::new(None);

async fn settings(store: &crate::store::Store) -> NetwatchSettings {
    if let Some(s) = SETTINGS.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return s;
    }
    let s: NetwatchSettings = store.get_setting(SETTINGS_KEY).await.ok().flatten().unwrap_or_default();
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    s
}

async fn state(store: &crate::store::Store, s: NetwatchSettings) -> NetwatchState {
    let learning_until = s.learn_since.map(|t| t + LEARN_S).filter(|t| s.alerts && *t > now_s());
    let history_since = sqlx::query_scalar::<_, Option<i64>>("SELECT MIN(first_seen) FROM netconn").fetch_one(store.pool()).await.ok().flatten();
    NetwatchState { settings: s, available: cfg!(target_os = "macos"), learning_until, history_since }
}

pub async fn get(store: &crate::store::Store) -> NetwatchState {
    state(store, settings(store).await).await
}

pub async fn set(store: &crate::store::Store, mut s: NetwatchSettings) -> Result<NetwatchState> {
    if s.alerts && s.learn_since.is_none() {
        s.learn_since = Some(now_s());
    }
    s.muted.sort();
    s.muted.dedup();
    store.set_setting(SETTINGS_KEY, Some(&s)).await?;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    Ok(state(store, s).await)
}

// ---------- history and alerts ----------

/// What a connection is in the history: the app, the direction and the far end (for incoming
/// ones the port of the service, not the caller's).
fn hist_key(c: &Conn) -> (String, u16) {
    match c.dir {
        Dir::Listen => (String::new(), c.local_port.unwrap_or(0)),
        Dir::In => (c.remote_ip.clone().unwrap_or_default(), c.local_port.unwrap_or(0)),
        Dir::Out => (c.remote_ip.clone().unwrap_or_default(), c.remote_port.unwrap_or(0)),
    }
}

/// A new connection worth a notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub app: String,
    pub text: String,
}

/// Records the connections (loopback aside, and the outgoing ones once their name is known) and
/// sets their `first_seen`. Returns the new destinations: for an app a domain (or address) it never
/// had, a port it never listened on, or a connection from the internet on a new port.
pub async fn record(pool: &sqlx::SqlitePool, conns: &mut [Conn], now: i64) -> Result<Vec<Alert>> {
    let mut alerts = vec![];
    let mut tx = pool.begin().await?;
    for c in conns.iter_mut() {
        // Ports from the ephemeral range change at every start of the app: not a destination.
        let ephemeral = c.dir == Dir::Listen && c.local_port.is_none_or(|p| p >= EPHEMERAL);
        if c.loopback || !c.named || ephemeral {
            continue;
        }
        let (remote, port) = hist_key(c);
        let row = sqlx::query(
            "INSERT INTO netconn (app, dir, proto, remote, port, host, first_seen, last_seen, samples, bytes_in, bytes_out) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?) \
             ON CONFLICT (app, dir, proto, remote, port) DO UPDATE SET host = COALESCE(excluded.host, host), last_seen = excluded.last_seen, \
             samples = samples + 1, bytes_in = bytes_in + excluded.bytes_in, bytes_out = bytes_out + excluded.bytes_out \
             RETURNING first_seen, samples",
        )
        .bind(&c.app)
        .bind(c.dir.id())
        .bind(&c.proto)
        .bind(&remote)
        .bind(port as i64)
        .bind(&c.host)
        .bind(now)
        .bind(now)
        .bind(c.d_in as i64)
        .bind(c.d_out as i64)
        .fetch_one(&mut *tx)
        .await?;
        c.first_seen = Some(row.get::<i64, _>(0));
        if row.get::<i64, _>(1) != 1 {
            continue;
        }
        // First time for this exact row: new for the app too?
        let text = match c.dir {
            Dir::Listen => Some(format!("ascolta sulla porta {port} ({})", c.proto)),
            Dir::Out => {
                // The same service: the same domain, or without a name the same network.
                let dom = c.host.as_deref().map(domain);
                let net = format!("{}%", net_prefix(&remote));
                let seen: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM netconn WHERE app = ? AND dir = 'out' AND NOT (proto = ? AND remote = ? AND port = ?) \
                     AND (remote LIKE ? OR (? IS NOT NULL AND (host = ? OR host LIKE '%.' || ?)))",
                )
                .bind(&c.app)
                .bind(&c.proto)
                .bind(&remote)
                .bind(port as i64)
                .bind(&net)
                .bind(&dom)
                .bind(&dom)
                .bind(&dom)
                .fetch_one(&mut *tx)
                .await?;
                let local = c.remote_ip.as_deref().and_then(ip_of).is_some_and(|ip| is_local(&ip));
                (seen == 0 && !local).then(|| format!("si collega a {} (porta {port})", c.host.clone().unwrap_or_else(|| remote.clone())))
            }
            Dir::In => {
                let local = c.remote_ip.as_deref().and_then(ip_of).is_some_and(|ip| is_local(&ip));
                (!local).then(|| format!("riceve una connessione da {} sulla porta {port}", c.host.clone().unwrap_or_else(|| remote.clone())))
            }
        };
        if let Some(text) = text {
            alerts.push(Alert { app: c.app.clone(), text });
        }
    }
    tx.commit().await?;
    Ok(alerts)
}

/// The network of an address, for a destination without a name: `1.2.3.` (a /24), or the first
/// three groups of an IPv6 one (a /48).
fn net_prefix(ip: &str) -> String {
    if ip.contains(':') {
        let g: Vec<&str> = ip.splitn(4, ':').collect();
        return if g.len() == 4 { format!("{}:{}:{}:", g[0], g[1], g[2]) } else { ip.to_string() };
    }
    match ip.rsplit_once('.') {
        Some((net, _)) => format!("{net}."),
        None => ip.to_string(),
    }
}

pub async fn prune(pool: &sqlx::SqlitePool, now: i64) -> Result<u64> {
    Ok(sqlx::query("DELETE FROM netconn WHERE last_seen < ?").bind(now - KEEP_S).execute(pool).await?.rows_affected())
}

/// Notifications for the new connections, if the alerts are on, learnt and the app not muted.
fn notify(app: &AppHandle, s: &NetwatchSettings, alerts: Vec<Alert>, now: i64) {
    if !s.alerts || s.learn_since.is_none_or(|t| now < t + LEARN_S) {
        return;
    }
    let mut per_app: HashMap<&str, usize> = HashMap::new();
    let alerts: Vec<&Alert> = alerts.iter().filter(|a| !s.muted.contains(&a.app)).collect();
    let shown: Vec<&&Alert> = alerts
        .iter()
        .filter(|a| {
            let n = per_app.entry(&a.app).or_insert(0);
            *n += 1;
            *n <= MAX_PER_APP
        })
        .take(MAX_ALERTS)
        .collect();
    for a in &shown {
        crate::monitor::notify(app, &format!("Connessione nuova: {}", a.app), &a.text);
    }
    if alerts.len() > shown.len() {
        crate::monitor::notify(app, "Connessioni nuove", &format!("Altre {} connessioni nuove: vedi Questo Mac → Connessioni", alerts.len() - shown.len()));
    }
}

/// Reads the connections now, records them and notifies the new ones.
pub async fn snapshot(app: &AppHandle) -> Result<Vec<Conn>> {
    let mut conns = tokio::task::spawn_blocking(read_now).await??;
    let state = app.state::<AppState>();
    let s = settings(&state.store).await;
    let now = now_s();
    // Open toward a blocked address: the block is not working.
    let (_, applied) = crate::netblock::load(&state.store).await;
    if let Some(a) = applied.filter(|a| !a.addrs.is_empty()) {
        // TCP only: a UDP socket stays «connected» while its packets are dropped.
        for c in conns.iter_mut().filter(|c| c.dir == Dir::Out && c.proto == "TCP" && c.state == "Established") {
            c.leak = c.remote_ip.as_deref().and_then(|ip| crate::netblock::leak(&a, ip, c.remote_port));
        }
    }
    // The connections are shown even if the history can't be written.
    match record(state.store.pool(), &mut conns, now).await {
        Ok(alerts) => notify(app, &s, alerts, now),
        Err(e) => log::warn!("connessioni: storico non aggiornato: {e}"),
    }
    Ok(conns)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistRow {
    pub app: String,
    pub dir: String,
    pub proto: String,
    pub remote: String,
    pub port: i64,
    pub host: Option<String>,
    pub first_seen: i64,
    pub last_seen: i64,
    pub bytes_in: i64,
    pub bytes_out: i64,
}

/// The history, most recent first; `search` in the app, the host or the address.
pub async fn history(pool: &sqlx::SqlitePool, search: &str, limit: i64) -> Result<Vec<HistRow>> {
    let like = format!("%{}%", search.trim());
    let rows = sqlx::query(
        "SELECT app, dir, proto, remote, port, host, first_seen, last_seen, bytes_in, bytes_out FROM netconn \
         WHERE app LIKE ? OR remote LIKE ? OR IFNULL(host, '') LIKE ? ORDER BY last_seen DESC LIMIT ?",
    )
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(limit.clamp(1, 5000))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| HistRow {
            app: r.get(0),
            dir: r.get(1),
            proto: r.get(2),
            remote: r.get(3),
            port: r.get(4),
            host: r.get(5),
            first_seen: r.get(6),
            last_seen: r.get(7),
            bytes_in: r.get(8),
            bytes_out: r.get(9),
        })
        .collect())
}

/// With the alerts on, reads every 10 s in the background (the tab reads on its own while open);
/// stops with the screen locked. Prunes the history at start and every day.
pub fn start(app: &AppHandle) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut pruned = 0i64;
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let state = app.state::<AppState>();
            let now = now_s();
            if now - pruned > 24 * 3600 {
                pruned = now;
                if let Err(e) = prune(state.store.pool(), now).await {
                    log::warn!("connessioni: pulizia dello storico non riuscita: {e}");
                }
            }
            if !settings(&state.store).await.alerts || crate::lockwatch::screen_locked() {
                continue;
            }
            if let Err(e) = snapshot(&app).await {
                log::warn!("connessioni: lettura non riuscita: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCP: &str = include_str!("../tests/fixtures/netwatch/nettop-tcp.csv");
    const UDP: &str = include_str!("../tests/fixtures/netwatch/nettop-udp.csv");

    fn find<'a>(procs: &'a [Proc], name: &str) -> &'a Proc {
        procs.iter().find(|p| p.name == name).unwrap()
    }

    #[test]
    fn addresses() {
        assert_eq!(parse_addr("192.168.1.10:54387", false), Addr { ip: Some("192.168.1.10".into()), port: Some(54387) });
        assert_eq!(parse_addr("*:*", false), Addr { ip: None, port: None });
        assert_eq!(parse_addr("::1.8021", true), Addr { ip: Some("::1".into()), port: Some(8021) });
        assert_eq!(parse_addr("*.7000", true), Addr { ip: None, port: Some(7000) });
        assert_eq!(parse_addr("*.*", true), Addr { ip: None, port: None });
    }

    #[test]
    fn tcp_sample() {
        let procs = parse_nettop(TCP);
        // Names with spaces and dots: the pid is after the last dot.
        let chrome = find(&procs, "Google Chrome H");
        assert_eq!(chrome.pid, 5777);
        assert_eq!(chrome.socks.len(), 10);
        assert_eq!(find(&procs, "com.apple.WebKi").pid, 13252);
        let apsd = find(&procs, "apsd");
        assert_eq!(
            apsd.socks[0],
            Sock {
                proto: "tcp4".into(),
                local: Addr { ip: Some("192.168.1.10".into()), port: Some(54387) },
                remote: Addr { ip: Some("17.57.146.29".into()), port: Some(5223) },
                iface: "en0".into(),
                state: "Established".into(),
                bytes_in: 23276,
                bytes_out: 64433,
            }
        );
        // System processes are there without root.
        assert!(procs.iter().any(|p| p.name == "launchd" && p.pid == 1));
    }

    #[test]
    fn directions() {
        let procs = parse_nettop(TCP);
        // rapportd listens on 57406 and was called on it: incoming.
        let r = classify(find(&procs, "rapportd"), &listening(&procs));
        let dirs: Vec<Dir> = r.iter().map(|(_, d)| *d).collect();
        assert_eq!(dirs, [Dir::Listen, Dir::Listen, Dir::In]);
        assert_eq!(r[2].0.remote.ip.as_deref(), Some("192.168.1.20"));
        // ssh opened its connection: outgoing.
        assert_eq!(classify(find(&procs, "ssh"), &listening(&procs))[0].1, Dir::Out);
        // java: listens on 63343, 5990 and 57417, was called on each, and calls itself.
        let j = classify(find(&procs, "java"), &listening(&procs));
        assert_eq!(j.iter().filter(|(_, d)| *d == Dir::Listen).count(), 3);
        assert_eq!(j.iter().filter(|(_, d)| *d == Dir::In).count(), 3);
        assert_eq!(j.iter().filter(|(_, d)| *d == Dir::Out).count(), 2);
        let udp = parse_nettop(UDP);
        // UDP: bound ports listen, unbound sockets are dropped, QUIC with a remote goes out.
        let mdns = classify(find(&udp, "mDNSResponder"), &listening(&udp));
        assert_eq!(mdns.iter().map(|(s, d)| (s.local.port, *d)).collect::<Vec<_>>(), [(Some(5353), Dir::Listen), (Some(5353), Dir::Listen)]);
        assert!(classify(find(&udp, "airportd"), &listening(&udp)).is_empty());
        let q = classify(find(&udp, "nsurlsessiond"), &listening(&udp));
        assert_eq!((q[0].0.proto.as_str(), q[0].1), ("quic4", Dir::Out));
    }

    #[test]
    fn child_accepts() {
        // sshd listens; the child that got the call has no listening socket: still incoming.
        let out = "time,,interface,state,bytes_in,bytes_out,\n\
                   1,sshd.100,,,0,0,\n1,tcp4 *:22<->*:*,,Listen,,,\n\
                   1,sshd-session.200,,,10,10,\n1,tcp4 192.168.1.10:22<->203.0.113.5:51234,en0,Established,10,10,\n";
        let procs = parse_nettop(out);
        assert_eq!(classify(&procs[1], &listening(&procs))[0].1, Dir::In);
    }

    #[test]
    fn twin_sockets() {
        // The same port twice (IPv4 and IPv6, or two interfaces): two rows, each with its own bytes.
        let mut r = Reader::default();
        let out = "1,mDNSResponder.466,,,0,0,\n1,udp4 *:5353<->*:*,en0,WiFi,100,0,\n1,udp4 *:5353<->*:*,en0,WiFi,5000,0,\n1,udp6 *.5353<->*.*,lo0,Loop,7,0,\n";
        let t0 = Instant::now();
        let a = connections(&mut r, &parse_nettop(out), t0);
        assert_eq!(a.iter().map(|c| (c.v6, c.n)).collect::<Vec<_>>(), [(false, 0), (false, 1), (true, 0)]);
        let b = connections(&mut r, &parse_nettop(&out.replace(",100,", ",300,")), t0 + Duration::from_secs(1));
        assert_eq!(b.iter().map(|c| c.d_in).collect::<Vec<_>>(), [200, 0, 0]);
    }

    #[test]
    fn networks() {
        assert_eq!(net_prefix("172.64.153.110"), "172.64.153.");
        assert_eq!(net_prefix("2a00:1450:4001:82a::200e"), "2a00:1450:4001:");
    }

    #[test]
    fn speeds_and_flags() {
        let mut r = Reader::default();
        let procs = parse_nettop(TCP);
        let t0 = Instant::now();
        let first = connections(&mut r, &procs, t0);
        assert!(first.iter().all(|c| c.rx == 0.0 && c.d_in == 0));
        // Two seconds later ssh has received 2000 bytes more.
        let mut later = procs.clone();
        later.iter_mut().find(|p| p.name == "ssh").unwrap().socks[0].bytes_in += 2000;
        let second = connections(&mut r, &later, t0 + Duration::from_secs(2));
        let ssh = second.iter().find(|c| c.pid == 5596).unwrap();
        assert_eq!((ssh.rx, ssh.tx, ssh.d_in), (1000.0, 0.0, 2000));
        assert!(ssh.netbird && !ssh.loopback);
        assert_eq!((ssh.proto.as_str(), ssh.state.as_str(), ssh.dir), ("TCP", "Established", Dir::Out));
        let node = second.iter().find(|c| c.pid == 13158).unwrap();
        assert!(node.loopback && node.named);
    }

    #[test]
    fn bundles() {
        assert_eq!(bundle_of("/Applications/Google Chrome.app/Contents/Frameworks/X.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"), "/Applications/Google Chrome.app");
        assert_eq!(bundle_of("/usr/sbin/sshd"), "/usr/sbin/sshd");
    }

    #[test]
    fn domains() {
        assert_eq!(domain("fra16s50-in-f14.1e100.net"), "1e100.net");
        assert_eq!(domain("www.bbc.co.uk."), "bbc.co.uk");
        assert_eq!(domain("example.com"), "example.com");
    }

    #[test]
    fn reverse_lookup() {
        assert!(host_of("127.0.0.1".parse().unwrap()) == Some(None));
        // The system's resolver names the loopback (/etc/hosts); an address without a name is None.
        #[cfg(unix)]
        assert!(reverse("127.0.0.1".parse().unwrap()).is_some());
    }

    fn conn(app: &str, dir: Dir, ip: &str, port: u16, host: Option<&str>) -> Conn {
        Conn {
            app: app.into(),
            pid: 1,
            proto: "TCP".into(),
            v6: false,
            n: 0,
            dir,
            local_ip: Some("192.168.1.10".into()),
            local_port: Some(if dir == Dir::Out { 50000 } else { port }),
            remote_ip: (dir != Dir::Listen).then(|| ip.to_string()),
            remote_port: Some(if dir == Dir::Out { port } else { 50001 }),
            host: host.map(str::to_string),
            iface: "en0".into(),
            state: "Established".into(),
            bytes_in: 0,
            bytes_out: 0,
            rx: 0.0,
            tx: 0.0,
            loopback: false,
            netbird: false,
            first_seen: None,
            exe: None,
            leak: None,
            d_in: 100,
            d_out: 10,
            named: true,
        }
    }

    #[tokio::test]
    async fn history_and_alerts() {
        let dir = std::env::temp_dir().join(format!("connector-netwatch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("app.db")).await.unwrap();
        let pool = store.pool();
        let mut a = vec![conn("Chrome", Dir::Out, "142.250.1.1", 443, Some("fra1.1e100.net")), conn("Chrome", Dir::Listen, "", 9222, None)];
        let al = record(pool, &mut a, 1000).await.unwrap();
        assert_eq!(al.len(), 2);
        assert_eq!(a[0].first_seen, Some(1000));
        // Same again: known, bytes added, first_seen kept.
        let al = record(pool, &mut a, 1010).await.unwrap();
        assert!(al.is_empty());
        assert_eq!(a[0].first_seen, Some(1000));
        // Another address of the same service: not new for the app.
        let mut b = vec![conn("Chrome", Dir::Out, "142.250.9.9", 443, Some("muc2.1e100.net"))];
        assert!(record(pool, &mut b, 1020).await.unwrap().is_empty());
        // The same service for another app, a new one for Chrome: new.
        let mut c = vec![conn("Mail", Dir::Out, "142.250.1.1", 443, Some("fra1.1e100.net")), conn("Chrome", Dir::Out, "1.2.3.4", 443, Some("evil.example"))];
        let al = record(pool, &mut c, 1030).await.unwrap();
        assert_eq!(al.iter().map(|a| a.app.as_str()).collect::<Vec<_>>(), ["Mail", "Chrome"]);
        assert_eq!(al[1].text, "si collega a evil.example (porta 443)");
        // The LAN and incoming calls from it: recorded, no alert.
        let mut d = vec![conn("Chrome", Dir::Out, "192.168.1.20", 8080, None), conn("rapportd", Dir::In, "192.168.1.20", 57406, None)];
        assert!(record(pool, &mut d, 1040).await.unwrap().is_empty());
        assert!(d[1].first_seen.is_some());
        // Loopback and names still looked up: not recorded.
        let mut e = vec![Conn { loopback: true, ..conn("node", Dir::Out, "127.0.0.1", 1420, None) }, Conn { named: false, ..conn("Mail", Dir::Out, "5.6.7.8", 993, None) }];
        assert!(record(pool, &mut e, 1050).await.unwrap().is_empty());
        assert!(e.iter().all(|c| c.first_seen.is_none()));
        // A port from the ephemeral range: not recorded. Without a name, the same /24 is not new.
        let mut f = vec![conn("Chrome", Dir::Listen, "", 60354, None), conn("Slack", Dir::Out, "172.64.153.110", 443, None)];
        assert_eq!(record(pool, &mut f, 1060).await.unwrap().len(), 1);
        assert!(f[0].first_seen.is_none());
        let mut g = vec![conn("Slack", Dir::Out, "172.64.153.7", 443, None)];
        assert!(record(pool, &mut g, 1070).await.unwrap().is_empty());
        let h = history(pool, "", 100).await.unwrap();
        assert_eq!(h.len(), 9);
        let fra = h.iter().find(|r| r.app == "Chrome" && r.remote == "142.250.1.1").unwrap();
        assert_eq!((fra.first_seen, fra.last_seen, fra.bytes_in, fra.host.as_deref()), (1000, 1010, 200, Some("fra1.1e100.net")));
        assert_eq!(history(pool, "evil", 100).await.unwrap().len(), 1);
        // 30 days later the old rows go.
        assert_eq!(prune(pool, 1025 + KEEP_S).await.unwrap(), 3);
    }
}
