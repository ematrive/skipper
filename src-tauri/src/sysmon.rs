//! This Mac's numbers for the menu bar widgets (see `menubar`): CPU, load, memory, swap, network,
//! volumes, disk throughput, the heaviest processes and the battery. Native calls through `sysinfo`
//! (no process started at every sample); only the battery runs `pmset`, every 30 s.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub avail: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Iface {
    pub name: String,
    pub ipv4: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub pct: u8,
    /// `charging`, `discharging`, `charged`, `finishing charge`, `AC attached`… as `pmset` says.
    pub state: String,
    pub on_ac: bool,
    /// `4:32` (to empty, or to full while charging).
    pub remaining: Option<String>,
}

impl Battery {
    pub fn charging(&self) -> bool {
        self.state == "charging" || self.state == "finishing charge"
    }
}

/// The memory split as Monitoraggio Attività does (bytes): app + wired + compressed is the memory
/// used; cached files can be taken back at once; free is the rest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemParts {
    pub app: u64,
    pub wired: u64,
    pub compressed: u64,
    pub cache: u64,
    pub free: u64,
}

/// An app reading and writing the disk (bytes per second).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskApp {
    pub name: String,
    pub read: f64,
    pub write: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub cpu: f32,
    pub cores: usize,
    pub load: [f64; 3],
    pub mem_total: u64,
    pub mem_used: u64,
    /// 1 normal, 2 warning, 4 critical (`kern.memorystatus_vm_pressure_level`).
    pub mem_pressure: Option<u32>,
    pub swap_total: u64,
    pub swap_used: u64,
    /// Bytes per second.
    pub net_rx: f64,
    pub net_tx: f64,
    /// Bytes since Skipper started.
    pub net_rx_session: u64,
    pub net_tx_session: u64,
    pub ifaces: Vec<Iface>,
    pub volumes: Vec<Volume>,
    pub disk_read: f64,
    pub disk_write: f64,
    /// Processes grouped by name (the helpers of an app add up), heaviest first.
    pub top_cpu: Vec<(String, f32)>,
    pub top_mem: Vec<(String, u64)>,
    pub battery: Option<Battery>,
    /// Only with a panel open (`Wants::detail`): each core's use, in the system's order.
    pub per_core: Vec<f32>,
    /// User and system share of the CPU (macOS: the kernel's tick counters), with the panel open.
    pub cpu_user: Option<f32>,
    pub cpu_sys: Option<f32>,
    /// The kinds of cores (Apple Silicon: `Performance` 8, `Efficiency` 2), with the panel open.
    pub core_kinds: Vec<(String, u32)>,
    /// Seconds since boot.
    pub uptime: u64,
    /// With the memory panel open.
    pub mem_parts: Option<MemParts>,
    /// With the disk panel open: the apps reading and writing the most, heaviest first.
    pub top_disk: Vec<DiskApp>,
    /// With the network panel open: apps, router, public address (`netprobe`).
    pub net_detail: Option<crate::netprobe::NetDetail>,
    /// «Qualità della rete» now (`netquality`), when switched on: the network widget's colors.
    pub net_grade: Option<crate::netquality::Grade>,
    /// The Claude widget's last reading (`claudeusage`), while it is on or its panel open.
    pub claude: Option<crate::claudeusage::Snapshot>,
}

impl Sample {
    pub fn mem_pct(&self) -> f64 {
        if self.mem_total == 0 { 0.0 } else { self.mem_used as f64 * 100.0 / self.mem_total as f64 }
    }
    /// The start-up volume (`/`): what the disk widget shows.
    pub fn main_volume(&self) -> Option<&Volume> {
        self.volumes.iter().find(|v| v.mount == "/").or(self.volumes.first())
    }
}

/// What the enabled widgets need: the rest is not read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wants {
    pub cpu: bool,
    pub mem: bool,
    pub net: bool,
    pub disk: bool,
    pub battery: bool,
    /// A widget's panel is open: per-core use, user/system, kinds of cores.
    pub detail: bool,
    /// The memory panel is open: the split of the memory.
    pub mem_parts: bool,
    /// The disk panel is open: what each app reads and writes (every process read every sample).
    pub disk_procs: bool,
    /// The network panel is open: its own thread reads apps, router and public address.
    pub net_detail: bool,
    /// The public address may be asked (Impostazioni → Attività in background).
    pub public_ip: bool,
}

