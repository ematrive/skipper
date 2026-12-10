//! «CPU e memoria»: who uses the CPU and the memory of a server (or of this computer), every
//! 3 seconds while the panel is open. One long command prints `/proc` (on macOS `ps`, `vm_stat`,
//! `sysctl`, `top`); Rust turns two consecutive readings into a frame: CPU split (user, system,
//! disk wait, steal), memory split, pressure, processes grouped by owner (systemd service,
//! Docker container, user session, app on the Mac) and advisories with an optional command.
//!
//! Everything here only reads: the commands go to the UI, which types them into a terminal
//! (the user presses Enter) or hands them to an agent. Skipper never runs them.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex as StdMutex};

use anyhow::Result;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::ssh::{SshPool, SshTarget};

/// Commands longer than this are cut (the UI shows one line anyway).
const MAX_ARGS: usize = 400;
const GIB: u64 = 1024 * 1024 * 1024;

/// The block end is written `@@""end` so the script text (visible in `ps` as our own process)
/// never contains the marker; the script's process is recognised by it and left out.
const OURS: &str = "@@\"\"end";

/// Linux (server, or this computer when it is not a Mac). A first reading after 1 second, then
/// every 3 seconds, at the lowest priority; 600 readings (30 minutes) and it stops by itself, the
/// stream starts it again while the panel is open. Container names every 20 readings.
pub const LINUX_SCRIPT: &str = r#"export LC_ALL=C; renice -n 19 $$ >/dev/null 2>&1
echo @@info; nproc; getconf PAGESIZE; getconf CLK_TCK
echo @@fpm; grep -H -E '^[[:space:]]*pm\.max_children[[:space:]]*=' /etc/php/*/fpm/pool.d/*.conf 2>/dev/null
echo @@redis; for f in /etc/redis/redis.conf /etc/redis.conf; do [ -r "$f" ] && { echo "file $f"; grep -E '^[[:space:]]*maxmemory[[:space:]]' "$f"; }; done
echo @@""end
i=0; while [ $i -lt 600 ]; do
if [ $((i % 20)) -eq 0 ]; then echo @@docker; command -v docker >/dev/null 2>&1 && timeout 5 docker ps --no-trunc --format '{{.ID}} {{.Names}}' 2>/dev/null; fi
echo @@up; cat /proc/uptime; echo @@stat; head -1 /proc/stat; echo @@load; cat /proc/loadavg
echo @@mem; cat /proc/meminfo
echo @@psi; for r in cpu memory io; do [ -r /proc/pressure/$r ] && echo "$r $(head -1 /proc/pressure/$r)"; done
echo @@pstat; cat /proc/[0-9]*/stat 2>/dev/null
echo @@swap; grep -H '^VmSwap:' /proc/[0-9]*/status 2>/dev/null
echo @@cg; grep -H '' /proc/[0-9]*/cgroup 2>/dev/null
echo @@ps; ps -eo pid=,user:32=,args= 2>/dev/null
echo @@""end; i=$((i+1)); if [ $i -eq 1 ]; then sleep 1; else sleep 3; fi; done
"#;

/// macOS: `ps` already gives a %CPU per process; `top -l 2` measures user/sys over 1 second
/// (its first sample is not an interval, the second one is).
pub const MAC_SCRIPT: &str = r#"export LC_ALL=C; renice -n 19 $$ >/dev/null 2>&1
i=0; while [ $i -lt 600 ]; do
echo @@info; sysctl -n hw.ncpu hw.memsize
echo @@vm; vm_stat
echo @@swapusage; sysctl -n vm.swapusage
echo @@pressure; sysctl -n kern.memorystatus_vm_pressure_level 2>/dev/null
echo @@load; sysctl -n vm.loadavg
echo @@top; top -l 2 -n 0 -s 1 2>/dev/null | grep 'CPU usage'
echo @@ps; ps -axo pid=,ppid=,user=,state=,%cpu=,rss=,etime=,time=,command=
echo @@""end; i=$((i+1)); sleep 2; done
"#;

