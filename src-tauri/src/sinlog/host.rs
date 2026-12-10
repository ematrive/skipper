//! Read-only server overview over SSH (no sudo): load, memory, disks, systemd services, a Docker
//! summary; journal / Laravel / container log streaming.
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::drivers::dump::sh_quote;

use super::runner::Runner;
use crate::ssh::{SshPool, SshTarget};

/// Units shown by default (the rest is available with "tutti").
const RELEVANT: &[&str] = &[
    "mysql", "mariadb", "redis", "php", "caddy", "nginx", "apache2", "httpd", "emqx", "sinlog", "supervisor", "horizon", "laravel", "cron",
];

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub filesystem: String,
    pub mount: String,
    pub size: u64,
    pub used: u64,
    pub available: u64,
    pub percent: u32,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub unit: String,
    pub description: String,
    pub active: String,
    pub sub: String,
    pub relevant: bool,
    pub restarts: Option<u32>,
    pub since: Option<String>,
    pub pid: Option<u32>,
    pub memory: Option<u64>,
    /// `UnitFileState`: enabled, disabled, static…
    pub enabled: Option<String>,
    pub can_reload: bool,
    /// Its file changed on disk: `systemctl daemon-reload` needed.
    pub need_reload: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerOverview {
    pub hostname: String,
    pub os: String,
    pub uptime_secs: u64,
    pub load: [f64; 3],
    pub cpus: u32,
    pub mem_total: u64,
    pub mem_available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub disks: Vec<Disk>,
    pub services: Vec<Service>,
    /// systemctl was available.
    pub systemd: bool,
    /// HTTPS certificates of the sites configured in Caddy, nginx or Apache, as served on 127.0.0.1:443.
    pub certs: Vec<Cert>,
    /// Containers by state, when Docker is installed (see `docker::SUMMARY_SECTION`).
    pub docker: Option<super::docker::DockerSummary>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cert {
    pub domain: String,
    /// RFC 3339.
    pub not_after: String,
    pub days_left: i64,
}

/// `domain|Feb 10 12:00:00 2027 GMT` lines (openssl -enddate), soonest expiry first.
pub fn parse_certs(lines: &[String], now: chrono::DateTime<chrono::Utc>) -> Vec<Cert> {
    let mut certs: Vec<Cert> = lines
        .iter()
        .filter_map(|l| {
            let (domain, date) = l.split_once('|')?;
            let date = date.trim().trim_end_matches("GMT").trim();
            let t = chrono::NaiveDateTime::parse_from_str(date, "%b %e %H:%M:%S %Y").ok()?.and_utc();
            Some(Cert { domain: domain.trim().to_string(), not_after: t.to_rfc3339(), days_left: (t - now).num_days() })
        })
        .collect();
    certs.sort_by(|a, b| a.days_left.cmp(&b.days_left).then(a.domain.cmp(&b.domain)));
    certs
}

impl ServerOverview {
    pub fn max_disk_percent(&self) -> u32 {
        self.disks.iter().map(|d| d.percent).max().unwrap_or(0)
    }
    pub fn failed_units(&self) -> Vec<String> {
        self.services.iter().filter(|s| s.active == "failed").map(|s| s.unit.clone()).collect()
    }
}

fn overview_script() -> String {
    let pattern = RELEVANT.join("|");
    format!(
        r#"echo @@hostname; hostname
echo @@os; (. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME") || uname -sr
echo @@uptime; cat /proc/uptime
echo @@loadavg; cat /proc/loadavg
echo @@nproc; nproc 2>/dev/null || getconf _NPROCESSORS_ONLN
echo @@meminfo; cat /proc/meminfo
echo @@df; df -P -B1 -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null || df -P -k
echo @@units; systemctl list-units --type=service --all --no-pager --plain --no-legend 2>/dev/null || echo __NO_SYSTEMD__
echo @@show; U=$(systemctl list-units --type=service --all --no-pager --plain --no-legend 2>/dev/null | awk '{{print $1}}' | grep -E '^({pattern})'); [ -n "$U" ] && systemctl show -p Id,ActiveState,SubState,NRestarts,ActiveEnterTimestamp,MainPID,MemoryCurrent,UnitFileState,CanReload,NeedDaemonReload --no-pager $U
echo @@certs; if command -v openssl >/dev/null 2>&1; then for d in $({{ grep -hiE '^[[:space:]]*(server_name|ServerName|ServerAlias)[[:space:]]' /etc/nginx/sites-enabled/* /etc/nginx/conf.d/*.conf /etc/apache2/sites-enabled/* /etc/httpd/conf.d/*.conf 2>/dev/null | awk '{{for(i=2;i<=NF;i++)print $i}}'; grep -hE '^[^#[:space:]][^{{]*[{{]' /etc/caddy/Caddyfile /etc/caddy/*.caddy /etc/caddy/conf.d/* /etc/caddy/sites-enabled/* 2>/dev/null | tr -d '{{' | tr ', ' '\n\n' | sed -E 's#^https?://##; s#:[0-9]+$##'; }} | tr -d ';' | grep -E '^[A-Za-z0-9.-]+[.][A-Za-z]{{2,}}$' | sort -u | head -10); do (x=$(echo | timeout 4 openssl s_client -connect 127.0.0.1:443 -servername "$d" 2>/dev/null | openssl x509 -noout -enddate -checkhost "$d" 2>/dev/null); case "$x" in *"does match"*) echo "$d|$(echo "$x" | sed -n 's/^notAfter=//p')";; esac) & done; wait; fi
{docker}
echo @@end
"#,
        docker = super::docker::SUMMARY_SECTION
    )
}

pub(crate) fn sections(out: &str) -> std::collections::HashMap<String, Vec<String>> {
    let mut map = std::collections::HashMap::new();
    let mut cur = String::new();
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("@@") {
            cur = name.trim().to_string();
            map.entry(cur.clone()).or_insert_with(Vec::new);
        } else if !cur.is_empty() {
            map.entry(cur.clone()).or_insert_with(Vec::new).push(line.to_string());
        }
    }
    map
}

pub(crate) fn parse_df(lines: &[String]) -> Vec<Disk> {
    let Some(header) = lines.first() else { return vec![] };
    // "1024-blocks", "1-blocks", "1B-blocks"…
    let unit: u64 = header
        .split_whitespace()
        .nth(1)
        .and_then(|h| h.split('-').next())
        .map(|n| n.trim_end_matches('B'))
        .and_then(|n| n.parse().ok())
        .unwrap_or(1024);
    let mut out: Vec<Disk> = lines[1..]
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 6 {
                return None;
            }
            let n = |i: usize| f[i].parse::<u64>().ok().map(|v| v * unit);
            Some(Disk {
                filesystem: f[0].to_string(),
                mount: f[5..].join(" "),
                size: n(1)?,
                used: n(2)?,
                available: n(3)?,
                percent: f[4].trim_end_matches('%').parse().unwrap_or(0),
            })
        })
        .filter(|d| d.size > 0 && !d.filesystem.starts_with("tmpfs") && !d.mount.starts_with("/snap") && !d.mount.starts_with("/run"))
        .collect();
    out.dedup_by(|a, b| a.filesystem == b.filesystem && a.mount == b.mount);
    out
}

fn parse_units(lines: &[String]) -> Vec<Service> {
    lines
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 4 || !f[0].ends_with(".service") {
                return None;
            }
            let unit = f[0].to_string();
            let name = unit.trim_end_matches(".service");
            Some(Service {
                relevant: RELEVANT.iter().any(|r| name.starts_with(r)),
                unit,
                active: f[2].to_string(),
                sub: f[3].to_string(),
                description: f[4..].join(" "),
                ..Default::default()
            })
        })
        .collect()
}

/// `systemctl show` blocks (key=value, separated by blank lines).
fn apply_show(services: &mut [Service], lines: &[String]) {
    let mut block: Vec<(String, String)> = vec![];
    let mut flush = |block: &mut Vec<(String, String)>| {
        let get = |k: &str| block.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        if let Some(id) = get("Id")
            && let Some(s) = services.iter_mut().find(|s| s.unit == id)
        {
            s.restarts = get("NRestarts").and_then(|v| v.parse().ok());
            s.since = get("ActiveEnterTimestamp").filter(|v| !v.is_empty() && v != "n/a");
            s.pid = get("MainPID").and_then(|v| v.parse().ok()).filter(|p| *p > 0);
            s.memory = get("MemoryCurrent").and_then(|v| v.parse().ok()).filter(|m| *m < u64::MAX / 2);
            s.enabled = get("UnitFileState").filter(|v| !v.is_empty());
            s.can_reload = get("CanReload").as_deref() == Some("yes");
            s.need_reload = get("NeedDaemonReload").as_deref() == Some("yes");
        }
        block.clear();
    };
    for l in lines {
        if l.trim().is_empty() {
            flush(&mut block);
        } else if let Some((k, v)) = l.split_once('=') {
            block.push((k.to_string(), v.to_string()));
        }
    }
    flush(&mut block);
}

pub fn parse_overview(out: &str) -> ServerOverview {
    let s = sections(out);
    let first = |k: &str| s.get(k).and_then(|v| v.first()).cloned().unwrap_or_default();
    let mut o = ServerOverview {
        hostname: first("hostname").trim().to_string(),
        os: first("os").trim().to_string(),
        uptime_secs: first("uptime").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64,
        cpus: first("nproc").trim().parse().unwrap_or(1),
        ..Default::default()
    };
    let load: Vec<f64> = first("loadavg").split_whitespace().take(3).filter_map(|v| v.parse().ok()).collect();
    for (i, v) in load.into_iter().enumerate() {
        o.load[i] = v;
    }
    for l in s.get("meminfo").into_iter().flatten() {
        let mut it = l.split_whitespace();
        let (Some(k), Some(v)) = (it.next(), it.next().and_then(|v| v.parse::<u64>().ok())) else { continue };
        let v = v * 1024;
        match k {
            "MemTotal:" => o.mem_total = v,
            "MemAvailable:" => o.mem_available = v,
            "SwapTotal:" => o.swap_total = v,
            "SwapFree:" => o.swap_free = v,
            _ => {}
        }
    }
    o.disks = parse_df(s.get("df").map(Vec::as_slice).unwrap_or_default());
    let units = s.get("units").cloned().unwrap_or_default();
    o.systemd = !units.iter().any(|l| l.contains("__NO_SYSTEMD__"));
    o.services = parse_units(&units);
    apply_show(&mut o.services, s.get("show").map(Vec::as_slice).unwrap_or_default());
    o.docker = super::docker::parse_summary(s.get("docker").map(Vec::as_slice).unwrap_or_default());
    o.certs = parse_certs(s.get("certs").map(Vec::as_slice).unwrap_or_default(), chrono::Utc::now());
    o.services.sort_by(|a, b| b.relevant.cmp(&a.relevant).then((a.active != "failed").cmp(&(b.active != "failed"))).then(a.unit.cmp(&b.unit)));
    o
}

pub async fn overview(pool: &SshPool, t: &SshTarget) -> Result<ServerOverview> {
    overview_on(&Runner::Ssh(pool.get(t).await?)).await
}

/// The overview of a server, or of Questo Mac (on macOS read with the Mac's commands).
pub async fn overview_on(runner: &Runner) -> Result<ServerOverview> {
    if runner.is_local() && cfg!(target_os = "macos") {
        return super::machost::overview().await;
    }
    let out = runner.exec(&format!("sh -c {}", sh_quote(&overview_script()))).await?;
    if !out.stdout.contains("@@end") {
        bail!("risposta incompleta dal server: {}", out.stderr.trim());
    }
    Ok(parse_overview(&out.stdout))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LogSource {
    /// `journalctl -u <unit>`
    Unit { unit: String },
    /// Newest file in `<appPath>/storage/logs`.
    Laravel,
    /// `docker logs -f <container>`
    Docker { container: String },
}

pub fn log_command(source: &LogSource, app_path: Option<&str>, lines: u32) -> Result<String> {
    let lines = lines.clamp(10, 5000);
    let script = match source {
        LogSource::Unit { unit } => {
            if !unit.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c)) {
                bail!("nome servizio non valido");
            }
            format!("exec journalctl -u {} -n {lines} -f -o short-iso --no-pager 2>&1", sh_quote(unit))
        }
        LogSource::Laravel => {
            let Some(app) = app_path.map(str::trim).filter(|p| !p.is_empty()) else {
                bail!("imposta il percorso dell'app Laravel nella connessione");
            };
            let dir = format!("{}/storage/logs", app.trim_end_matches('/'));
            format!(
                "f=$(ls -t {d}/*.log 2>/dev/null | head -1); if [ -z \"$f\" ]; then echo \"nessun file .log in {}\"; exit 1; fi; echo \"== $f\"; exec tail -n {lines} -F \"$f\" 2>&1",
                dir.replace('"', ""),
                d = sh_quote(&dir)
            )
        }
        LogSource::Docker { container } => super::docker::log_script(container, lines)?,
    };
    Ok(format!("sh -c {}", sh_quote(&script)))
}

const LOG_MAX: Duration = Duration::from_secs(30 * 60);

/// Streams log lines in batches (~200 ms, at most 1000 per batch) until cancelled.
pub async fn stream_logs<F>(session: Runner, cmd: String, cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(Vec<String>) -> bool + Send + Sync + 'static,
{
    let buf: Arc<StdMutex<(Vec<String>, String, usize)>> = Default::default();
    let sink = Arc::new(sink);
    // Flusher: batches lines to the UI, stops the stream if the UI is gone.
    let fb = buf.clone();
    let fs = sink.clone();
    let fc = cancel.clone();
    let flusher = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        let deadline = tokio::time::sleep(LOG_MAX);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = &mut deadline => {
                    fs(vec!["[log] fermato automaticamente dopo 30 minuti".into()]);
                    fc.cancel();
                    break;
                }
                _ = fc.cancelled() => break,
            }
            let batch = {
                let mut b = fb.lock().unwrap();
                let mut lines = std::mem::take(&mut b.0);
                if b.2 > 0 {
                    lines.push(format!("[log] {} righe scartate (troppo traffico)", b.2));
                    b.2 = 0;
                }
                lines
            };
            if !batch.is_empty() && !fs(batch) {
                fc.cancel();
                break;
            }
        }
    });
    let pb = buf.clone();
    let r = session
        .exec_stream(&cmd, tokio::io::empty(), move |chunk| {
            let mut b = pb.lock().unwrap();
            b.1.push_str(&String::from_utf8_lossy(chunk));
            while let Some(i) = b.1.find('\n') {
                let line: String = b.1.drain(..=i).collect();
                if b.0.len() < 1000 {
                    b.0.push(line.trim_end().to_string());
                } else {
                    b.2 += 1;
                }
            }
            Ok(())
        }, &cancel)
        .await;
    // Give the flusher a last chance, then stop it.
    tokio::time::sleep(Duration::from_millis(250)).await;
    cancel.cancel();
    let _ = flusher.await;
    let rest = std::mem::take(&mut buf.lock().unwrap().1);
    if !rest.trim().is_empty() {
        sink(vec![rest.trim_end().to_string()]);
    }
    match r {
        Ok(exit) => {
            sink(vec![format!("[log] terminato (codice {})", exit.exit_code.map_or("?".into(), |c| c.to_string()))]);
            Ok(())
        }
        Err(e) if format!("{e}").contains("annullat") => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certs() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-08T12:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let lines = ["shop.example.it|Feb 10 12:00:00 2027 GMT", "api.example.it|Nov 12 12:00:00 2026 GMT", "broken|garbage"].map(String::from);
        let c = parse_certs(&lines, now);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].domain.as_str(), c[0].days_left), ("api.example.it", 4));
        assert_eq!(c[1].days_left, 94);
        assert_eq!(c[1].not_after, "2027-02-10T12:00:00+00:00");
    }

    const SAMPLE: &str = "@@hostname
cliente-demo
@@os
Ubuntu 24.04.1 LTS
@@uptime
954321.12 1800000.00
@@loadavg
0.52 0.40 0.31 1/234 5678
@@nproc
4
@@meminfo
MemTotal:        8000000 kB
MemFree:          500000 kB
MemAvailable:    4000000 kB
SwapTotal:       2000000 kB
SwapFree:        1000000 kB
@@df
Filesystem       1B-blocks        Used   Available Capacity Mounted on
/dev/sda1      100000000000 87000000000 13000000000      87% /
/dev/sdb1       50000000000 10000000000 40000000000      20% /var/lib/mysql data
@@units
mysql.service                 loaded active running MySQL Community Server
redis-server.service          loaded active running Advanced key-value store
sinlog-core-mqtt.service      loaded failed failed  SinLog core MQTT
ssh.service                   loaded active running OpenBSD Secure Shell server
@@show
Id=mysql.service
ActiveState=active
SubState=running
NRestarts=0
ActiveEnterTimestamp=Mon 2026-11-02 10:00:00 CET
MainPID=812
MemoryCurrent=734003200
UnitFileState=enabled
CanReload=no
NeedDaemonReload=yes

Id=sinlog-core-mqtt.service
ActiveState=failed
SubState=failed
NRestarts=5
ActiveEnterTimestamp=
MainPID=0
MemoryCurrent=[not set]
@@end
";

    #[test]
    fn overview_parsing() {
        let o = parse_overview(SAMPLE);
        assert_eq!(o.hostname, "cliente-demo");
        assert_eq!(o.uptime_secs, 954321);
        assert_eq!(o.load, [0.52, 0.40, 0.31]);
        assert_eq!(o.cpus, 4);
        assert_eq!(o.mem_available, 4_000_000 * 1024);
        assert_eq!(o.disks.len(), 2);
        assert_eq!(o.disks[1].mount, "/var/lib/mysql data");
        assert_eq!(o.disks[0].used, 87_000_000_000);
        assert_eq!(o.max_disk_percent(), 87);
        assert!(o.systemd);
        assert_eq!(o.failed_units(), ["sinlog-core-mqtt.service"]);
        // Relevant and failed first.
        assert_eq!(o.services[0].unit, "sinlog-core-mqtt.service");
        assert_eq!(o.services[0].restarts, Some(5));
        assert_eq!(o.services[0].pid, None);
        let my = o.services.iter().find(|s| s.unit == "mysql.service").unwrap();
        assert_eq!((my.pid, my.memory), (Some(812), Some(734003200)));
        assert_eq!((my.enabled.as_deref(), my.can_reload, my.need_reload), (Some("enabled"), false, true));
        assert!(!o.services.iter().find(|s| s.unit == "ssh.service").unwrap().relevant);
    }

    #[test]
    fn df_in_kilobytes() {
        let d = parse_df(&["Filesystem 1024-blocks Used Available Capacity Mounted on".into(), "/dev/vda 1000 400 600 40% /".into()]);
        assert_eq!(d[0].size, 1_024_000);
    }

    #[test]
    fn log_commands() {
        let c = log_command(&LogSource::Unit { unit: "sinlog-core@1.service".into() }, None, 200).unwrap();
        assert!(c.contains("journalctl -u"), "{c}");
        assert!(log_command(&LogSource::Unit { unit: "x; rm -rf /".into() }, None, 200).is_err());
        assert!(log_command(&LogSource::Laravel, None, 200).is_err());
        assert!(log_command(&LogSource::Laravel, Some("/var/www/sinlog/"), 200).unwrap().contains("/var/www/sinlog/storage/logs"));
    }
}
