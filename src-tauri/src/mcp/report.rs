//! «Rapporto d'intervento» of brave mode: what happened on a server (sudo switched on and
//! off, every command with its approval and exit code, the agent's summary), from the log of
//! this Mac, as Markdown to hand to the customer.
use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use serde::Serialize;

use crate::store::{ProdLogEntry, Store};

/// Action of the agent's summary (`Brave <agent>: riassunto`).
pub const SUMMARY_ACTION: &str = "riassunto";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub server_id: String,
    pub server_name: String,
    /// ISO 8601 UTC; None when there is nothing to report.
    pub from: Option<String>,
    pub to: Option<String>,
    /// The latest summary written by the agent (`intervention_summary`).
    pub summary: Option<String>,
    /// Everything but the title and the summary.
    pub body: String,
    pub commands: usize,
}

fn at(e: &ProdLogEntry) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&e.at).ok().map(|d| d.with_timezone(&Utc))
}

fn relevant(e: &ProdLogEntry) -> bool {
    e.action.starts_with("Brave") || super::is_ai_action(&e.action)
}

/// Where an intervention starts: Claude Code connected from the Mac, or sudo switched on.
fn is_start(e: &ProdLogEntry) -> bool {
    e.action == "Brave" && (e.detail.contains("collegato al server") || e.detail.starts_with("sudo senza password ATTIVATO"))
}

/// The entries of the intervention, oldest first: everything since `since`, or (without it)
/// from the latest start (with the brave entries just before it: Claude Code started, then sudo
/// switched on) to its last brave entry, plus the agent's entries in between and in the quarter
/// of an hour after (the end of the session). Other agents' calls later on are not part of it.
pub fn episode(newest_first: &[ProdLogEntry], since: Option<DateTime<Utc>>) -> Vec<&ProdLogEntry> {
    let list: Vec<(&ProdLogEntry, DateTime<Utc>)> = newest_first.iter().filter(|e| relevant(e)).filter_map(|e| at(e).map(|t| (e, t))).collect();
    let mut out: Vec<&ProdLogEntry> = match since {
        Some(s) => list.iter().filter(|(_, t)| *t >= s).map(|(e, _)| *e).collect(),
        None => {
            let Some(si) = list.iter().position(|(e, _)| is_start(e)) else { return vec![] };
            let mut from = list[si].1;
            for (e, t) in &list[si + 1..] {
                if !e.action.starts_with("Brave") || from - *t > chrono::Duration::minutes(30) {
                    break;
                }
                from = *t;
            }
            let last_brave = list[..=si].iter().find(|(e, _)| e.action.starts_with("Brave")).map(|(_, t)| *t).unwrap_or(from);
            let to = last_brave + chrono::Duration::minutes(15);
            list.iter().filter(|(_, t)| *t >= from && *t <= to).map(|(e, _)| *e).collect()
        }
    };
    out.reverse();
    out
}

fn hm(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%H:%M").to_string()
}

/// A table cell: one line, pipes escaped (the help's Markdown understands `\|`).
fn cell(s: &str) -> String {
    s.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ⏎ ").replace('|', "\\|")
}

fn code(s: &str) -> String {
    let c = cell(s);
    if c.contains('`') { c } else { format!("`{c}`") }
}

/// A shell entry: (command, how it was approved, exit code).
fn shell_parts(detail: &str) -> (String, String, Option<String>) {
    let (cmd, rest) = detail.split_once("\nMotivo dell'agente: ").unwrap_or((detail, ""));
    let cmd = cmd.lines().filter(|l| !(l.starts_with("(in ") && l.ends_with(')'))).collect::<Vec<_>>().join("\n");
    let how = rest.lines().find(|l| l.starts_with('(') && l.ends_with(')')).map(|l| l.trim_matches(['(', ')']).to_string()).unwrap_or_default();
    let exit = rest.lines().find_map(|l| l.strip_prefix("exit ")).map(|l| l.split_whitespace().next().unwrap_or("?").to_string());
    (cmd, how, exit)
}

