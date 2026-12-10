//! Versions of Note and Testi: the previous text kept before it is overwritten, so a note emptied
//! by mistake (or overwritten by another window, or by the Assistente) can be restored. One table
//! `versions` for both: a whole copy each, never a diff. Also the trash: a note deleted or an
//! unsaved text closed leaves a `deleted` version, restorable for 30 days.
//!
//! When a version is made (`reason`): `auto` at a save if the item's last version is older than
//! 10 minutes (about one per writing session), `big-change` when the text loses more than half
//! or becomes empty, `conflict` when a save was based on an older text (another window),
//! `assistant` before a change of the Assistente / Claude Code, `restore` before a restore,
//! `deleted` at deletion. The same text twice in a row is not kept.
//!
//! How many are kept (`prune`, after each new version for that item and once a day for all):
//! every version of the last 24 hours, the last of each day for 30 days, the last of each week
//! for 6 months, at most 50 per item; the trash for 30 days; 50 MB in all (the oldest go first,
//! those of the last 24 hours last, the newest of each item never). Texts over 1 MB get none.
//! They can be deleted for good (a password pasted by mistake must not stay for months).
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;
use sqlx::Row;
use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use crate::store::Store;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;
/// A new `auto` version at most this often.
pub const AUTO_EVERY: i64 = 10 * MIN;
const PER_ITEM: usize = 50;
const TRASH_DAYS: i64 = 30;
const DAILY_DAYS: i64 = 30;
const WEEKLY_DAYS: i64 = 183;
const TOTAL_BYTES: i64 = 50 * 1024 * 1024;
/// A longer text gets no versions (a pasted log, a big file with changes): as a note's limit.
pub const MAX_BODY: usize = 1_000_000;

pub const KINDS: &[&str] = &["note", "text"];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: i64,
    pub kind: String,
    pub item_id: String,
    /// Unix milliseconds.
    pub ts: i64,
    pub reason: String,
    pub title: String,
    pub size: i64,
    /// What else is needed to restore it: the whole note (a deleted one comes back as it was),
    /// or the path, name and type of a text.
    pub meta: Option<serde_json::Value>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Whether saving `new` over `prev` keeps `prev` as a version, and why. `last` is the item's
/// last version (time, text).
pub fn reason_for(prev: &str, new: &str, last: Option<(i64, &str)>, now: i64) -> Option<&'static str> {
    if prev.trim().is_empty() || prev == new || last.is_some_and(|(_, b)| b == prev) {
        return None;
    }
    if new.trim().is_empty() || new.len() * 2 < prev.len() {
        return Some("big-change");
    }
    match last {
        Some((ts, _)) if now - ts < AUTO_EVERY => None,
        _ => Some("auto"),
    }
}

/// A version as `prune` sees it.
#[derive(Clone, Debug)]
pub struct Row0 {
    pub id: i64,
    pub item: String,
    pub ts: i64,
    pub deleted: bool,
    pub size: i64,
}

/// The versions to drop at `now` (see the module's comment).
pub fn prune(rows: &[Row0], now: i64) -> Vec<i64> {
    let mut drop: HashSet<i64> = HashSet::new();
    let mut by_item: HashMap<&str, Vec<&Row0>> = HashMap::new();
    for r in rows {
        by_item.entry(&r.item).or_default().push(r);
    }
    for list in by_item.values_mut() {
        list.sort_by_key(|r| std::cmp::Reverse((r.ts, r.id)));
        // Deleted long ago and never restored (no newer version): the whole history goes.
        if list[0].deleted && now - list[0].ts >= TRASH_DAYS * DAY {
            drop.extend(list.iter().map(|r| r.id));
            continue;
        }
        let mut days = HashSet::new();
        let mut weeks = HashSet::new();
        let mut kept = 0;
        for (i, r) in list.iter().enumerate() {
            let age = now - r.ts;
            let keep = if (i == 0 && r.deleted) || age < DAY {
                true
            } else if age < DAILY_DAYS * DAY {
                days.insert(r.ts.div_euclid(DAY))
            } else if age < WEEKLY_DAYS * DAY {
                weeks.insert(r.ts.div_euclid(7 * DAY))
            } else {
                false
            };
            if keep && kept < PER_ITEM {
                kept += 1;
            } else {
                drop.insert(r.id);
            }
        }
    }
    // The size of all of them: the oldest go first, then those of the last 24 hours; the newest
    // of each item stays (at most 1 MB each).
    let newest: HashSet<i64> = by_item.values().map(|l| l[0].id).collect();
    let mut left: Vec<&Row0> = rows.iter().filter(|r| !drop.contains(&r.id) && !newest.contains(&r.id)).collect();
    let mut total: i64 = rows.iter().filter(|r| !drop.contains(&r.id)).map(|r| r.size).sum();
    if total > TOTAL_BYTES {
        left.sort_by_key(|r| (now - r.ts < DAY, r.ts, r.id));
        for r in left {
            if total <= TOTAL_BYTES {
                break;
            }
            total -= r.size;
            drop.insert(r.id);
        }
    }
    let mut out: Vec<i64> = drop.into_iter().collect();
    out.sort_unstable();
    out
}

