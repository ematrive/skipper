//! Earlier versions of the boxes of the personal dashboards and the boxes removed lately, so that
//! a change of the chat («Annulla l'ultima modifica della chat») or a removal can be undone.
//! Kept in the settings: at most `MAX_VERSIONS` per box and `MAX_REMOVED` boxes in all. The view
//! options changed from the interface (zebra, filters, sort) are not versions: too frequent.
use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::servers::{self, SavedCall};
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::store::Store;

const VERSIONS: &str = "box_versions";
const REMOVED: &str = "boxes_removed";
const MAX_VERSIONS: usize = 10;
const MAX_REMOVED: usize = 30;

/// A box as it was: when (ms), who changed or removed it («chat», «utente»), what changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub at: i64,
    pub by: String,
    #[serde(default)]
    pub note: String,
    pub call: SavedCall,
}

async fn versions(store: &Store) -> BTreeMap<String, Vec<Version>> {
    store.get_setting(VERSIONS).await.ok().flatten().unwrap_or_default()
}

async fn removed_all(store: &Store) -> Vec<Version> {
    store.get_setting(REMOVED).await.ok().flatten().unwrap_or_default()
}

/// A time after every version kept, so two changes in the same millisecond stay apart.
fn stamp(after: Option<i64>) -> i64 {
    let now = chrono::Utc::now().timestamp_millis();
    after.map_or(now, |a| now.max(a + 1))
}

/// Keeps `old` (the box before a change) as the newest version.
pub async fn remember(store: &Store, old: &SavedCall, by: &str, note: &str) -> Result<()> {
    let mut all = versions(store).await;
    let list = all.entry(old.id.clone()).or_default();
    let at = stamp(list.first().map(|v| v.at));
    list.insert(0, Version { at, by: by.into(), note: note.into(), call: old.clone() });
    list.truncate(MAX_VERSIONS);
    store.set_setting(VERSIONS, Some(&all)).await
}

/// The versions of a box, newest first.
pub async fn list(store: &Store, id: &str) -> Vec<Version> {
    versions(store).await.remove(id).unwrap_or_default()
}

/// Puts back the version `at` of a box; the box as it is now becomes the newest version, so the
/// restore can be undone the same way.
pub async fn restore(store: &Store, id: &str, at: i64) -> Result<Vec<SavedCall>> {
    let cur = servers::saved_list(store).await.into_iter().find(|c| c.id == id).ok_or_else(|| anyhow!("il box non c'è più: si ripristina da «Box tolti di recente»"))?;
    let board = cur.board.clone();
    let mut all = versions(store).await;
    let list = all.entry(id.to_string()).or_default();
    let i = list.iter().position(|v| v.at == at).ok_or_else(|| anyhow!("versione non trovata"))?;
    let v = list.remove(i);
    let stamp_at = stamp(list.first().map(|x| x.at).max(Some(v.at)));
    list.insert(0, Version { at: stamp_at, by: "utente".into(), note: "prima del ripristino".into(), call: cur });
    list.truncate(MAX_VERSIONS);
    store.set_setting(VERSIONS, Some(&all)).await?;
    // On the dashboard it is on now: a version never moves it back.
    servers::saved_save(store, SavedCall { board, ..v.call }).await
}

/// Keeps a box being removed among the boxes removed lately (personal dashboards only).
pub async fn removed(store: &Store, old: &SavedCall, by: &str) -> Result<()> {
    if old.board.is_empty() {
        return Ok(());
    }
    let mut all = removed_all(store).await;
    all.retain(|v| v.call.id != old.id);
    let at = stamp(all.first().map(|v| v.at));
    all.insert(0, Version { at, by: by.into(), note: String::new(), call: old.clone() });
    all.truncate(MAX_REMOVED);
    store.set_setting(REMOVED, Some(&all)).await
}

/// The boxes removed lately from a dashboard, newest first.
pub async fn removed_list(store: &Store, board: &str) -> Vec<Version> {
    removed_all(store).await.into_iter().filter(|v| v.call.board == board).collect()
}

/// Puts back a removed box, at the end of its dashboard (if the dashboard is still there).
pub async fn restore_removed(store: &Store, id: &str) -> Result<Vec<SavedCall>> {
    let mut all = removed_all(store).await;
    let i = all.iter().position(|v| v.call.id == id).ok_or_else(|| anyhow!("box non trovato tra quelli tolti"))?;
    let v = all.remove(i);
    if !super::boards::list(store).await.iter().any(|b| b.id == v.call.board) {
        anyhow::bail!("la dashboard di questo box non c'è più");
    }
    let saved = servers::saved_save(store, v.call).await?;
    store.set_setting(REMOVED, Some(&all)).await?;
    Ok(saved)
}

/// A box of a server's page removed: its versions go (they could not be restored).
pub async fn forget_box(store: &Store, id: &str) -> Result<()> {
    let mut v = versions(store).await;
    if v.remove(id).is_some() {
        store.set_setting(VERSIONS, Some(&v)).await?;
    }
    Ok(())
}