/// The body of the report (the title and the summary are added by the window, editable).
pub fn render(server_name: &str, entries: &[&ProdLogEntry]) -> (String, usize) {
    let mut md = String::new();
    let (Some(first), Some(last)) = (entries.first().and_then(|e| at(e)), entries.last().and_then(|e| at(e))) else {
        return (format!("Nessun intervento in modalità brave registrato su «{server_name}» da questo Mac.\n"), 0);
    };
    md.push_str(&format!("**Server:** {server_name}  \n"));
    md.push_str(&format!("**Periodo:** {} – {}  \n", first.with_timezone(&Local).format("%d/%m/%Y %H:%M"), hm(last)));
    let mut rows = vec![];
    let mut timeline = vec![];
    let (mut ran, mut refused) = (0, 0);
    for e in entries {
        let t = at(e).map(hm).unwrap_or_default();
        let kind = e.action.split_once(": ").map(|(_, k)| k).unwrap_or("");
        if e.action.starts_with("Brave ") && kind.starts_with("comando") {
            let (cmd, how, exit) = shell_parts(&e.detail);
            let outcome = match (kind, exit, &e.error) {
                ("comando", Some(x), None) => format!("exit {x}"),
                ("comando", Some(x), Some(err)) => format!("exit {x}, {}", cell(err)),
                ("comando", None, Some(err)) => format!("errore: {}", cell(err)),
                ("comando", None, None) => "?".into(),
                (k, _, err) => format!("non eseguito ({}){}", k.trim_start_matches("comando ").trim(), err.as_deref().map(|x| format!(": {}", cell(x))).unwrap_or_default()),
            };
            if kind == "comando" { ran += 1 } else { refused += 1 }
            rows.push(format!("| {t} | {} | {outcome} | {} |", code(&cmd), cell(&how)));
        } else if kind == SUMMARY_ACTION {
            continue;
        } else {
            let what = e.detail.lines().next().unwrap_or("");
            let extra = e.detail.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ");
            let err = e.error.as_deref().map(|x| format!(" — errore: {}", x.lines().next().unwrap_or(""))).unwrap_or_default();
            timeline.push(format!("- {t} — {what}{}{err}", if extra.is_empty() { String::new() } else { format!(" ({extra})") }));
        }
    }
    md.push_str(&format!("**Comandi:** {ran} eseguiti{}\n", if refused > 0 { format!(", {refused} non eseguiti (rifiutati, scaduti o non confermati)") } else { String::new() }));
    md.push_str("\n## Comandi sul server\n\n");
    if rows.is_empty() {
        md.push_str("Nessun comando.\n");
    } else {
        md.push_str("| Ora | Comando | Esito | Approvazione |\n|---|---|---|---|\n");
        for r in &rows {
            md.push_str(r);
            md.push('\n');
        }
    }
    md.push_str("\n## Cronologia\n\n");
    for l in &timeline {
        md.push_str(l);
        md.push('\n');
    }
    md.push_str("\n_Generato da Skipper dal registro di questo Mac. Sul server, sudo registra anche l'output dei comandi in /var/log/sudo-io (dove supportato)._\n");
    (md, rows.len())
}