/// The name of a tab of Testi as the interface shows it: a file by its name, an untitled text by
/// its first line.
pub fn text_title(b: &serde_json::Value) -> String {
    let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("");
    if b.get("path").and_then(|p| p.as_str()).is_some() {
        return name.to_string();
    }
    let first = b.get("text").and_then(|t| t.as_str()).unwrap_or("").lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(60).collect::<String>());
    first.unwrap_or_else(|| name.to_string())
}

/// What a text needs to come back from the trash: where it was, its name and type.
pub fn text_meta(b: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "path": b.get("path"), "name": b.get("name"), "lang": b.get("lang"), "crlf": b.get("crlf") })
}

fn version_of(r: &sqlx::sqlite::SqliteRow) -> Option<Version> {
    Some(Version {
        id: r.try_get("id").ok()?,
        kind: r.try_get("kind").ok()?,
        item_id: r.try_get("item_id").ok()?,
        ts: r.try_get("ts").ok()?,
        reason: r.try_get("reason").ok()?,
        title: r.try_get("title").ok()?,
        size: r.try_get("size").ok()?,
        meta: r.try_get::<Option<String>, _>("meta").ok()?.and_then(|m| serde_json::from_str(&m).ok()),
    })
}

const COLS: &str = "id, kind, item_id, ts, reason, title, size, meta";

impl Store {
    /// Keeps `body` as a version of the item (not when empty, nor when the same as its last
    /// version, except `deleted`, which the trash needs). True when kept.
    pub async fn add_version(&self, kind: &str, item_id: &str, title: &str, body: &str, reason: &str, meta: Option<&serde_json::Value>) -> Result<bool> {
        if body.trim().is_empty() && (reason != "deleted" || title.trim().is_empty()) {
            return Ok(false);
        }
        if body.len() > MAX_BODY {
            log::info!("«{title}»: testo di {} KB, troppo lungo per tenerne le versioni", body.len() / 1024);
            return Ok(false);
        }
        if reason != "deleted" {
            let last: Option<String> = sqlx::query_scalar("SELECT body FROM versions WHERE kind = ? AND item_id = ? ORDER BY ts DESC, id DESC LIMIT 1").bind(kind).bind(item_id).fetch_optional(&self.pool).await?;
            if last.as_deref() == Some(body) {
                return Ok(false);
            }
        }
        sqlx::query("INSERT INTO versions (kind, item_id, ts, reason, title, body, size, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(kind)
            .bind(item_id)
            .bind(now_ms())
            .bind(reason)
            .bind(title)
            .bind(body)
            .bind(body.len() as i64)
            .bind(meta.map(|m| m.to_string()))
            .execute(&self.pool)
            .await?;
        self.prune_versions(Some((kind, item_id))).await?;
        Ok(true)
    }

    /// At a save of `new` over `prev`: the version `reason_for` asks for, or the one `force`d
    /// (conflict, assistant). The reason kept, if any.
    #[allow(clippy::too_many_arguments)]
    pub async fn version_on_change(&self, kind: &str, item_id: &str, title: &str, prev: &str, new: &str, meta: Option<&serde_json::Value>, force: Option<&'static str>) -> Result<Option<&'static str>> {
        if prev.trim().is_empty() || prev == new {
            return Ok(None);
        }
        let reason = match force {
            Some(r) => Some(r),
            None => {
                let last = sqlx::query("SELECT ts, body FROM versions WHERE kind = ? AND item_id = ? ORDER BY ts DESC, id DESC LIMIT 1").bind(kind).bind(item_id).fetch_optional(&self.pool).await?;
                let last = last.map(|r| (r.get::<i64, _>(0), r.get::<String, _>(1)));
                reason_for(prev, new, last.as_ref().map(|(t, b)| (*t, b.as_str())), now_ms())
            }
        };
        match reason {
            Some(r) if self.add_version(kind, item_id, title, prev, r, meta).await? => Ok(Some(r)),
            _ => Ok(None),
        }
    }

    /// The versions of an item, the newest first (without their text).
    pub async fn list_versions(&self, kind: &str, item_id: &str) -> Result<Vec<Version>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {COLS} FROM versions WHERE kind = ? AND item_id = ? ORDER BY ts DESC, id DESC"))).bind(kind).bind(item_id).fetch_all(&self.pool).await?;
        Ok(rows.iter().filter_map(version_of).collect())
    }

    pub async fn get_version(&self, id: i64) -> Result<Option<(Version, String)>> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {COLS}, body FROM versions WHERE id = ?"))).bind(id).fetch_optional(&self.pool).await?;
        Ok(row.and_then(|r| Some((version_of(&r)?, r.try_get("body").ok()?))))
    }

