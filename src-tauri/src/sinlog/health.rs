//! Health thresholds of the customer dashboard: the single source of truth for both the UI and the background monitor.
use serde::{Deserialize, Serialize};

use super::multi::{DashboardCheck, ReplicaChannel};

// Thresholds as (warning, problem). Host, Questo Mac and the dashboard charts read the same values from
// src/lib/thresholds.ts; scripts/tests/thresholds.test.ts fails if the two drift apart.
/// Fullest disk, used %: above.
pub const DISK_PCT: (u32, u32) = (85, 90);
/// Load average (1 min) per CPU: above.
pub const LOAD_PER_CPU: (f64, f64) = (1.0, 2.0);
/// Available memory %: below.
pub const MEM_FREE_PCT: (u32, u32) = (15, 5);
/// Days before the HTTPS certificate expires: below (Let's Encrypt renews 30 days before, so under 21 the renewal is failing).
pub const CERT_DAYS: (i64, i64) = (21, 7);
/// Redis used memory over maxmemory, %: above.
pub const REDIS_MEM_PCT: (f64, f64) = (80.0, 90.0);
/// Jobs waiting in the queue: above (warning only).
pub const JOBS_PENDING: i64 = 1000;
/// Replica lag in seconds: above (warning only).
pub const REPLICA_LAG_SECS: i64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    #[default]
    Ok,
    Warn,
    Bad,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Bad => "bad",
        }
    }
    pub fn parse(s: &str) -> Level {
        match s {
            "warn" => Level::Warn,
            "bad" => Level::Bad,
            _ => Level::Ok,
        }
    }
}

/// Why a connection could not be checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// Timeout, refused, unreachable: may be the customer or our network (NetBird, sleep).
    Network,
    /// Host key to confirm, rejected credentials, missing agent key: needs the user, never notified.
    Config,
}

/// Classifies a connection error from its message (errors cross several crates and arrive as text).
pub fn classify(message: &str) -> ErrorKind {
    let m = message.to_lowercase();
    const CONFIG: &[&str] = &[
        "host key",
        "ssh-agent",
        "agent non",
        "chiave rifiutata",
        "chiavi dell'agent",
        "password ssh rifiutata",
        "passphrase",
        "access denied",
        "authentication failed",
        "password authentication",
        "login failed",
        "invalid username/password",
        "ora-01017",
        "keychain",
        "portachiavi",
    ];
    if CONFIG.iter().any(|k| m.contains(k)) { ErrorKind::Config } else { ErrorKind::Network }
}

pub fn replica_level(c: &ReplicaChannel) -> Level {
    if c.io_running != "Yes" || c.sql_running != "Yes" || !c.last_error.is_empty() {
        return Level::Bad;
    }
    match c.seconds_behind {
        Some(s) if s <= REPLICA_LAG_SECS => Level::Ok,
        _ => Level::Warn,
    }
}