// ---------- what the UI gets ----------

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CpuSplit {
    /// Percent of the whole machine (all cores = 100).
    pub user: f64,
    pub system: f64,
    pub iowait: f64,
    pub steal: f64,
    pub idle: f64,
    /// False on macOS when `top` gave nothing: only the processes are known.
    pub known: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// `apps`, `cache`, `shared`, `kernel`, `wired`, `compressed`, `free`.
    pub key: String,
    pub label: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemSplit {
    pub total: u64,
    /// What programs can still get without swapping (MemAvailable, as in the Host tile).
    pub available: u64,
    /// The memory from the largest consumer to the free part; they add up to `total`.
    pub segments: Vec<Segment>,
    pub swap_total: u64,
    pub swap_used: u64,
    /// macOS memory pressure: `normale`, `attenzione`, `critica`.
    pub pressure: Option<String>,
}

/// Pressure stall information: share of the last 10 s some task waited for the resource.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Psi {
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    pub io: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub user: String,
    /// R running, S sleeping, D waiting for the disk, Z zombie…
    pub state: String,
    /// 100 = one full core (as in `top`).
    pub cpu: f64,
    pub rss: u64,
    pub swap: u64,
    pub age_secs: u64,
    /// CPU time used since it started.
    pub cpu_secs: u64,
    pub threads: u32,
    pub command: String,
    /// Key of its `ProcGroup`.
    pub group: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcGroup {
    pub key: String,
    /// `service`, `container`, `session`, `app`, `kernel`, `other`.
    pub kind: String,
    /// systemd unit (with `.service`), container name, app or program name.
    pub name: String,
    pub label: String,
    pub cpu: f64,
    pub rss: u64,
    pub swap: u64,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Advisory {
    pub id: String,
    pub label: String,
    pub detail: String,
    /// `info` or `attenzione`.
    pub risk: String,
    /// To check or to fix, typed into a terminal (never run by Skipper).
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcFrame {
    /// Unix milliseconds (this computer's clock).
    pub t: i64,
    pub cores: u32,
    pub load: [f64; 3],
    pub cpu: CpuSplit,
    pub mem: MemSplit,
    pub psi: Option<Psi>,
    /// Largest first by CPU, then by memory.
    pub groups: Vec<ProcGroup>,
    pub procs: Vec<Proc>,
    pub advisories: Vec<Advisory>,
    pub mac: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProcEvent {
    Frame(Box<ProcFrame>),
    Error { message: String },
}

// ---------- Linux parsing ----------

#[derive(Debug, Clone, Default)]
struct Info {
    cores: u32,
    page: u64,
    hz: u64,
    /// PHP version (8.2) → pm.max_children of its pools, summed.
    fpm: HashMap<String, u64>,
    /// A readable redis.conf, and its maxmemory (None = not set).
    redis_conf: Option<Option<u64>>,
}

#[derive(Debug, Clone, Default)]
struct PStat {
    pid: u32,
    comm: String,
    state: String,
    ppid: u32,
    ticks: u64,
    threads: u32,
    start: u64,
    rss_pages: u64,
}

#[derive(Debug, Clone, Default)]
struct Reading {
    uptime: f64,
    /// user, nice, system, idle, iowait, irq, softirq, steal.
    cpu: [u64; 8],
    load: [f64; 3],
    mem: HashMap<String, u64>,
    psi: Option<Psi>,
    procs: Vec<PStat>,
    swap: HashMap<u32, u64>,
    cgroup: HashMap<u32, String>,
    ps: HashMap<u32, (String, String)>,
    docker: Option<HashMap<String, String>>,
}

fn sections(block: &str) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in block.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            out.push((s.trim(), Vec::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push(line);
        }
    }
    out
}

/// `/proc/PID/stat`: the name is in parentheses and may hold spaces or `)`, so the fields
/// start after the last `)`.
fn parse_pstat(line: &str) -> Option<PStat> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    let pid = line[..open].trim().parse().ok()?;
    let comm = line.get(open + 1..close)?.to_string();
    let f: Vec<&str> = line[close + 1..].split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    Some(PStat {
        pid,
        comm,
        state: f.first()?.to_string(),
        ppid: n(1) as u32,
        ticks: n(11) + n(12),
        threads: n(17) as u32,
        start: n(19),
        rss_pages: n(21),
    })
}

/// `/proc/123/status:VmSwap:   1024 kB` or `/proc/123/cgroup:0::/system.slice/x.service`.
fn proc_file_line(line: &str) -> Option<(u32, &str)> {
    let rest = line.strip_prefix("/proc/")?;
    let (pid, rest) = rest.split_once('/')?;
    let (_, value) = rest.split_once(':')?;
    Some((pid.parse().ok()?, value))
}

fn parse_reading(block: &str, info: &mut Info) -> Reading {
    let mut r = Reading::default();
    for (name, lines) in sections(block) {
        match name {
            "info" => {
                let v: Vec<u64> = lines.iter().filter_map(|l| l.trim().parse().ok()).collect();
                info.cores = v.first().copied().unwrap_or(1).max(1) as u32;
                info.page = v.get(1).copied().filter(|p| *p > 0).unwrap_or(4096);
                info.hz = v.get(2).copied().filter(|h| *h > 0).unwrap_or(100);
            }
            "fpm" => {
                for l in lines {
                    // /etc/php/8.2/fpm/pool.d/www.conf:pm.max_children = 5
                    let Some((file, rest)) = l.split_once(':') else { continue };
                    let Some(ver) = file.strip_prefix("/etc/php/").and_then(|v| v.split('/').next()) else { continue };
                    if let Some(n) = rest.split('=').nth(1).and_then(|v| v.trim().parse::<u64>().ok()) {
                        *info.fpm.entry(ver.to_string()).or_default() += n;
                    }
                }
            }
            "redis" => {
                for l in lines {
                    if l.starts_with("file ") {
                        info.redis_conf = Some(None);
                    } else if let Some(v) = l.split_whitespace().nth(1) {
                        let bytes = mem_size(v);
                        info.redis_conf = Some(bytes.filter(|b| *b > 0));
                    }
                }
            }
            "docker" => {
                let mut m = HashMap::new();
                for l in lines {
                    if let Some((id, name)) = l.trim().split_once(' ') {
                        m.insert(id.to_string(), name.trim().to_string());
                    }
                }
                r.docker = Some(m);
            }
            "up" => r.uptime = lines.first().and_then(|l| l.split_whitespace().next()).and_then(|v| v.parse().ok()).unwrap_or(0.0),
            "stat" => {
                if let Some(l) = lines.iter().find(|l| l.starts_with("cpu ")) {
                    for (i, v) in l.split_whitespace().skip(1).take(8).enumerate() {
                        r.cpu[i] = v.parse().unwrap_or(0);
                    }
                }
            }
            "load" => {
                let v: Vec<f64> = lines.first().map(|l| l.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
                for (i, x) in v.into_iter().enumerate() {
                    r.load[i] = x;
                }
            }
            "mem" => {
                for l in lines {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    if f.len() >= 2 {
                        let kb: u64 = f[1].parse().unwrap_or(0);
                        r.mem.insert(f[0].trim_end_matches(':').to_string(), kb * 1024);
                    }
                }
            }
            "psi" => {
                let mut p = Psi::default();
                for l in lines {
                    // cpu some avg10=1.23 avg60=… total=…
                    let mut it = l.split_whitespace();
                    let res = it.next().unwrap_or("");
                    let avg = it.find_map(|x| x.strip_prefix("avg10=")).and_then(|v| v.parse::<f64>().ok());
                    match res {
                        "cpu" => p.cpu = avg,
                        "memory" => p.memory = avg,
                        "io" => p.io = avg,
                        _ => {}
                    }
                }
                if p != Psi::default() {
                    r.psi = Some(p);
                }
            }
            "pstat" => r.procs = lines.iter().filter_map(|l| parse_pstat(l)).collect(),
            "swap" => {
                for l in lines {
                    if let Some((pid, v)) = proc_file_line(l) {
                        let kb: u64 = v.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
                        r.swap.insert(pid, kb * 1024);
                    }
                }
            }
            "cg" => {
                // v2: one «0::/path» line; v1: one per controller, the systemd one is the useful one.
                let mut rank: HashMap<u32, u8> = HashMap::new();
                for l in lines {
                    let Some((pid, v)) = proc_file_line(l) else { continue };
                    let mut parts = v.splitn(3, ':');
                    let (num, ctl, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                    let score = if num == "0" && ctl.is_empty() {
                        4
                    } else if ctl == "name=systemd" {
                        3
                    } else if ctl.split(',').any(|c| c == "memory" || c == "pids") {
                        2
                    } else {
                        1
                    };
                    if rank.get(&pid).is_none_or(|s| score > *s) {
                        rank.insert(pid, score);
                        r.cgroup.insert(pid, path.to_string());
                    }
                }
            }
            "ps" => {
                for l in lines {
                    let l = l.trim_start();
                    let mut it = l.splitn(2, char::is_whitespace);
                    let Some(pid) = it.next().and_then(|p| p.parse::<u32>().ok()) else { continue };
                    let rest = it.next().unwrap_or("").trim_start();
                    let (user, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                    r.ps.insert(pid, (user.to_string(), args.trim().to_string()));
                }
            }
            _ => {}
        }
    }
    r
}

/// `2gb`, `512mb`, `1073741824`, `100k` (redis.conf units).
fn mem_size(v: &str) -> Option<u64> {
    let v = v.trim().to_ascii_lowercase();
    let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u64 = digits.parse().ok()?;
    let mult = match &v[digits.len()..] {
        "" | "b" => 1,
        "k" => 1000,
        "kb" => 1024,
        "m" => 1000 * 1000,
        "mb" => 1024 * 1024,
        "g" => 1000 * 1000 * 1000,
        "gb" => GIB,
        _ => return None,
    };
    Some(n * mult)
}

/// What owns a process, from its cgroup path.
fn owner(path: &str, docker: &HashMap<String, String>) -> (String, String, String) {
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for (i, s) in segs.iter().enumerate() {
        let id = s.strip_prefix("docker-").and_then(|x| x.strip_suffix(".scope")).or_else(|| (i > 0 && segs[i - 1] == "docker" && s.len() == 64).then_some(*s));
        if let Some(id) = id.filter(|id| id.len() >= 12 && id.chars().all(|c| c.is_ascii_hexdigit())) {
            let name = docker.get(id).cloned().unwrap_or_else(|| id[..12].to_string());
            return (format!("container:{name}"), "container".into(), name);
        }
    }
    if let Some(s) = segs.iter().rev().find(|s| s.ends_with(".service")) {
        return (format!("service:{s}"), "service".into(), s.to_string());
    }
    if segs.iter().any(|s| s.starts_with("session-") && s.ends_with(".scope")) {
        let uid = segs.iter().find_map(|s| s.strip_prefix("user-").and_then(|x| x.strip_suffix(".slice"))).unwrap_or("?");
        return (format!("session:{uid}"), "session".into(), uid.to_string());
    }
    if segs.last() == Some(&"init.scope") {
        return ("service:init.scope".into(), "service".into(), "systemd".into());
    }
    ("other".into(), "other".into(), String::new())
}

// ---------- the tracker: two readings make a frame ----------

#[derive(Default)]
pub struct Tracker {
    info: Info,
    prev: Option<Reading>,
    docker: HashMap<String, String>,
    steal: VecDeque<f64>,
}

impl Tracker {
    /// One block of `LINUX_SCRIPT` output (up to `@@end`); a frame from the second reading on.
    pub fn feed_linux(&mut self, block: &str, t: i64) -> Option<ProcFrame> {
        let cur = parse_reading(block, &mut self.info);
        if let Some(d) = &cur.docker {
            self.docker = d.clone();
        }
        if cur.procs.is_empty() {
            return None; // the header (info, PHP-FPM, Redis)
        }
        let prev = self.prev.take();
        let frame = prev.map(|prev| self.frame(&prev, &cur, t));
        self.prev = Some(cur);
        frame
    }

    fn frame(&mut self, a: &Reading, b: &Reading, t: i64) -> ProcFrame {
        let info = &self.info;
        let dt = (b.uptime - a.uptime).max(0.001);
        // CPU of the machine.
        let d: Vec<f64> = (0..8).map(|i| b.cpu[i].saturating_sub(a.cpu[i]) as f64).collect();
        let total: f64 = d.iter().sum();
        let pct = |v: f64| if total > 0.0 { (v / total * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        let cpu = CpuSplit { user: pct(d[0] + d[1]), system: pct(d[2] + d[5] + d[6]), iowait: pct(d[4]), steal: pct(d[7]), idle: pct(d[3]), known: true };
        self.steal.push_back(cpu.steal);
        if self.steal.len() > 5 {
            self.steal.pop_front();
        }

        // Processes: CPU over the interval, matched on pid + start time (pids are reused).
        let before: HashMap<(u32, u64), u64> = a.procs.iter().map(|p| ((p.pid, p.start), p.ticks)).collect();
        let hz = info.hz as f64;
        let mut procs: Vec<Proc> = b
            .procs
            .iter()
            .map(|p| {
                let dticks = before.get(&(p.pid, p.start)).map(|x| p.ticks.saturating_sub(*x)).unwrap_or(0);
                let (user, args) = b.ps.get(&p.pid).cloned().unwrap_or_default();
                let kernel = (p.pid == 2 || p.ppid == 2) && (args.is_empty() || args.starts_with('['));
                let (key, _, _): (String, String, String) = if kernel { ("kernel".into(), String::new(), String::new()) } else { b.cgroup.get(&p.pid).map(|c| owner(c, &self.docker)).unwrap_or(("other".into(), String::new(), String::new())) };
                let mut command = if args.is_empty() { format!("[{}]", p.comm) } else { args };
                if command.len() > MAX_ARGS {
                    let mut cut = MAX_ARGS;
                    while !command.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    command.truncate(cut);
                    command.push('…');
                }
                Proc {
                    pid: p.pid,
                    ppid: p.ppid,
                    user,
                    state: p.state.clone(),
                    cpu: (dticks as f64 / hz / dt * 100.0).max(0.0),
                    rss: p.rss_pages * info.page,
                    swap: b.swap.get(&p.pid).copied().unwrap_or(0),
                    age_secs: (b.uptime - p.start as f64 / hz).max(0.0) as u64,
                    cpu_secs: (p.ticks as f64 / hz) as u64,
                    threads: p.threads,
                    command,
                    group: key,
                }
            })
            .collect();
        // The script's own cat/grep/ps are not interesting.
        let ours: Vec<u32> = b.procs.iter().filter(|p| matches!(p.comm.as_str(), "cat" | "grep" | "ps" | "sleep" | "head") && b.procs.iter().any(|q| q.pid == p.ppid && q.comm == "sh")).map(|p| p.pid).collect();
        procs.retain(|p| !ours.contains(&p.pid) && !p.command.contains(OURS));

        let groups = self.groups(&procs);
        let mem = linux_mem(&b.mem);
        let mut f = ProcFrame { t, cores: info.cores, load: b.load, cpu, mem, psi: b.psi.clone(), groups, procs, advisories: Vec::new(), mac: false };
        sort_procs(&mut f.procs);
        f.advisories = linux_advisories(&f, &b.mem, info, &self.steal);
        f
    }

    fn groups(&self, procs: &[Proc]) -> Vec<ProcGroup> {
        let mut m: HashMap<String, ProcGroup> = HashMap::new();
        for p in procs {
            let g = m.entry(p.group.clone()).or_insert_with(|| {
                let (kind, name) = match p.group.split_once(':') {
                    Some((k, n)) => (k.to_string(), n.to_string()),
                    None => (p.group.clone(), String::new()),
                };
                let label = match kind.as_str() {
                    "service" if name.starts_with("user@") => format!("servizi utente di {}", if p.user.is_empty() { name.trim_start_matches("user@").trim_end_matches(".service").to_string() } else { p.user.clone() }),
                    "service" => name.trim_end_matches(".service").to_string(),
                    "container" => name.clone(),
                    "session" => format!("sessioni di {}", if p.user.is_empty() { format!("uid {name}") } else { p.user.clone() }),
                    "kernel" => "thread del kernel".to_string(),
                    _ => "altri processi".to_string(),
                };
                ProcGroup { key: p.group.clone(), kind, name, label, ..Default::default() }
            });
            g.cpu += p.cpu;
            g.rss += p.rss;
            g.swap += p.swap;
            g.count += 1;
        }
        let mut v: Vec<ProcGroup> = m.into_values().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss)));
        v
    }
}

fn sort_procs(v: &mut [Proc]) {
    v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss)));
}

fn seg(key: &str, label: &str, bytes: u64) -> Segment {
    Segment { key: key.into(), label: label.into(), bytes }
}

fn linux_mem(m: &HashMap<String, u64>) -> MemSplit {
    let g = |k: &str| m.get(k).copied().unwrap_or(0);
    let total = g("MemTotal");
    let free = g("MemFree");
    let shared = g("Shmem");
    let cache = (g("Buffers") + g("Cached") + g("SReclaimable")).saturating_sub(shared);
    let kernel = g("SUnreclaim") + g("PageTables") + g("KernelStack");
    let apps = total.saturating_sub(free + cache + shared + kernel);
    MemSplit {
        total,
        available: g("MemAvailable"),
        segments: vec![seg("apps", "programmi", apps), seg("shared", "condivisa e tmpfs", shared), seg("kernel", "kernel", kernel), seg("cache", "cache dei file", cache), seg("free", "libera", free)],
        swap_total: g("SwapTotal"),
        swap_used: g("SwapTotal").saturating_sub(g("SwapFree") + g("SwapCached")),
        pressure: None,
    }
}

pub(crate) fn adv(id: &str, label: impl Into<String>, detail: impl Into<String>, warn: bool, command: Option<String>) -> Advisory {
    Advisory { id: id.into(), label: label.into(), detail: detail.into(), risk: if warn { "attenzione" } else { "info" }.into(), command }
}

fn gb(b: u64) -> String {
    let g = b as f64 / GIB as f64;
    if g >= 10.0 {
        format!("{g:.0} GB")
    } else if g >= 1.0 {
        format!("{g:.1} GB").replace('.', ",")
    } else {
        format!("{} MB", b / 1024 / 1024)
    }
}

/// The few largest memory groups, for the explanation of an advisory.
fn top_memory(f: &ProcFrame, n: usize) -> String {
    let mut g: Vec<&ProcGroup> = f.groups.iter().filter(|g| g.kind != "kernel").collect();
    g.sort_by_key(|a| std::cmp::Reverse(a.rss));
    g.iter().take(n).map(|g| format!("{} {}", g.label, gb(g.rss))).collect::<Vec<_>>().join(", ")
}

/// CPU hogs for a long time, from one frame: at least a full core now and busy for most of their
/// life (10 minutes at least), so a pause of the panel changes nothing and a long-lived daemon
/// with a momentary spike (mysqld up for a month) is not one.
fn hogs(f: &ProcFrame) -> Vec<&Proc> {
    f.procs.iter().filter(|p| p.group != "kernel" && p.cpu >= 90.0 && p.age_secs >= 600 && p.cpu_secs as f64 >= p.age_secs as f64 * 0.8).take(3).collect()
}

fn age(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d} g {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

fn linux_advisories(f: &ProcFrame, m: &HashMap<String, u64>, info: &Info, steal: &VecDeque<f64>) -> Vec<Advisory> {
    let mut out = Vec::new();
    let mem = &f.mem;
    let g = |k: &str| m.get(k).copied().unwrap_or(0);
    let avail_pct = if mem.total > 0 { mem.available as f64 * 100.0 / mem.total as f64 } else { 100.0 };

    if avail_pct < 10.0 {
        out.push(adv("mem-low", format!("Memoria quasi finita: {} disponibili su {}", gb(mem.available), gb(mem.total)), format!("Se finisce, il kernel uccide il processo più grande (OOM killer). Chi ne usa di più: {}.", top_memory(f, 3)), true, None));
    }
    if mem.swap_total == 0 && avail_pct < 15.0 {
        out.push(adv(
            "no-swap",
            "Nessuno swap",
            "Con la memoria quasi piena e senza swap, un picco fa intervenire subito l'OOM killer. Uno swap di 1-2 GB dà margine (rallenta invece di uccidere). Il comando crea /swapfile da 2 GB e lo rende permanente: controlla prima lo spazio su disco.",
            true,
            Some("sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile && echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab".into()),
        ));
    }
    if mem.swap_total > 0 && mem.swap_used * 2 > mem.swap_total && avail_pct < 20.0 {
        let mut s: Vec<&Proc> = f.procs.iter().filter(|p| p.swap > 0).collect();
        s.sort_by_key(|a| std::cmp::Reverse(a.swap));
        let who = s.iter().take(3).map(|p| format!("{} {}", short_cmd(&p.command), gb(p.swap))).collect::<Vec<_>>().join(", ");
        out.push(adv("swap-busy", format!("Swap usato per più di metà ({} su {})", gb(mem.swap_used), gb(mem.swap_total)), format!("La RAM non basta per tutto quello che gira: le parti in swap rispondono lente. In swap: {who}."), true, None));
    }
    if steal.len() >= 2 {
        let avg = steal.iter().sum::<f64>() / steal.len() as f64;
        if avg >= 10.0 {
            out.push(adv("steal", format!("CPU rubata dall'hypervisor: {avg:.0}%"), "La macchina virtuale aspetta CPU che il fornitore dà ad altri (steal): il server rallenta anche se i processi non consumano. Non si risolve da qui: serve un piano con CPU dedicate o parlarne con il fornitore della VPS.", true, None));
        }
    }
    let cores = f.cores.max(1) as f64;
    if f.load[0] > cores * 2.0 && f.load[1] > cores {
        let why = if f.cpu.iowait >= 20.0 {
            "Buona parte è attesa del disco (iowait): processi fermi in lettura o scrittura, non CPU che manca."
        } else {
            "Ci sono più processi pronti che core: rispondono tutti più lenti."
        };
        out.push(adv("load", format!("Carico {:.1} su {} core", f.load[0], f.cores), why, true, Some("ps -eo pid,user,stat,pcpu,etime,args --sort=-pcpu | head -20".into())));
    }
    for p in hogs(f) {
        let unit = f.groups.iter().find(|g| g.key == p.group && g.kind == "service").map(|g| g.name.clone());
        let cmd = match &unit {
            Some(u) => format!("journalctl -u {u} -n 100 --no-pager"),
            None => format!("ps -o pid,ppid,user,etime,time,args -p {}", p.pid),
        };
        out.push(adv(&format!("hog-{}", p.pid), format!("{} al {:.0}% da molto", short_cmd(&p.command), p.cpu), format!("PID {} gira da {} e ha usato {} di CPU: un ciclo infinito, un job bloccato o un lavoro molto lungo. Guarda cosa sta facendo prima di fermarlo.", p.pid, age(p.age_secs), age(p.cpu_secs)), true, Some(cmd)));
    }
    let zombies: Vec<&Proc> = f.procs.iter().filter(|p| p.state == "Z").collect();
    if !zombies.is_empty() {
        let mut parents: Vec<u32> = zombies.iter().map(|p| p.ppid).collect();
        parents.sort();
        parents.dedup();
        let names = parents.iter().take(3).map(|pp| f.procs.iter().find(|p| p.pid == *pp).map(|p| format!("{} (PID {pp})", short_cmd(&p.command))).unwrap_or(format!("PID {pp}"))).collect::<Vec<_>>().join(", ");
        out.push(adv(
            "zombie",
            format!("{} processi zombie", zombies.len()),
            format!("Processi finiti che il padre non ha raccolto: non usano CPU né memoria, ma molti indicano un programma difettoso. Padre: {names}. Spariscono quando il padre viene riavviato."),
            zombies.len() >= 10,
            Some(format!("ps -o pid,ppid,stat,etime,args --ppid {}", parents[0])),
        ));
    }
    // PHP-FPM: max children × the memory of a worker against the RAM.
    for (ver, max) in &info.fpm {
        let workers: Vec<&Proc> = f.procs.iter().filter(|p| p.command.starts_with("php-fpm: pool") && f.procs.iter().any(|m| m.pid == p.ppid && m.command.contains(&format!("/etc/php/{ver}/")))).collect();
        if workers.is_empty() {
            continue;
        }
        let avg = workers.iter().map(|p| p.rss).sum::<u64>() / workers.len() as u64;
        let need = avg * max;
        if need > mem.total * 8 / 10 {
            out.push(adv(
                &format!("fpm-{ver}"),
                format!("PHP-FPM {ver}: fino a {} figli da ~{}", max, gb(avg)),
                format!("Al massimo PHP-FPM {ver} può chiedere ~{} su {} di RAM: sotto carico la memoria finisce prima dei figli. Valuta di abbassare pm.max_children (la stima è pessimistica: una parte della memoria di ogni figlio è condivisa).", gb(need), gb(mem.total)),
                true,
                Some(format!("grep -H -E '^[[:space:]]*pm' /etc/php/{ver}/fpm/pool.d/*.conf")),
            ));
        }
    }
    if let Some(None) = info.redis_conf
        && let Some(r) = f.procs.iter().find(|p| p.command.starts_with("/usr/bin/redis-server") || p.command.starts_with("redis-server"))
    {
        out.push(adv("redis-maxmemory", format!("Redis senza limite di memoria (ora {})", gb(r.rss)), "Senza maxmemory Redis cresce finché c'è RAM. Per una cache conviene un limite con una politica di espulsione (maxmemory-policy allkeys-lru); per code e sessioni prima controlla cosa contiene.", false, Some("redis-cli info memory | grep -E 'used_memory_human|maxmemory_human|maxmemory_policy'".into())));
    }
    if let Some(db) = f.procs.iter().find(|p| p.group != "kernel" && ["mysqld", "mariadbd"].iter().any(|n| short_cmd(&p.command) == *n))
        && mem.total > 0 && db.rss * 2 > mem.total
    {
        out.push(adv("db-memory", format!("{} usa {} su {}", short_cmd(&db.command), gb(db.rss), gb(mem.total)), "Più di metà della RAM: di solito è il buffer pool di InnoDB. Va bene su un server dedicato al database; se ci girano anche PHP e Redis lascia loro spazio.", false, Some("mysql -e \"SHOW VARIABLES LIKE 'innodb_buffer_pool_size'\"".into())));
    }
    let shmem = g("Shmem");
    if shmem > GIB / 2 && shmem * 5 > mem.total {
        out.push(adv("shmem", format!("{} in memoria condivisa e tmpfs", gb(shmem)), "File in /dev/shm, /run o altri tmpfs e memoria condivisa fra processi: non si libera da sola come la cache.", true, Some("df -h -t tmpfs".into())));
    }
    let sun = g("SUnreclaim");
    if sun > GIB / 2 && sun * 100 > mem.total * 15 {
        out.push(adv("slab", format!("{} trattenuti dal kernel", gb(sun)), "Memoria del kernel che non si recupera (slab non recuperabile): spesso connessioni, inode o un modulo che perde memoria.", true, Some("sudo slabtop -o -s c | head -25".into())));
    }
    out
}

/// The program name of a command line (`/usr/sbin/mysqld --x` → `mysqld`, `php-fpm: pool www` → `php-fpm`).
fn short_cmd(c: &str) -> String {
    let first = c.split_whitespace().next().unwrap_or(c).trim_end_matches(':');
    let base = first.rsplit('/').next().unwrap_or(first);
    base.trim_start_matches('[').trim_end_matches(']').to_string()
}

// ---------- macOS ----------

/// `[[dd-]hh:]mm:ss[.cc]` (ps etime and time) in seconds.
fn clock_secs(v: &str) -> u64 {
    let (days, rest) = match v.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().unwrap_or(0), r),
        None => (0, v),
    };
    let parts: Vec<f64> = rest.split(':').map(|x| x.parse::<f64>().unwrap_or(0.0)).collect();
    let s = parts.iter().fold(0.0, |acc, x| acc * 60.0 + x);
    days * 86400 + s as u64
}