/// The report of the latest intervention on a server (or of the last `hours`).
pub async fn build(store: &Store, server_id: &str, server_name: &str, hours: Option<u32>) -> Result<Report> {
    let all = store.list_prod_log(Some(server_id), "", 5000).await?;
    let since = hours.map(|h| Utc::now() - chrono::Duration::hours(h as i64));
    let entries = episode(&all, since);
    let summary = entries.iter().rev().find(|e| e.action.ends_with(&format!(": {SUMMARY_ACTION}"))).map(|e| e.detail.clone());
    let (body, commands) = render(server_name, &entries);
    Ok(Report {
        server_id: server_id.to_string(),
        server_name: server_name.to_string(),
        from: entries.first().map(|e| e.at.clone()),
        to: entries.last().map(|e| e.at.clone()),
        summary,
        body,
        commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: i64, at: &str, action: &str, detail: &str, error: Option<&str>) -> ProdLogEntry {
        ProdLogEntry { id, at: at.into(), conn_id: "s".into(), conn_name: "Test".into(), action: action.into(), detail: detail.into(), error: error.map(String::from), snapshots: 0 }
    }

    #[test]
    fn report_of_the_latest_intervention() {
        // Newest first, as the log returns them.
        let log = vec![
            e(9, "2026-11-09T15:10:00Z", "Agente", "fine accesso di claude (scheda chiusa, 4 chiamate)", None),
            e(8, "2026-11-09T15:05:00Z", "Brave claude: riassunto", "Riavviato php-fpm: il pool era saturo.", None),
            e(7, "2026-11-09T15:04:00Z", "Brave claude: comando rifiutato", "sudo -n reboot\nMotivo dell'agente: riavvio", Some("no")),
            e(6, "2026-11-09T15:03:00Z", "Brave claude: comando", "ps aux | grep php\nMotivo dell'agente: guardo\n(approvato)\nexit 0 in 30 ms", None),
            e(5, "2026-11-09T15:02:00Z", "Brave claude: comando", "sudo -n systemctl restart php8.2-fpm\n(in /var/www)\nMotivo dell'agente: pool saturo\n(approvato con modifiche dell'utente, confermato con Touch ID)\nexit 0 in 900 ms", None),
            e(4, "2026-11-09T15:00:00Z", "Brave", "sudo senza password ATTIVATO per dev fino alle 2026-11-09T16:00:00Z (timer: systemd)\nMotivo: php-fpm bloccato", None),
            e(3, "2026-11-09T14:59:00Z", "Brave", "claude sul Mac collegato al server (comandi tramite Skipper)", None),
            // An older intervention, the day before: not in this report.
            e(2, "2026-11-08T09:00:00Z", "Brave", "sudo senza password revocato (Revoca ora)", None),
            e(1, "2026-11-09T14:00:00Z", "SQL", "update", None),
        ];
        let ep = episode(&log, None);
        assert_eq!(ep.iter().map(|e| e.id).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7, 8, 9]);
        // The next day another agent works on the server: not part of the intervention.
        let mut later = vec![e(20, "2026-11-10T10:00:00Z", "Agente claude", "db_query: select 1", None), e(19, "2026-11-10T09:59:00Z", "Agente", "accesso in sola lettura per claude", None)];
        later.extend(log.iter().cloned());
        assert_eq!(episode(&later, None).iter().map(|e| e.id).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7, 8, 9]);
        // sudo left on until it expires hours later: the commands are still in.
        let mut expired = vec![e(21, "2026-11-09T19:00:00Z", "Brave", "sudo senza password scaduto", None)];
        expired.extend(log.iter().cloned());
        assert_eq!(episode(&expired, None).iter().map(|e| e.id).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7, 8, 9, 21]);
        let (md, n) = render("Test", &ep);
        assert_eq!(n, 3);
        assert!(md.contains("| `sudo -n systemctl restart php8.2-fpm` | exit 0 | approvato con modifiche dell'utente, confermato con Touch ID |"), "{md}");
        assert!(md.contains("| `ps aux \\| grep php` | exit 0 | approvato |"), "{md}");
        assert!(md.contains("| `sudo -n reboot` | non eseguito (rifiutato): no |"), "{md}");
        assert!(md.contains("**Comandi:** 2 eseguiti, 1 non eseguiti"));
        assert!(md.contains("sudo senza password ATTIVATO per dev") && md.contains("(Motivo: php-fpm bloccato)") && !md.contains("Riavviato php-fpm"));
        let since = DateTime::parse_from_rfc3339("2026-11-08T00:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(episode(&log, Some(since)).len(), 8);
        assert!(episode(&log[8..], None).is_empty());
        assert_eq!(render("Test", &[]).1, 0);
    }
}
