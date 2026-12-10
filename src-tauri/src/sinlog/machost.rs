//! «Host» of Questo Mac on macOS: the same `ServerOverview` and `LivePoint` of the servers, read
//! with the Mac's commands (sysctl, vm_stat, df, iostat, netstat, ioreg) instead of /proc and
//! systemd. The services are Homebrew's (`brew services`).
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use anyhow::{bail, Result};
use tokio_util::sync::CancellationToken;

use super::host::{sections, ServerOverview, Service};
use super::live::LivePoint;
use super::runner::Runner;
use crate::drivers::dump::sh_quote;

fn overview_script() -> String {
    format!(
        r#"echo @@hostname; scutil --get ComputerName 2>/dev/null || hostname
echo @@os; echo "macOS $(sw_vers -productVersion 2>/dev/null) ($(uname -m))"
echo @@now; date +%s
echo @@sysctl; sysctl -n kern.boottime hw.ncpu hw.memsize vm.loadavg vm.swapusage
echo @@vmstat; vm_stat
echo @@df; LC_ALL=C df -P -k
{docker}
echo @@brew; command -v brew >/dev/null 2>&1 && timeout 15 brew services list --json 2>/dev/null
echo @@end
"#,
        docker = super::docker::SUMMARY_SECTION
    )
}

/// Bytes from `vm_stat` (pages × page size): free + inactive + speculative + purgeable is what
/// macOS can hand out without swapping (Activity Monitor's «memoria usata» is the rest).
fn vm_available(lines: &[String]) -> u64 {
    let page = lines
        .first()
        .and_then(|l| l.split("page size of ").nth(1))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(4096);
    let pages: HashMap<&str, u64> = lines
        .iter()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim(), v.trim().trim_end_matches('.').parse().ok()?))
        })
        .collect();
    ["Pages free", "Pages inactive", "Pages speculative", "Pages purgeable"].iter().filter_map(|k| pages.get(k)).sum::<u64>() * page
}

/// `total = 2048.00M  used = 1024.50M  free = 1023.50M  (encrypted)` → (total, free) in bytes.
fn parse_swap(line: &str) -> (u64, u64) {
    let get = |k: &str| {
        let v = line.split(&format!("{k} = ")).nth(1)?.split_whitespace().next()?;
        let (n, mul) = match v.chars().last()? {
            'K' => (&v[..v.len() - 1], 1024.0),
            'M' => (&v[..v.len() - 1], 1024.0 * 1024.0),
            'G' => (&v[..v.len() - 1], 1024.0 * 1024.0 * 1024.0),
            _ => (v, 1.0),
        };
        Some((n.replace(',', ".").parse::<f64>().ok()? * mul) as u64)
    };
    (get("total").unwrap_or(0), get("free").unwrap_or(0))
}

