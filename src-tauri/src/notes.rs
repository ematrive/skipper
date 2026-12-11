//! «Note»: notes, to-dos and meeting minutes kept on this Mac (Markdown), with an optional
//! reminder sent as a notification of the Mac. One row per note in `notes`: the whole note as
//! JSON in `data`, and beside it the fields the reminder loop and the lists query
//! (`remind_at`, `reminded`, `done`), which win over the JSON.

use std::time::Duration;

use anyhow::{Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use crate::store::Store;

/// `prompt`: a prompt for an AI agent, written in its Multitasking project (`project`).
pub const KINDS: &[&str] = &["note", "todo", "meeting", "prompt"];
/// Longest text of a note (a pasted log stays out).
const MAX_BODY: usize = 1_000_000;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Note {
    pub id: String,
    /// note | todo | meeting
    pub kind: String,
    pub title: String,
    /// Markdown; `- [ ]` / `- [x]` are tasks.
    pub body: String,
    pub tags: Vec<String>,
    /// Kept at the top of the list.
    pub pinned: bool,
    /// A to-do completed (any kind can be marked done; reminders of done notes don't fire).
    pub done: bool,
    /// When it was marked done (RFC 3339, UTC): set by `save_note`, for the «Completate» list. Kept in `data`.
    pub done_at: Option<String>,
    /// RFC 3339, UTC.
    pub remind_at: Option<String>,
    /// The reminder was sent (back to false when `remind_at` changes).
    pub reminded: bool,
    /// Meeting: when (RFC 3339 or a date) and who.
    pub meeting_at: Option<String>,
    pub attendees: Vec<String>,
    /// Prompt: id of its Multitasking project (where it is written; kept in `data`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub created_at: String,
    /// Milliseconds (older notes: seconds). Sent back by the interface as the text its change is
    /// based on: an older one than stored means another window (or the Assistente) saved meanwhile.
    pub updated_at: String,
    /// Only in the answer of a save: the note had changed since `updated_at`, and the text that
    /// was overwritten is kept among its versions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conflict: bool,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A new `updated_at`, to the millisecond and always after `old`: two saves in the same millisecond must differ too, or
/// a window with the older one would not see the change (the revision check compares them).
fn stamp_after(old: Option<&str>) -> String {
    let now = Utc::now();
    let after = old.and_then(|o| chrono::DateTime::parse_from_rfc3339(o).ok()).map(|o| o.with_timezone(&Utc) + chrono::Duration::milliseconds(1));
    match after {
        Some(a) if a > now => a.to_rfc3339_opts(SecondsFormat::Millis, true),
        _ => now.to_rfc3339_opts(SecondsFormat::Millis, true),
    }
}

/// Who saves a note: a window of Skipper (its label), or the Assistente / Claude Code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By<'a> {
    Window(&'a str),
    Assistant,
}

/// A save that found the note changed since the text it was based on (`By::Assistant` only:
/// it reads the note again and retries; a window overwrites, keeping the other text as a version).
#[derive(Debug, thiserror::Error)]
#[error("la nota è cambiata nel frattempo")]
pub struct Changed;

/// A time as the database keeps it (UTC, seconds, «Z»): compared as text.
/// Without an offset (`2026-11-21T09:00`, `2026-11-21 09:00:00`) it is this Mac's local time.
pub fn norm_time(s: &str) -> Result<String> {
    let s = s.trim();
    let utc = match DateTime::parse_from_rfc3339(s) {
        Ok(t) => t.with_timezone(&Utc),
        Err(_) => ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"]
            .iter()
            .find_map(|f| chrono::NaiveDateTime::parse_from_str(s, f).ok())
            .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
            .map(|t| t.with_timezone(&Utc))
            .ok_or_else(|| anyhow::anyhow!("data e ora non valide: «{s}» (es. 2026-11-21T09:00:00+01:00)"))?,
    };
    Ok(utc.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// A stored time as this Mac shows it («21/11/2026 09:00»).
pub fn local_time(s: &str) -> String {
    DateTime::parse_from_rfc3339(s).map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_else(|_| s.to_string())
}

/// The note checked and cleaned up before saving: kind known, tags trimmed and once each,
/// reminder time normalized, a title from the first line when missing.
pub fn clean(mut n: Note) -> Result<Note> {
    if n.kind.is_empty() {
        n.kind = "note".into();
    }
    if !KINDS.contains(&n.kind.as_str()) {
        bail!("tipo di nota sconosciuto: «{}» (note, todo, meeting, prompt)", n.kind);
    }
    if n.body.len() > MAX_BODY {
        bail!("nota troppo lunga ({} KB, al massimo {} KB)", n.body.len() / 1024, MAX_BODY / 1024);
    }
    n.title = n.title.trim().to_string();
    let mut tags: Vec<String> = vec![];
    for t in n.tags.iter().map(|t| t.trim().trim_start_matches('#').trim().to_string()) {
        if !t.is_empty() && !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            tags.push(t);
        }
    }
    n.tags = tags;
    n.remind_at = match n.remind_at.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(norm_time(s)?),
        None => None,
    };
    n.attendees = n.attendees.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
    n.meeting_at = n.meeting_at.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    n.project = n.project.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Ok(n)
}

/// The title shown: the note's, else its first line (as the list in the view), else «Senza titolo».
pub fn title_of(n: &Note) -> String {
    if !n.title.is_empty() {
        return n.title.clone();
    }
    n.body
        .lines()
        .map(|l| {
            let l = l.trim().trim_start_matches('#').trim();
            let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l).trim_start();
            l.strip_prefix("[ ]").or_else(|| l.strip_prefix("[x]")).or_else(|| l.strip_prefix("[X]")).unwrap_or(l).trim()
        })
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
        .unwrap_or_else(|| "Senza titolo".into())
}

fn from_row(r: &sqlx::sqlite::SqliteRow) -> Option<Note> {
    let mut n: Note = serde_json::from_str(&r.try_get::<String, _>("data").ok()?).ok()?;
    n.id = r.try_get("id").ok()?;
    n.kind = r.try_get("kind").ok()?;
    n.remind_at = r.try_get("remind_at").ok()?;
    n.reminded = r.try_get::<i64, _>("reminded").ok()? != 0;
    n.done = r.try_get::<i64, _>("done").ok()? != 0;
    n.created_at = r.try_get("created_at").ok()?;
    n.updated_at = r.try_get("updated_at").ok()?;
    Some(n)
}


impl Store {
    /// All the notes, the last changed first.
    pub async fn list_notes(&self) -> Result<Vec<Note>> {
        let rows = sqlx::query("SELECT id, kind, data, remind_at, reminded, done, created_at, updated_at FROM notes ORDER BY updated_at DESC, rowid DESC").fetch_all(&self.pool).await?;
        Ok(rows.iter().filter_map(from_row).collect())
    }

    pub async fn get_note(&self, id: &str) -> Result<Option<Note>> {
        let row = sqlx::query("SELECT id, kind, data, remind_at, reminded, done, created_at, updated_at FROM notes WHERE id = ?").bind(id).fetch_optional(&self.pool).await?;
        Ok(row.as_ref().and_then(from_row))
    }

    /// Saves a note (new without id) from a window: see `save_note_by`.
    pub async fn save_note(&self, n: Note) -> Result<Note> {
        self.save_note_by(n, By::Window("")).await
    }

    /// Saves a note: the reminder is armed again when its time changes. The text being
    /// replaced may become a version (versions.rs). The note's `updated_at` is the stored one
    /// the change is based on: when the stored one is newer someone saved meanwhile, and the
    /// text overwritten is kept as a `conflict` version (`conflict` in the answer); for the
    /// Assistente it is an error (`Changed`) instead. Written only if the row is still the one
    /// read (compare and swap), else read again.
    pub async fn save_note_by(&self, n: Note, by: By<'_>) -> Result<Note> {
        let base = n.updated_at.clone();
        let mut n = clean(n)?;
        n.conflict = false;
        if n.id.is_empty() {
            n.id = uuid::Uuid::new_v4().to_string();
        }
        for _ in 0..5 {
            let old = self.get_note(&n.id).await?;
            let conflict = old.as_ref().is_some_and(|o| !base.is_empty() && base != o.updated_at && o.body != n.body);
            if conflict && by == By::Assistant {
                return Err(Changed.into());
            }
            let mut n = n.clone();
            n.created_at = old.as_ref().map(|o| o.created_at.clone()).filter(|c| !c.is_empty()).or_else(|| Some(n.created_at.clone()).filter(|c| !c.is_empty())).unwrap_or_else(now);
            n.updated_at = stamp_after(old.as_ref().map(|o| o.updated_at.as_str()));
            // Done: the first time it becomes done (kept while it stays done, cleared when it is to do again).
            n.done_at = match (&old, n.done) {
                (_, false) => None,
                (Some(o), true) if o.done => o.done_at.clone().or_else(|| n.done_at.clone()).or_else(|| Some(now())),
                _ => Some(now()),
            };
            n.reminded = match &old {
                Some(o) if o.remind_at == n.remind_at => o.reminded,
                _ => false,
            };
            let data = serde_json::to_string(&n)?;
            let written = match &old {
                Some(o) => sqlx::query("UPDATE notes SET kind = ?, data = ?, remind_at = ?, reminded = ?, done = ?, created_at = ?, updated_at = ? WHERE id = ? AND updated_at = ?")
                    .bind(&n.kind)
                    .bind(&data)
                    .bind(&n.remind_at)
                    .bind(n.reminded as i64)
                    .bind(n.done as i64)
                    .bind(&n.created_at)
                    .bind(&n.updated_at)
                    .bind(&n.id)
                    .bind(&o.updated_at)
                    .execute(&self.pool)
                    .await?
                    .rows_affected(),
                None => sqlx::query("INSERT INTO notes (id, kind, data, remind_at, reminded, done, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING")
                    .bind(&n.id)
                    .bind(&n.kind)
                    .bind(&data)
                    .bind(&n.remind_at)
                    .bind(n.reminded as i64)
                    .bind(n.done as i64)
                    .bind(&n.created_at)
                    .bind(&n.updated_at)
                    .execute(&self.pool)
                    .await?
                    .rows_affected(),
            };
            if written == 0 {
                continue;
            }
            if let Some(o) = &old {
                let force = if conflict {
                    Some("conflict")
                } else if by == By::Assistant {
                    Some("assistant")
                } else {
                    None
                };
                let title = title_of(o);
                let kept = self.version_on_change("note", &n.id, &title, &o.body, &n.body, Some(&serde_json::to_value(o)?), force).await;
                match kept {
                    Ok(Some("big-change")) => {
                        let who = match by {
                            By::Window(w) => format!("finestra {}", if w.is_empty() { "?" } else { w }),
                            By::Assistant => "Assistente".into(),
                        };
                        log::warn!("nota «{title}» ({}) accorciata da {} a {} byte ({who}): la versione precedente è nelle Versioni", n.id, o.body.len(), n.body.len());
                    }
                    Ok(Some("conflict")) => log::warn!("nota «{title}» ({}) cambiata altrove mentre era aperta: il testo sovrascritto è nelle Versioni", n.id),
                    Ok(_) => {}
                    Err(e) => log::warn!("versione della nota {}: {e:#}", n.id),
                }
            }
            n.conflict = conflict;
            return Ok(n);
        }
        anyhow::bail!("nota non salvata: cambiata più volte mentre la salvavo, riprova")
    }

    /// Deletes a note: it goes to the trash (a `deleted` version, restorable for 30 days).
    pub async fn delete_note(&self, id: &str) -> Result<()> {
        if let Some(n) = self.get_note(id).await? {
            self.add_version("note", id, &title_of(&n), &n.body, "deleted", Some(&serde_json::to_value(&n)?)).await?;
        }
        sqlx::query("DELETE FROM notes WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Restores a version (also of a deleted note, which comes back as it was): the text there
    /// now is kept as a `restore` version first.
    pub async fn restore_note_version(&self, version: i64) -> Result<Note> {
        let (v, body) = self.get_version(version).await?.ok_or_else(|| anyhow::anyhow!("versione non trovata: forse è stata eliminata dalla pulizia"))?;
        if v.kind != "note" {
            bail!("non è una versione di una nota");
        }
        let saved: Option<Note> = v.meta.clone().and_then(|m| serde_json::from_value(m).ok());
        let n = match self.get_note(&v.item_id).await? {
            Some(cur) => {
                self.add_version("note", &cur.id, &title_of(&cur), &cur.body, "restore", Some(&serde_json::to_value(&cur)?)).await?;
                Note { body: body.clone(), title: saved.map(|s| s.title).unwrap_or(cur.title.clone()), ..cur }
            }
            None => {
                let mut n = saved.unwrap_or_else(|| Note { id: v.item_id.clone(), ..Default::default() });
                n.id = v.item_id.clone();
                n.body = body.clone();
                n.updated_at = String::new();
                // A reminder already past does not come again.
                if n.remind_at.as_deref().is_some_and(|r| r <= now().as_str()) {
                    n.remind_at = None;
                }
                n
            }
        };
        self.save_note(n).await
    }
    /// Notes whose reminder is due at `now` and not sent yet (done ones never).
    pub async fn due_reminders(&self, now: &str) -> Result<Vec<Note>> {
        let rows = sqlx::query("SELECT id, kind, data, remind_at, reminded, done, created_at, updated_at FROM notes WHERE remind_at IS NOT NULL AND remind_at <= ? AND reminded = 0 AND done = 0 ORDER BY remind_at").bind(now).fetch_all(&self.pool).await?;
        Ok(rows.iter().filter_map(from_row).collect())
    }

    /// The reminder sent: not again until its time changes.
    pub async fn mark_reminded(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE notes SET reminded = 1 WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }
}

/// Open tasks and all tasks (`- [ ]` / `- [x]`) in a note's text.
pub fn task_count(body: &str) -> (usize, usize) {
    let (mut open, mut all) = (0, 0);
    for l in body.lines() {
        let t = l.trim_start();
        let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).map(str::trim_start);
        match t.map(|t| t.get(..3)) {
            Some(Some("[ ]")) => (open, all) = (open + 1, all + 1),
            Some(Some("[x]" | "[X]")) => all += 1,
            _ => {}
        }
    }
    (open, all)
}

/// Text added at the end of a note (the Assistente never rewrites what is there).
pub fn append(body: &str, add: &str) -> String {
    match (body.trim_end(), add.trim_end()) {
        ("", a) => a.to_string(),
        (b, "") => b.to_string(),
        (b, a) => format!("{b}\n\n{a}"),
    }
}

/// Tells the open views a note changed elsewhere (the Assistente, a reminder).
pub fn changed(app: &AppHandle, id: &str) {
    changed_by(app, id, "");
}

/// A note changed by window `from`: the other windows reload it (that one already has it).
pub fn changed_by(app: &AppHandle, id: &str, from: &str) {
    let _ = app.emit("notes:changed", serde_json::json!({ "id": id, "from": from }));
}

// ---------- commands ----------

#[tauri::command]
pub async fn notes_list(state: State<'_, AppState>) -> CmdResult<Vec<Note>> {
    Ok(state.store.list_notes().await?)
}

#[tauri::command]
pub async fn notes_save(app: AppHandle, window: tauri::Window, state: State<'_, AppState>, note: Note) -> CmdResult<Note> {
    let n = state.store.save_note_by(note, By::Window(window.label())).await.map_err(|e| AppError::other(format!("{e:#}")))?;
    changed_by(&app, &n.id, window.label());
    Ok(n)
}

#[tauri::command]
pub async fn notes_delete(app: AppHandle, window: tauri::Window, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state.store.delete_note(&id).await?;
    changed_by(&app, &id, window.label());
    Ok(())
}

/// «Ripristina» in the Versions of a note, or from «Eliminate di recente».
#[tauri::command]
pub async fn notes_restore_version(app: AppHandle, state: State<'_, AppState>, version: i64) -> CmdResult<Note> {
    let n = state.store.restore_note_version(version).await.map_err(|e| AppError::other(format!("{e:#}")))?;
    changed(&app, &n.id);
    Ok(n)
}

// ---------- reminders ----------

/// Every 30 seconds the reminders due: a notification of the Mac and `notes:reminder` for the
/// window (a message with «Apri» and «Rimanda»). Those due while Skipper was closed come at start.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            if let Err(e) = remind(&app).await {
                log::warn!("promemoria delle note: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

async fn remind(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    for n in state.store.due_reminders(&now()).await? {
        state.store.mark_reminded(&n.id).await?;
        let title = title_of(&n);
        let head = match n.kind.as_str() {
            "todo" => "Da fare",
            "meeting" => "Riunione",
            "prompt" => "Prompt",
            _ => "Promemoria",
        };
        crate::monitor::notify(app, head, &title);
        let _ = app.emit("notes:reminder", serde_json::json!({ "id": n.id, "title": title, "kind": n.kind }));
        changed(app, &n.id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> Store {
        let dir = std::env::temp_dir().join(format!("connector-notes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(&dir.join("app.db")).await.unwrap()
    }

    #[tokio::test]
    async fn save_list_delete() {
        let s = store().await;
        let n = s.save_note(Note { kind: "todo".into(), body: "# Spesa\n- [ ] latte".into(), tags: vec![" casa ".into(), "#Casa".into(), "".into()], ..Default::default() }).await.unwrap();
        assert!(!n.id.is_empty());
        assert_eq!(n.title, "");
        assert_eq!(title_of(&n), "Spesa");
        assert_eq!(title_of(&Note { body: "\n- [ ] latte".into(), ..Default::default() }), "latte");
        assert_eq!(n.tags, vec!["casa"]);
        let m = s.save_note(Note { kind: "meeting".into(), title: "Stand-up".into(), attendees: vec!["Anna".into(), " ".into()], ..Default::default() }).await.unwrap();
        assert_eq!(m.attendees, vec!["Anna"]);
        let all = s.list_notes().await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(n.done_at.is_none());
        let again = s.save_note(Note { done: true, ..n.clone() }).await.unwrap();
        assert_eq!(again.created_at, n.created_at);
        let stored = s.get_note(&n.id).await.unwrap().unwrap();
        assert!(stored.done && stored.done_at.is_some());
        // Edited while done: the date stays; to do again: no date.
        let edited = s.save_note(Note { body: "# Spesa\n- [x] latte".into(), done_at: Some("2000-01-01T00:00:00Z".into()), ..stored.clone() }).await.unwrap();
        assert_eq!(edited.done_at, stored.done_at);
        let undone = s.save_note(Note { done: false, ..edited }).await.unwrap();
        assert!(undone.done_at.is_none());
        s.save_note(Note { done: true, ..undone }).await.unwrap();
        s.delete_note(&n.id).await.unwrap();
        assert_eq!(s.list_notes().await.unwrap().len(), 1);
        assert!(s.save_note(Note { kind: "boh".into(), ..Default::default() }).await.is_err());
        let p = s.save_note(Note { kind: "prompt".into(), project: Some(" p1 ".into()), body: "Aggiungi il filtro".into(), ..Default::default() }).await.unwrap();
        assert_eq!(s.get_note(&p.id).await.unwrap().unwrap().project.as_deref(), Some("p1"), "the project is kept in data");
        assert!(s.save_note(Note { kind: "prompt".into(), project: Some(" ".into()), ..Default::default() }).await.unwrap().project.is_none());
        assert!(s.save_note(Note { remind_at: Some("domani".into()), ..Default::default() }).await.is_err());
    }

    #[tokio::test]
    async fn reminders_fire_once_and_rearm() {
        let s = store().await;
        let n = s.save_note(Note { title: "Chiama".into(), remind_at: Some("2026-11-20T10:00:00.000+01:00".into()), ..Default::default() }).await.unwrap();
        assert_eq!(n.remind_at.as_deref(), Some("2026-11-20T09:00:00Z"));
        assert!(s.due_reminders("2026-11-20T08:59:59Z").await.unwrap().is_empty());
        assert_eq!(s.due_reminders("2026-11-20T09:00:00Z").await.unwrap().len(), 1);
        s.mark_reminded(&n.id).await.unwrap();
        assert!(s.due_reminders("2026-11-21T00:00:00Z").await.unwrap().is_empty());
        // Saved again with the same time (an edit): still sent.
        let n = s.save_note(Note { body: "x".into(), ..s.get_note(&n.id).await.unwrap().unwrap() }).await.unwrap();
        assert!(n.reminded);
        // «Rimanda»: a new time arms it again.
        let n = s.save_note(Note { remind_at: Some("2026-11-20T09:10:00Z".into()), ..n }).await.unwrap();
        assert!(!n.reminded);
        assert_eq!(s.due_reminders("2026-11-20T09:10:00Z").await.unwrap().len(), 1);
        // Done: never.
        s.save_note(Note { done: true, ..n }).await.unwrap();
        assert!(s.due_reminders("2026-11-22T00:00:00Z").await.unwrap().is_empty());
    }

    #[test]
    fn revisions_always_grow() {
        let ahead = (Utc::now() + chrono::Duration::seconds(5)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let next = stamp_after(Some(&ahead));
        assert!(next > ahead, "{next} after {ahead}");
        assert!(stamp_after(Some("2020-01-01T00:00:00.000Z")).as_str() > "2026");
        assert!(stamp_after(None).ends_with('Z'));
    }

    #[tokio::test]
    async fn versions_conflicts_and_trash() {
        let s = store().await;
        let a = s.save_note(Note { title: "Diario".into(), body: "uno due tre quattro".into(), ..Default::default() }).await.unwrap();
        // Typing: one `auto` version at the first change, none for the next ones within 10 minutes.
        let b = s.save_note(Note { body: "uno due tre quattro cinque".into(), ..a.clone() }).await.unwrap();
        let c = s.save_note(Note { body: "uno due tre quattro cinque sei".into(), ..b.clone() }).await.unwrap();
        assert!(!c.conflict);
        let v = s.list_versions("note", &a.id).await.unwrap();
        assert_eq!(v.iter().map(|v| v.reason.as_str()).collect::<Vec<_>>(), vec!["auto"]);
        // Emptied: kept at once.
        let d = s.save_note(Note { body: "".into(), ..c.clone() }).await.unwrap();
        assert_eq!(s.list_versions("note", &a.id).await.unwrap()[0].reason, "big-change");
        // Another window, with the note as it was before `d`: its text wins, the other is kept.
        let e = s.save_note_by(Note { body: "dall'altra finestra".into(), ..c.clone() }, By::Window("main-2")).await.unwrap();
        assert!(e.conflict);
        assert_eq!(s.get_note(&a.id).await.unwrap().unwrap().body, "dall'altra finestra");
        assert!(!s.get_note(&a.id).await.unwrap().unwrap().conflict);
        // Same text with an old base: nothing lost, no conflict.
        let f = s.save_note(Note { pinned: true, ..Note { body: e.body.clone(), ..d.clone() } }).await.unwrap();
        assert!(!f.conflict);
        // The Assistente on an old base: an error, it reads again.
        let err = s.save_note_by(Note { body: "x".into(), ..d.clone() }, By::Assistant).await.unwrap_err();
        assert!(err.is::<Changed>());
        let g = s.save_note_by(Note { body: append(&f.body, "- [ ] nuovo"), ..f.clone() }, By::Assistant).await.unwrap();
        assert_eq!(s.list_versions("note", &a.id).await.unwrap()[0].reason, "assistant");
        // Restore the emptied one's previous text: the current one is kept first.
        let big = s.list_versions("note", &a.id).await.unwrap().into_iter().find(|v| v.reason == "big-change").unwrap();
        let r = s.restore_note_version(big.id).await.unwrap();
        assert_eq!(r.body, "uno due tre quattro cinque sei");
        let l = s.list_versions("note", &a.id).await.unwrap();
        assert_eq!(l[0].reason, "restore");
        assert_eq!(s.get_version(l[0].id).await.unwrap().unwrap().1, g.body);
        // Deleted: in the trash, and back as it was.
        s.delete_note(&a.id).await.unwrap();
        assert!(s.get_note(&a.id).await.unwrap().is_none());
        let t = s.trash("note").await.unwrap();
        assert_eq!(t.len(), 1);
        let back = s.restore_note_version(t[0].id).await.unwrap();
        assert_eq!((back.id.as_str(), back.title.as_str(), back.body.as_str(), back.pinned), (a.id.as_str(), "Diario", r.body.as_str(), true));
        assert_eq!(back.created_at, a.created_at);
        assert!(s.trash("note").await.unwrap().is_empty());
    }

    #[test]
    fn append_keeps_the_text() {
        assert_eq!(append("# A\n- [ ] uno\n\n", "- [ ] due"), "# A\n- [ ] uno\n\n- [ ] due");
        assert_eq!(append("", "x"), "x");
        assert_eq!(append("x", "  "), "x");
    }

    #[test]
    fn local_times_without_offset() {
        let t = chrono::NaiveDate::from_ymd_opt(2026, 11, 21).unwrap().and_hms_opt(9, 0, 0).unwrap().and_local_timezone(chrono::Local).earliest().unwrap();
        let want = t.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true);
        assert_eq!(norm_time("2026-11-21T09:00").unwrap(), want);
        assert_eq!(norm_time("2026-11-21 09:00:00").unwrap(), want);
        assert_eq!(local_time(&want), "21/11/2026 09:00");
        assert!(norm_time("domani alle 9").is_err());
    }

    #[test]
    fn tasks_counted() {
        assert_eq!(task_count("- [ ] a\n- [x] b\n  * [X] c\n-  [ ] d\n- [] no\ntesto [ ]"), (2, 4));
    }
}