/// The app of a command: the outermost `X.app` in its path, otherwise the program name.
fn mac_owner(command: &str) -> (String, String) {
    if let Some(i) = command.find(".app/") {
        let name = command[..i].rsplit('/').next().unwrap_or("").to_string();
        if !name.is_empty() {
            return (format!("app:{name}"), name);
        }
    }
    let name = short_cmd(command);
    (format!("cmd:{name}"), name)
}

pub fn parse_mac(block: &str, t: i64) -> Option<ProcFrame> {
    let mut f = ProcFrame { t, mac: true, ..Default::default() };
    let mut vm: HashMap<String, u64> = HashMap::new();
    let mut page = 16384u64;
    for (name, lines) in sections(block) {
        match name {
            "info" => {
                f.cores = lines.first().and_then(|l| l.trim().parse().ok()).unwrap_or(1);
                f.mem.total = lines.get(1).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
            }
            "vm" => {
                for l in lines {
                    if let Some(p) = l.split("page size of ").nth(1).and_then(|x| x.split_whitespace().next()).and_then(|x| x.parse().ok()) {
                        page = p;
                    } else if let Some((k, v)) = l.split_once(':')
                        && let Ok(n) = v.trim().trim_end_matches('.').parse::<u64>()
                    {
                        vm.insert(k.trim().trim_matches('"').to_string(), n);
                    }
                }
            }
            "swapusage" => {
                // total = 2048.00M  used = 1024.50M  free = 1023.50M  (encrypted)
                let l = lines.first().copied().unwrap_or("");
                let val = |key: &str| l.split(key).nth(1).and_then(|x| x.split_whitespace().next()).map(mac_size).unwrap_or(0);
                f.mem.swap_total = val("total = ");
                f.mem.swap_used = val("used = ");
            }
            "pressure" => {
                f.mem.pressure = lines.first().and_then(|l| l.trim().parse::<u32>().ok()).map(|p| match p {
                    4 => "critica",
                    2 => "attenzione",
                    _ => "normale",
                }.to_string());
            }
            "load" => {
                let v: Vec<f64> = lines.first().map(|l| l.split_whitespace().filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
                for (i, x) in v.into_iter().take(3).enumerate() {
                    f.load[i] = x;
                }
            }
            "top" => {
                // CPU usage: 7.69% user, 11.53% sys, 80.76% idle — the last line is the interval.
                if let Some(l) = lines.iter().rev().find(|l| l.contains("CPU usage")) {
                    let p = |k: &str| l.split(',').find(|x| x.contains(k)).and_then(|x| x.split('%').next()).and_then(|x| x.split_whitespace().last()).and_then(|x| x.parse::<f64>().ok());
                    if let (Some(u), Some(s), Some(i)) = (p("user"), p("sys"), p("idle")) {
                        f.cpu = CpuSplit { user: u, system: s, idle: i, iowait: 0.0, steal: 0.0, known: true };
                    }
                }
            }
            "ps" => {
                for l in lines {
                    let mut it = l.split_whitespace();
                    let (Some(pid), Some(ppid), Some(user), Some(state), Some(cpu), Some(rss), Some(etime), Some(time)) = (it.next(), it.next(), it.next(), it.next(), it.next(), it.next(), it.next(), it.next()) else { continue };
                    let Ok(pid) = pid.parse::<u32>() else { continue };
                    // The command is the rest of the line, spaces included.
                    let cmd = rest_after(l, 8);
                    if cmd.starts_with("ps -axo") || cmd.contains(OURS) {
                        continue;
                    }
                    let (key, _) = if pid == 0 { ("kernel".to_string(), String::new()) } else { mac_owner(cmd) };
                    let mut command = cmd.to_string();
                    if command.len() > MAX_ARGS {
                        let mut cut = MAX_ARGS;
                        while !command.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        command.truncate(cut);
                        command.push('…');
                    }
                    f.procs.push(Proc {
                        pid,
                        ppid: ppid.parse().unwrap_or(0),
                        user: user.to_string(),
                        state: state.chars().next().map(String::from).unwrap_or_default(),
                        cpu: cpu.replace(',', ".").parse().unwrap_or(0.0),
                        rss: rss.parse::<u64>().unwrap_or(0) * 1024,
                        swap: 0,
                        age_secs: clock_secs(etime),
                        cpu_secs: clock_secs(time),
                        threads: 0,
                        command,
                        group: key,
                    });
                }
            }
            _ => {}
        }
    }
    if f.procs.is_empty() {
        return None;
    }
    let p = |k: &str| vm.get(k).copied().unwrap_or(0) * page;
    let total = f.mem.total;
    let wired = p("Pages wired down");
    let compressed = p("Pages occupied by compressor");
    let purgeable = p("Pages purgeable");
    let apps = p("Anonymous pages").saturating_sub(purgeable);
    let cache = p("File-backed pages") + purgeable;
    let used = apps + wired + compressed;
    let free = total.saturating_sub(used + cache);
    f.mem.available = total.saturating_sub(used);
    f.mem.segments = vec![seg("apps", "app", apps), seg("wired", "kernel (wired)", wired), seg("compressed", "compressa", compressed), seg("cache", "cache dei file", cache), seg("free", "libera", free)];
    if !f.cpu.known {
        let busy: f64 = f.procs.iter().map(|p| p.cpu).sum::<f64>() / f.cores.max(1) as f64;
        f.cpu.user = busy.min(100.0);
        f.cpu.idle = (100.0 - busy).max(0.0);
    }
    sort_procs(&mut f.procs);
    // Groups (the app, or the program).
    let mut m: HashMap<String, ProcGroup> = HashMap::new();
    for p in &f.procs {
        let g = m.entry(p.group.clone()).or_insert_with(|| {
            let (kind, name) = match p.group.split_once(':') {
                Some(("app", n)) => ("app", n.to_string()),
                Some((_, n)) => ("other", n.to_string()),
                None => ("kernel", "kernel_task".to_string()),
            };
            ProcGroup { key: p.group.clone(), kind: kind.into(), label: name.clone(), name, ..Default::default() }
        });
        g.cpu += p.cpu;
        g.rss += p.rss;
        g.count += 1;
    }
    f.groups = m.into_values().collect();
    f.groups.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss)));
    f.advisories = mac_advisories(&f);
    Some(f)
}

