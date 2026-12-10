//! Live host charts: one long SSH command prints /proc every 2 seconds; Rust turns two consecutive
//! readings into a point (CPU %, memory, network and disk throughput).
use std::sync::{Arc, Mutex as StdMutex};

use anyhow::Result;
use serde::Serialize;
use tokio_util::sync::CancellationToken;


/// 900 readings × 2 s = 30 minutes at most, even if Skipper never says stop.
pub const SCRIPT: &str = "i=0; while [ $i -lt 900 ]; do echo @@up; cat /proc/uptime; echo @@stat; head -1 /proc/stat; echo @@mem; \
grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo; echo @@net; cat /proc/net/dev; echo @@disk; cat /proc/diskstats; \
echo @@load; cat /proc/loadavg; echo @@end; i=$((i+1)); sleep 2; done";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub uptime: f64,
    /// (total, idle, iowait) jiffies.
    pub cpu: (u64, u64, u64),
    pub mem_total: u64,
    pub mem_available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub net_rx: u64,
    pub net_tx: u64,
    /// Sectors (512 bytes) read and written by whole disks.
    pub disk_read: u64,
    pub disk_write: u64,
    pub load1: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LivePoint {
    /// Unix milliseconds (this Mac's clock).
    pub t: i64,
    pub cpu: f64,
    pub iowait: f64,
    pub mem_used_pct: f64,
    pub swap_used_pct: f64,
    /// Bytes per second.
    pub net_rx: f64,
    pub net_tx: f64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub load1: f64,
}

fn whole_disk(name: &str) -> bool {
    let tail_digits = |p: &str| name.strip_prefix(p).is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_lowercase()));
    if tail_digits("sd") || tail_digits("vd") || tail_digits("xvd") || tail_digits("hd") {
        return true;
    }
    // nvme0n1 (not nvme0n1p1), mmcblk0 (not mmcblk0p1).
    if let Some(r) = name.strip_prefix("nvme") {
        return r.split_once('n').is_some_and(|(a, b)| !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()) && !b.is_empty() && b.chars().all(|c| c.is_ascii_digit()));
    }
    name.strip_prefix("mmcblk").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))
}

