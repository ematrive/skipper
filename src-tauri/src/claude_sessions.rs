//! Claude Code sessions on this Mac, seen through the hooks of the `skipper` plugin
//! (`mcp/plugin.rs`): each event is a POST to `/hook` on the port of «Accesso da Claude Code»
//! (`mcp::handle`) and updates an in-memory map `session_id → Session`. No conversation content:
//! folder, branch, title, state and the last message, shortened and masked. Every change goes to
//! the page as the `claude-sessions` event.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use serde_json::{json, Value};

/// A session without events for this long is gone (terminal closed without SessionEnd).
const STALE_MS: i64 = 12 * 3600 * 1000;
const TITLE_MAX: usize = 80;
const MESSAGE_MAX: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Just opened, no request yet.
    Ready,
    /// Working on a request.
    Working,
    /// Waiting for a permission (or a choice of the user).
    Permission,
    /// Done, waiting for the next request.
    Waiting,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub cwd: String,
    /// Last folder of `cwd`.
    pub project: String,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub state: State,
    /// Since when it is in this state (ms since the epoch).
    pub since: i64,
    pub last_event: i64,
    /// Last message of Claude or of the notification, shortened and masked.
    pub message: Option<String>,
    /// The process that ran the hook and its ancestors (to find the terminal tab).
    pub pids: Vec<u32>,
    /// The tmux session it runs in (its name), if any.
    pub tmux: Option<String>,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

fn short(s: &str, max: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let masked = crate::redact::redact_secrets(&one).into_owned();
    if masked.chars().count() <= max {
        return masked;
    }
    let mut out: String = masked.chars().take(max - 1).collect();
    out.push('…');
    out
}

fn project_of(cwd: &str) -> String {
    cwd.trim_end_matches('/').rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(cwd).to_string()
}

/// The git branch of `dir` from `.git/HEAD` (worktrees too), without running git.
pub fn branch_of(dir: &str) -> Option<String> {
    let mut d = std::path::PathBuf::from(dir);
    for _ in 0..40 {
        let g = d.join(".git");
        let head = if g.is_dir() {
            std::fs::read_to_string(g.join("HEAD")).ok()
        } else if g.is_file() {
            let link = std::fs::read_to_string(&g).ok()?;
            let gitdir = link.trim().strip_prefix("gitdir:")?.trim().to_string();
            let p = if std::path::Path::new(&gitdir).is_absolute() { std::path::PathBuf::from(gitdir) } else { d.join(gitdir) };
            std::fs::read_to_string(p.join("HEAD")).ok()
        } else {
            None
        };
        if let Some(h) = head {
            let h = h.trim();
            return Some(match h.strip_prefix("ref: refs/heads/") {
                Some(b) => b.to_string(),
                None => h.chars().take(7).collect(),
            });
        }
        if !d.pop() {
            break;
        }
    }
    None
}

/// What an event changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    /// A new session (branch and process chain still to read).
    New,
    Updated,
    Removed,
}