/// The text after the first `n` whitespace-separated fields of `l`.
fn rest_after(l: &str, n: usize) -> &str {
    let mut s = l.trim_start();
    for _ in 0..n {
        s = s.trim_start();
        match s.find(char::is_whitespace) {
            Some(i) => s = &s[i..],
            None => return "",
        }
    }
    s.trim()
}

/// `1024.50M`, `2.00G` (vm.swapusage).
fn mac_size(v: &str) -> u64 {
    let v = v.trim();
    let (n, unit) = v.split_at(v.len().saturating_sub(1));
    let n: f64 = n.replace(',', ".").parse().unwrap_or(0.0);
    let mult = match unit {
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => GIB as f64,
        _ => 1.0,
    };
    (n * mult) as u64
}

fn mac_advisories(f: &ProcFrame) -> Vec<Advisory> {
    let mut out = Vec::new();
    let mem = &f.mem;
    match mem.pressure.as_deref() {
        Some("critica") => out.push(adv("pressure", "Pressione della memoria critica", format!("macOS sta comprimendo e scrivendo su disco tutto quello che può: il Mac rallenta. Chi usa più memoria: {}.", top_memory(f, 3)), true, None)),
        Some("attenzione") => out.push(adv("pressure", "Pressione della memoria alta", format!("La memoria comincia a mancare. Chi ne usa di più: {}.", top_memory(f, 3)), true, None)),
        _ => {}
    }
    if mem.swap_used > 4 * GIB && mem.swap_used * 4 > mem.total {
        out.push(adv("swap", format!("{} di swap in uso", gb(mem.swap_used)), "Il Mac ha spostato su disco parecchia memoria: chiudere le app che non servono (o riavviare quelle che crescono da giorni) la fa rientrare.", false, None));
    }
    for g in f.groups.iter().filter(|g| g.kind != "kernel" && mem.total > 0 && g.rss * 4 > mem.total).take(3) {
        out.push(adv(&format!("big-{}", g.key), format!("{} usa {}", g.label, gb(g.rss)), format!("Più di un quarto della RAM ({} processi). Spesso sono schede o finestre rimaste aperte da giorni.", g.count), false, None));
    }
    for p in hogs(f) {
        out.push(adv(&format!("hog-{}", p.pid), format!("{} al {:.0}% da molto", short_cmd(&p.command), p.cpu), format!("PID {} gira da {} e ha usato {} di CPU: scalda il Mac e consuma batteria.", p.pid, age(p.age_secs), age(p.cpu_secs)), true, Some(format!("ps -o pid,ppid,user,etime,time,command -p {}", p.pid))));
    }
    let zombies = f.procs.iter().filter(|p| p.state == "Z").count();
    if zombies >= 5 {
        out.push(adv("zombie", format!("{zombies} processi zombie"), "Processi finiti che il padre non ha raccolto: non costano niente, ma il programma padre è difettoso.", false, Some("ps -axo pid,ppid,state,command | awk '$3 ~ /Z/'".into())));
    }
    out
}

