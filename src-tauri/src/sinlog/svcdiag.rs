//! «Diagnosi dei servizi» (the «Servizi in errore» tile of Host): every unit in error (services,
//! timers, mounts…) and every service that keeps restarting, with why it stopped in plain words,
//! its last log lines and the processes the kernel killed for lack of memory in the last 7 days.
//! Read only, no sudo: two commands (the list, then the details of at most `MAX_UNITS` units).
use std::collections::HashMap;

use anyhow::Result;
use serde::Serialize;

use super::procs::{adv, Advisory};
use crate::drivers::dump::sh_quote;

const MAX_UNITS: usize = 12;
const LOG_LINES: u32 = 30;
/// A running service restarted more than this many times is «in loop».
const LOOP_RESTARTS: u32 = 3;

pub const LIST_SCRIPT: &str = r#"export LC_ALL=C
echo @@journal; if [ "$(id -u)" = 0 ] || id -nG | grep -qwE 'adm|systemd-journal|wheel'; then echo yes; else echo no; fi
echo @@failed; systemctl list-units --state=failed --all --plain --no-legend --no-pager 2>/dev/null
echo @@restarts; U=$(systemctl list-units --type=service --all --plain --no-legend --no-pager 2>/dev/null | awk '$3 == "active" || $3 == "activating" {print $1}'); [ -n "$U" ] && systemctl show -p Id,NRestarts,ActiveState,SubState --no-pager $U 2>/dev/null
echo @@oom; journalctl -k --since -7d --no-pager -o short-iso 2>/dev/null | grep -E 'Out of memory: Killed process|oom-kill:' | tail -n 60
echo @@end
"#;