/// Applies a hook event to the map. Pure: the clock comes from outside.
pub fn apply(map: &mut HashMap<String, Session>, ev: &Value, now: i64) -> Change {
    let Some(id) = ev["session_id"].as_str().filter(|s| !s.is_empty()) else { return Change::None };
    let name = ev["hook_event_name"].as_str().unwrap_or("");
    map.retain(|k, s| k == id || now - s.last_event < STALE_MS);
    if name == "SessionEnd" {
        return if map.remove(id).is_some() { Change::Removed } else { Change::None };
    }
    let cwd = ev["cwd"].as_str().unwrap_or("").to_string();
    let mut change = Change::Updated;
    let s = map.entry(id.to_string()).or_insert_with(|| {
        change = Change::New;
        Session { id: id.to_string(), project: project_of(&cwd), cwd: cwd.clone(), branch: None, title: None, state: State::Ready, since: now, last_event: now, message: None, pids: vec![], tmux: None }
    });
    s.last_event = now;
    if !cwd.is_empty() && s.cwd != cwd && change != Change::New {
        s.cwd = cwd.clone();
        s.project = project_of(&cwd);
    }
    if let Some(t) = ev["session_title"].as_str().filter(|t| !t.trim().is_empty()) {
        s.title = Some(short(t, TITLE_MAX));
    }
    let next = match name {
        "SessionStart" => Some(State::Ready),
        "UserPromptSubmit" => {
            if s.title.is_none()
                && let Some(p) = ev["prompt"].as_str().filter(|p| !p.trim().is_empty()) {
                    s.title = Some(short(p, TITLE_MAX));
                }
            s.message = None;
            Some(State::Working)
        }
        "PreToolUse" | "PostToolUse" => Some(State::Working),
        "Notification" => {
            let kind = ev["notification_type"].as_str().unwrap_or("");
            let state = match kind {
                "permission_prompt" | "elicitation_dialog" => Some(State::Permission),
                "idle_prompt" => Some(State::Waiting),
                _ => None,
            };
            if state.is_some()
                && let Some(m) = ev["message"].as_str().filter(|m| !m.trim().is_empty()) {
                    s.message = Some(short(m, MESSAGE_MAX));
                }
            state
        }
        "Stop" => {
            if let Some(m) = ev["last_assistant_message"].as_str().filter(|m| !m.trim().is_empty()) {
                s.message = Some(short(m, MESSAGE_MAX));
            }
            Some(State::Waiting)
        }
        _ => None,
    };
    if let Some(st) = next
        && st != s.state {
            s.state = st;
            s.since = now;
        }
    change
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The process and its ancestors (up to init), to find the shell of the tab.
fn ancestors(pid: u32) -> Vec<u32> {
    let mut out = vec![pid];
    let mut cur = pid;
    for _ in 0..30 {
        let Ok(o) = std::process::Command::new("ps").args(["-o", "ppid=", "-p", &cur.to_string()]).env("LC_ALL", "C").output() else { break };
        let Ok(p) = String::from_utf8_lossy(&o.stdout).trim().parse::<u32>() else { break };
        if p <= 1 || out.contains(&p) {
            break;
        }
        out.push(p);
        cur = p;
    }
    out
}

fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 sends nothing, it only checks that the process exists.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Drops the sessions gone: a closed terminal sends no SessionEnd, but the Claude Code process
/// (first of the chain) is no longer there.
fn prune(map: &mut HashMap<String, Session>) {
    let now = now_ms();
    map.retain(|_, s| now - s.last_event < STALE_MS && s.pids.first().is_none_or(|p| alive(*p)));
}

/// The sessions still alive, most recent first.
pub fn list() -> Vec<Session> {
    let mut map = SESSIONS.lock().unwrap();
    prune(&mut map);
    let mut v: Vec<Session> = map.values().cloned().collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.last_event));
    v
}

/// How many sessions wait for the user's permission.
pub fn waiting_permission() -> usize {
    let mut map = SESSIONS.lock().unwrap();
    prune(&mut map);
    map.values().filter(|s| s.state == State::Permission).count()
}

fn emit(app: &Option<tauri::AppHandle>) {
    if let Some(app) = app {
        let _ = tauri::Emitter::emit(app, "claude-sessions", list());
    }
}

/// An event from the hook. `pid` is the parent of the script (Claude Code), `tmux` the name of its tmux session.
/// Answers with the output for Claude Code: `{}` means no decision.
pub async fn hook<H: crate::mcp::Host>(host: &H, ev: Value, pid: Option<u32>, tmux: Option<String>) -> Value {
    let app = host.app_handle();
    let name = ev["hook_event_name"].as_str().unwrap_or("").to_string();
    let id = ev["session_id"].as_str().unwrap_or("").to_string();
    let (change, before) = {
        let mut map = SESSIONS.lock().unwrap();
        let before = map.get(&id).map(|s| s.state);
        (apply(&mut map, &ev, now_ms()), before)
    };
    log::debug!("hook di Claude Code: {name} ({change:?})");
    if change == Change::New {
        let cwd = ev["cwd"].as_str().unwrap_or("").to_string();
        let (branch, pids) = tokio::task::spawn_blocking(move || (branch_of(&cwd), pid.map(ancestors).unwrap_or_default())).await.unwrap_or_default();
        if let Some(s) = SESSIONS.lock().unwrap().get_mut(&id) {
            s.branch = branch;
            s.pids = pids;
            s.tmux = tmux.filter(|t| !t.is_empty());
        }
    }
    let after = SESSIONS.lock().unwrap().get(&id).map(|s| s.state);
    if change != Change::None && (change != Change::Updated || before != after || name == "Stop" || name == "SessionStart") {
        emit(&app);
        if before == Some(State::Permission) || after == Some(State::Permission) {
            crate::menubar::wake();
        }
    }
    if name == "PreToolUse" && ev["tool_name"] == "Bash"
        && let Some(command) = ev["tool_input"]["command"].as_str() {
            return guard(host, &app, &id, command, ev["cwd"].as_str().unwrap_or("")).await;
        }
    json!({})
}