    /// The trash: the last `deleted` version of each item that is gone (a note not in `notes`,
    /// a text not among the open tabs) and was not saved again after, the newest first.
    pub async fn trash(&self, kind: &str) -> Result<Vec<Version>> {
        let table = if kind == "note" { "notes" } else { "text_buffers" };
        let sql = format!(
            "SELECT {COLS} FROM versions v WHERE kind = ? AND reason = 'deleted' AND ts >= ? \
             AND NOT EXISTS (SELECT 1 FROM {table} t WHERE t.id = v.item_id) \
             AND NOT EXISTS (SELECT 1 FROM versions w WHERE w.kind = v.kind AND w.item_id = v.item_id AND (w.ts > v.ts OR (w.ts = v.ts AND w.id > v.id))) \
             ORDER BY ts DESC"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(kind).bind(now_ms() - TRASH_DAYS * DAY).fetch_all(&self.pool).await?;
        Ok(rows.iter().filter_map(version_of).collect())
    }

    /// Applies `prune`, to one item or to all (then also the total size).
    pub async fn prune_versions(&self, only: Option<(&str, &str)>) -> Result<usize> {
        let rows = match only {
            Some((k, i)) => sqlx::query("SELECT id, item_id, ts, reason, size FROM versions WHERE kind = ? AND item_id = ?").bind(k).bind(i).fetch_all(&self.pool).await?,
            None => sqlx::query("SELECT id, kind || ':' || item_id AS item_id, ts, reason, size FROM versions").fetch_all(&self.pool).await?,
        };
        let rows: Vec<Row0> = rows
            .iter()
            .map(|r| Row0 { id: r.get("id"), item: r.get("item_id"), ts: r.get("ts"), deleted: r.get::<String, _>("reason") == "deleted", size: r.get("size") })
            .collect();
        let drop = prune(&rows, now_ms());
        for chunk in drop.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut q = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM versions WHERE id IN ({marks})")));
            for id in chunk {
                q = q.bind(id);
            }
            q.execute(&self.pool).await?;
        }
        Ok(drop.len())
    }

    /// Deleted for good: one version, all those of an item, or the whole trash of a kind (every
    /// version of the items in it).
    pub async fn delete_version(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM versions WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn clear_versions(&self, kind: &str, item_id: &str) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM versions WHERE kind = ? AND item_id = ?").bind(kind).bind(item_id).execute(&self.pool).await?.rows_affected())
    }

    pub async fn empty_trash(&self, kind: &str) -> Result<usize> {
        let items: Vec<String> = self.trash(kind).await?.into_iter().map(|v| v.item_id).collect();
        for i in &items {
            self.clear_versions(kind, i).await?;
        }
        Ok(items.len())
    }

    /// Bytes taken by the versions.
    pub async fn versions_size(&self) -> Result<i64> {
        Ok(sqlx::query_scalar::<_, Option<i64>>("SELECT SUM(size) FROM versions").fetch_one(&self.pool).await?.unwrap_or(0))
    }
}

