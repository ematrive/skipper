//! Google Calendar in Skipper (account of `google.rs`):
//! - maintenance windows ↔ a shared «Manutenzioni» calendar, both ways: a maintenance started by
//!   hand becomes the event «🔧 [Server] nota»; an event with «[Server]» in the title puts the
//!   server under maintenance for its time (also on the colleagues' Macs, which read the same
//!   calendar). Planned starts are announced (ntfy, Google Chat) when they really begin;
//! - an intervention with passwordless sudo, at revocation or expiry, becomes an event of the
//!   interventions calendar with its real duration and the report;
//! - today's events for the Home.
//!
//! Everything runs in the background: a calendar error never blocks maintenance or brave mode.
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::error::CmdResult;
use crate::google::{event_time, events, has_calendar, insert_event, patch_event, servers_in_title, time_json};
use crate::manager::AppState;
use crate::monitor::Maintenance;

const KEY: &str = "google.calendar";
/// How far ahead the maintenance calendar is read.
const AHEAD_HOURS: i64 = 24;
/// Longest description of an intervention event.
const MAX_DESCRIPTION: usize = 8000;

static WAKE: LazyLock<tokio::sync::Notify> = LazyLock::new(tokio::sync::Notify::new);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CalendarSettings {
    /// Shared calendar of the maintenance windows.
    pub maintenance_cal: Option<String>,
    /// Calendar of the interventions with passwordless sudo.
    pub interventions_cal: Option<String>,
    /// An event at every revocation or expiry.
    pub interventions_auto: bool,
    /// Calendars shown in the Home (empty = the primary one).
    pub home_cals: Vec<String>,
}

impl Default for CalendarSettings {
    fn default() -> Self {
        CalendarSettings { maintenance_cal: None, interventions_cal: None, interventions_auto: true, home_cals: vec![] }
    }
}