/// The production check of a Bash command; while it waits for the user the session shows as
/// waiting for a permission.
async fn guard<H: crate::mcp::Host>(host: &H, app: &Option<tauri::AppHandle>, id: &str, command: &str, cwd: &str) -> Value {
    let set = |st: State| {
        let changed = SESSIONS.lock().unwrap().get_mut(id).is_some_and(|s| {
            let c = s.state != st;
            if c {
                s.state = st;
                s.since = now_ms();
            }
            c
        });
        if changed {
            emit(app);
            crate::menubar::wake();
        }
    };
    let Some(server) = crate::mcp::prodguard::find(host, command).await else { return json!({}) };
    set(State::Permission);
    let out = crate::mcp::prodguard::ask(host, &server, command, cwd).await;
    set(State::Working);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(name: &str, extra: Value) -> Value {
        let mut v = json!({"session_id": "s1", "cwd": "/Users/x/projects/skipper", "hook_event_name": name});
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    }

    #[test]
    fn states_follow_the_events() {
        let mut m = HashMap::new();
        assert_eq!(apply(&mut m, &ev("SessionStart", json!({})), 1), Change::New);
        assert_eq!(m["s1"].state, State::Ready);
        assert_eq!(m["s1"].project, "skipper");
        apply(&mut m, &ev("UserPromptSubmit", json!({"prompt": "sistema i   test\n del login"})), 2);
        assert_eq!(m["s1"].state, State::Working);
        assert_eq!(m["s1"].title.as_deref(), Some("sistema i test del login"));
        apply(&mut m, &ev("Notification", json!({"notification_type": "permission_prompt", "message": "Claude needs your permission to use Bash"})), 3);
        assert_eq!(m["s1"].state, State::Permission);
        assert_eq!(m["s1"].since, 3);
        apply(&mut m, &ev("PostToolUse", json!({})), 4);
        assert_eq!(m["s1"].state, State::Working);
        apply(&mut m, &ev("PostToolUse", json!({})), 5);
        assert_eq!(m["s1"].since, 4, "same state: since does not move");
        apply(&mut m, &ev("Stop", json!({"last_assistant_message": "Fatto."})), 6);
        assert_eq!(m["s1"].state, State::Waiting);
        assert_eq!(m["s1"].message.as_deref(), Some("Fatto."));
        // A notification of another kind does not change the state.
        apply(&mut m, &ev("Notification", json!({"notification_type": "auth_success"})), 7);
        assert_eq!(m["s1"].state, State::Waiting);
        assert_eq!(apply(&mut m, &ev("SessionEnd", json!({})), 8), Change::Removed);
        assert!(m.is_empty());
    }

    #[test]
    fn title_from_session_title_wins_and_stale_sessions_go() {
        let mut m = HashMap::new();
        apply(&mut m, &ev("SessionStart", json!({"session_title": "Correzione dei test"})), 1);
        apply(&mut m, &ev("UserPromptSubmit", json!({"prompt": "altro"})), 2);
        assert_eq!(m["s1"].title.as_deref(), Some("Correzione dei test"));
        let other = json!({"session_id": "s2", "cwd": "/tmp", "hook_event_name": "SessionStart"});
        apply(&mut m, &other, 2 + STALE_MS);
        assert!(!m.contains_key("s1"));
        assert!(m.contains_key("s2"));
        // Without session_id nothing happens.
        assert_eq!(apply(&mut m, &json!({"hook_event_name": "Stop"}), 3), Change::None);
    }

    #[test]
    fn long_text_is_cut() {
        let s = short(&"a".repeat(300), 10);
        assert_eq!(s.chars().count(), 10);
        assert!(s.ends_with('…'));
    }

    #[test]
    fn branch_from_git_head() {
        let d = std::env::temp_dir().join(format!("skipper-branch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::create_dir_all(d.join("src/a")).unwrap();
        std::fs::write(d.join(".git/HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        assert_eq!(branch_of(d.join("src/a").to_str().unwrap()).as_deref(), Some("feature/x"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