/// Level and human notes (problems first, then warnings) of a dashboard check.
pub fn assess(d: &DashboardCheck) -> (Level, Vec<String>) {
    if !d.ok {
        return (Level::Bad, vec![d.error.clone().unwrap_or_else(|| "non raggiungibile".into())]);
    }
    let mut bad: Vec<String> = vec![];
    let mut warn: Vec<String> = vec![];
    if let Some(h) = &d.host {
        if !h.failed_units.is_empty() {
            let units: Vec<&str> = h.failed_units.iter().map(|u| u.strip_suffix(".service").unwrap_or(u)).collect();
            bad.push(format!("servizi in errore: {}", units.join(", ")));
        }
        if h.disk_max_percent > DISK_PCT.1 {
            bad.push(format!("disco al {}%", h.disk_max_percent));
        } else if h.disk_max_percent > DISK_PCT.0 {
            warn.push(format!("disco al {}%", h.disk_max_percent));
        }
        if h.load_per_cpu > LOAD_PER_CPU.1 {
            bad.push(format!("carico {:.1}×CPU", h.load_per_cpu));
        } else if h.load_per_cpu > LOAD_PER_CPU.0 {
            warn.push(format!("carico {:.1}×CPU", h.load_per_cpu));
        }
        if let Some(c) = &h.cert {
            if c.days_left < 0 {
                bad.push(format!("certificato HTTPS di {} scaduto", c.domain));
            } else if c.days_left < CERT_DAYS.1 {
                bad.push(format!("certificato HTTPS di {} scade fra {} giorni", c.domain, c.days_left));
            } else if c.days_left < CERT_DAYS.0 {
                warn.push(format!("certificato HTTPS di {} scade fra {} giorni", c.domain, c.days_left));
            }
        }
        if let Some(dk) = &h.docker
            && !dk.problems.is_empty()
        {
            bad.push(format!("Docker: {}", dk.problems.join(", ")));
        }
        if h.mem_available_percent < MEM_FREE_PCT.1 {
            bad.push(format!("memoria libera {}%", h.mem_available_percent));
        } else if h.mem_available_percent < MEM_FREE_PCT.0 {
            warn.push(format!("memoria libera {}%", h.mem_available_percent));
        }
    }
    if let Some(r) = &d.redis {
        if let Some(pct) = redis_mem_percent(d) {
            if pct > REDIS_MEM_PCT.1 {
                bad.push(format!("memoria Redis al {pct:.0}%"));
            } else if pct > REDIS_MEM_PCT.0 {
                warn.push(format!("memoria Redis al {pct:.0}%"));
            }
        }
        if r.evicted_keys > 0 {
            warn.push(format!("{} chiavi espulse per memoria", r.evicted_keys));
        }
        if r.rejected_connections > 0 {
            warn.push(format!("{} connessioni rifiutate", r.rejected_connections));
        }
        if r.queue_pending.unwrap_or(0) > JOBS_PENDING {
            warn.push(format!("{} job in coda", r.queue_pending.unwrap_or(0)));
        }
    }
    if let Some(e) = &d.host_error {
        warn.push(e.clone());
    }
    if d.failed_24h.unwrap_or(0) > 0 {
        warn.push(format!("{} job falliti nelle ultime 24h", d.failed_24h.unwrap_or(0)));
    }
    if d.jobs_pending.unwrap_or(0) > JOBS_PENDING {
        warn.push(format!("{} job in coda", d.jobs_pending.unwrap_or(0)));
    }
    for c in d.replica.iter().flatten() {
        let what = format!(
            "replica {}IO {}/SQL {}, ritardo {} s",
            if c.channel.is_empty() { String::new() } else { format!("{} ", c.channel) },
            c.io_running,
            c.sql_running,
            c.seconds_behind.map_or("?".into(), |s| s.to_string())
        );
        match replica_level(c) {
            Level::Bad => bad.push(what),
            Level::Warn => warn.push(what),
            Level::Ok => {}
        }
    }
    let level = if !bad.is_empty() {
        Level::Bad
    } else if !warn.is_empty() {
        Level::Warn
    } else {
        Level::Ok
    };
    bad.extend(warn);
    (level, bad)
}

pub fn redis_mem_percent(d: &DashboardCheck) -> Option<f64> {
    let r = d.redis.as_ref()?;
    (r.maxmemory > 0).then(|| r.used_memory as f64 * 100.0 / r.maxmemory as f64)
}

/// Fills `level`, `notes` and `error_kind` of a check.
pub fn finish(mut d: DashboardCheck) -> DashboardCheck {
    let (level, notes) = assess(&d);
    d.level = level;
    d.notes = notes;
    d.error_kind = if d.ok { None } else { Some(classify(d.error.as_deref().unwrap_or(""))) };
    d
}