fn check_kind(kind: &str) -> CmdResult<()> {
    if KINDS.contains(&kind) { Ok(()) } else { Err(AppError::other(format!("tipo sconosciuto: {kind}"))) }
}

// ---------- commands ----------

#[tauri::command]
pub async fn versions_list(state: State<'_, AppState>, kind: String, id: String) -> CmdResult<Vec<Version>> {
    check_kind(&kind)?;
    Ok(state.store.list_versions(&kind, &id).await?)
}

#[derive(Serialize)]
pub struct VersionText {
    #[serde(flatten)]
    pub version: Version,
    pub body: String,
}

#[tauri::command]
pub async fn versions_read(state: State<'_, AppState>, id: i64) -> CmdResult<VersionText> {
    let (version, body) = state.store.get_version(id).await?.ok_or_else(|| AppError::other("versione non trovata: forse è stata eliminata dalla pulizia"))?;
    Ok(VersionText { version, body })
}

#[tauri::command]
pub async fn versions_trash(state: State<'_, AppState>, kind: String) -> CmdResult<Vec<Version>> {
    check_kind(&kind)?;
    Ok(state.store.trash(&kind).await?)
}

/// A text keeps its current content before the interface replaces it (restoring a version in
/// Testi, which lives in the window).
#[tauri::command]
pub async fn versions_keep(state: State<'_, AppState>, kind: String, id: String, title: String, body: String, meta: Option<serde_json::Value>) -> CmdResult<bool> {
    check_kind(&kind)?;
    Ok(state.store.add_version(&kind, &id, &title, &body, "restore", meta.as_ref()).await?)
}

/// «Elimina» on a version, «Svuota» for an item or for the trash (`item` absent).
#[tauri::command]
pub async fn versions_delete(state: State<'_, AppState>, kind: String, id: Option<i64>, item: Option<String>, trash: Option<bool>) -> CmdResult<()> {
    check_kind(&kind)?;
    match (id, item, trash.unwrap_or(false)) {
        (Some(id), _, _) => state.store.delete_version(id).await?,
        (None, Some(item), _) => {
            state.store.clear_versions(&kind, &item).await?;
        }
        (None, None, true) => {
            state.store.empty_trash(&kind).await?;
        }
        _ => return Err(AppError::other("niente da eliminare")),
    }
    Ok(())
}

