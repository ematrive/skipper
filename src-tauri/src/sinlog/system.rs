//! «Sistema» (the Uptime tile of Host): restarts and how the previous boots ended, reboot needed,
//! kernel in use against the newest installed, pending updates (security first, from the apt
//! cache: nothing is downloaded), automatic updates and the clock. One read-only command, no sudo.
use anyhow::Result;
use serde::Serialize;

use super::diskusage::version_cmp;
use super::procs::{adv, Advisory};

pub const SCRIPT: &str = r#"export LC_ALL=C
echo @@uptime; cat /proc/uptime
echo @@boot; uptime -s 2>/dev/null
echo @@os; . /etc/os-release 2>/dev/null; echo "$PRETTY_NAME"
echo @@last; last -x -F reboot shutdown 2>/dev/null | head -n 40
echo @@boots; journalctl --list-boots --no-pager 2>/dev/null | tail -n 10
echo @@kernel; uname -r
echo @@kernels; ls -1 /boot/vmlinuz-* 2>/dev/null
echo @@rr; if [ -f /var/run/reboot-required ]; then echo yes; cat /var/run/reboot-required.pkgs 2>/dev/null; fi
echo @@apt; if command -v apt >/dev/null 2>&1; then echo present; timeout 30 apt list --upgradable 2>/dev/null; fi
echo @@aptage; for f in /var/lib/apt/periodic/update-success-stamp /var/lib/apt/lists; do if [ -e "$f" ]; then stat -c %Y "$f"; break; fi; done; date +%s
echo @@unattended; echo "enabled $(systemctl is-enabled unattended-upgrades 2>/dev/null)"; grep -rhs 'APT::Periodic::Unattended-Upgrade' /etc/apt/apt.conf.d/ 2>/dev/null
echo @@ulog; tail -n 5 /var/log/unattended-upgrades/unattended-upgrades.log 2>/dev/null
echo @@time; timedatectl show 2>/dev/null
echo @@end
"#;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    /// As the server prints it (its own time zone).
    pub start: String,
    pub end: Option<String>,
    /// None: still running, or unknown.
    pub clean: Option<bool>,
    pub kernel: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub name: String,
    pub from: String,
    pub to: String,
    pub security: bool,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub kernel: String,
    /// The newest kernel in /boot, when it is not the one in use.
    pub kernel_newest: Option<String>,
    pub uptime_secs: u64,
    pub boot_time: Option<String>,
    /// Newest first.
    pub boots: Vec<Boot>,
    /// From `last` (it knows how a boot ended) or only from the journal.
    pub boots_source: String,
    pub reboot_required: bool,
    pub reboot_pkgs: Vec<String>,
    /// None: not a Debian/Ubuntu server (no apt).
    pub updates: Option<Vec<Update>>,
    /// Days since the package lists were last refreshed.
    pub apt_age_days: Option<f64>,
    /// `enabled`, `disabled`, `not-found`…
    pub unattended: Option<String>,
    /// APT::Periodic::Unattended-Upgrade "1".
    pub unattended_periodic: Option<bool>,
    pub unattended_log: Vec<String>,
    pub ntp: Option<bool>,
    pub ntp_synced: Option<bool>,
    pub timezone: Option<String>,
    pub advisories: Vec<Advisory>,
}

fn sections(out: &str) -> Vec<(&str, Vec<&str>)> {
    let mut v: Vec<(&str, Vec<&str>)> = Vec::new();
    for l in out.lines() {
        if let Some(s) = l.strip_prefix("@@") {
            v.push((s.trim(), Vec::new()));
        } else if let Some(last) = v.last_mut() {
            last.1.push(l);
        }
    }
    v
}

/// `Mon Nov  4 10:00:01 2026` → `2026-11-04 10:00` (the server's time).
fn last_date(tokens: &[&str]) -> Option<String> {
    if tokens.len() < 5 {
        return None;
    }
    let s = tokens[..5].join(" ");
    chrono::NaiveDateTime::parse_from_str(&s, "%a %b %e %H:%M:%S %Y").ok().map(|d| d.format("%Y-%m-%d %H:%M").to_string())
}