pub struct Sampler {
    sys: System,
    nets: Option<Networks>,
    disks: Option<Disks>,
    last: Option<Instant>,
    net_session: (u64, u64),
    tick: u64,
    top_cpu: Vec<(String, f32)>,
    top_mem: Vec<(String, u64)>,
    battery: Option<(Instant, Option<Battery>)>,
    /// The kernel's CPU ticks at the last sample (user, system, idle, nice).
    ticks: Option<[u64; 4]>,
    core_kinds: Option<Vec<(String, u32)>>,
    /// When the processes' disk counters were last read (None: not being read).
    disk_procs_at: Option<Instant>,
}

/// The processes are read every few samples (hundreds of them: the expensive part).
const PROCS_EVERY: u64 = 3;
const BATTERY_EVERY: Duration = Duration::from_secs(30);
pub const TOP: usize = 5;

impl Sampler {
    pub fn new() -> Option<Self> {
        Some(Self { sys: System::new().ok()?, nets: None, disks: None, last: None, net_session: (0, 0), tick: 0, top_cpu: vec![], top_mem: vec![], battery: None, ticks: None, core_kinds: None, disk_procs_at: None })
    }

    pub fn sample(&mut self, want: Wants) -> Sample {
        let now = Instant::now();
        let secs = self.last.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
        self.last = Some(now);
        let rate = |b: u64| if secs > 0.0 { b as f64 / secs } else { 0.0 };
        let mut s = Sample::default();
        if want.cpu {
            self.sys.refresh_cpu_usage();
            s.cpu = self.sys.global_cpu_usage().clamp(0.0, 100.0);
            s.cores = self.sys.cpus().len();
            if let Ok(l) = System::load_average() {
                s.load = [l.one, l.five, l.fifteen];
            }
            s.uptime = System::uptime().unwrap_or(0);
            // Cheap (one call), kept even with the panel closed so the share is ready when it opens.
            if let Some(t) = cpu_ticks() {
                if let Some((u, sy)) = self.ticks.and_then(|p| tick_shares(p, t)) {
                    s.cpu_user = Some(u);
                    s.cpu_sys = Some(sy);
                }
                self.ticks = Some(t);
            }
            if want.detail {
                s.per_core = self.sys.cpus().iter().map(|c| c.usage().clamp(0.0, 100.0)).collect();
                s.core_kinds = self.core_kinds.get_or_insert_with(core_kinds).clone();
            }
        }
        if want.mem {
            self.sys.refresh_memory_specifics(MemoryRefreshKind::everything());
            s.mem_total = self.sys.total_memory();
            s.mem_used = self.sys.used_memory().min(s.mem_total);
            s.swap_total = self.sys.total_swap();
            s.swap_used = self.sys.used_swap();
            s.mem_pressure = memory_pressure();
            if want.mem_parts {
                s.mem_parts = mem_parts(s.mem_total);
            }
        }
        if want.cpu || want.mem {
            if self.tick.is_multiple_of(PROCS_EVERY) {
                self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory().with_exe(UpdateKind::OnlyIfNotSet));
                let mut by_name: HashMap<String, (f32, u64)> = HashMap::new();
                for p in self.sys.processes().values() {
                    let e = by_name.entry(app_name(p.exe(), &p.name().to_string_lossy())).or_default();
                    e.0 += p.cpu_usage();
                    e.1 += p.memory();
                }
                let mut v: Vec<_> = by_name.into_iter().collect();
                v.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
                self.top_cpu = v.iter().take(TOP).map(|(n, (c, _))| (n.clone(), *c)).collect();
                v.sort_by_key(|e| std::cmp::Reverse(e.1.1));
                self.top_mem = v.iter().take(TOP).map(|(n, (_, m))| (n.clone(), *m)).collect();
            }
            s.top_cpu = self.top_cpu.clone();
            s.top_mem = self.top_mem.clone();
        }
        if want.net {
            let nets = self.nets.get_or_insert_with(|| Networks::new_with_refreshed_list().unwrap_or_else(|_| Networks::new().expect("networks")));
            if self.tick > 0 {
                nets.refresh(true);
            }
            let (mut rx, mut tx) = (0u64, 0u64);
            for (name, n) in nets.iter() {
                let name = name.to_string_lossy();
                if name.starts_with("lo") {
                    continue;
                }
                rx += n.received();
                tx += n.transmitted();
                let ipv4: Vec<String> = n.ip_networks().iter().filter(|ip| ip.addr.is_ipv4() && !ip.addr.is_loopback()).map(|ip| ip.addr.to_string()).collect();
                if !ipv4.is_empty() {
                    s.ifaces.push(Iface { name: name.into_owned(), ipv4 });
                }
            }
            s.ifaces.sort_by(|a, b| a.name.cmp(&b.name));
            // The first reading counts everything since boot: not a rate, not this session.
            if secs > 0.0 {
                self.net_session.0 += rx;
                self.net_session.1 += tx;
                s.net_rx = rate(rx);
                s.net_tx = rate(tx);
            }
            (s.net_rx_session, s.net_tx_session) = self.net_session;
        }
        crate::netprobe::want(want.net_detail, want.public_ip);
        if want.net_detail {
            s.net_detail = crate::netprobe::snapshot();
        }
        if want.disk {
            let disks = self.disks.get_or_insert_with(|| Disks::new_with_refreshed_list().unwrap_or_else(|_| Disks::new().expect("disks")));
            // The list again now and then (volumes mounted and ejected), the numbers every time.
            disks.refresh(self.tick.is_multiple_of(15));
            let (mut rd, mut wr) = (0u64, 0u64);
            // On macOS the counters are the physical disk's: every APFS volume on it (/, Data,
            // VM, Preboot…) reports the same ones. Counted once per disk.
            let mut counted = std::collections::HashSet::new();
            for d in disks.iter() {
                let mount = d.mount_point().to_string_lossy().into_owned();
                let u = d.usage();
                if counted.insert((u.total_read_bytes, u.total_written_bytes)) {
                    rd += u.read_bytes;
                    wr += u.written_bytes;
                }
                if shown_volume(&mount) && d.total_space() > 0 {
                    let name = d.name().to_string_lossy().into_owned();
                    s.volumes.push(Volume { name: if name.is_empty() { mount.clone() } else { name }, mount, total: d.total_space(), avail: d.available_space() });
                }
            }
            s.volumes.sort_by(|a, b| (a.mount != "/").cmp(&(b.mount != "/")).then(a.name.cmp(&b.name)));
            s.volumes.dedup_by(|a, b| a.mount == b.mount);
            if secs > 0.0 && self.tick > 0 {
                s.disk_read = rate(rd);
                s.disk_write = rate(wr);
            }
        }
        if want.disk_procs {
            self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_disk_usage().with_exe(UpdateKind::OnlyIfNotSet));
            // The first reading counts everything since each process started: not a rate.
            let since = self.disk_procs_at.map(|t| now.duration_since(t).as_secs_f64()).filter(|s| *s > 0.0);
            self.disk_procs_at = Some(now);
            if let Some(secs) = since {
                let mut by_name: HashMap<String, (u64, u64)> = HashMap::new();
                for p in self.sys.processes().values() {
                    let u = p.disk_usage();
                    if u.read_bytes + u.written_bytes == 0 {
                        continue;
                    }
                    let e = by_name.entry(app_name(p.exe(), &p.name().to_string_lossy())).or_default();
                    e.0 += u.read_bytes;
                    e.1 += u.written_bytes;
                }
                s.top_disk = top_disk(by_name, secs);
            }
        } else {
            self.disk_procs_at = None;
        }
        if want.battery {
            let stale = self.battery.as_ref().is_none_or(|(at, _)| now.duration_since(*at) >= BATTERY_EVERY);
            if stale {
                self.battery = Some((now, read_battery()));
            }
            s.battery = self.battery.as_ref().and_then(|(_, b)| b.clone());
        }
        self.tick += 1;
        s
    }
}