/// `brew services list --json`: name, status (started, stopped, none, error, scheduled…), file.
fn parse_brew(lines: &[String]) -> Vec<Service> {
    let text = lines.join("\n");
    let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(text.trim()) else { return vec![] };
    let mut out: Vec<Service> = v
        .iter()
        .filter_map(|s| {
            let name = s.get("name")?.as_str()?.to_string();
            let status = s.get("status").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let active = match status.as_str() {
                "started" | "scheduled" => "active",
                "error" => "failed",
                _ => "inactive",
            };
            Some(Service {
                relevant: true,
                description: s.get("file").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                active: active.into(),
                sub: status,
                enabled: s.get("user").and_then(|x| x.as_str()).filter(|u| !u.is_empty()).map(|u| format!("utente {u}")),
                unit: name,
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| (a.active != "failed").cmp(&(b.active != "failed")).then((a.active != "active").cmp(&(b.active != "active"))).then(a.unit.cmp(&b.unit)));
    out
}

pub fn parse_overview(out: &str) -> ServerOverview {
    let s = sections(out);
    let first = |k: &str| s.get(k).and_then(|v| v.first()).cloned().unwrap_or_default();
    let sysctl = s.get("sysctl").cloned().unwrap_or_default();
    let line = |i: usize| sysctl.get(i).map(String::as_str).unwrap_or("");
    let now: u64 = first("now").trim().parse().unwrap_or(0);
    // `{ sec = 1731500000, usec = 123456 } Thu Nov 13 …`
    let boot: u64 = line(0).split("sec = ").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or(now);
    let mut o = ServerOverview {
        hostname: first("hostname").trim().to_string(),
        os: first("os").trim().to_string(),
        uptime_secs: now.saturating_sub(boot),
        cpus: line(1).trim().parse().unwrap_or(1),
        mem_total: line(2).trim().parse().unwrap_or(0),
        ..Default::default()
    };
    // `{ 2.10 2.35 2.40 }`
    for (i, v) in line(3).trim_matches(|c| c == '{' || c == '}' || c == ' ').split_whitespace().take(3).filter_map(|v| v.replace(',', ".").parse::<f64>().ok()).enumerate() {
        o.load[i] = v;
    }
    (o.swap_total, o.swap_free) = parse_swap(line(4));
    o.mem_available = vm_available(s.get("vmstat").map(Vec::as_slice).unwrap_or_default()).min(o.mem_total);
    o.disks = super::diskusage::local_disks_filter(super::host::parse_df(s.get("df").map(Vec::as_slice).unwrap_or_default()));
    o.docker = super::docker::parse_summary(s.get("docker").map(Vec::as_slice).unwrap_or_default());
    o.services = parse_brew(s.get("brew").map(Vec::as_slice).unwrap_or_default());
    o.systemd = false;
    o
}

pub async fn overview() -> Result<ServerOverview> {
    let out = Runner::Local.exec(&format!("sh -c {}", sh_quote(&overview_script()))).await?;
    if !out.stdout.contains("@@end") {
        bail!("risposta incompleta dal Mac: {}", out.stderr.trim());
    }
    Ok(parse_overview(&out.stdout))
}

// ---------- live charts ----------

/// One block every ~2 s: CPU and load of the last second (iostat), memory, swap, network and
/// disk counters (cumulative: rates by difference).
const LIVE_SCRIPT: &str = r#"while :; do
echo @@cpu; iostat -c 2 -w 1 -n 0 | tail -1
echo @@mem; sysctl -n hw.memsize vm.swapusage; vm_stat
echo @@net; netstat -ibn
echo @@disk; ioreg -c IOBlockStorageDriver -r -w 0 | grep -o '"Bytes (Read)"=[0-9]*\|"Bytes (Write)"=[0-9]*'
echo @@end
sleep 1
done"#;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MacReading {
    pub cpu: f64,
    pub load1: f64,
    pub mem_used_pct: f64,
    pub swap_used_pct: f64,
    pub net_rx: u64,
    pub net_tx: u64,
    pub disk_read: u64,
    pub disk_write: u64,
}

pub fn parse_live(block: &str) -> MacReading {
    let s = sections(block);
    let mut r = MacReading::default();
    // `   5  3 92  2.10 2.35 2.40`: us sy id 1m 5m 15m.
    if let Some(l) = s.get("cpu").and_then(|v| v.iter().rev().find(|l| !l.trim().is_empty())) {
        let f: Vec<f64> = l.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if f.len() >= 4 {
            r.cpu = (f[0] + f[1]).clamp(0.0, 100.0);
            r.load1 = f[3];
        }
    }
    let mem = s.get("mem").cloned().unwrap_or_default();
    let total: u64 = mem.first().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
    if total > 0 {
        let avail = vm_available(&mem[2.min(mem.len())..]).min(total);
        r.mem_used_pct = (total - avail) as f64 * 100.0 / total as f64;
    }
    let (st, sf) = parse_swap(mem.get(1).map(String::as_str).unwrap_or(""));
    if st > 0 {
        r.swap_used_pct = st.saturating_sub(sf) as f64 * 100.0 / st as f64;
    }
    // netstat -ibn: one `<Link#N>` row per interface; the last 7 columns are
    // Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll (the address may be missing).
    for l in s.get("net").into_iter().flatten() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 9 || !f[2].starts_with("<Link#") || f[0].starts_with("lo") {
            continue;
        }
        let n = |i: usize| f[f.len() - i].parse::<u64>().unwrap_or(0);
        r.net_rx += n(5);
        r.net_tx += n(2);
    }
    for l in s.get("disk").into_iter().flatten() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v: u64 = v.trim().parse().unwrap_or(0);
        if k.contains("Read") {
            r.disk_read += v;
        } else if k.contains("Write") {
            r.disk_write += v;
        }
    }
    r
}

