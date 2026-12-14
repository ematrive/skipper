//! The past cases of every server: investigations and helpdesk requests, read only and with
//! personal data masked, for any agent (on a server, Claude Code of this Mac, «Accesso da Claude
//! Code», the Assistente). They need no server session: nothing is read from the servers.
//! `similar` picks the closed investigations like a new one, for its brief.
use std::collections::{HashMap, HashSet};

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use super::investigate::{self, Investigation};
use super::mask::free_text;
use crate::manager::AppState;

pub const SEARCH: &str = "investigation_search";
pub const READ: &str = "investigation_read";
pub const REQUESTS: &str = "helpdesk_requests";
pub const NAMES: [&str; 3] = [SEARCH, READ, REQUESTS];

const OTHERS: &str = "Cases of other customers are masked and are for your analysis only: never quote them, nor their customers, to this customer.";

pub fn definitions() -> Vec<Value> {
    let ro = json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    let since = json!({ "type": "string", "description": "Only from this date on (YYYY-MM-DD)." });
    let limit = json!({ "type": "integer", "minimum": 1, "maximum": 100, "description": "Default 20." });
    vec![
        json!({
            "name": SEARCH,
            "title": "Indagini di tutti i server",
            "description": format!("Past investigations of EVERY server in Skipper (customer reports and how they were solved), newest first: id, server, customer, title, status, date, the start of the outcome, whether it has a draft reply and whether it came from the helpdesk. Use it before investigating a new report, to find similar cases and the fixes that worked; read one with `{READ}`. {OTHERS}"),
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "Words to find in title, report, outcome and reply (all of them)." },
                "server": { "type": "string", "description": "Only this server (name)." },
                "customer": { "type": "string", "description": "Only the servers of this customer (workspace)." },
                "status": { "type": "string", "enum": ["aperta", "chiusa"] },
                "since": since, "limit": limit,
            }, "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": READ,
            "title": "Leggi un'indagine di qualunque server",
            "description": format!("One past investigation of any server (id from `{SEARCH}`): report, outcome, draft reply, history, and the helpdesk request it came from. Personal data masked. {OTHERS}"),
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"], "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": REQUESTS,
            "title": "Richieste di assistenza",
            "description": format!("The mails of customers to the helpdesk classified by Skipper, of the last year, newest first: title, one-line summary, the text (masked), status (attesa, presa, risolta, scartata = not support, unita = joined to another), server, sender's name and domain, mails in the conversation, the investigation opened on it, what the customer replied after it was solved. {OTHERS}"),
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "Words to find in title, summary, text, subject and sender." },
                "server": { "type": "string", "description": "Only this server (name)." },
                "status": { "type": "string", "enum": ["attesa", "presa", "risolta", "scartata", "unita"] },
                "since": since, "limit": limit,
            }, "additionalProperties": false },
            "annotations": ro,
        }),
    ]
}

fn arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

fn words(q: Option<&str>) -> Vec<String> {
    q.map(|q| q.to_lowercase().split_whitespace().map(String::from).collect()).unwrap_or_default()
}

fn first_line(s: &str, max: usize) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(max).collect()
}