/// The apps that read and wrote the most (bytes since the last reading, over `secs`), as rates.
pub fn top_disk(by_name: HashMap<String, (u64, u64)>, secs: f64) -> Vec<DiskApp> {
    let mut v: Vec<_> = by_name.into_iter().filter(|(_, (r, w))| r + w > 0).collect();
    v.sort_by(|a, b| (b.1.0 + b.1.1).cmp(&(a.1.0 + a.1.1)).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().take(TOP).map(|(name, (r, w))| DiskApp { name, read: r as f64 / secs, write: w as f64 / secs }).collect()
}

/// The memory split from the kernel's page counts (macOS `host_statistics64`), like
/// Monitoraggio Attività: app = internal − purgeable, cache = external + purgeable, free = the rest
/// of `total`.
#[allow(clippy::too_many_arguments)]
pub fn vm_parts(total: u64, page: u64, internal: u64, purgeable: u64, wired: u64, compressor: u64, external: u64) -> MemParts {
    let app = internal.saturating_sub(purgeable) * page;
    let wired = wired * page;
    let compressed = compressor * page;
    let cache = (external + purgeable) * page;
    let free = total.saturating_sub(app + wired + compressed + cache);
    MemParts { app, wired, compressed, cache, free }
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn mem_parts(total: u64) -> Option<MemParts> {
    let mut v: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let r = unsafe { libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, &mut v as *mut _ as libc::host_info64_t, &mut count) };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if r != 0 || page <= 0 || total == 0 {
        return None;
    }
    let n = |x: u32| x as u64;
    Some(vm_parts(total, page as u64, n(v.internal_page_count), n(v.purgeable_count), n(v.wire_count), n(v.compressor_page_count), n(v.external_page_count)))
}

#[cfg(target_os = "linux")]
fn mem_parts(_total: u64) -> Option<MemParts> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn mem_parts(_total: u64) -> Option<MemParts> {
    None
}

/// Linux (to try the panel): no wired or compressed memory; cache = buffers, page cache and
/// reclaimable slab.
pub fn parse_meminfo(text: &str) -> Option<MemParts> {
    let kb = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok()).map(|v| v * 1024);
    let total = kb("MemTotal")?;
    let free = kb("MemFree")?;
    let cache = kb("Buffers").unwrap_or(0) + kb("Cached").unwrap_or(0) + kb("SReclaimable").unwrap_or(0);
    Some(MemParts { app: total.saturating_sub(free + cache), wired: 0, compressed: 0, cache, free })
}