/// `last -x -F reboot shutdown`, newest first: a boot ended cleanly when a shutdown record comes
/// right before (newer than) its reboot record.
fn parse_last(lines: &[&str]) -> Vec<Boot> {
    let recs: Vec<(&str, Vec<&str>)> = lines
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            match f.first() {
                Some(&"reboot") | Some(&"shutdown") if f.len() >= 9 => Some((f[0], f)),
                _ => None,
            }
        })
        .collect();
    let mut boots = Vec::new();
    for (i, (kind, f)) in recs.iter().enumerate() {
        if *kind != "reboot" {
            continue;
        }
        let start = last_date(&f[4..]).unwrap_or_default();
        let rest = f[9..].join(" ");
        let running = rest.contains("still running") || rest.contains("still logged in");
        let end = if running { None } else { rest.strip_prefix("- ").and_then(|r| last_date(&r.split_whitespace().collect::<Vec<_>>())) };
        let clean = if running {
            None
        } else if rest.contains("crash") {
            Some(false)
        } else if i == 0 {
            None
        } else {
            Some(recs[i - 1].0 == "shutdown")
        };
        boots.push(Boot { start, end, clean, kernel: f[3].to_string() });
    }
    boots
}

/// `journalctl --list-boots`: ` -1 abcd… Sun 2026-10-20 08:00:00 CEST Mon 2026-11-04 09:59:40 CET`.
fn parse_journal_boots(lines: &[&str]) -> Vec<Boot> {
    let mut v: Vec<Boot> = lines
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.first()?.parse::<i64>().ok()?;
            if f.len() < 10 {
                return None;
            }
            Some(Boot { start: format!("{} {}", f[3], &f[4][..f[4].len().min(5)]), end: Some(format!("{} {}", f[7], &f[8][..f[8].len().min(5)])), clean: None, kernel: String::new() })
        })
        .collect();
    v.reverse();
    if let Some(b) = v.first_mut() {
        b.end = None; // the current boot
    }
    v
}

/// `nginx/noble-updates,noble-security 1.24.0-2ubuntu7.1 amd64 [upgradable from: 1.24.0-2ubuntu7]`
fn parse_update(l: &str) -> Option<Update> {
    let (name, rest) = l.split_once('/')?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    if f.len() < 2 || !l.contains("upgradable") {
        return None;
    }
    let from = l.split("upgradable from: ").nth(1).map(|x| x.trim_end_matches(']').to_string()).unwrap_or_default();
    Some(Update { name: name.to_string(), to: f[1].to_string(), from, security: f[0].contains("-security") })
}