pub async fn call(state: &AppState, name: &str, args: &Value) -> Result<String> {
    let servers = state.store.list_servers().await?;
    let group: HashMap<&str, &str> = servers.iter().map(|s| (s.id.as_str(), s.group.as_str())).collect();
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(20).clamp(1, 100) as usize;
    let since = arg(args, "since");
    let server = arg(args, "server").map(str::to_lowercase);
    match name {
        SEARCH => {
            let q = words(arg(args, "query"));
            let customer = arg(args, "customer").map(str::to_lowercase);
            let status = arg(args, "status");
            let mut l = investigate::list(state, None).await?;
            l.sort_by(|a, b| b.created.cmp(&a.created));
            let v: Vec<Value> = l
                .iter()
                .filter(|i| status.is_none_or(|s| i.status == s))
                .filter(|i| since.is_none_or(|d| i.created.as_str() >= d))
                .filter(|i| server.as_deref().is_none_or(|s| i.server_name.to_lowercase() == s))
                .filter(|i| customer.as_deref().is_none_or(|c| group.get(i.server_id.as_str()).is_some_and(|g| g.to_lowercase() == c)))
                .filter(|i| {
                    let hay = format!("{} {} {} {}", i.title, i.sent_text, i.outcome, i.reply).to_lowercase();
                    q.iter().all(|w| hay.contains(w))
                })
                .take(limit)
                .map(|i| {
                    json!({
                        "id": i.id, "server": i.server_name, "customer": group.get(i.server_id.as_str()).copied().unwrap_or(""),
                        "title": free_text(&i.title), "status": i.status, "created": i.created, "by": i.by,
                        "outcome": free_text(&first_line(&i.outcome, 240)), "hasReply": !i.reply.trim().is_empty(), "fromHelpdesk": i.request.is_some(),
                    })
                })
                .collect();
            Ok(json!({ "investigations": v }).to_string())
        }
        READ => {
            let id = arg(args, "id").ok_or_else(|| anyhow!("manca «id»: trovalo con {SEARCH}"))?;
            let i = investigate::get(state, id).await.map_err(|_| anyhow!("indagine inesistente: cercala con {SEARCH}"))?;
            let events: Vec<Value> = i.events.iter().map(|e| json!({ "at": e.at, "text": free_text(&e.text) })).collect();
            let request = match &i.request {
                Some(r) => crate::helpdesk::all_requests(state, true).await.into_iter().find(|x| x.id == *r).map(|r| {
                    json!({ "from": r.from, "fromDomain": r.from_domain, "received": r.received, "mails": r.messages, "status": r.status, "summary": free_text(&r.summary), "closingReply": free_text(&r.closing_reply) })
                }),
                None => None,
            };
            Ok(json!({
                "id": i.id, "server": i.server_name, "customer": group.get(i.server_id.as_str()).copied().unwrap_or(""),
                "title": free_text(&i.title), "status": i.status, "created": i.created, "by": i.by,
                "report": free_text(&i.sent_text), "outcome": free_text(&i.outcome), "reply": free_text(&i.reply), "screenshots": i.images.len(),
                "history": events, "helpdeskRequest": request,
            })
            .to_string())
        }
        REQUESTS => {
            let q = words(arg(args, "query"));
            let status = arg(args, "status");
            // The history (older than a month) only when the dates reach it.
            let month_ago = (chrono::Utc::now() - chrono::Duration::days(30)).format("%Y-%m-%d").to_string();
            let old = since.is_none_or(|d| d < month_ago.as_str());
            let v: Vec<Value> = crate::helpdesk::all_requests(state, old)
                .await
                .into_iter()
                .filter(|r| status.is_none_or(|s| r.status == s))
                .filter(|r| since.is_none_or(|d| r.received.as_str() >= d))
                .filter(|r| server.as_deref().is_none_or(|s| r.server_name.to_lowercase() == s))
                .filter(|r| {
                    let hay = format!("{} {} {} {} {} {}", r.title, r.summary, r.text, r.subject, r.from, r.from_domain).to_lowercase();
                    q.iter().all(|w| hay.contains(w))
                })
                .take(limit)
                .map(|r| {
                    json!({
                        "id": r.id, "server": r.server_name, "title": free_text(&r.title), "summary": free_text(&r.summary), "text": free_text(&r.text),
                        "support": r.support, "status": r.status, "from": r.from, "fromDomain": r.from_domain, "received": r.received, "mails": r.messages,
                        "investigation": r.investigation, "closingReply": free_text(&r.closing_reply),
                    })
                })
                .collect();
            Ok(json!({ "requests": v }).to_string())
        }
        other => Err(anyhow!("strumento sconosciuto: {other}")),
    }
}

/// Words that say nothing about a problem.
const STOP: &[&str] = &[
    "buongiorno", "buonasera", "salve", "grazie", "cordiali", "saluti", "distinti", "gentile", "gentili", "questo", "questa", "questi", "queste", "quello", "quella", "sono", "siamo", "stato", "stata",
    "essere", "come", "dove", "quando", "perché", "perche", "anche", "ancora", "sempre", "dalla", "dalle", "dallo", "della", "delle", "dello", "degli", "nella", "nelle", "nello", "negli", "alla",
    "alle", "allo", "agli", "sulla", "sulle", "sullo", "dopo", "prima", "però", "pero", "oppure", "molto", "tutto", "tutti", "tutte", "fare", "fatto", "abbiamo", "avete", "hanno", "potete",
    "potreste", "vorrei", "volevo", "chiedo", "chiedere", "sapere", "vedere", "verificare", "problema", "problemi", "segnalo", "segnalare", "oggi", "ieri", "domani", "mattina", "settimana",
    "allegato", "allegati", "screenshot", "immagine", "invio", "inviato", "mail", "email", "nostro", "nostra", "vostro", "vostra", "loro", "ogni", "qualche", "niente", "nulla", "funziona",
];