/// User and system percent between two readings of the tick counters (user, system, idle, nice;
/// nice counts as user, like Monitoraggio Attività). None when no time passed.
pub fn tick_shares(prev: [u64; 4], now: [u64; 4]) -> Option<(f32, f32)> {
    let d: Vec<u64> = (0..4).map(|i| now[i].saturating_sub(prev[i])).collect();
    let total: u64 = d.iter().sum();
    if total == 0 {
        return None;
    }
    let pct = |v: u64| (v as f64 * 100.0 / total as f64) as f32;
    Some((pct(d[0] + d[3]), pct(d[1])))
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn cpu_ticks() -> Option<[u64; 4]> {
    let mut info = libc::host_cpu_load_info { cpu_ticks: [0; libc::CPU_STATE_MAX as usize] };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    let r = unsafe { libc::host_statistics(libc::mach_host_self(), libc::HOST_CPU_LOAD_INFO, &mut info as *mut _ as libc::host_info_t, &mut count) };
    if r != 0 {
        return None;
    }
    let t = info.cpu_ticks;
    Some([t[libc::CPU_STATE_USER as usize] as u64, t[libc::CPU_STATE_SYSTEM as usize] as u64, t[libc::CPU_STATE_IDLE as usize] as u64, t[libc::CPU_STATE_NICE as usize] as u64])
}

/// `/proc/stat`'s first line: user, nice, system, idle (iowait and the rest left out).
#[cfg(target_os = "linux")]
fn cpu_ticks() -> Option<[u64; 4]> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    parse_proc_stat(&text)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn cpu_ticks() -> Option<[u64; 4]> {
    None
}

/// In the same order as macOS: user, system, idle, nice.
pub fn parse_proc_stat(text: &str) -> Option<[u64; 4]> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    (v.len() >= 4).then(|| [v[0], v[2], v[3], v[1]])
}