// ---------- streaming ----------

/// Splits the output into blocks ending with `@@end` and makes frames of them.
struct Feeder {
    buf: String,
    tracker: Tracker,
    mac: bool,
    frames: usize,
}

impl Feeder {
    fn push(&mut self, chunk: &[u8], sink: &dyn Fn(ProcEvent) -> bool) -> bool {
        self.buf.push_str(&String::from_utf8_lossy(chunk));
        while let Some(i) = self.buf.find("@@end\n") {
            let block: String = self.buf.drain(..i + 6).collect();
            let t = chrono::Utc::now().timestamp_millis();
            let frame = if self.mac { parse_mac(&block, t) } else { self.tracker.feed_linux(&block, t) };
            if let Some(f) = frame {
                self.frames += 1;
                if !sink(ProcEvent::Frame(Box::new(f))) {
                    return false;
                }
            }
        }
        true
    }
}

/// Streams frames of a server until cancelled or the UI is gone (the script stops after 30
/// minutes: it starts again).
pub async fn stream_ssh<F>(pool: Arc<SshPool>, t: SshTarget, cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(ProcEvent) -> bool + Send + Sync + 'static,
{
    let sink = Arc::new(sink);
    while !cancel.is_cancelled() {
        let session = pool.get(&t).await?;
        let feeder = Arc::new(StdMutex::new(Feeder { buf: String::new(), tracker: Tracker::default(), mac: false, frames: 0 }));
        let c2 = cancel.clone();
        let s2 = sink.clone();
        let f2 = feeder.clone();
        let r = session
            .exec_stream(
                &format!("sh -c {}", crate::drivers::dump::sh_quote(LINUX_SCRIPT)),
                tokio::io::empty(),
                move |chunk| {
                    if !f2.lock().unwrap().push(chunk, &*s2) {
                        c2.cancel();
                    }
                    Ok(())
                },
                &cancel,
            )
            .await;
        match r {
            Ok(_) => {}
            Err(e) if format!("{e}").contains("annullat") => return Ok(()),
            Err(e) => return Err(e),
        }
        let out = feeder.lock().unwrap();
        if out.frames == 0 && !cancel.is_cancelled() {
            anyhow::bail!("la lettura dei processi è finita senza dati: {}", out.buf.trim().chars().take(300).collect::<String>());
        }
    }
    Ok(())
}

/// The same on this computer: `MAC_SCRIPT` on macOS, `LINUX_SCRIPT` elsewhere.
pub async fn stream_local<F>(cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(ProcEvent) -> bool + Send + Sync + 'static,
{
    use tokio::io::AsyncReadExt;
    let mac = cfg!(target_os = "macos");
    let path = crate::localenv::login_path().await;
    while !cancel.is_cancelled() {
        let mut child = tokio::process::Command::new("/bin/sh")
            .args(["-c", if mac { MAC_SCRIPT } else { LINUX_SCRIPT }])
            .env("PATH", &path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()?;
        let pid = child.id();
        let mut out = child.stdout.take().expect("stdout");
        let mut feeder = Feeder { buf: String::new(), tracker: Tracker::default(), mac, frames: 0 };
        let mut buf = vec![0u8; 64 * 1024];
        let mut stop = false;
        loop {
            tokio::select! {
                _ = cancel.cancelled() => { stop = true; break; }
                n = out.read(&mut buf) => match n {
                    Ok(0) | Err(_) => break,
                    Ok(n) => if !feeder.push(&buf[..n], &sink) { stop = true; break; },
                },
            }
        }
        // Its own process group: top/ps started by the script stop with it.
        super::runner::kill_group(pid);
        let _ = child.wait().await;
        if stop {
            break;
        }
        if feeder.frames == 0 {
            anyhow::bail!("la lettura dei processi è finita senza dati");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "@@info\n4\n4096\n100\n@@fpm\n/etc/php/8.2/fpm/pool.d/www.conf:pm.max_children = 50\n@@redis\nfile /etc/redis/redis.conf\n@@end\n";

    fn block(up: &str, cpu: &str, mysql_ticks: u64, cgroup_v1: bool) -> String {
        let cg = if cgroup_v1 {
            "/proc/812/cgroup:12:memory:/system.slice/mysql.service\n/proc/812/cgroup:1:name=systemd:/system.slice/mysql.service\n/proc/900/cgroup:1:name=systemd:/docker/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n"
        } else {
            "/proc/812/cgroup:0::/system.slice/mysql.service\n/proc/900/cgroup:0::/system.slice/docker-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.scope\n"
        };
        format!(
            "@@docker\naaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa web\n@@up\n{up} 1.00\n@@stat\ncpu  {cpu}\n@@load\n0.50 0.40 0.30 1/100 123\n@@mem\nMemTotal: 4000000 kB\nMemFree: 1000000 kB\nMemAvailable: 2000000 kB\nBuffers: 100000 kB\nCached: 900000 kB\nSwapCached: 0 kB\nShmem: 50000 kB\nSReclaimable: 50000 kB\nSUnreclaim: 30000 kB\nKernelStack: 10000 kB\nPageTables: 10000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n\
@@psi\ncpu some avg10=1.50 avg60=0.80 avg300=0.10 total=1\nio some avg10=12.00 avg60=0 avg300=0 total=1\n\
@@pstat\n1 (systemd) S 0 1 1 0 -1 0 0 0 0 0 10 10 0 0 20 0 1 0 1 1000 2000\n12 (kworker/0:1) I 2 0 0 0 -1 0 0 0 0 0 0 5 0 0 20 0 1 0 5 0 0\n812 (mysqld) S 1 812 812 0 -1 0 0 0 0 0 {mysql_ticks} 0 0 0 20 0 38 0 100 0 600000\n900 (my (weird) name) R 1 900 900 0 -1 0 0 0 0 0 5 5 0 0 20 0 1 0 200 0 1000\n901 (php) Z 900 900 900 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 300 0 0\n\
@@swap\n/proc/812/status:VmSwap:\t    2048 kB\n@@cg\n{cg}@@ps\n    1 root     /sbin/init\n  812 mysql    /usr/sbin/mysqld --daemonize\n  900 www-data node server.js\n  901 www-data [php] <defunct>\n@@end\n"
        )
    }

    /// The real script on this computer: two frames, our own shell left out, then cancel stops it.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn local_stream() {
        // Other readings may be running (Skipper itself on a Mac with this computer as a server).
        let scripts = || {
            let out = std::process::Command::new("pgrep").args(["-f", "VmSwap:' /proc"]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).split_whitespace().map(String::from).collect::<std::collections::HashSet<_>>()
        };
        let before = scripts();
        let frames: Arc<StdMutex<Vec<ProcFrame>>> = Default::default();
        let cancel = CancellationToken::new();
        let (f2, c2) = (frames.clone(), cancel.clone());
        let sink = move |e: ProcEvent| {
            if let ProcEvent::Frame(f) = e {
                let mut v = f2.lock().unwrap();
                v.push(*f);
                if v.len() >= 2 {
                    c2.cancel();
                }
            }
            true
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), stream_local(cancel, sink)).await.expect("stops when cancelled").unwrap();
        let v = frames.lock().unwrap();
        assert_eq!(v.len(), 2);
        let f = &v[1];
        assert!(f.procs.len() > 10 && f.mem.total > 0 && f.cores > 0, "{} processes", f.procs.len());
        assert!(f.procs.iter().all(|p| !p.command.contains(OURS) && !p.command.contains("/proc/[0-9]*/stat")), "our script is listed");
        assert!(f.procs.iter().any(|p| p.cpu > 0.0), "no CPU measured");
        // The script is gone with its process group.
        let left: Vec<String> = scripts().difference(&before).cloned().collect();
        assert!(left.is_empty(), "script still running: {left:?}");
    }

    #[test]
    fn pstat_with_parentheses_in_the_name() {
        let p = parse_pstat("900 (my (weird) name) R 1 900 900 0 -1 0 0 0 0 0 5 7 0 0 20 0 3 0 200 0 1000").unwrap();
        assert_eq!((p.pid, p.comm.as_str(), p.state.as_str(), p.ppid, p.ticks, p.threads, p.start, p.rss_pages), (900, "my (weird) name", "R", 1, 12, 3, 200, 1000));
    }

    #[test]
    fn two_readings_make_a_frame() {
        for v1 in [false, true] {
            let mut t = Tracker::default();
            assert!(t.feed_linux(HEADER, 0).is_none());
            assert_eq!((t.info.cores, t.info.page, t.info.hz), (4, 4096, 100));
            assert_eq!(t.info.fpm.get("8.2"), Some(&50));
            assert_eq!(t.info.redis_conf, Some(None));
            assert!(t.feed_linux(&block("1000.00", "100 0 100 700 100 0 0 0", 1000, v1), 1).is_none());
            // 3 s later: mysqld used 150 ticks = 1.5 s of CPU = 50% of a core.
            let f = t.feed_linux(&block("1003.00", "200 0 200 1300 300 0 0 200", 1150, v1), 2).unwrap();
            // 1200 jiffies: 100 user, 100 system, 600 idle, 200 iowait, 200 steal.
            assert!((f.cpu.steal - 200.0 / 1200.0 * 100.0).abs() < 1e-9, "{:?}", f.cpu);
            let my = f.procs.iter().find(|p| p.pid == 812).unwrap();
            assert!((my.cpu - 50.0).abs() < 1e-9, "{my:?}");
            assert_eq!((my.rss, my.swap, my.user.as_str(), my.group.as_str(), my.threads), (600000 * 4096, 2048 * 1024, "mysql", "service:mysql.service", 38));
            assert_eq!(my.age_secs, 1002);
            let web = f.procs.iter().find(|p| p.pid == 900).unwrap();
            assert_eq!(web.group, "container:web");
            assert_eq!(f.procs.iter().find(|p| p.pid == 12).unwrap().group, "kernel");
            let g = f.groups.iter().find(|g| g.key == "service:mysql.service").unwrap();
            assert_eq!((g.label.as_str(), g.count), ("mysql", 1));
            assert_eq!(f.groups.iter().find(|g| g.key == "container:web").unwrap().count, 1);
            assert_eq!(f.psi.as_ref().map(|p| (p.cpu, p.memory, p.io)), Some((Some(1.5), None, Some(12.0))));
            // Memory: the segments add up to the total; available as MemAvailable.
            assert_eq!(f.mem.segments.iter().map(|s| s.bytes).sum::<u64>(), f.mem.total);
            assert_eq!(f.mem.available, 2000000 * 1024);
            assert!(f.advisories.iter().any(|a| a.id == "zombie"), "{:?}", f.advisories);
        }
    }

    #[test]
    fn reused_pid_is_not_a_spike() {
        let mut t = Tracker::default();
        t.feed_linux(HEADER, 0);
        t.feed_linux(&block("1000.00", "100 0 100 700 100 0 0 0", 1000, false), 1);
        // Same pid 812 but another start time: no delta against the old process.
        let b = block("1003.00", "200 0 200 1300 300 0 0 0", 99999, false).replace("20 0 38 0 100 0", "20 0 38 0 250 0");
        let f = t.feed_linux(&b, 2).unwrap();
        assert_eq!(f.procs.iter().find(|p| p.pid == 812).unwrap().cpu, 0.0);
    }

    #[test]
    fn owners() {
        let d: HashMap<String, String> = HashMap::new();
        assert_eq!(owner("/user.slice/user-1000.slice/session-3.scope", &d).0, "session:1000");
        assert_eq!(owner("/system.slice/php8.2-fpm.service", &d).0, "service:php8.2-fpm.service");
        assert_eq!(owner("/init.scope", &d).0, "service:init.scope");
        assert_eq!(owner("/system.slice/docker-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.scope", &d).0, "container:0123456789ab");
        assert_eq!(owner("/", &d).0, "other");
        assert_eq!(mem_size("2gb"), Some(2 * GIB));
        assert_eq!(mem_size("100mb"), Some(100 * 1024 * 1024));
        assert_eq!(short_cmd("/usr/sbin/mysqld --x"), "mysqld");
        assert_eq!(short_cmd("php-fpm: pool www"), "php-fpm");
    }

    #[test]
    fn advisories() {
        let mut f = ProcFrame { cores: 2, load: [5.0, 3.0, 1.0], ..Default::default() };
        f.mem = MemSplit { total: 4 * GIB, available: GIB / 4, swap_total: 0, ..Default::default() };
        f.procs = vec![
            Proc { pid: 10, ppid: 1, cpu: 99.0, age_secs: 7200, cpu_secs: 7000, command: "php artisan queue:work".into(), group: "service:q.service".into(), ..Default::default() },
            Proc { pid: 11, ppid: 1, cpu: 99.0, age_secs: 60, cpu_secs: 59, command: "short".into(), group: "other".into(), ..Default::default() },
            // A month-old database with a spike: hours of CPU, but a small part of its life.
            Proc { pid: 12, ppid: 1, cpu: 95.0, age_secs: 30 * 86400, cpu_secs: 20 * 3600, command: "/usr/sbin/mysqld".into(), group: "service:mysql.service".into(), ..Default::default() },
            Proc { pid: 20, ppid: 1, command: "php-fpm: master process (/etc/php/8.2/fpm/php-fpm.conf)".into(), group: "service:php8.2-fpm.service".into(), ..Default::default() },
            Proc { pid: 21, ppid: 20, rss: 200 * 1024 * 1024, command: "php-fpm: pool www".into(), group: "service:php8.2-fpm.service".into(), ..Default::default() },
            Proc { pid: 30, ppid: 1, rss: 50 * 1024 * 1024, command: "/usr/bin/redis-server 127.0.0.1:6379".into(), group: "service:redis-server.service".into(), ..Default::default() },
        ];
        f.groups = vec![ProcGroup { key: "service:q.service".into(), kind: "service".into(), name: "q.service".into(), label: "q".into(), ..Default::default() }];
        let info = Info { cores: 2, fpm: HashMap::from([("8.2".to_string(), 50)]), redis_conf: Some(None), ..Default::default() };
        let steal = VecDeque::from([15.0, 12.0]);
        let ids: Vec<String> = linux_advisories(&f, &HashMap::new(), &info, &steal).into_iter().map(|a| a.id).collect();
        for want in ["mem-low", "no-swap", "steal", "load", "hog-10", "fpm-8.2", "redis-maxmemory"] {
            assert!(ids.iter().any(|i| i == want), "{want} missing in {ids:?}");
        }
        assert!(!ids.iter().any(|i| i == "hog-11" || i == "hog-12"), "{ids:?}");
    }

    #[test]
    fn mac() {
        let out = "@@info\n8\n17179869184\n@@vm\nMach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                               10000.\nPages active:                            200000.\nPages wired down:                        100000.\nPages purgeable:                          10000.\n\"Translation faults\":                 1.\nFile-backed pages:                       300000.\nAnonymous pages:                         400000.\nPages occupied by compressor:             50000.\n\
@@swapusage\ntotal = 2048.00M  used = 1024.50M  free = 1023.50M  (encrypted)\n@@pressure\n2\n@@load\n{ 1.23 1.45 1.67 }\n\
@@top\nCPU usage: 3.00% user, 2.00% sys, 95.00% idle\nCPU usage: 7.69% user, 11.53% sys, 80.76% idle\n\
@@ps\n    0     0 root     R      5,0      0   10-02:03:04  1:00:00.00 kernel_task\n  500     1 me       S     99.0 2097152      30:00     29:00.50 /Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer) --type=renderer\n  501     1 me       S      1.0  1048576   01:00:00   0:10.00 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome\n  600   599 me       Ss     0.0   2048      00:05      0:00.01 -zsh\n@@end\n";
        let f = parse_mac(out, 1).unwrap();
        assert_eq!((f.cores, f.mem.total), (8, 16 * GIB));
        assert!((f.cpu.user - 7.69).abs() < 1e-9 && f.cpu.known);
        assert_eq!(f.mem.swap_used, (1024.5 * 1024.0 * 1024.0) as u64);
        assert_eq!(f.mem.pressure.as_deref(), Some("attenzione"));
        assert_eq!(f.load, [1.23, 1.45, 1.67]);
        let chrome = f.groups.iter().find(|g| g.key == "app:Google Chrome").unwrap();
        assert_eq!((chrome.count, chrome.rss), (2, 3 * GIB));
        assert_eq!(f.procs.iter().find(|p| p.pid == 600).unwrap().group, "cmd:-zsh");
        let k = f.procs.iter().find(|p| p.pid == 0).unwrap();
        assert_eq!((k.age_secs, k.cpu_secs, k.cpu, k.group.as_str()), (10 * 86400 + 2 * 3600 + 3 * 60 + 4, 3600, 5.0, "kernel"));
        let r = f.procs.iter().find(|p| p.pid == 500).unwrap();
        assert!(r.command.ends_with("--type=renderer"));
        assert_eq!(r.cpu_secs, 29 * 60);
        assert_eq!(f.mem.segments.iter().map(|s| s.bytes).sum::<u64>(), f.mem.total);
        let ids: Vec<&str> = f.advisories.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"pressure") && ids.contains(&"hog-500"), "{ids:?}");
    }
}

