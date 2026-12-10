//! «Ore lavorate»: the hours of each day and project, from the activity of Claude Code on the
//! servers chosen and on this Mac (`collect`, `compute`), offered as MCP tools (`tool`) to the
//! Claude Code of this Mac and to the Assistente's chat, which match the tasks and register them
//! on the user's task tracker; what was registered and the task of each project are kept here.
//! Settings in Impostazioni → Assistente → Ore lavorate.
pub mod collect;
pub mod compute;
pub mod reminder;
pub mod tool;

use std::collections::BTreeMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

const SETTING: &str = "worklog";
const DONE: &str = "worklog_done";
/// The source «this Mac» in `sources`.
pub const LOCAL: &str = "local";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schedule: compute::Schedule,
    /// Server ids, and `local` for this Mac.
    pub sources: Vec<String>,
    /// `cwd#branch` (or `cwd`) → task chosen before.
    pub mappings: BTreeMap<String, TaskRef>,
    /// Projects never counted (personal ones): a folder name (any folder of the path) or a full path.
    pub excluded: Vec<String>,
    /// «Riepilogo a fine giornata»: a notification after the last working slot (see `reminder`).
    pub reminder: bool,
}

/// Whether `cwd` is one of the `excluded` projects: a name matches any folder of the path, ignoring
/// case («progetto-x» → `/Users/e/projects/progetto-x/web`); with a `/` it is a path and its subfolders.
pub fn excluded(list: &[String], cwd: &str) -> bool {
    let cwd = cwd.trim_end_matches('/');
    list.iter().map(|e| e.trim().trim_end_matches('/')).filter(|e| !e.is_empty()).any(|e| {
        if e.contains('/') {
            cwd == e || cwd.starts_with(&format!("{e}/"))
        } else {
            cwd.split('/').any(|seg| seg.eq_ignore_ascii_case(e))
        }
    })
}

pub async fn settings(store: &crate::store::Store) -> Settings {
    let mut s = store.get_setting::<Settings>(SETTING).await.ok().flatten().unwrap_or_default();
    if s.sources.is_empty() {
        s.sources = vec![LOCAL.into()];
    }
    s
}

pub async fn save_settings(store: &crate::store::Store, s: &Settings) -> Result<()> {
    s.schedule.check()?;
    store.set_setting(SETTING, Some(s)).await
}

/// A row already registered (so it is not proposed again).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    pub date: String,
    pub key: String,
    pub task_id: String,
    pub task_name: String,
    pub minutes: i64,
    pub description: String,
    pub at: String,
}

pub async fn done_list(store: &crate::store::Store) -> Vec<Done> {
    store.get_setting::<Vec<Done>>(DONE).await.ok().flatten().unwrap_or_default()
}

/// Adds registered rows; keeps the last 180 days.
pub async fn done_add(store: &crate::store::Store, rows: Vec<Done>) -> Result<Vec<Done>> {
    let mut all = done_list(store).await;
    all.extend(rows);
    let limit = (chrono::Local::now() - chrono::Duration::days(180)).format("%Y-%m-%d").to_string();
    all.retain(|d| d.date >= limit);
    store.set_setting(DONE, Some(&all)).await?;
    Ok(all)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collected {
    pub days: Vec<compute::Day>,
    /// Sources that could not be read, with why.
    pub errors: Vec<String>,
    pub done: Vec<Done>,
}

/// Reads the sources and computes the days from `from` to `to` (YYYY-MM-DD, local time).
pub async fn collect(state: &crate::manager::AppState, from: &str, to: &str) -> Result<Collected> {
    use chrono::TimeZone;
    let s = settings(&state.store).await;
    let d0 = chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d")?;
    let d1 = chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d")?;
    if d1 < d0 || (d1 - d0).num_days() > 62 {
        anyhow::bail!("periodo non valido (al massimo due mesi)");
    }
    let local_ts = |d: chrono::NaiveDate| chrono::Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|t| t.timestamp()).unwrap_or(0);
    let (since, until) = (local_ts(d0), local_ts(d1 + chrono::Duration::days(1)));
    let mut errors = vec![];
    let mut all: Vec<(String, Vec<collect::Session>)> = vec![];
    for src in &s.sources {
        let read = async {
            if src == LOCAL {
                return Ok(("Mac".to_string(), collect::local(since, until).await?));
            }
            let server = state.store.get_server(src).await?;
            let (_, target) = state.ssh_target(src).await?;
            let ssh = tokio::time::timeout(std::time::Duration::from_secs(20), state.ssh.get(&target)).await.map_err(|_| anyhow::anyhow!("connessione SSH scaduta"))??;
            Ok::<_, anyhow::Error>((server.name.clone(), collect::remote(&ssh, since, until).await?))
        };
        match read.await {
            Ok((name, mut ss)) => {
                ss.retain(|x| !excluded(&s.excluded, &x.cwd));
                all.push((name, ss));
            }
            Err(e) => errors.push(format!("{}: {e:#}", if src == LOCAL { "questo Mac".to_string() } else { state.store.get_server(src).await.map(|s| s.name).unwrap_or_else(|_| src.clone()) })),
        }
    }
    let sourced: Vec<compute::Sourced> = all.iter().flat_map(|(name, ss)| ss.iter().map(move |s| compute::Sourced { source: name, session: s })).collect();
    let days = compute::days(&sourced, &s.schedule, |t| chrono::Local.timestamp_opt(t, 0).single().map(|d| d.naive_local()).unwrap_or_default());
    let done = done_list(&state.store).await.into_iter().filter(|d| d.date.as_str() >= from && d.date.as_str() <= to).collect();
    Ok(Collected { days, errors, done })
}

#[cfg(test)]
mod tests {
    #[test]
    fn excluded_projects() {
        let l = vec!["progetto-x".to_string(), " Blog ".into(), "/srv/www/muse/".into(), "".into()];
        assert!(super::excluded(&l, "/Users/e/projects/progetto-x"));
        assert!(super::excluded(&l, "/home/e/progetto-x/web/"));
        assert!(super::excluded(&l, "/Users/e/projects/blog"));
        assert!(super::excluded(&l, "/srv/www/muse"));
        assert!(super::excluded(&l, "/srv/www/muse/app"));
        assert!(!super::excluded(&l, "/srv/www/muse-sing"));
        assert!(!super::excluded(&l, "/Users/e/projects/progetto-xlia"));
        assert!(!super::excluded(&l, "/Users/e/projects/skipper"));
        assert!(!super::excluded(&[], "/x"));
    }
}