/// The kinds of cores: on Apple Silicon `hw.perflevelN.name` and `.logicalcpu` (performance first);
/// empty elsewhere.
#[cfg(target_os = "macos")]
fn core_kinds() -> Vec<(String, u32)> {
    let n = sysctl_u32("hw.nperflevels").unwrap_or(0).min(4);
    (0..n)
        .filter_map(|i| {
            let cpus = sysctl_u32(&format!("hw.perflevel{i}.logicalcpu"))?;
            let name = sysctl_string(&format!("hw.perflevel{i}.name")).unwrap_or_else(|| format!("Tipo {}", i + 1));
            Some((name, cpus))
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn core_kinds() -> Vec<(String, u32)> {
    vec![]
}

#[cfg(target_os = "macos")]
fn sysctl_u32(name: &str) -> Option<u32> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut v: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), &mut v as *mut _ as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    (r == 0 && v > 0).then_some(v as u32)
}

#[cfg(target_os = "macos")]
fn sysctl_string(name: &str) -> Option<String> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut buf = [0u8; 64];
    let mut len = buf.len();
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr() as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    if r != 0 {
        return None;
    }
    let s = String::from_utf8_lossy(&buf[..len]).trim_end_matches('\0').trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// The app a process belongs to: the outermost `.app` bundle of its executable, so Chrome's or
/// Code's helpers (inside `Google Chrome.app/…/Google Chrome Helper.app`) add up under the app.
/// Other processes keep their name.
pub fn app_name(exe: Option<&std::path::Path>, name: &str) -> String {
    exe.and_then(|p| p.components().find_map(|c| c.as_os_str().to_str().and_then(|s| s.strip_suffix(".app")).map(str::to_string))).unwrap_or_else(|| name.to_string())
}

/// The volumes a person cares about: the start-up disk and the ones in /Volumes (not the system's
/// own APFS volumes under /System/Volumes, which share the start-up disk's space).
fn shown_volume(mount: &str) -> bool {
    mount == "/" || (mount.starts_with("/Volumes/") && !mount.contains("/.timemachine")) || (cfg!(not(target_os = "macos")) && (mount == "/home" || mount.starts_with("/media/") || mount.starts_with("/mnt/")))
}

#[cfg(target_os = "macos")]
fn memory_pressure() -> Option<u32> {
    let name = std::ffi::CString::new("kern.memorystatus_vm_pressure_level").ok()?;
    let mut v: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), &mut v as *mut _ as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    (r == 0 && v > 0).then_some(v as u32)
}

#[cfg(not(target_os = "macos"))]
fn memory_pressure() -> Option<u32> {
    None
}

#[cfg(target_os = "macos")]
fn read_battery() -> Option<Battery> {
    let out = std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output().ok()?;
    parse_pmset(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(target_os = "macos"))]
fn read_battery() -> Option<Battery> {
    None
}

