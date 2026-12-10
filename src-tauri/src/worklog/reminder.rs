//! «Riepilogo a fine giornata» of the Ore lavorate: on a working day, once the last working slot
//! is over, a notification of the Mac and `worklog:reminder` for the window (a card with
//! «Registra con l'Assistente» and «Rimanda»), only when today has hours not registered yet.
//! Once a day (`worklog_reminder_day`); «Rimanda» asks again after a while.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, Timelike};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::compute::Schedule;
use crate::manager::AppState;

const DAY: &str = "worklog_reminder_day";
static SNOOZE: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub date: String,
    /// Minutes of the projects not registered yet.
    pub minutes: i64,
    pub projects: usize,
    pub unassigned: i64,
}

/// End of the last working slot of the day, in minutes after midnight.
fn day_end(s: &Schedule) -> Option<u32> {
    s.slots.iter().filter_map(|(_, b)| b.trim().split_once(':').and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?))).max()
}

/// Whether the summary of `now`'s day is due: a working day, after its last slot, not yet shown today.
pub fn due(now: NaiveDateTime, s: &Schedule, shown_day: Option<&str>) -> bool {
    let today = now.date().format("%Y-%m-%d").to_string();
    s.workday(now.date()) && day_end(s).is_some_and(|end| now.hour() * 60 + now.minute() >= end) && shown_day != Some(today.as_str())
}

/// «6 h 45», «45 min».
pub fn hours(min: i64) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

pub fn text(s: &Summary) -> String {
    let mut t = format!("Oggi {} da registrare su {} {}", hours(s.minutes), s.projects, if s.projects == 1 { "progetto" } else { "progetti" });
    if s.unassigned > 0 {
        t.push_str(&format!(", {} non attribuite", hours(s.unassigned)));
    }
    t
}

async fn summary(state: &AppState, date: &str) -> anyhow::Result<Summary> {
    let c = super::collect(state, date, date).await?;
    let day = c.days.into_iter().find(|d| d.date == date);
    let rows: Vec<_> = day.as_ref().map(|d| d.rows.iter().filter(|r| r.minutes > 0 && !c.done.iter().any(|x| x.date == date && x.key == r.key)).collect()).unwrap_or_default();
    Ok(Summary { date: date.to_string(), minutes: rows.iter().map(|r| r.minutes).sum(), projects: rows.len(), unassigned: day.map(|d| d.unassigned).unwrap_or(0) })
}

/// «Rimanda»: the summary again in `minutes`.
pub fn snooze(minutes: u64) {
    *SNOOZE.lock().unwrap() = Some(Instant::now() + Duration::from_secs(minutes.clamp(1, 24 * 60) * 60));
}

async fn tick(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let settings = super::settings(&state.store).await;
    if !settings.reminder {
        return Ok(());
    }
    let now = chrono::Local::now().naive_local();
    let today = now.date().format("%Y-%m-%d").to_string();
    let snoozed = {
        let mut sn = SNOOZE.lock().unwrap();
        match *sn {
            Some(t) if Instant::now() >= t => {
                *sn = None;
                true
            }
            _ => false,
        }
    };
    let shown: Option<String> = state.store.get_setting(DAY).await.ok().flatten();
    if !snoozed && !due(now, &settings.schedule, shown.as_deref()) {
        return Ok(());
    }
    // The day is marked only once the hours are read: a failure tries again at the next minute.
    let s = summary(&state, &today).await?;
    state.store.set_setting(DAY, Some(&today)).await?;
    if s.minutes <= 0 {
        return Ok(());
    }
    crate::monitor::notify(app, "Ore lavorate", &text(&s));
    let _ = app.emit("worklog:reminder", &s);
    Ok(())
}

/// Every minute, in the background (also with the window closed: the notification still comes).
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            if let Err(e) = tick(&app).await {
                log::warn!("riepilogo delle ore: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn due_after_the_last_slot_once_a_day() {
        let s = Schedule::default();
        // 2026-12-01 is a Tuesday.
        assert!(!due(at("2026-12-01 17:59"), &s, None));
        assert!(due(at("2026-12-01 18:00"), &s, None));
        assert!(due(at("2026-12-01 21:30"), &s, Some("2026-11-30")));
        assert!(!due(at("2026-12-01 18:05"), &s, Some("2026-12-01")));
        // Saturday: not a working day.
        assert!(!due(at("2026-12-05 18:30"), &s, None));
        let evening = Schedule { slots: vec![("14:00".into(), "20:30".into()), ("09:00".into(), "12:00".into())], ..Schedule::default() };
        assert!(!due(at("2026-12-01 20:00"), &evening, None));
        assert!(due(at("2026-12-01 20:30"), &evening, None));
    }

    #[test]
    fn the_text() {
        assert_eq!(hours(405), "6 h 45");
        assert_eq!(hours(120), "2 h");
        assert_eq!(hours(45), "45 min");
        let s = Summary { date: "x".into(), minutes: 405, projects: 3, unassigned: 75 };
        assert_eq!(text(&s), "Oggi 6 h 45 da registrare su 3 progetti, 1 h 15 non attribuite");
        assert_eq!(text(&Summary { minutes: 60, projects: 1, unassigned: 0, ..s }), "Oggi 1 h da registrare su 1 progetto");
    }
}