/// Once at start and then every day: the old versions go.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            match app.state::<AppState>().store.prune_versions(None).await {
                Ok(n) if n > 0 => log::info!("versioni di note e testi: {n} vecchie eliminate"),
                Ok(_) => {}
                Err(e) => log::warn!("pulizia delle versioni: {e:#}"),
            }
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_version_is_made() {
        let t = 1_000_000_000_000;
        // Nothing to keep: empty before, or unchanged.
        assert_eq!(reason_for("", "abc", None, t), None);
        assert_eq!(reason_for("abc", "abc", None, t), None);
        // First change: kept.
        assert_eq!(reason_for("abc", "abcd", None, t), Some("auto"));
        // Again within 10 minutes: not; after: yes.
        assert_eq!(reason_for("abcd", "abcde", Some((t - 9 * MIN, "abc")), t), None);
        assert_eq!(reason_for("abcd", "abcde", Some((t - 10 * MIN, "abc")), t), Some("auto"));
        // Already the last version.
        assert_eq!(reason_for("abc", "x", Some((t - HOUR, "abc")), t), None);
        // Emptied or halved: always, even a moment after the last one.
        assert_eq!(reason_for("una nota lunga", "", Some((t - MIN, "una")), t), Some("big-change"));
        assert_eq!(reason_for("una nota lunga", "  \n", Some((t - MIN, "una")), t), Some("big-change"));
        assert_eq!(reason_for("una nota lunga", "una", Some((t - MIN, "x")), t), Some("big-change"));
        assert_eq!(reason_for("una nota lunga", "una nota", Some((t - MIN, "x")), t), None);
    }

    fn row(id: i64, item: &str, ts: i64) -> Row0 {
        Row0 { id, item: item.into(), ts, deleted: false, size: 10 }
    }

    #[test]
    fn the_ladder() {
        let now = 400 * DAY + 12 * HOUR;
        let mut rows = vec![];
        let mut id = 0;
        // Every hour for the last 3 days, then every 6 hours back to a year ago.
        for h in 0..72 {
            id += 1;
            rows.push(row(id, "a", now - h * HOUR));
        }
        for h in (72..365 * 24).step_by(6) {
            id += 1;
            rows.push(row(id, "a", now - h * HOUR));
        }
        let drop: HashSet<i64> = prune(&rows, now).into_iter().collect();
        let kept: Vec<&Row0> = rows.iter().filter(|r| !drop.contains(&r.id)).collect();
        // At most 50, the newest: the last 24 hours all (24 or 25 of them).
        assert_eq!(kept.len(), PER_ITEM);
        assert!(rows.iter().filter(|r| now - r.ts < DAY).all(|r| !drop.contains(&r.id)));
        // Past the last day: one per day.
        let older: Vec<i64> = kept.iter().filter(|r| now - r.ts >= DAY).map(|r| r.ts.div_euclid(DAY)).collect();
        let distinct: HashSet<i64> = older.iter().copied().collect();
        assert_eq!(older.len(), distinct.len());
        // Nothing older than 6 months.
        assert!(kept.iter().all(|r| now - r.ts < WEEKLY_DAYS * DAY));
    }

    #[test]
    fn weekly_after_a_month() {
        let now = 400 * DAY;
        // One a day from 40 to 100 days ago: one per week stays.
        let rows: Vec<Row0> = (40..100).map(|d| row(d, "a", now - d * DAY)).collect();
        let drop: HashSet<i64> = prune(&rows, now).into_iter().collect();
        let kept: Vec<&Row0> = rows.iter().filter(|r| !drop.contains(&r.id)).collect();
        assert!((8..=10).contains(&kept.len()), "{}", kept.len());
    }

    #[test]
    fn the_trash() {
        let now = 400 * DAY;
        let mut rows = vec![row(1, "a", now - 40 * DAY), Row0 { deleted: true, ..row(2, "a", now - 31 * DAY) }, row(3, "b", now - 40 * DAY), Row0 { deleted: true, ..row(4, "b", now - 29 * DAY) }];
        // Restored after being deleted: it is not in the trash any more, its history stays.
        rows.push(row(5, "c", now - 3 * DAY));
        rows.push(Row0 { deleted: true, ..row(6, "c", now - 40 * DAY) });
        assert_eq!(prune(&rows, now), vec![1, 2]);
    }

    #[test]
    fn the_total_size() {
        let now = 400 * DAY;
        let big = TOTAL_BYTES / 4;
        let rows: Vec<Row0> = (0..6).map(|i| Row0 { size: big, ..row(i, "a", now - (10 - i) * DAY) }).chain([Row0 { size: big, ..row(9, "new", now - HOUR) }]).collect();
        // 7 × ¼ of the limit: the 3 oldest go.
        assert_eq!(prune(&rows, now), vec![0, 1, 2]);
        // Within the last 24 hours too, but never the newest of an item.
        let fresh: Vec<Row0> = (0..6).map(|i| Row0 { size: big, ..row(i, "a", now - HOUR - i * MIN) }).chain([Row0 { size: big, ..row(9, "b", now - 2 * HOUR) }]).collect();
        assert_eq!(prune(&fresh, now), vec![3, 4, 5]);
        let alone: Vec<Row0> = (0..6).map(|i| Row0 { size: big, ..row(i, &format!("i{i}"), now - HOUR) }).collect();
        assert!(prune(&alone, now).is_empty());
    }

    async fn store() -> Store {
        let dir = std::env::temp_dir().join(format!("connector-versions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(&dir.join("app.db")).await.unwrap()
    }

    #[tokio::test]
    async fn texts_versions_and_trash() {
        let s = store().await;
        let buf = |text: Option<&str>, saved: Option<&str>, path: Option<&str>| serde_json::json!({ "id": "t1", "path": path, "name": "Senza titolo 1", "text": text, "saved": saved, "lang": "text" });
        s.save_text("t1", 0, &buf(Some("appunti lunghi di oggi"), Some(""), None)).await.unwrap();
        s.save_text("t1", 0, &buf(Some("appunti lunghi di oggi, altri"), Some(""), None)).await.unwrap();
        s.save_text("t1", 0, &buf(Some(""), Some(""), None)).await.unwrap();
        let l = s.list_versions("text", "t1").await.unwrap();
        assert_eq!(l.iter().map(|v| v.reason.as_str()).collect::<Vec<_>>(), vec!["big-change", "auto"]);
        assert_eq!(l[0].title, "appunti lunghi di oggi, altri");
        // Closed with its text: in the trash, with what is needed to reopen it.
        s.save_text("t1", 0, &buf(Some("da non perdere"), Some(""), None)).await.unwrap();
        s.delete_text("t1").await.unwrap();
        let t = s.trash("text").await.unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].meta.as_ref().unwrap()["name"], "Senza titolo 1");
        // Reopened (same id): out of the trash.
        s.save_text("t1", 0, &buf(Some("da non perdere"), Some(""), None)).await.unwrap();
        assert!(s.trash("text").await.unwrap().is_empty());
        // A file without changes (stored without text): nothing kept, nothing in the trash.
        s.save_text("f1", 1, &serde_json::json!({ "id": "f1", "path": "/tmp/a.txt", "name": "a.txt", "text": null, "saved": null })).await.unwrap();
        s.delete_text("f1").await.unwrap();
        assert!(s.list_versions("text", "f1").await.unwrap().is_empty());
        // A file closed with its changes: in the trash.
        s.save_text("f2", 1, &serde_json::json!({ "id": "f2", "path": "/tmp/b.txt", "name": "b.txt", "text": "nuovo", "saved": "vecchio" })).await.unwrap();
        s.delete_text("f2").await.unwrap();
        let t = s.trash("text").await.unwrap();
        assert_eq!((t.len(), t[0].title.as_str()), (1, "b.txt"));
    }

    #[tokio::test]
    async fn kept_listed_and_deduplicated() {
        let s = store().await;
        assert!(s.add_version("note", "n1", "T", "uno", "auto", None).await.unwrap());
        assert!(!s.add_version("note", "n1", "T", "uno", "auto", None).await.unwrap());
        assert!(!s.add_version("note", "n1", "T", "  ", "auto", None).await.unwrap());
        // Just kept: another `auto` waits 10 minutes, a text emptied doesn't.
        assert_eq!(s.version_on_change("note", "n1", "T", "uno due", "uno due tre", None, None).await.unwrap(), None);
        assert_eq!(s.version_on_change("note", "n1", "T", "uno due", "", None, None).await.unwrap(), Some("big-change"));
        assert_eq!(s.version_on_change("note", "n1", "T", "x", "y", None, Some("conflict")).await.unwrap(), Some("conflict"));
        let l = s.list_versions("note", "n1").await.unwrap();
        assert_eq!(l.iter().map(|v| v.reason.as_str()).collect::<Vec<_>>(), vec!["conflict", "big-change", "auto"]);
        let (v, body) = s.get_version(l[1].id).await.unwrap().unwrap();
        assert_eq!((v.size, body.as_str()), (7, "uno due"));
        // Deleted: in the trash while the note does not exist.
        s.add_version("note", "n1", "T", "x", "deleted", Some(&serde_json::json!({"id": "n1"}))).await.unwrap();
        let t = s.trash("note").await.unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].meta.as_ref().unwrap()["id"], "n1");
        assert!(s.trash("text").await.unwrap().is_empty());
        assert!(s.versions_size().await.unwrap() > 0);
        // Too long: none.
        assert!(!s.add_version("note", "n2", "T", &"x".repeat(MAX_BODY + 1), "auto", None).await.unwrap());
        // Deleted for good: the trash emptied, then everything of an item.
        assert_eq!(s.empty_trash("note").await.unwrap(), 1);
        assert!(s.list_versions("note", "n1").await.unwrap().is_empty());
        s.add_version("text", "t9", "T", "uno", "auto", None).await.unwrap();
        s.add_version("text", "t9", "T", "due", "auto", None).await.unwrap();
        let l = s.list_versions("text", "t9").await.unwrap();
        s.delete_version(l[0].id).await.unwrap();
        assert_eq!(s.list_versions("text", "t9").await.unwrap().len(), 1);
        assert_eq!(s.clear_versions("text", "t9").await.unwrap(), 1);
    }
}