/// A dashboard deleted: the versions of its boxes and its removed boxes go too.
pub async fn forget_board(store: &Store, board: &str, boxes: &[String]) -> Result<()> {
    let mut v = versions(store).await;
    v.retain(|k, _| !boxes.contains(k));
    store.set_setting(VERSIONS, Some(&v)).await?;
    let mut r = removed_all(store).await;
    r.retain(|x| x.call.board != board);
    store.set_setting(REMOVED, Some(&r)).await
}

/// What a change of the chat touched, for the list of versions.
pub fn note_of(args: &serde_json::Value) -> String {
    let parts: Vec<&str> = [
        (&["calls", "transform", "render"][..], "ricetta"),
        (&["title"], "titolo"),
        (&["table"], "tabella"),
        (&["w", "h"], "dimensioni"),
        (&["alert"], "avviso"),
        (&["actions"], "azioni"),
        (&["refresh_min"], "aggiornamento"),
    ]
    .iter()
    .filter(|(keys, _)| keys.iter().any(|k| args.get(*k).is_some()))
    .map(|(_, n)| *n)
    .collect();
    parts.join(", ")
}

#[tauri::command]
pub async fn box_versions(state: State<'_, AppState>, id: String) -> CmdResult<Vec<Version>> {
    Ok(list(&state.store, &id).await)
}

#[tauri::command]
pub async fn box_restore(state: State<'_, AppState>, id: String, at: i64) -> CmdResult<Vec<SavedCall>> {
    Ok(restore(&state.store, &id, at).await?)
}

#[tauri::command]
pub async fn board_removed(state: State<'_, AppState>, board: String) -> CmdResult<Vec<Version>> {
    Ok(removed_list(&state.store, &board).await)
}

#[tauri::command]
pub async fn box_restore_removed(state: State<'_, AppState>, id: String) -> CmdResult<Vec<SavedCall>> {
    Ok(restore_removed(&state.store, &id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn store() -> Store {
        let dir = std::env::temp_dir().join(format!("connector-box-versions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(&dir.join("t.db")).await.unwrap()
    }

    fn a_box(board: &str, title: &str) -> SavedCall {
        serde_json::from_value(json!({ "id": "", "board": board, "title": title, "tool": "worklog_hours", "recipe": { "calls": [{ "server": "skipper", "tool": "worklog_hours" }], "transform": "", "render": "kpi" } })).unwrap()
    }

    #[tokio::test]
    async fn versions_and_removed_boxes() {
        let st = store().await;
        let b = super::super::boards::create(&st, "Prova").await.unwrap();
        let first = servers::saved_save(&st, a_box(&b.id, "Ore")).await.unwrap().remove(0);
        // The chat changes the title: the old box is a version; restored, and the restore undone.
        remember(&st, &first, "chat", "titolo").await.unwrap();
        servers::saved_save(&st, SavedCall { title: "Ore di oggi".into(), ..first.clone() }).await.unwrap();
        let v = list(&st, &first.id).await;
        assert_eq!((v.len(), v[0].by.as_str(), v[0].note.as_str(), v[0].call.title.as_str()), (1, "chat", "titolo", "Ore"));
        let now = restore(&st, &first.id, v[0].at).await.unwrap();
        assert_eq!(now[0].title, "Ore");
        let v = list(&st, &first.id).await;
        assert_eq!((v.len(), v[0].call.title.as_str(), v[0].note.as_str()), (1, "Ore di oggi", "prima del ripristino"));
        restore(&st, &first.id, v[0].at).await.unwrap();
        assert_eq!(servers::saved_list(&st).await[0].title, "Ore di oggi");
        // At most 10 versions, newest first.
        for i in 0..12 {
            remember(&st, &SavedCall { title: format!("v{i}"), ..first.clone() }, "chat", "").await.unwrap();
        }
        let v = list(&st, &first.id).await;
        assert_eq!((v.len(), v[0].call.title.as_str()), (10, "v11"));
        assert!(v.windows(2).all(|w| w[0].at > w[1].at));
        // Removed and put back, with the same id.
        let cur = servers::saved_list(&st).await.remove(0);
        removed(&st, &cur, "utente").await.unwrap();
        servers::saved_delete(&st, &cur.id).await.unwrap();
        assert_eq!(removed_list(&st, &b.id).await.len(), 1);
        assert!(restore(&st, &cur.id, 0).await.is_err(), "a removed box has no current version");
        let back = restore_removed(&st, &cur.id).await.unwrap();
        assert_eq!((back.len(), back[0].id.as_str()), (1, cur.id.as_str()));
        assert!(removed_list(&st, &b.id).await.is_empty());
        // Boxes of a server's page are not kept; at most 30 removed.
        removed(&st, &a_box("", "pagina"), "utente").await.unwrap();
        for i in 0..32 {
            removed(&st, &SavedCall { id: format!("x{i}"), ..a_box(&b.id, "t") }, "chat").await.unwrap();
        }
        assert_eq!(removed_list(&st, &b.id).await.len(), 30);
        // The dashboard deleted: all of it goes.
        forget_board(&st, &b.id, std::slice::from_ref(&cur.id)).await.unwrap();
        assert!(removed_list(&st, &b.id).await.is_empty() && list(&st, &cur.id).await.is_empty());
        assert_eq!(note_of(&json!({ "transform": "x", "table": {} })), "ricetta, tabella");
    }
}