fn point(prev: &MacReading, cur: &MacReading, secs: f64, t: i64) -> LivePoint {
    let rate = |a: u64, b: u64| if secs > 0.0 { b.saturating_sub(a) as f64 / secs } else { 0.0 };
    LivePoint {
        t,
        cpu: cur.cpu,
        iowait: 0.0,
        mem_used_pct: cur.mem_used_pct,
        swap_used_pct: cur.swap_used_pct,
        net_rx: rate(prev.net_rx, cur.net_rx),
        net_tx: rate(prev.net_tx, cur.net_tx),
        disk_read: rate(prev.disk_read, cur.disk_read),
        disk_write: rate(prev.disk_write, cur.disk_write),
        load1: cur.load1,
    }
}

/// Text not yet parsed, and the last reading with when it arrived.
type LiveState = (String, Option<(MacReading, Instant)>);

pub async fn live_stream<F>(cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(LivePoint) -> bool + Send + Sync + 'static,
{
    let state: Arc<StdMutex<LiveState>> = Default::default();
    let c2 = cancel.clone();
    let r = Runner::Local
        .exec_stream(
            &format!("sh -c {}", sh_quote(LIVE_SCRIPT)),
            tokio::io::empty(),
            move |chunk| {
                let mut s = state.lock().unwrap();
                s.0.push_str(&String::from_utf8_lossy(chunk));
                while let Some(i) = s.0.find("@@end\n") {
                    let block: String = s.0.drain(..i + 6).collect();
                    let cur = (parse_live(&block), Instant::now());
                    if let Some((prev, at)) = s.1.replace(cur.clone())
                        && !sink(point(&prev, &cur.0, cur.1.duration_since(at).as_secs_f64(), chrono::Utc::now().timestamp_millis()))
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

// ---------- Homebrew services ----------

/// `brew services start|stop|restart <name>`: the output.
pub async fn service_action(name: &str, action: &str) -> Result<String> {
    if !["start", "stop", "restart"].contains(&action) {
        bail!("azione non prevista: {action}");
    }
    if name.is_empty() || name.starts_with('-') || !name.chars().all(|c| c.is_ascii_alphanumeric() || "@._-+".contains(c)) {
        bail!("nome servizio non valido");
    }
    let out = Runner::Local.exec(&format!("timeout 120 brew services {action} {} 2>&1", sh_quote(name))).await?;
    if out.exit_code != Some(0) {
        bail!("{}", out.stdout.trim().lines().take(6).collect::<Vec<_>>().join("\n"));
    }
    Ok(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM_STAT: &str = "Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               10000.
Pages active:                            300000.
Pages inactive:                          200000.
Pages speculative:                         5000.
Pages throttled:                              0.
Pages wired down:                        150000.
Pages purgeable:                           1000.
\"Translation faults\":                 123456789.";

    #[test]
    fn overview() {
        let out = format!(
            "@@hostname\nMacBook di Prova\n@@os\nmacOS 15.1 (arm64)\n@@now\n1731600000\n@@sysctl\n{{ sec = 1731500000, usec = 1234 }} Wed Nov 13 12:00:00 2024\n10\n17179869184\n{{ 2,10 2,35 2,40 }}\ntotal = 2048.00M  used = 512.00M  free = 1536.00M  (encrypted)\n@@vmstat\n{VM_STAT}\n@@df\nFilesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s1s1 971350180 10000000 500000000 3% /\ndevfs 200 200 0 100% /dev\n/dev/disk3s5 971350180 400000000 500000000 45% /System/Volumes/Data\n/dev/disk3s6 971350180 2000000 500000000 1% /System/Volumes/VM\n@@docker\n__NO_DOCKER__\n@@brew\n[{{\"name\":\"mysql\",\"status\":\"started\",\"user\":\"mario\",\"file\":\"/Users/e/Library/LaunchAgents/homebrew.mxcl.mysql.plist\",\"exit_code\":0}},{{\"name\":\"redis\",\"status\":\"none\",\"user\":null,\"file\":null,\"exit_code\":null}},{{\"name\":\"nginx\",\"status\":\"error\",\"user\":\"mario\",\"file\":\"x\",\"exit_code\":1}}]\n@@end\n"
        );
        let o = parse_overview(&out);
        assert_eq!(o.hostname, "MacBook di Prova");
        assert_eq!(o.uptime_secs, 100000);
        assert_eq!(o.cpus, 10);
        assert_eq!(o.mem_total, 17179869184);
        assert_eq!(o.load, [2.10, 2.35, 2.40]);
        assert_eq!(o.swap_total, 2048 * 1024 * 1024);
        assert_eq!(o.swap_free, 1536 * 1024 * 1024);
        assert_eq!(o.mem_available, (10000 + 200000 + 5000 + 1000) * 16384u64);
        assert_eq!(o.disks.iter().map(|d| d.mount.as_str()).collect::<Vec<_>>(), ["/", "/System/Volumes/Data"]);
        assert!(o.docker.is_none());
        assert!(!o.systemd);
        assert_eq!(o.services.iter().map(|s| (s.unit.as_str(), s.active.as_str())).collect::<Vec<_>>(), [("nginx", "failed"), ("mysql", "active"), ("redis", "inactive")]);
        assert_eq!(o.services[1].enabled.as_deref(), Some("utente mario"));
    }

    #[test]
    fn live() {
        let block = |cpu: &str, rx: u64, tx: u64, rd: u64, wr: u64| {
            format!(
                "@@cpu\n    us sy id   1m   5m   15m\n{cpu}\n@@mem\n17179869184\ntotal = 1024.00M  used = 256.00M  free = 768.00M  (encrypted)\n{VM_STAT}\n@@net\nName       Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll\nlo0        16384 <Link#1>                        100     0     999999      100     0     999999     0\nen0        1500  <Link#11>   aa:bb:cc:dd:ee:ff  5000     0     {rx}     4000     0     {tx}     0\nen0        1500  192.168.1     192.168.1.10       5000     -    {rx}     4000     -     {tx}     -\nutun0      1380  <Link#20>                          10     0       1000       10     0       2000     0\n@@disk\n\"Bytes (Read)\"={rd}\n\"Bytes (Write)\"={wr}\n\"Bytes (Read)\"=5\n@@end\n"
            )
        };
        let a = parse_live(&block("    4  2 94  1.50 1.60 1.70", 1_000_000, 500_000, 10_000_000, 20_000_000));
        assert_eq!(a.cpu, 6.0);
        assert_eq!(a.load1, 1.5);
        assert_eq!(a.net_rx, 1_001_000);
        assert_eq!(a.net_tx, 502_000);
        assert_eq!(a.disk_read, 10_000_005);
        assert_eq!(a.swap_used_pct, 25.0);
        let total = 17179869184f64;
        let avail = ((10000 + 200000 + 5000 + 1000) * 16384u64) as f64;
        assert!((a.mem_used_pct - (total - avail) * 100.0 / total).abs() < 1e-9);
        let b = parse_live(&block("   20 10 70  2.00 1.60 1.70", 1_200_000, 600_000, 10_400_000, 21_000_000));
        let p = point(&a, &b, 2.0, 0);
        assert_eq!(p.cpu, 30.0);
        assert_eq!(p.net_rx, 100_000.0);
        assert_eq!(p.net_tx, 50_000.0);
        assert_eq!(p.disk_read, 200_000.0);
        assert_eq!(p.disk_write, 500_000.0);
    }
}