/// One block of the script output (between two «@@end»).
pub fn parse(block: &str) -> Reading {
    let mut r = Reading::default();
    let mut section = "";
    for line in block.lines() {
        if let Some(s) = line.strip_prefix("@@") {
            section = match s.trim() {
                "up" => "up",
                "stat" => "stat",
                "mem" => "mem",
                "net" => "net",
                "disk" => "disk",
                "load" => "load",
                _ => "",
            };
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        match section {
            "up" => r.uptime = f.first().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            "stat" if f.first() == Some(&"cpu") => {
                let n: Vec<u64> = f[1..].iter().take(8).filter_map(|v| v.parse().ok()).collect();
                let total: u64 = n.iter().sum();
                let iowait = n.get(4).copied().unwrap_or(0);
                r.cpu = (total, n.get(3).copied().unwrap_or(0) + iowait, iowait);
            }
            "mem" => {
                let kb = f.get(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024;
                match f.first().copied() {
                    Some("MemTotal:") => r.mem_total = kb,
                    Some("MemAvailable:") => r.mem_available = kb,
                    Some("SwapTotal:") => r.swap_total = kb,
                    Some("SwapFree:") => r.swap_free = kb,
                    _ => {}
                }
            }
            "net" => {
                if let Some((iface, rest)) = line.split_once(':') {
                    let iface = iface.trim();
                    if iface == "lo" {
                        continue;
                    }
                    let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if v.len() >= 9 {
                        r.net_rx += v[0];
                        r.net_tx += v[8];
                    }
                }
            }
            "disk" if f.len() >= 10 && whole_disk(f[2]) => {
                r.disk_read += f[5].parse::<u64>().unwrap_or(0);
                r.disk_write += f[9].parse::<u64>().unwrap_or(0);
            }
            "load" => r.load1 = f.first().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            _ => {}
        }
    }
    r
}

/// The point between two readings (counters that went backwards, e.g. a reboot, give 0).
pub fn point(a: &Reading, b: &Reading, t: i64) -> LivePoint {
    let dt = (b.uptime - a.uptime).max(0.001);
    let rate = |x: u64, y: u64| y.saturating_sub(x) as f64 / dt;
    let dtotal = b.cpu.0.saturating_sub(a.cpu.0) as f64;
    let pct = |v: f64| if dtotal > 0.0 { (v / dtotal * 100.0).clamp(0.0, 100.0) } else { 0.0 };
    LivePoint {
        t,
        cpu: pct(dtotal - b.cpu.1.saturating_sub(a.cpu.1) as f64),
        iowait: pct(b.cpu.2.saturating_sub(a.cpu.2) as f64),
        mem_used_pct: if b.mem_total > 0 { 100.0 - b.mem_available as f64 * 100.0 / b.mem_total as f64 } else { 0.0 },
        swap_used_pct: if b.swap_total > 0 { 100.0 - b.swap_free as f64 * 100.0 / b.swap_total as f64 } else { 0.0 },
        net_rx: rate(a.net_rx, b.net_rx),
        net_tx: rate(a.net_tx, b.net_tx),
        disk_read: rate(a.disk_read, b.disk_read) * 512.0,
        disk_write: rate(a.disk_write, b.disk_write) * 512.0,
        load1: b.load1,
    }
}

/// Streams live points until cancelled, the UI is gone or 30 minutes have passed.
pub async fn stream<F>(session: super::runner::Runner, cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(LivePoint) -> bool + Send + Sync + 'static,
{
    if session.is_local() && cfg!(target_os = "macos") {
        return super::machost::live_stream(cancel, sink).await;
    }
    let state: Arc<StdMutex<(String, Option<Reading>)>> = Default::default();
    let c2 = cancel.clone();
    let r = session
        .exec_stream(
            &format!("sh -c {}", crate::drivers::dump::sh_quote(SCRIPT)),
            tokio::io::empty(),
            move |chunk| {
                let mut s = state.lock().unwrap();
                s.0.push_str(&String::from_utf8_lossy(chunk));
                while let Some(i) = s.0.find("@@end\n") {
                    let block: String = s.0.drain(..i + 6).collect();
                    let cur = parse(&block);
                    if let Some(prev) = s.1.replace(cur.clone())
                        && !sink(point(&prev, &cur, chrono::Utc::now().timestamp_millis()))
                    {
                        c2.cancel();
                    }
                }
                Ok(())
            },
            &cancel,
        )
        .await;
    match r {
        Ok(_) => Ok(()),
        Err(e) if format!("{e}").contains("annullat") => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(up: &str, cpu: &str, avail: u64, rx: u64, tx: u64, rd: u64, wr: u64) -> String {
        format!(
            "@@up\n{up} 100.00\n@@stat\ncpu  {cpu}\n@@mem\nMemTotal:       1000 kB\nMemAvailable:    {avail} kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n@@net\nInter-|   Receive\n face |bytes\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: {rx} 10 0 0 0 0 0 0 {tx} 10 0 0 0 0 0 0\n@@disk\n   8       0 sda 100 0 {rd} 0 50 0 {wr} 0 0 0 0\n   8       1 sda1 100 0 999999 0 50 0 999999 0 0 0 0\n 259 0 nvme0n1 1 0 0 0 1 0 0 0 0 0 0\n@@load\n0.50 0.40 0.30 1/100 123\n@@end\n"
        )
    }

    #[test]
    fn two_readings_make_a_point() {
        let a = parse(&block("1000.00", "100 0 100 700 100 0 0 0", 500, 1000, 2000, 10, 20));
        assert_eq!(a.cpu, (1000, 800, 100));
        assert_eq!((a.net_rx, a.net_tx), (1000, 2000));
        assert_eq!((a.disk_read, a.disk_write), (10, 20));
        let b = parse(&block("1002.00", "200 0 200 1300 300 0 0 0", 250, 3000, 2000, 30, 20));
        let p = point(&a, &b, 1);
        // 1000 jiffies, of which 800 idle+iowait (600 + 200): 20% busy, 20% iowait.
        assert!((p.cpu - 20.0).abs() < 1e-9, "{p:?}");
        assert!((p.iowait - 20.0).abs() < 1e-9);
        assert!((p.mem_used_pct - 75.0).abs() < 1e-9);
        assert_eq!(p.net_rx, 1000.0);
        assert_eq!(p.net_tx, 0.0);
        assert_eq!(p.disk_read, 10.0 * 512.0);
        assert_eq!(p.load1, 0.5);
        assert!(whole_disk("sda") && whole_disk("nvme0n1") && whole_disk("mmcblk0") && !whole_disk("sda1") && !whole_disk("nvme0n1p1") && !whole_disk("loop0"));
    }
}