pub fn parse(out: &str) -> Result<SystemInfo> {
    let mut s = SystemInfo::default();
    let mut last_boots = Vec::new();
    let mut journal_boots = Vec::new();
    let mut kernels: Vec<String> = Vec::new();
    for (name, lines) in sections(out) {
        let first = lines.first().map(|l| l.trim()).unwrap_or("");
        match name {
            "uptime" => s.uptime_secs = first.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64,
            "boot" => s.boot_time = Some(first.to_string()).filter(|x| !x.is_empty()),
            "os" => s.os = first.to_string(),
            "last" => last_boots = parse_last(&lines),
            "boots" => journal_boots = parse_journal_boots(&lines),
            "kernel" => s.kernel = first.to_string(),
            "kernels" => kernels = lines.iter().filter_map(|l| l.trim().strip_prefix("/boot/vmlinuz-")).map(String::from).collect(),
            "rr" => {
                s.reboot_required = first == "yes";
                s.reboot_pkgs = lines.iter().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            }
            "apt" if first == "present" => s.updates = Some(lines.iter().skip(1).filter_map(|l| parse_update(l)).collect()),
            "aptage" => {
                let v: Vec<f64> = lines.iter().filter_map(|l| l.trim().parse().ok()).collect();
                if v.len() == 2 {
                    s.apt_age_days = Some(((v[1] - v[0]) / 86400.0).max(0.0));
                }
            }
            "unattended" => {
                for l in &lines {
                    if let Some(v) = l.strip_prefix("enabled ") {
                        s.unattended = Some(v.trim().to_string()).filter(|x| !x.is_empty());
                    } else if l.contains("Unattended-Upgrade") && !l.trim_start().starts_with("//") {
                        s.unattended_periodic = Some(l.contains("\"1\"") || l.contains("\"true\""));
                    }
                }
            }
            "ulog" => s.unattended_log = lines.iter().map(|l| l.to_string()).filter(|l| !l.trim().is_empty()).collect(),
            "time" => {
                for l in &lines {
                    match l.split_once('=') {
                        Some(("NTP", v)) => s.ntp = Some(v == "yes"),
                        Some(("NTPSynchronized", v)) => s.ntp_synced = Some(v == "yes"),
                        Some(("Timezone", v)) => s.timezone = Some(v.to_string()),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if !last_boots.is_empty() {
        s.boots = last_boots;
        s.boots_source = "last".into();
    } else if !journal_boots.is_empty() {
        s.boots = journal_boots;
        s.boots_source = "journal".into();
    }
    // Generic kernels only sort by version: the newest installed one should be in use.
    if let Some(newest) = kernels.iter().max_by(|a, b| version_cmp(a, b))
        && !s.kernel.is_empty() && *newest != s.kernel && version_cmp(newest, &s.kernel).is_gt()
    {
        s.kernel_newest = Some(newest.clone());
    }
    s.advisories = advisories(&s);
    Ok(s)
}

fn advisories(s: &SystemInfo) -> Vec<Advisory> {
    let mut out = Vec::new();
    if s.reboot_required {
        let pkgs = if s.reboot_pkgs.is_empty() { String::new() } else { format!(" Lo chiedono: {}.", s.reboot_pkgs.iter().take(6).cloned().collect::<Vec<_>>().join(", ")) };
        out.push(adv("reboot-required", "Riavvio necessario", format!("Alcuni aggiornamenti installati (di solito kernel, libc o systemd) diventano attivi solo dopo un riavvio.{pkgs} Pianifica il riavvio in un momento tranquillo."), true, Some("cat /var/run/reboot-required.pkgs".into())));
    } else if let Some(k) = &s.kernel_newest {
        out.push(adv("kernel", format!("Kernel {k} installato ma non in uso"), format!("Il server usa ancora {}: il kernel nuovo, con le sue correzioni, si attiva al prossimo riavvio.", s.kernel), false, None));
    }
    if let Some(u) = &s.updates {
        let sec = u.iter().filter(|x| x.security).count();
        if sec > 0 {
            out.push(adv("security", format!("{sec} aggiornamenti di sicurezza in attesa"), "Correzioni di sicurezza già pubblicate ma non installate. Controlla l'elenco e installale (meglio fuori dall'orario di lavoro: alcuni servizi si riavviano).", true, Some("sudo apt update && sudo apt upgrade".into())));
        } else if !u.is_empty() {
            out.push(adv("updates", format!("{} aggiornamenti in attesa", u.len()), "Nessuno è di sicurezza: si possono installare con calma.", false, Some("sudo apt update && sudo apt upgrade".into())));
        }
        if let Some(d) = s.apt_age_days.filter(|d| *d >= 7.0) {
            out.push(adv("apt-age", format!("Elenco dei pacchetti vecchio di {d:.0} giorni"), "Gli aggiornamenti si contano sull'ultimo elenco scaricato: quelli usciti dopo non compaiono.", false, Some("sudo apt update".into())));
        }
        let off = s.unattended.as_deref().is_some_and(|v| v != "enabled") || s.unattended_periodic == Some(false);
        if off {
            out.push(adv("unattended", "Aggiornamenti automatici di sicurezza spenti", "Con unattended-upgrades attivo, le correzioni di sicurezza si installano da sole ogni giorno.", false, Some("sudo dpkg-reconfigure -plow unattended-upgrades".into())));
        }
    }
    let crashes = s.boots.iter().filter(|b| b.clean == Some(false)).count();
    if crashes > 0 {
        out.push(adv(
            "unclean",
            format!("{crashes} {} senza spegnimento regolare", if crashes == 1 { "avvio finito" } else { "avvii finiti" }),
            "Il server si è fermato di colpo (mancanza di corrente, blocco, riavvio forzato dal fornitore) invece di spegnersi. Il journal dell'avvio precedente mostra le ultime cose successe.",
            true,
            Some("journalctl -b -1 -n 80 --no-pager".into()),
        ));
    }
    if s.ntp_synced == Some(false) {
        out.push(adv("ntp", "Orologio non sincronizzato", "Con l'ora sbagliata log, scadenze, token e job pianificati sbagliano. Di solito basta attivare la sincronizzazione NTP.", true, Some("timedatectl status".into())));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "@@uptime\n1296000.12 100.0\n@@boot\n2026-10-28 08:00:00\n@@os\nUbuntu 24.04.1 LTS\n\
@@last\nreboot   system boot  6.8.0-45-generic Wed Oct 28 08:00:00 2026   still running\n\
reboot   system boot  6.8.0-45-generic Tue Oct 20 08:00:00 2026 - Wed Oct 28 07:59:00 2026 (7+23:59)\n\
shutdown system down  6.8.0-40-generic Tue Oct 20 07:58:00 2026 - Tue Oct 20 08:00:00 2026  (00:02)\n\
reboot   system boot  6.8.0-40-generic Tue Sep  1 10:00:00 2026 - Tue Oct 20 07:58:00 2026 (48+21:58)\n\
\nwtmp begins Tue Sep  1 10:00:00 2026\n\
@@boots\n@@kernel\n6.8.0-45-generic\n@@kernels\n/boot/vmlinuz-6.8.0-40-generic\n/boot/vmlinuz-6.8.0-45-generic\n/boot/vmlinuz-6.8.0-48-generic\n\
@@rr\nyes\nlinux-image-6.8.0-48-generic\nlibc6\n\
@@apt\npresent\nListing...\nnginx/noble-updates,noble-security 1.24.0-2ubuntu7.1 amd64 [upgradable from: 1.24.0-2ubuntu7]\ncurl/noble-updates 8.5.0-2ubuntu10.5 amd64 [upgradable from: 8.5.0-2ubuntu10.4]\n\
@@aptage\n1762000000\n1762864000\n@@unattended\nenabled disabled\nAPT::Periodic::Unattended-Upgrade \"1\";\n@@ulog\n\
@@time\nTimezone=Europe/Rome\nNTP=yes\nNTPSynchronized=no\n@@end\n";

    #[test]
    fn parses() {
        let s = parse(OUT).unwrap();
        assert_eq!((s.os.as_str(), s.kernel.as_str(), s.uptime_secs), ("Ubuntu 24.04.1 LTS", "6.8.0-45-generic", 1296000));
        assert_eq!(s.kernel_newest.as_deref(), Some("6.8.0-48-generic"));
        assert_eq!(s.boots.len(), 3);
        assert_eq!((s.boots[0].start.as_str(), s.boots[0].clean), ("2026-10-28 08:00", None));
        // Ended without a shutdown record before the next reboot: a crash.
        assert_eq!((s.boots[1].clean, s.boots[1].end.as_deref()), (Some(false), Some("2026-10-28 07:59")));
        assert_eq!(s.boots[2].clean, Some(true));
        assert!(s.reboot_required);
        assert_eq!(s.reboot_pkgs, vec!["linux-image-6.8.0-48-generic", "libc6"]);
        let u = s.updates.as_ref().unwrap();
        assert_eq!(u.len(), 2);
        assert_eq!((u[0].name.as_str(), u[0].security, u[0].from.as_str()), ("nginx", true, "1.24.0-2ubuntu7"));
        assert!((s.apt_age_days.unwrap() - 10.0).abs() < 0.01);
        assert_eq!((s.unattended.as_deref(), s.unattended_periodic), (Some("disabled"), Some(true)));
        assert_eq!((s.ntp, s.ntp_synced, s.timezone.as_deref()), (Some(true), Some(false), Some("Europe/Rome")));
        let ids: Vec<&str> = s.advisories.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["reboot-required", "security", "apt-age", "unattended", "unclean", "ntp"]);
    }

    #[test]
    fn journal_boots_and_no_apt() {
        let out = "@@uptime\n100 1\n@@last\n@@boots\nIDX BOOT ID                          FIRST ENTRY                 LAST ENTRY\n -1 aaaa Sun 2026-10-20 08:00:00 CEST Mon 2026-11-04 09:59:40 CET\n  0 bbbb Mon 2026-11-04 10:00:01 CET Wed 2026-11-12 10:00:00 CET\n@@kernel\n6.1.0\n@@apt\n@@end\n";
        let s = parse(out).unwrap();
        assert_eq!(s.boots_source, "journal");
        assert_eq!((s.boots[0].start.as_str(), s.boots[0].end.clone()), ("2026-11-04 10:00", None));
        assert_eq!(s.boots[1].end.as_deref(), Some("2026-11-04 09:59"));
        assert!(s.updates.is_none());
    }
}