/// `pmset -g batt`:
/// ```text
/// Now drawing from 'Battery Power'
///  -InternalBattery-0 (id=4653155)<TAB>87%; discharging; 4:32 remaining present: true
/// ```
/// No internal battery (Mac mini, iMac): None.
pub fn parse_pmset(text: &str) -> Option<Battery> {
    let on_ac = text.lines().next().is_some_and(|l| l.contains("AC Power"));
    let line = text.lines().find(|l| l.contains("InternalBattery"))?;
    let rest = line.split_once('\t').map(|(_, r)| r).unwrap_or(line);
    let mut parts = rest.split(';').map(str::trim);
    let pct = parts.next()?.trim_end_matches('%').trim().parse::<u8>().ok()?;
    let state = parts.next().unwrap_or("").to_string();
    let remaining = parts.next().and_then(|r| r.split_whitespace().next()).filter(|t| t.contains(':') && *t != "0:00").map(str::to_string);
    Some(Battery { pct: pct.min(100), state, on_ac, remaining })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pmset_discharging() {
        let b = parse_pmset("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t87%; discharging; 4:32 remaining present: true\n").unwrap();
        assert_eq!(b, Battery { pct: 87, state: "discharging".into(), on_ac: false, remaining: Some("4:32".into()) });
        assert!(!b.charging());
    }

    #[test]
    fn pmset_charging_and_charged() {
        let b = parse_pmset("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t42%; charging; 1:05 remaining present: true\n").unwrap();
        assert!(b.on_ac && b.charging());
        assert_eq!(b.remaining.as_deref(), Some("1:05"));
        let b = parse_pmset("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n").unwrap();
        assert_eq!((b.pct, b.state.as_str(), b.remaining), (100, "charged", None));
        let b = parse_pmset("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t64%; discharging; (no estimate) present: true\n").unwrap();
        assert_eq!(b.remaining, None);
    }

    #[test]
    fn pmset_no_battery() {
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n"), None);
    }

    #[test]
    fn app_names() {
        use std::path::Path;
        let helper = Path::new("/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/1/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)");
        assert_eq!(app_name(Some(helper), "Google Chrome Helper (Renderer)"), "Google Chrome");
        assert_eq!(app_name(Some(Path::new("/usr/sbin/mDNSResponder")), "mDNSResponder"), "mDNSResponder");
        assert_eq!(app_name(None, "kernel_task"), "kernel_task");
    }

    #[test]
    fn cpu_shares() {
        assert_eq!(tick_shares([100, 50, 800, 0], [130, 60, 860, 0]), Some((30.0, 10.0)));
        assert_eq!(tick_shares([1, 1, 1, 1], [1, 1, 1, 1]), None);
        assert_eq!(parse_proc_stat("cpu  10 2 30 400 5 0 1 0 0 0\ncpu0 1 2 3 4\n"), Some([10, 30, 400, 2]));
    }

    #[test]
    fn memory_split() {
        // 16 GB, 16 KB pages (Apple Silicon).
        let p = vm_parts(16 << 30, 16384, 400_000, 20_000, 150_000, 50_000, 100_000);
        assert_eq!(p.app, 380_000 * 16384);
        assert_eq!(p.cache, 120_000 * 16384);
        assert_eq!(p.app + p.wired + p.compressed + p.cache + p.free, 16 << 30);
        // More counted than the total (counters read at different moments): free is 0, not a wrap.
        assert_eq!(vm_parts(1 << 30, 16384, 100_000, 0, 0, 0, 0).free, 0);
        let m = parse_meminfo("MemTotal:       16000000 kB\nMemFree:         2000000 kB\nBuffers:          100000 kB\nCached:          3000000 kB\nSReclaimable:     400000 kB\n").unwrap();
        assert_eq!((m.free, m.cache, m.app), (2_000_000 * 1024, 3_500_000 * 1024, 10_500_000 * 1024));
    }

    #[test]
    fn disk_apps() {
        let by: HashMap<String, (u64, u64)> = [("Code".into(), (2_000_000, 0)), ("Idle".into(), (0, 0)), ("Time Machine".into(), (1_000_000, 4_000_000))].into_iter().collect();
        let v = top_disk(by, 2.0);
        assert_eq!(v, vec![DiskApp { name: "Time Machine".into(), read: 500_000.0, write: 2_000_000.0 }, DiskApp { name: "Code".into(), read: 1_000_000.0, write: 0.0 }]);
    }

    #[test]
    fn volumes_shown() {
        assert!(shown_volume("/"));
        assert!(shown_volume("/Volumes/Backup"));
        assert!(!shown_volume("/System/Volumes/Data"));
        assert!(!shown_volume("/System/Volumes/VM"));
    }

    #[test]
    fn sampler_runs() {
        let mut s = Sampler::new().unwrap();
        let all = Wants { cpu: true, mem: true, net: true, disk: true, battery: true, detail: true, mem_parts: true, disk_procs: true, net_detail: false, public_ip: false };
        s.sample(all);
        std::thread::sleep(Duration::from_millis(250));
        let x = s.sample(all);
        assert!(x.mem_total > 0 && x.mem_used <= x.mem_total);
        assert!(x.cores > 0);
        assert_eq!(x.per_core.len(), x.cores);
        #[cfg(target_os = "linux")]
        assert!(x.mem_parts.is_some_and(|p| p.app + p.cache + p.free > 0));
        assert!(!x.top_mem.is_empty() || x.top_cpu.is_empty());
    }
}