/// Days until a percentage reaches 100, from a least-squares line over `(unix seconds, percent)` samples.
/// `None` when there is too little data (under 12 h or 6 samples) or the trend is flat or falling.
pub fn days_to_full(samples: &[(i64, f64)]) -> Option<f64> {
    if samples.len() < 6 {
        return None;
    }
    let (t0, t1) = (samples.first()?.0, samples.last()?.0);
    if t1 - t0 < 12 * 3600 {
        return None;
    }
    let n = samples.len() as f64;
    let xs: Vec<f64> = samples.iter().map(|(t, _)| (t - t0) as f64 / 86400.0).collect();
    let mx = xs.iter().sum::<f64>() / n;
    let my = samples.iter().map(|(_, v)| v).sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (x, (_, y)) in xs.iter().zip(samples) {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx) * (x - mx);
    }
    if sxx == 0.0 {
        return None;
    }
    let slope = sxy / sxx; // percent per day
    if slope < 0.05 {
        return None;
    }
    let now_x = *xs.last()?;
    let now_y = my + slope * (now_x - mx);
    Some(((100.0 - now_y) / slope).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sinlog::multi::{HostHealth, RedisHealth};

    fn ok() -> DashboardCheck {
        DashboardCheck { ok: true, ..Default::default() }
    }

    #[test]
    fn thresholds() {
        assert_eq!(assess(&ok()).0, Level::Ok);
        let mut d = ok();
        d.host = Some(HostHealth { disk_max_percent: 86, load_per_cpu: 0.5, mem_available_percent: 50, failed_units: vec![], cert: None, docker: None });
        assert_eq!(assess(&d), (Level::Warn, vec!["disco al 86%".to_string()]));
        d.host.as_mut().unwrap().disk_max_percent = 91;
        assert_eq!(assess(&d).0, Level::Bad);
        d.host = Some(HostHealth { disk_max_percent: 10, load_per_cpu: 2.5, mem_available_percent: 4, failed_units: vec!["nginx.service".into()], cert: None, docker: None });
        let (l, notes) = assess(&d);
        assert_eq!(l, Level::Bad);
        assert_eq!(notes, ["servizi in errore: nginx", "carico 2.5×CPU", "memoria libera 4%"]);
        let mut d = ok();
        let cert = |days| Some(crate::sinlog::host::Cert { domain: "x.it".into(), not_after: String::new(), days_left: days });
        d.host = Some(HostHealth { disk_max_percent: 10, load_per_cpu: 0.1, mem_available_percent: 50, failed_units: vec![], cert: cert(30), docker: None });
        assert_eq!(assess(&d).0, Level::Ok);
        d.host.as_mut().unwrap().cert = cert(20);
        assert_eq!(assess(&d), (Level::Warn, vec!["certificato HTTPS di x.it scade fra 20 giorni".to_string()]));
        d.host.as_mut().unwrap().cert = cert(-1);
        assert_eq!(assess(&d), (Level::Bad, vec!["certificato HTTPS di x.it scaduto".to_string()]));
        let mut d = ok();
        d.redis = Some(RedisHealth { used_memory: 85, maxmemory: 100, evicted_keys: 0, ..Default::default() });
        d.failed_24h = Some(3);
        let (l, notes) = assess(&d);
        assert_eq!(l, Level::Warn);
        assert_eq!(notes, ["memoria Redis al 85%", "3 job falliti nelle ultime 24h"]);
        let d = DashboardCheck { ok: false, error: Some("timeout".into()), ..Default::default() };
        assert_eq!(assess(&d), (Level::Bad, vec!["timeout".to_string()]));
    }

    #[test]
    fn replica() {
        let c = |io: &str, sql: &str, s: Option<i64>| ReplicaChannel {
            channel: String::new(),
            source: String::new(),
            io_running: io.into(),
            sql_running: sql.into(),
            seconds_behind: s,
            last_error: String::new(),
        };
        assert_eq!(replica_level(&c("Yes", "Yes", Some(3))), Level::Ok);
        assert_eq!(replica_level(&c("Yes", "Yes", Some(301))), Level::Warn);
        assert_eq!(replica_level(&c("Yes", "Yes", None)), Level::Warn);
        assert_eq!(replica_level(&c("Yes", "No", Some(0))), Level::Bad);
        let mut d = ok();
        d.replica = Some(vec![c("Yes", "No", None)]);
        assert_eq!(assess(&d), (Level::Bad, vec!["replica IO Yes/SQL No, ritardo ? s".to_string()]));
    }

    #[test]
    fn classification() {
        assert_eq!(classify("timeout connettendo a 10.0.0.1:22 via SSH"), ErrorKind::Network);
        assert_eq!(classify("Connection refused (os error 61)"), ErrorKind::Network);
        assert_eq!(classify("Host key sconosciuta per x:22 (SHA256:abc)"), ErrorKind::Config);
        assert_eq!(classify("password SSH rifiutata"), ErrorKind::Config);
        assert_eq!(classify("Access denied for user 'x'@'y'"), ErrorKind::Config);
    }

    #[test]
    fn disk_forecast() {
        let day = 86400;
        // +2 %/day from 80 %: the last sample is at 92 %, full 4 days later.
        let s: Vec<(i64, f64)> = (0..=6).map(|i| (i * day, 80.0 + 2.0 * i as f64)).collect();
        let d = days_to_full(&s).unwrap();
        assert!((d - 4.0).abs() < 1e-9, "{d}");
        let flat: Vec<(i64, f64)> = (0..=6).map(|i| (i * day, 70.0)).collect();
        assert_eq!(days_to_full(&flat), None);
        let short: Vec<(i64, f64)> = (0..10).map(|i| (i * 60, 50.0 + i as f64)).collect();
        assert_eq!(days_to_full(&short), None);
    }
}
