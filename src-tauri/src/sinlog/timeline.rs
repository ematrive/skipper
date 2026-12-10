//! «Timeline» of a server: what happened in a time window, from what Skipper already knows
//! (production log, brave mode and agents, monitor state changes, investigations, maintenance) plus
//! the application's git history read over SSH.
use anyhow::Result;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;

use crate::manager::AppState;
use crate::sinlog::health::Level;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    /// RFC 3339, UTC.
    pub at: String,
    /// change | brave | agent | maintenance | health | investigation | deploy
    pub kind: String,
    pub title: String,
    pub detail: String,
    /// ok | warn | bad (health events), or "bad" for failed actions.
    pub level: Option<String>,
    /// The resource it concerns, when not the server itself.
    pub resource: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub events: Vec<TimelineEvent>,
    /// What could not be read (git unreachable…), shown above the list.
    pub notes: Vec<String>,
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Any RFC 3339 / ISO timestamp as UTC with milliseconds (so that strings sort by time).
fn norm(at: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(at).ok().map(|d| iso(d.with_timezone(&Utc)))
}

pub fn kind_of(action: &str) -> &'static str {
    if action.starts_with("Brave") {
        "brave"
    } else if crate::mcp::is_ai_action(action) {
        "agent"
    } else if action.starts_with("Manutenzione") {
        "maintenance"
    } else {
        "change"
    }
}

fn level_word(l: Level) -> &'static str {
    match l {
        Level::Ok => "tornato a posto",
        Level::Warn => "attenzione",
        Level::Bad => "problemi",
    }
}

/// State changes of a series of (unix seconds, level) samples: the first sample counts only when not ok.
pub fn level_changes(samples: &[(i64, Level)]) -> Vec<(i64, Level)> {
    let mut out = vec![];
    let mut prev: Option<Level> = None;
    for (ts, l) in samples {
        if prev != Some(*l) && (prev.is_some() || *l != Level::Ok) {
            out.push((*ts, *l));
        }
        prev = Some(*l);
    }
    out
}

pub async fn build(state: &AppState, server_id: &str, from: DateTime<Utc>, to: DateTime<Utc>, with_git: bool) -> Result<Timeline> {
    let server = state.store.get_server(server_id).await?;
    let resources = state.store.resources_of(server_id).await?;
    let name_of = |id: &str| resources.iter().find(|r| r.id == id).map(|r| r.name.clone());
    let mut ids = vec![server_id.to_string()];
    ids.extend(resources.iter().map(|r| r.id.clone()));
    let mut t = Timeline::default();

    // Production log, brave mode, agents, maintenance.
    for e in state.store.prod_log_between(&ids, &iso(from), &iso(to), 2000).await? {
        let Some(at) = norm(&e.at) else { continue };
        let resource = name_of(&e.conn_id);
        let mut detail = e.detail.clone();
        if let Some(err) = &e.error {
            detail = format!("{detail}\nErrore: {err}").trim().to_string();
        }
        t.events.push(TimelineEvent { at, kind: kind_of(&e.action).into(), title: e.action.clone(), detail, level: e.error.as_ref().map(|_| "bad".into()), resource });
    }

    // Monitor: when the server and its resources changed state.
    for id in &ids {
        let samples = state.store.health_samples(id, from.timestamp()).await?;
        let series: Vec<(i64, Level)> = samples.iter().filter(|s| s.ts <= to.timestamp()).map(|s| (s.ts, Level::parse(&s.level))).collect();
        for (ts, l) in level_changes(&series) {
            let Some(at) = DateTime::from_timestamp(ts, 0) else { continue };
            let who = name_of(id).unwrap_or_else(|| "host".into());
            t.events.push(TimelineEvent { at: iso(at), kind: "health".into(), title: format!("Monitoraggio: {who} {}", level_word(l)), detail: String::new(), level: Some(l.as_str().into()), resource: name_of(id) });
        }
    }

    // Investigations: opened, and every step of their history.
    for inv in crate::mcp::investigate::list(state, Some(server_id)).await.unwrap_or_default() {
        let (f, tt) = (iso(from), iso(to));
        if let Some(at) = norm(&inv.created).filter(|a| *a >= f && *a <= tt) {
            t.events.push(TimelineEvent { at, kind: "investigation".into(), title: format!("Indagine aperta: {}", inv.title), detail: inv.sent_text.chars().take(400).collect(), level: None, resource: None });
        }
        for ev in &inv.events {
            if let Some(at) = norm(&ev.at).filter(|a| *a >= f && *a <= tt) {
                t.events.push(TimelineEvent { at, kind: "investigation".into(), title: format!("Indagine «{}»", inv.title), detail: ev.text.clone(), level: None, resource: None });
            }
        }
    }

    // The application's commits (deploys), when the server has SSH and an app folder.
    if with_git {
        let all = server.laravel_apps(&resources);
        let many = all.len() > 1;
        let apps: Vec<(Option<String>, String)> = all.into_iter().map(|a| (many.then_some(a.name), a.path)).collect();
        if server.ssh.is_some() && !apps.is_empty() {
            match state.ssh_target(server_id).await {
                Ok((_, target)) => match state.ssh.get(&target).await {
                    Ok(ssh) => {
                        for (who, path) in apps {
                            let q = crate::drivers::dump::sh_quote;
                            let cmd = format!(
                                "git --no-pager -C {} log --no-color -n 300 --since={} --until={} --date=iso-strict --format='%h%x09%ad%x09%an%x09%s' 2>&1",
                                q(&path),
                                q(&from.to_rfc3339()),
                                q(&to.to_rfc3339())
                            );
                            match ssh.exec(&cmd).await {
                                Ok(o) if o.exit_code == Some(0) => {
                                    for line in o.stdout.lines() {
                                        let p: Vec<&str> = line.splitn(4, '\t').collect();
                                        if p.len() == 4
                                            && let Some(at) = norm(p[1])
                                        {
                                            t.events.push(TimelineEvent { at, kind: "deploy".into(), title: format!("Commit {}: {}", p[0], p[3]), detail: format!("{} · {path}", p[2]), level: None, resource: who.clone() });
                                        }
                                    }
                                }
                                Ok(o) if o.stdout.contains("not a git repository") => {}
                                Ok(o) => t.notes.push(format!("git in {path}: {}", o.stdout.lines().next().unwrap_or("errore"))),
                                Err(e) => t.notes.push(format!("git in {path}: {e:#}")),
                            }
                        }
                    }
                    Err(e) => t.notes.push(format!("commit non letti (SSH): {e:#}")),
                },
                Err(e) => t.notes.push(format!("commit non letti: {e:#}")),
            }
        }
    }

    t.events.sort_by(|a, b| b.at.cmp(&a.at));
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_and_kinds() {
        use Level::*;
        assert_eq!(level_changes(&[(1, Ok), (2, Ok), (3, Bad), (4, Bad), (5, Ok)]), vec![(3, Bad), (5, Ok)]);
        assert_eq!(level_changes(&[(1, Warn), (2, Warn)]), vec![(1, Warn)]);
        assert_eq!(kind_of("Brave claude: comando"), "brave");
        assert_eq!(kind_of("Agente opencode: propose_sql"), "agent");
        assert_eq!(kind_of("Assistente (chat): propose_sql"), "agent");
        assert_eq!(kind_of("SQL"), "change");
        assert_eq!(norm("2026-11-09T15:32:00+01:00").as_deref(), Some("2026-11-09T14:32:00.000Z"));
        assert_eq!(norm("2026-11-09T14:32:00.120Z").as_deref(), Some("2026-11-09T14:32:00.120Z"));
    }
}