async fn load(state: &AppState) -> CalendarSettings {
    state.store.get_setting(KEY).await.ok().flatten().unwrap_or_default()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[tauri::command]
pub async fn calendar_settings(state: tauri::State<'_, AppState>) -> CmdResult<CalendarSettings> {
    Ok(load(&state).await)
}

#[tauri::command]
pub async fn calendar_set_settings(state: tauri::State<'_, AppState>, settings: CalendarSettings) -> CmdResult<CalendarSettings> {
    state.store.set_setting(KEY, Some(&settings)).await?;
    WAKE.notify_one();
    Ok(settings)
}

/// The note of a maintenance from the title of its event: «🔧 [Initech] aggiornamento PHP» → «aggiornamento PHP».
pub fn note_of(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().trim_start_matches(|c: char| !c.is_alphanumeric()).trim().to_string()
}

/// What the maintenance calendar asks for: per server, the first event (from now on) naming it.
pub fn wanted(evs: &[Value], servers: &[(String, String)], ts: i64) -> HashMap<String, Maintenance> {
    let mut out: HashMap<String, (i64, Maintenance)> = HashMap::new();
    for e in evs {
        if e["status"].as_str() == Some("cancelled") {
            continue;
        }
        let (Some(id), Some(start), Some(end)) = (e["id"].as_str(), event_time(&e["start"]), event_time(&e["end"])) else { continue };
        if end <= ts {
            continue;
        }
        let title = e["summary"].as_str().unwrap_or("");
        for sid in servers_in_title(title, servers) {
            let m = Maintenance { until: end, note: note_of(title), from: (start > ts).then_some(start), event: Some(id.to_string()) };
            if out.get(sid).is_none_or(|(s, _)| start < *s) {
                out.insert(sid.to_string(), (start, m));
            }
        }
    }
    out.into_iter().map(|(k, (_, m))| (k, m)).collect()
}

/// The maintenance of the servers after reading the calendar: entries of events no longer there
/// go, events update their entries; a maintenance started by hand stays, and takes the event
/// of its server if it had none (an event created by Skipper and not linked yet).
pub fn merge(current: &HashMap<String, Maintenance>, wanted: &HashMap<String, Maintenance>, ts: i64) -> HashMap<String, Maintenance> {
    let mut out = HashMap::new();
    for (sid, m) in current {
        match (&m.event, wanted.get(sid)) {
            (Some(ev), Some(w)) if w.event.as_ref() == Some(ev) => {
                out.insert(sid.clone(), w.clone());
            }
            // The event is gone (deleted, moved away, renamed): its maintenance too.
            (Some(_), _) => {}
            // Running by hand: it takes the event of its server only if that one is running too
            // (its own event, not linked yet); a planned one waits for it to end.
            (None, Some(w)) if m.active(ts) => {
                let m = if w.active(ts) { Maintenance { note: if m.note.trim().is_empty() { w.note.clone() } else { m.note.clone() }, ..w.clone() } } else { m.clone() };
                out.insert(sid.clone(), m);
            }
            (None, Some(_)) => {}
            (None, None) => {
                out.insert(sid.clone(), m.clone());
            }
        }
    }
    for (sid, w) in wanted {
        out.entry(sid.clone()).or_insert_with(|| w.clone());
    }
    out
}

async fn sync(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let Some(cal) = load(&state).await.maintenance_cal.filter(|c| !c.is_empty()) else { return Ok(()) };
    if !has_calendar().await {
        return Ok(());
    }
    let now = chrono::Utc::now();
    let evs = events(&cal, now, now + chrono::Duration::hours(AHEAD_HOURS)).await?;
    let servers: Vec<(String, String)> = state.store.list_servers().await?.into_iter().map(|s| (s.id, s.name)).collect();
    let mut settings = state.monitor.settings();
    let merged = merge(&settings.maintenance, &wanted(&evs, &servers, now.timestamp()), now.timestamp());
    if merged != settings.maintenance {
        settings.maintenance = merged;
        state.monitor.apply_settings(app, settings, true).await?;
    }
    Ok(())
}

/// Planned maintenance that began between `since` and `ts`: announced like one started by hand.
async fn announce_starts(app: &AppHandle, since: i64, ts: i64) {
    let state = app.state::<AppState>();
    let settings = state.monitor.settings();
    let starting: Vec<(String, Maintenance)> = settings.maintenance.iter().filter(|(_, m)| m.from.is_some_and(|f| f > since && f <= ts) && m.until > ts).map(|(k, m)| (k.clone(), m.clone())).collect();
    if starting.is_empty() {
        return;
    }
    let servers = state.store.list_servers().await.unwrap_or_default();
    let mut alerts = vec![];
    for (sid, m) in starting {
        let name = servers.iter().find(|s| s.id == sid).map(|s| s.name.clone()).unwrap_or_else(|| sid.clone());
        let (mut a, log) = crate::monitor::maintenance_started(&name, &m);
        a.server_id = Some(sid.clone());
        alerts.push(a);
        let _ = state.store.add_prod_log(&sid, &name, "Manutenzione", &log, None).await;
    }
    crate::notify::dispatch(app, alerts, false);
    crate::monitor::refresh_tray(app).await;
    let _ = tauri::Emitter::emit(app, "monitor:update", ());
}

/// The background loop: every minute the planned starts, every 5 minutes (or when the settings
/// change) the maintenance calendar.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last = now();
        let mut fetched = 0;
        loop {
            let woke = tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => false,
                _ = WAKE.notified() => true,
            };
            let ts = now();
            announce_starts(&app, last, ts).await;
            last = ts;
            if woke || ts - fetched >= 300 {
                fetched = ts;
                if let Err(e) = sync(&app).await {
                    log::warn!("calendario delle manutenzioni: {e:#}");
                }
            }
        }
    });
}

/// A maintenance started by hand: its event in the maintenance calendar, linked to the entry.
pub fn maintenance_created(app: &AppHandle, server_id: &str, name: &str, m: &Maintenance) {
    let (app, sid, name, m) = (app.clone(), server_id.to_string(), name.to_string(), m.clone());
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let Some(cal) = load(&state).await.maintenance_cal.filter(|c| !c.is_empty()) else { return };
        if !has_calendar().await {
            return;
        }
        let title = if m.note.trim().is_empty() { format!("🔧 [{name}] manutenzione") } else { format!("🔧 [{name}] {}", m.note.trim()) };
        let ev = json!({
            "summary": title,
            "description": "Manutenzione messa da Skipper: il monitoraggio non manda allarmi per questo server fino alla fine dell'evento. Spostando o cancellando l'evento la manutenzione cambia anche in Skipper.",
            "start": time_json(now()),
            "end": time_json(m.until),
            "extendedProperties": { "private": { "connectorServer": sid } },
        });
        match insert_event(&cal, &ev).await {
            Ok(id) => {
                let mut s = state.monitor.settings();
                if let Some(e) = s.maintenance.get_mut(&sid).filter(|e| e.event.is_none() && e.until == m.until) {
                    e.event = Some(id);
                    if let Err(e) = state.monitor.apply_settings(&app, s, true).await {
                        log::warn!("manutenzione nel calendario: {e:#}");
                    }
                }
            }
            Err(e) => log::warn!("manutenzione nel calendario: {e:#}"),
        }
    });
}

