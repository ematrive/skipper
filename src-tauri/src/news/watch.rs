//! «Notizie» in the background, while Skipper is open (also only in the menu bar):
//! - every 30 minutes the feeds of every category are read (`Settings.background`) and the
//!   counts go to the window (`news:changed`: the number in the sidebar);
//! - once a day, after the chosen time, the morning digest: for each chosen category the news
//!   scored by Claude (when the category has interests) and a digest saved like those asked from
//!   the page, then one notification and `news:morning` for the window.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDateTime, Timelike, Weekday};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use super::{categories, digest_context, items, minutes_of, refresh, save_digest, settings, Filter, Morning};
use crate::manager::AppState;

const MORNING_DAY: &str = "news_morning_day";
pub const MORNING_EVENT: &str = "news:morning";
const EVERY: Duration = Duration::from_secs(30 * 60);
/// After the chosen time the digest is made within this many minutes (a Mac asleep at 8 makes it
/// when it wakes up, not in the evening).
const WINDOW_MIN: u32 = 6 * 60;

static LAST_READ: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the morning digest is due at `now` (local), not made yet on `done` (the day made last).
pub fn morning_due(now: NaiveDateTime, m: &Morning, done: Option<&str>) -> bool {
    if !m.enabled || m.categories.is_empty() {
        return false;
    }
    if done == Some(now.date().format("%Y-%m-%d").to_string().as_str()) {
        return false;
    }
    if m.weekdays_only && matches!(now.weekday(), Weekday::Sat | Weekday::Sun) {
        return false;
    }
    let Some(at) = minutes_of(&m.time) else { return false };
    let min = now.hour() * 60 + now.minute();
    min >= at && min < at + WINDOW_MIN
}

#[derive(Serialize, Clone)]
pub struct MorningCategory {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MorningDone {
    /// Categories with a new digest, in the order chosen.
    pub categories: Vec<MorningCategory>,
    pub errors: Vec<String>,
}

async fn morning(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let store = &state.store;
    let s = settings(store).await;
    let now = chrono::Local::now().naive_local();
    let done: Option<String> = store.get_setting(MORNING_DAY).await.ok().flatten();
    if !s.ai.enabled || !morning_due(now, &s.morning, done.as_deref()) {
        return Ok(());
    }
    // Marked first: a failure is told once, not tried again every minute.
    store.set_setting(MORNING_DAY, Some(&now.date().format("%Y-%m-%d").to_string())).await?;
    let cats = categories(store).await?;
    let mut out = MorningDone { categories: vec![], errors: vec![] };
    for id in &s.morning.categories {
        let Some(cat) = cats.iter().find(|c| &c.id == id) else { continue };
        let one = async {
            refresh(store, Some(id), false).await?;
            if !cat.interests.trim().is_empty() {
                if let Err(e) = super::rank::rank(store, id, &s.ai).await {
                    log::warn!("notizie, rilevanza di «{}»: {e:#}", cat.name);
                }
            }
            let list = items(store, &Filter { category: Some(id.clone()), since_hours: Some(24), limit: Some(400), ..Default::default() }).await?;
            if list.is_empty() {
                return Ok::<bool, anyhow::Error>(false);
            }
            let ctx = digest_context(cat, &list, 24, 150);
            let text = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::NewsDigest, context: ctx.text, question: None, model: s.ai.model.clone(), mask: s.ai.mask, truncated: false }).await?;
            save_digest(store, id, 24, ctx.count as i64, &text, true).await?;
            Ok(true)
        };
        match one.await {
            Ok(true) => out.categories.push(MorningCategory { id: cat.id.clone(), name: cat.name.clone() }),
            Ok(false) => {}
            Err(e) => out.errors.push(format!("{}: {e:#}", cat.name)),
        }
    }
    super::changed(app).await;
    if !out.categories.is_empty() {
        let names = out.categories.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
        crate::monitor::notify(app, "Specchietto del mattino", &format!("Pronto: {names}"));
    } else if !out.errors.is_empty() {
        crate::monitor::notify(app, "Specchietto del mattino non riuscito", &out.errors.join("; "));
    }
    if !out.categories.is_empty() || !out.errors.is_empty() {
        let _ = app.emit(MORNING_EVENT, &out);
    }
    Ok(())
}

async fn read_all(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    if !settings(&state.store).await.background || categories(&state.store).await?.is_empty() {
        return Ok(());
    }
    {
        let mut last = LAST_READ.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < EVERY) {
            return Ok(());
        }
        *last = Some(Instant::now());
    }
    let r = refresh(&state.store, None, false).await?;
    if r.new_items > 0 {
        log::info!("notizie: {} nuove", r.new_items);
    }
    super::changed(app).await;
    Ok(())
}

/// Every minute, in the background.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(45)).await;
        loop {
            if let Err(e) = morning(&app).await {
                log::warn!("specchietto del mattino: {e:#}");
                let _ = app.emit(MORNING_EVENT, json!({ "categories": [], "errors": [format!("{e:#}")] }));
            }
            if let Err(e) = read_all(&app).await {
                log::warn!("notizie in background: {e:#}");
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
    fn morning_once_a_day_after_the_time() {
        let m = Morning { enabled: true, time: "08:00".into(), weekdays_only: true, categories: vec!["c".into()] };
        // 2026-12-04 is a Friday.
        assert!(!morning_due(at("2026-12-04 07:59"), &m, None), "before the time");
        assert!(morning_due(at("2026-12-04 08:00"), &m, None));
        assert!(morning_due(at("2026-12-04 13:59"), &m, Some("2026-12-03")), "the Mac woke up later");
        assert!(!morning_due(at("2026-12-04 14:00"), &m, None), "not in the afternoon");
        assert!(!morning_due(at("2026-12-04 09:00"), &m, Some("2026-12-04")), "already made");
        assert!(!morning_due(at("2026-12-05 09:00"), &m, None), "Saturday");
        assert!(morning_due(at("2026-12-05 09:00"), &Morning { weekdays_only: false, ..m.clone() }, None));
        assert!(!morning_due(at("2026-12-04 09:00"), &Morning { enabled: false, ..m.clone() }, None));
        assert!(!morning_due(at("2026-12-04 09:00"), &Morning { categories: vec![], ..m.clone() }, None));
        assert!(!morning_due(at("2026-12-04 09:00"), &Morning { time: "boh".into(), ..m }, None));
    }
}