/// The words of a text worth comparing: lowercase, at least 4 letters, not empty ones.
pub fn keywords(text: &str) -> HashSet<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4 && !STOP.contains(w) && !w.contains('•')).map(String::from).collect()
}

/// The closed investigations with an outcome that look like `inv` (words in common in title and
/// report; +2 on the same server, +1 for the same customer), best first, at most `max`.
pub fn similar<'a>(inv: &Investigation, all: &'a [Investigation], group: &HashMap<String, String>, max: usize) -> Vec<&'a Investigation> {
    let mine = keywords(&format!("{} {}", inv.title, inv.sent_text));
    let my_group = group.get(&inv.server_id).filter(|g| !g.is_empty());
    let mut scored: Vec<(usize, &Investigation)> = all
        .iter()
        .filter(|o| o.id != inv.id && o.status == "chiusa" && !o.outcome.trim().is_empty())
        .filter_map(|o| {
            let common = keywords(&format!("{} {}", o.title, o.sent_text)).intersection(&mine).count();
            if common < 2 {
                return None;
            }
            let bonus = if o.server_id == inv.server_id { 2 } else if my_group.is_some() && group.get(&o.server_id) == my_group { 1 } else { 0 };
            Some((common + bonus, o))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.created.cmp(&a.1.created)));
    scored.into_iter().take(max).map(|(_, o)| o).collect()
}

/// The lines of «Casi simili già chiusi» in the brief of `inv`.
pub async fn similar_lines(state: &AppState, inv: &Investigation) -> Vec<String> {
    let all = investigate::list(state, None).await.unwrap_or_default();
    let group: HashMap<String, String> = state.store.list_servers().await.unwrap_or_default().into_iter().map(|s| (s.id, s.group)).collect();
    similar(inv, &all, &group, 5)
        .into_iter()
        .map(|o| {
            let day = o.created.get(..10).unwrap_or("");
            format!("«{}» ({}, {day}, id {}): {}", free_text(&o.title), o.server_name, o.id, free_text(&first_line(&o.outcome, 200)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(id: &str, server: &str, status: &str, title: &str, text: &str, created: &str) -> Investigation {
        Investigation { id: id.into(), server_id: server.into(), status: status.into(), title: title.into(), sent_text: text.into(), outcome: "Lock appeso tolto".into(), created: created.into(), ..Default::default() }
    }

    #[test]
    fn similar_cases() {
        let new = inv("n", "s1", "aperta", "Export lavori fermo", "Buongiorno, i lavori della M12 non arrivano in export_jobs da stamattina", "2026-12-14");
        let all = vec![
            new.clone(),
            inv("a", "s2", "chiusa", "Lavori M12 non esportati", "I lavori non arrivano in export_jobs", "2026-11-01"),
            inv("b", "s1", "chiusa", "Export fermo", "export_jobs bloccato, lavori in coda", "2026-10-01"),
            inv("c", "s1", "aperta", "Export fermo lavori export_jobs", "", "2026-12-01"),
            inv("d", "s3", "chiusa", "Cambio password", "Come cambio la password di un operatore? Grazie, buongiorno", "2026-12-01"),
        ];
        let group: HashMap<String, String> = [("s1", "Vega"), ("s2", "Vega"), ("s3", "Orione")].into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let ids: Vec<&str> = similar(&new, &all, &group, 5).iter().map(|i| i.id.as_str()).collect();
        // «b»: 4 words + same server; «a»: 4 words + same customer; open ones, itself and unrelated ones out.
        assert_eq!(ids, ["b", "a"]);
        assert!(!keywords("Buongiorno, grazie per la mail").contains("buongiorno"));
    }
}