pub fn detail_script(units: &[String]) -> String {
    let mut s = String::from("export LC_ALL=C\n");
    for u in units {
        let q = sh_quote(u);
        s.push_str(&format!(
            "echo '@@unit {u}'; systemctl show -p Id,Description,ActiveState,SubState,Result,ExecMainStatus,ExecMainCode,NRestarts,StateChangeTimestamp,UnitFileState,TriggeredBy --no-pager -- {q} 2>/dev/null\necho '@@log {u}'; journalctl -u {q} -n {LOG_LINES} --no-pager -o short-iso 2>&1\n"
        ));
    }
    s.push_str("echo @@end\n");
    s
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OomKill {
    pub when: String,
    pub process: String,
    pub pid: Option<u32>,
    /// systemd unit or container of the killed process, when the kernel says.
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnitDiag {
    pub unit: String,
    pub description: String,
    pub active: String,
    pub sub: String,
    /// systemd's Result: exit-code, signal, core-dump, oom-kill, timeout, start-limit-hit…
    pub result: String,
    pub restarts: u32,
    pub since: Option<String>,
    pub enabled: Option<String>,
    /// Why it stopped, in words.
    pub why: String,
    /// `failed` or `loop`.
    pub problem: String,
    pub ooms: Vec<OomKill>,
    pub log: Vec<String>,
    /// A timer or path unit that starts it.
    pub triggered_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServicesDiag {
    pub units: Vec<UnitDiag>,
    /// Units not detailed (beyond `MAX_UNITS`).
    pub more: usize,
    pub ooms: Vec<OomKill>,
    /// The SSH user can read the system journal (group adm or systemd-journal).
    pub journal: bool,
    pub advisories: Vec<Advisory>,
}

fn sections(out: &str) -> Vec<(String, Vec<&str>)> {
    let mut v: Vec<(String, Vec<&str>)> = Vec::new();
    for l in out.lines() {
        if let Some(s) = l.strip_prefix("@@") {
            v.push((s.trim().to_string(), Vec::new()));
        } else if let Some(last) = v.last_mut() {
            last.1.push(l);
        }
    }
    v
}

/// `systemctl show` of several units: blocks separated by blank lines, keyed by Id.
fn show_blocks(lines: &[&str]) -> Vec<HashMap<String, String>> {
    let mut out = Vec::new();
    let mut cur: HashMap<String, String> = HashMap::new();
    for l in lines {
        if l.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else if let Some((k, v)) = l.split_once('=') {
            cur.insert(k.to_string(), v.to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The units to look at: failed first, then running services that restarted often.
pub struct Listing {
    pub journal: bool,
    pub failed: Vec<String>,
    pub looping: Vec<(String, u32)>,
    pub ooms: Vec<OomKill>,
}

pub fn parse_list(out: &str) -> Listing {
    let mut l = Listing { journal: false, failed: Vec::new(), looping: Vec::new(), ooms: Vec::new() };
    for (name, lines) in sections(out) {
        match name.as_str() {
            "journal" => l.journal = lines.first().map(|x| x.trim()) == Some("yes"),
            "failed" => l.failed = lines.iter().filter_map(|x| x.split_whitespace().next()).filter(|u| super::units::unit_ok(u).is_ok()).map(String::from).collect(),
            "restarts" => {
                for b in show_blocks(&lines) {
                    let n: u32 = b.get("NRestarts").and_then(|v| v.parse().ok()).unwrap_or(0);
                    if let Some(id) = b.get("Id")
                        && (n >= LOOP_RESTARTS || b.get("SubState").map(String::as_str) == Some("auto-restart"))
                    {
                        l.looping.push((id.clone(), n));
                    }
                }
                l.looping.sort_by_key(|a| std::cmp::Reverse(a.1));
            }
            "oom" => l.ooms = parse_ooms(&lines),
            _ => {}
        }
    }
    l.looping.retain(|(u, _)| !l.failed.contains(u));
    l
}

/// Kernel lines: `oom-kill:…,task_memcg=/system.slice/x.service,task=php-fpm8.3,pid=1234,uid=33`
/// (with the unit) and `Out of memory: Killed process 1234 (php-fpm8.3) …` (older kernels).
fn parse_ooms(lines: &[&str]) -> Vec<OomKill> {
    let mut v: Vec<OomKill> = Vec::new();
    for l in lines {
        let when = l.split_whitespace().next().unwrap_or("").chars().take(16).collect::<String>().replace('T', " ");
        if let Some(i) = l.find("oom-kill:") {
            let kv: HashMap<&str, &str> = l[i + 9..].split(',').filter_map(|p| p.split_once('=')).collect();
            let unit = kv.get("task_memcg").and_then(|m| {
                let segs: Vec<&str> = m.split('/').filter(|s| !s.is_empty()).collect();
                segs.iter().rev().find(|s| s.ends_with(".service")).map(|s| s.to_string()).or_else(|| segs.iter().find_map(|s| s.strip_prefix("docker-").and_then(|x| x.strip_suffix(".scope")).map(|id| format!("container {}", &id[..id.len().min(12)]))))
            });
            v.push(OomKill { when, process: kv.get("task").unwrap_or(&"?").to_string(), pid: kv.get("pid").and_then(|p| p.trim().parse().ok()), unit });
        } else if let Some(rest) = l.split("Killed process ").nth(1) {
            let pid: Option<u32> = rest.split_whitespace().next().and_then(|p| p.parse().ok());
            if v.iter().any(|o| o.pid.is_some() && o.pid == pid) {
                continue;
            }
            let process = rest.split('(').nth(1).and_then(|x| x.split(')').next()).unwrap_or("?").to_string();
            v.push(OomKill { when, process, pid, unit: None });
        }
    }
    // The same kill gives both lines: keep one per pid.
    let mut seen = std::collections::HashSet::new();
    v.retain(|o| o.pid.is_none_or(|p| seen.insert(p)));
    v.reverse(); // newest first
    v
}

fn signal_name(n: i32) -> &'static str {
    match n {
        1 => "SIGHUP",
        2 => "SIGINT",
        6 => "SIGABRT",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => "",
    }
}

/// Why a unit stopped, from systemd's Result and the main process status.
fn why(b: &HashMap<String, String>) -> String {
    let g = |k: &str| b.get(k).map(String::as_str).unwrap_or("");
    let status: i32 = g("ExecMainStatus").parse().unwrap_or(0);
    let sig = || {
        let n = signal_name(status);
        if n.is_empty() { format!("segnale {status}") } else { format!("{n}, segnale {status}") }
    };
    match g("Result") {
        "exit-code" => {
            let hint = match status {
                203 => ": l'eseguibile di ExecStart non esiste o non è eseguibile",
                200 => ": la cartella di lavoro (WorkingDirectory) non esiste",
                217 => ": l'utente (User=) non esiste",
                216 => ": il gruppo (Group=) non esiste",
                209 => ": non riesce ad aprire stdout/stderr",
                127 => ": comando non trovato",
                1 => ": errore generico, la causa è nel log",
                _ => "",
            };
            format!("Il programma è uscito con il codice {status}{hint}.")
        }
        "signal" => match status {
            9 => "Ucciso a forza (SIGKILL): spesso per memoria esaurita, o da un altro processo.".into(),
            11 => "Andato in crash (SIGSEGV, accesso a memoria non valida).".into(),
            6 => "Si è interrotto da solo (SIGABRT): un errore interno, guarda il log.".into(),
            _ => format!("Fermato da un segnale ({}).", sig()),
        },
        "core-dump" => format!("Andato in crash con core dump ({}).", sig()),
        "oom-kill" => "Ucciso dal kernel per memoria esaurita (OOM).".into(),
        "timeout" => "Non è riuscito a partire, o a fermarsi, nel tempo concesso da systemd.".into(),
        "start-limit-hit" => "systemd ha smesso di riavviarlo: troppi tentativi in poco tempo. Capita la causa, «Azzera errore» e poi Avvia.".into(),
        "resources" => "Mancano le risorse per partire: un file, una cartella, un socket o un utente.".into(),
        "watchdog" => "Non ha risposto al watchdog di systemd: bloccato.".into(),
        "exec-condition" | "condition" => "Una condizione di avvio (ExecCondition/ConditionPathExists…) non era soddisfatta.".into(),
        "success" | "" => String::new(),
        r => format!("Fermato con esito «{r}»."),
    }
}

pub fn parse_details(out: &str, listing: &Listing) -> Vec<UnitDiag> {
    let mut units: Vec<UnitDiag> = Vec::new();
    for (name, lines) in sections(out) {
        if let Some(u) = name.strip_prefix("unit ") {
            let b = show_blocks(&lines).into_iter().next().unwrap_or_default();
            let g = |k: &str| b.get(k).cloned().filter(|v| !v.is_empty());
            let failed = listing.failed.iter().any(|f| f == u);
            let restarts = g("NRestarts").and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut why = why(&b);
            if !failed {
                why = format!("Gira ma si è riavviato {restarts} volte{}", if why.is_empty() { ".".to_string() } else { format!(": l'ultima volta. {why}") });
            }
            units.push(UnitDiag {
                unit: u.to_string(),
                description: g("Description").unwrap_or_default(),
                active: g("ActiveState").unwrap_or_default(),
                sub: g("SubState").unwrap_or_default(),
                result: g("Result").unwrap_or_default(),
                restarts,
                since: g("StateChangeTimestamp"),
                enabled: g("UnitFileState"),
                why,
                problem: if failed { "failed" } else { "loop" }.into(),
                ooms: listing.ooms.iter().filter(|o| o.unit.as_deref() == Some(u)).cloned().collect(),
                log: Vec::new(),
                triggered_by: g("TriggeredBy"),
            });
        } else if let Some(u) = name.strip_prefix("log ")
            && let Some(d) = units.iter_mut().find(|d| d.unit == u)
        {
            d.log = lines.iter().map(|l| l.to_string()).filter(|l| !l.starts_with("-- No entries") && !l.trim().is_empty()).collect();
        }
    }
    units
}

/// The units to detail, failed first.
pub fn chosen(l: &Listing) -> (Vec<String>, usize) {
    let all: Vec<String> = l.failed.iter().cloned().chain(l.looping.iter().map(|(u, _)| u.clone())).collect();
    let more = all.len().saturating_sub(MAX_UNITS);
    (all.into_iter().take(MAX_UNITS).collect(), more)
}

pub fn finish(l: Listing, units: Vec<UnitDiag>, more: usize) -> Result<ServicesDiag> {
    let mut a = Vec::new();
    let failed = units.iter().filter(|u| u.problem == "failed").count();
    if failed > 0 {
        a.push(adv("failed", format!("{failed} unità in errore"), "Ogni scheda qui sotto dice perché si è fermata e le ultime righe del log. Riavviare senza capire la causa di solito la fa ricadere.", true, None));
    }
    let looping = units.iter().filter(|u| u.problem == "loop").count();
    if looping > 0 {
        a.push(adv("loop", format!("{looping} {} che si riavvia{} spesso", if looping == 1 { "servizio" } else { "servizi" }, if looping == 1 { "" } else { "no" }), "Restano «attivi» ma systemd li fa ripartire di continuo: un crash a ripetizione che non si vede nello stato.", true, None));
    }
    if !l.ooms.is_empty() {
        let mut by: HashMap<String, usize> = HashMap::new();
        for o in &l.ooms {
            *by.entry(o.unit.clone().unwrap_or_else(|| o.process.clone())).or_default() += 1;
        }
        let mut who: Vec<(String, usize)> = by.into_iter().collect();
        who.sort_by_key(|a| std::cmp::Reverse(a.1));
        let who = who.iter().take(4).map(|(w, n)| format!("{w} ({n})")).collect::<Vec<_>>().join(", ");
        a.push(adv("oom", format!("{} processi uccisi per memoria esaurita negli ultimi 7 giorni", l.ooms.len()), format!("Il kernel ha finito la RAM e ha ucciso il processo più grande: {who}. Guarda «CPU e memoria» per capire chi la consuma."), true, None));
    }
    if !l.journal {
        a.push(adv("journal", "Log di sistema non leggibili", "L'utente SSH non è nel gruppo adm o systemd-journal: senza, i log dei servizi e i messaggi del kernel sulla memoria esaurita restano vuoti.", false, Some("sudo usermod -aG adm \"$USER\"".into())));
    }
    Ok(ServicesDiag { units, more, ooms: l.ooms, journal: l.journal, advisories: a })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "@@journal\nyes\n@@failed\nsinlog-core-mqtt.service loaded failed failed SinLog core MQTT\nbackup.timer loaded failed failed Nightly backup\n\
@@restarts\nId=mysql.service\nNRestarts=0\nActiveState=active\nSubState=running\n\nId=sinlog-queue@default.service\nNRestarts=14\nActiveState=active\nSubState=running\n\n\
@@oom\n2026-11-10T03:12:44+0100 h kernel: oom-kill:constraint=CONSTRAINT_NONE,nodemask=(null),cpuset=/,mems_allowed=0,global_oom,task_memcg=/system.slice/sinlog-core-mqtt.service,task=php,pid=1234,uid=33\n\
2026-11-10T03:12:44+0100 h kernel: Out of memory: Killed process 1234 (php) total-vm:1kB\n2026-11-09T01:00:00+0100 h kernel: Out of memory: Killed process 99 (mysqld) total-vm:1kB\n@@end\n";

    #[test]
    fn diagnosis() {
        let l = parse_list(LIST);
        assert!(l.journal);
        assert_eq!(l.failed, vec!["sinlog-core-mqtt.service", "backup.timer"]);
        assert_eq!(l.looping, vec![("sinlog-queue@default.service".to_string(), 14)]);
        assert_eq!(l.ooms.len(), 2, "{:?}", l.ooms);
        assert_eq!((l.ooms[1].process.as_str(), l.ooms[1].unit.as_deref(), l.ooms[1].when.as_str()), ("php", Some("sinlog-core-mqtt.service"), "2026-11-10 03:12"));
        assert_eq!((l.ooms[0].process.as_str(), l.ooms[0].unit.clone()), ("mysqld", None));
        let (units, more) = chosen(&l);
        assert_eq!((units.len(), more), (3, 0));
        let script = detail_script(&units);
        assert!(script.contains("journalctl -u 'backup.timer' -n 30"), "{script}");
        let out = "@@unit sinlog-core-mqtt.service\nId=sinlog-core-mqtt.service\nDescription=SinLog core MQTT\nActiveState=failed\nSubState=failed\nResult=exit-code\nExecMainStatus=203\nExecMainCode=1\nNRestarts=5\nStateChangeTimestamp=Wed 2026-11-11 10:00:00 CET\nUnitFileState=enabled\n\
@@log sinlog-core-mqtt.service\n2026-11-11T10:00:00+0100 h systemd[1]: sinlog-core-mqtt.service: Failed at step EXEC\n\
@@unit backup.timer\nId=backup.timer\nActiveState=failed\nResult=resources\n@@log backup.timer\n-- No entries --\n\
@@unit sinlog-queue@default.service\nId=sinlog-queue@default.service\nActiveState=active\nSubState=running\nResult=success\nNRestarts=14\n@@log sinlog-queue@default.service\n@@end\n";
        let d = parse_details(out, &l);
        assert_eq!(d.len(), 3);
        assert!(d[0].why.contains("203") && d[0].why.contains("ExecStart"), "{}", d[0].why);
        assert_eq!((d[0].ooms.len(), d[0].log.len(), d[0].problem.as_str()), (1, 1, "failed"));
        assert!(d[1].why.contains("risorse") && d[1].log.is_empty());
        assert_eq!(d[2].problem, "loop");
        assert!(d[2].why.contains("14 volte"), "{}", d[2].why);
        let r = finish(l, d, 0).unwrap();
        let ids: Vec<&str> = r.advisories.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["failed", "loop", "oom"]);
    }
}