/// A maintenance ended early by hand: its event ends now too.
pub fn maintenance_ended(app: &AppHandle, event: &str, ts: i64) {
    let (app, event) = (app.clone(), event.to_string());
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let Some(cal) = load(&state).await.maintenance_cal.filter(|c| !c.is_empty()) else { return };
        if let Err(e) = patch_event(&cal, &event, &json!({ "end": time_json(ts) })).await {
            log::warn!("fine della manutenzione nel calendario: {e:#}");
        }
    });
}

/// Title of the event of an intervention: «🔥 [Initech] » and the first line of the agent's summary.
pub fn intervention_title(server: &str, summary: Option<&str>) -> String {
    let first = summary.and_then(|s| s.lines().map(str::trim).find(|l| !l.is_empty())).map(|l| l.trim_start_matches('#').trim().chars().take(80).collect::<String>());
    format!("🔥 [{server}] {}", first.unwrap_or_else(|| "intervento con sudo senza password".into()))
}

/// Passwordless sudo revoked or expired on a server of this Mac: the intervention as an event.
pub fn intervention_ended(app: &AppHandle, server_id: &str) {
    let (app, sid) = (app.clone(), server_id.to_string());
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let cs = load(&state).await;
        let Some(cal) = cs.interventions_cal.filter(|c| cs.interventions_auto && !c.is_empty()) else { return };
        if !has_calendar().await {
            return;
        }
        let run = async {
            let server = state.store.get_server(&sid).await?;
            let r = crate::mcp::report::build(&state.store, &server.id, &server.name, None).await?;
            let Some(from) = r.from.as_deref().and_then(|f| chrono::DateTime::parse_from_rfc3339(f).ok()) else { return Ok(()) };
            let mut description = String::new();
            if let Some(s) = r.summary.as_deref().filter(|s| !s.trim().is_empty()) {
                description.push_str(s.trim());
                description.push_str("\n\n");
            }
            description.push_str(&format!("{} comandi. Rapporto d'intervento di Skipper:\n\n{}", r.commands, r.body.trim()));
            if description.chars().count() > MAX_DESCRIPTION {
                description = description.chars().take(MAX_DESCRIPTION).collect::<String>() + "\n…";
            }
            let ev = json!({
                "summary": intervention_title(&server.name, r.summary.as_deref()),
                "description": description,
                "start": time_json(from.timestamp()),
                "end": time_json(now().max(from.timestamp() + 60)),
                "extendedProperties": { "private": { "connectorServer": server.id, "connectorKind": "intervention" } },
            });
            insert_event(&cal, &ev).await.map(|_| ())
        };
        if let Err(e) = run.await {
            log::warn!("intervento nel calendario: {e:#}");
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayEvent {
    pub id: String,
    pub title: String,
    /// RFC 3339; for all-day events the day.
    pub start: String,
    pub end: String,
    pub all_day: bool,
    /// Google Meet link.
    pub meet: Option<String>,
    /// The event in Google Calendar.
    pub link: Option<String>,
}

/// From now to the end of the day, on the calendars of the Home; declined events left out.
#[tauri::command]
pub async fn calendar_today(state: tauri::State<'_, AppState>) -> CmdResult<Vec<TodayEvent>> {
    if !has_calendar().await {
        return Ok(vec![]);
    }
    let cs = load(&state).await;
    let cals = if cs.home_cals.is_empty() { vec!["primary".to_string()] } else { cs.home_cals };
    let now = chrono::Utc::now();
    let end = chrono::Local::now().date_naive().and_hms_opt(23, 59, 59).and_then(|d| d.and_local_timezone(chrono::Local).earliest()).map(|d| d.with_timezone(&chrono::Utc)).unwrap_or(now + chrono::Duration::hours(12));
    let mut out: Vec<(i64, TodayEvent)> = vec![];
    let mut seen = std::collections::HashSet::new();
    for cal in cals {
        for e in events(&cal, now, end).await? {
            let declined = e["attendees"].as_array().is_some_and(|a| a.iter().any(|x| x["self"].as_bool() == Some(true) && x["responseStatus"].as_str() == Some("declined")));
            let Some(id) = e["id"].as_str() else { continue };
            if declined || e["status"].as_str() == Some("cancelled") || !seen.insert(id.to_string()) {
                continue;
            }
            let all_day = e["start"]["date"].is_string();
            let pick = |t: &Value| t["dateTime"].as_str().or(t["date"].as_str()).unwrap_or("").to_string();
            out.push((
                event_time(&e["start"]).unwrap_or(0),
                TodayEvent {
                    id: id.to_string(),
                    title: e["summary"].as_str().unwrap_or("(senza titolo)").to_string(),
                    start: pick(&e["start"]),
                    end: pick(&e["end"]),
                    all_day,
                    meet: e["hangoutLink"].as_str().map(str::to_string),
                    link: e["htmlLink"].as_str().map(str::to_string),
                },
            ));
        }
    }
    out.sort_by_key(|(t, e)| (!e.all_day, *t));
    Ok(out.into_iter().map(|(_, e)| e).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str, title: &str, start: i64, end: i64) -> Value {
        json!({ "id": id, "summary": title, "start": time_json(start), "end": time_json(end) })
    }

    #[test]
    fn notes_and_titles() {
        assert_eq!(note_of("🔧 [Initech] aggiornamento PHP"), "aggiornamento PHP");
        assert_eq!(note_of("[Initech]"), "");
        assert_eq!(note_of("Riavvio [Initech] e [Acme]: kernel"), "Riavvio  e : kernel");
        assert_eq!(intervention_title("Initech", Some("## nginx non ripartiva\nDettagli")), "🔥 [Initech] nginx non ripartiva");
        assert_eq!(intervention_title("Initech", None), "🔥 [Initech] intervento con sudo senza password");
    }

    #[test]
    fn calendar_to_maintenance() {
        let servers = vec![("s1".to_string(), "Initech".to_string()), ("s2".to_string(), "Acme".to_string())];
        let ts = 1_000_000;
        let evs = vec![
            ev("e1", "🔧 [Initech] aggiornamento PHP", ts + 3600, ts + 7200),
            ev("e0", "[Initech] prima", ts - 60, ts + 600),
            ev("e2", "[Acme] finito", ts - 7200, ts - 60),
            ev("e3", "Riunione su Initech", ts, ts + 600),
            json!({ "id": "e4", "status": "cancelled", "summary": "[Acme] annullato", "start": time_json(ts), "end": time_json(ts + 600) }),
        ];
        let w = wanted(&evs, &servers, ts);
        assert_eq!(w.len(), 1);
        // The first event of the server wins; one already running has no `from`.
        assert_eq!(w["s1"], Maintenance { until: ts + 600, note: "prima".into(), from: None, event: Some("e0".into()) });
        let w = wanted(&evs[..1], &servers, ts);
        assert_eq!(w["s1"].from, Some(ts + 3600));
        assert!(!w["s1"].active(ts) && w["s1"].active(ts + 3600));
    }

    #[test]
    fn merging() {
        let ts = 1_000_000;
        let by_hand = Maintenance { until: ts + 600, note: "a mano".into(), from: None, event: None };
        let from_cal = Maintenance { until: ts + 900, note: "x".into(), from: None, event: Some("e1".into()) };
        let wanted_ev = |id: &str, until: i64| Maintenance { until, note: "cal".into(), from: None, event: Some(id.into()) };

        // A hand-made one with no event for its server stays; the calendar's new ones are added.
        let cur: HashMap<_, _> = [("a".to_string(), by_hand.clone())].into();
        let w: HashMap<_, _> = [("b".to_string(), wanted_ev("e9", ts + 60))].into();
        let m = merge(&cur, &w, ts);
        assert_eq!(m["a"], by_hand);
        assert_eq!(m["b"].event.as_deref(), Some("e9"));

        // The event moved: the entry follows; deleted: the entry goes.
        let cur: HashMap<_, _> = [("a".to_string(), from_cal.clone())].into();
        let m = merge(&cur, &[("a".to_string(), wanted_ev("e1", ts + 1800))].into(), ts);
        assert_eq!(m["a"].until, ts + 1800);
        assert!(merge(&cur, &HashMap::new(), ts).is_empty());

        // A hand-made one running takes the event of its server, keeping its note.
        let cur: HashMap<_, _> = [("a".to_string(), by_hand.clone())].into();
        let m = merge(&cur, &[("a".to_string(), wanted_ev("e5", ts + 1200))].into(), ts);
        assert_eq!(m["a"], Maintenance { until: ts + 1200, note: "a mano".into(), from: None, event: Some("e5".into()) });

        // …but not a planned one: that waits for the hand-made one to end.
        let planned = Maintenance { from: Some(ts + 3600), ..wanted_ev("e6", ts + 7200) };
        let m = merge(&cur, &[("a".to_string(), planned.clone())].into(), ts);
        assert_eq!(m["a"], by_hand);
        let expired = Maintenance { until: ts - 1, ..by_hand.clone() };
        let m = merge(&[("a".to_string(), expired)].into(), &[("a".to_string(), planned.clone())].into(), ts);
        assert_eq!(m["a"], planned);
    }
}
