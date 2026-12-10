//! The raw activity of Claude Code: its sessions (`~/.claude/projects/<dir>/<id>.jsonl`, with the
//! sub-agents under `<id>/subagents/`), reduced to folder, branch, title, last prompt and the
//! minutes with a message. On a server a python3 script does the reading (the files are large:
//! only the summary travels); on this Mac the same reading in Rust (macOS may have no python3).
//! The sessions of Skipper's own chat (`assistente-…` folders in its cache) are left out.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Session {
    pub id: String,
    pub cwd: String,
    pub branch: String,
    pub title: String,
    /// The last prompt typed, cut (helps to recognize the task).
    pub prompt: String,
    /// Epoch minutes with at least one message, sorted.
    pub minutes: Vec<i64>,
}

const PROMPT_MAX: usize = 200;

/// Skipper's own chat, and Claude Code's temporary folders (scratchpads of sub-agents).
fn skipped(cwd: &str) -> bool {
    (cwd.contains("/assistente-") && (cwd.contains("/connector/") || cwd.contains("/skipper/"))) || (cwd.contains("/claude-") && cwd.contains("/scratchpad"))
}

/// Builds the sessions from lines of jsonl files, keeping the minutes in `[since, until)` (epoch seconds).
#[derive(Default)]
pub struct Reader {
    sessions: BTreeMap<String, (Session, BTreeSet<i64>)>,
}

impl Reader {
    pub fn line(&mut self, line: &str, fallback_id: &str, since: i64, until: i64) {
        // Most lines (tool output, file snapshots) are skipped without parsing them.
        if !(line.contains("\"timestamp\"") || line.contains("\"ai-title\"") || line.contains("\"last-prompt\"")) {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
        let id = if s("sessionId").is_empty() { fallback_id.to_string() } else { s("sessionId").to_string() };
        let (sess, mins) = self.sessions.entry(id.clone()).or_insert_with(|| (Session { id, ..Default::default() }, BTreeSet::new()));
        match s("type") {
            "ai-title" if !s("aiTitle").is_empty() => sess.title = s("aiTitle").to_string(),
            "last-prompt" if !s("lastPrompt").is_empty() => sess.prompt = s("lastPrompt").chars().take(PROMPT_MAX).collect(),
            "user" | "assistant" => {
                if !s("cwd").is_empty() && sess.cwd.is_empty() {
                    sess.cwd = s("cwd").to_string();
                }
                if !s("gitBranch").is_empty() {
                    sess.branch = s("gitBranch").to_string();
                }
                if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s("timestamp")) {
                    let t = t.timestamp();
                    if t >= since && t < until {
                        mins.insert(t.div_euclid(60));
                    }
                }
            }
            _ => {}
        }
    }

    pub fn finish(self) -> Vec<Session> {
        self.sessions
            .into_values()
            .filter(|(s, m)| !m.is_empty() && !s.cwd.is_empty() && !skipped(&s.cwd))
            .map(|(mut s, m)| {
                s.minutes = m.into_iter().collect();
                s
            })
            .collect()
    }
}

fn jsonl_files(dir: &Path, since: i64, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            jsonl_files(&p, since, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            if mtime >= since {
                out.push(p);
            }
        }
    }
}

/// The sessions on this Mac (or any folder with Claude Code's layout).
pub fn local_in(root: &Path, since: i64, until: i64) -> Vec<Session> {
    use std::io::BufRead;
    let mut files = vec![];
    jsonl_files(root, since, &mut files);
    let mut r = Reader::default();
    for f in files {
        let fallback = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let Ok(file) = std::fs::File::open(&f) else { continue };
        for line in std::io::BufReader::new(file).split(b'\n').map_while(Result::ok) {
            r.line(&String::from_utf8_lossy(&line), &fallback, since, until);
        }
    }
    r.finish()
}

pub async fn local(since: i64, until: i64) -> Result<Vec<Session>> {
    let root = dirs::home_dir().context("cartella home non trovata")?.join(".claude/projects");
    Ok(tokio::task::spawn_blocking(move || local_in(&root, since, until)).await?)
}

/// The same reading as `Reader`, for a server: prints the sessions as JSON.
pub const SCRIPT: &str = r#"
import json, os, sys
from datetime import datetime
since, until = int(sys.argv[1]), int(sys.argv[2])
root = os.path.expanduser(sys.argv[3] if len(sys.argv) > 3 else '~/.claude/projects')
S = {}
for d, _, files in os.walk(root):
    for f in files:
        if not f.endswith('.jsonl'):
            continue
        p = os.path.join(d, f)
        try:
            if os.path.getmtime(p) < since:
                continue
            fh = open(p, encoding='utf-8', errors='replace')
        except OSError:
            continue
        with fh:
            for line in fh:
                if '"timestamp"' not in line and '"ai-title"' not in line and '"last-prompt"' not in line:
                    continue
                try:
                    v = json.loads(line)
                except ValueError:
                    continue
                if not isinstance(v, dict):
                    continue
                g = lambda k: v.get(k) if isinstance(v.get(k), str) else ''
                sid = g('sessionId') or f[:-6]
                s = S.setdefault(sid, {'id': sid, 'cwd': '', 'branch': '', 'title': '', 'prompt': '', 'm': set()})
                t = g('type')
                if t == 'ai-title' and g('aiTitle'):
                    s['title'] = g('aiTitle')
                elif t == 'last-prompt' and g('lastPrompt'):
                    s['prompt'] = g('lastPrompt')[:200]
                elif t in ('user', 'assistant'):
                    if g('cwd') and not s['cwd']:
                        s['cwd'] = g('cwd')
                    if g('gitBranch'):
                        s['branch'] = g('gitBranch')
                    try:
                        ts = int(datetime.fromisoformat(g('timestamp').replace('Z', '+00:00')).timestamp())
                    except ValueError:
                        continue
                    if since <= ts < until:
                        s['m'].add(ts // 60)
out = []
for s in S.values():
    c = s['cwd']
    if not s['m'] or not c or ('/assistente-' in c and ('/connector/' in c or '/skipper/' in c)) or ('/claude-' in c and '/scratchpad' in c):
        continue
    out.append({'id': s['id'], 'cwd': c, 'branch': s['branch'], 'title': s['title'], 'prompt': s['prompt'], 'minutes': sorted(s['m'])})
out.sort(key=lambda s: s['id'])
json.dump(out, sys.stdout, ensure_ascii=False, separators=(',', ':'))
"#;

/// The sessions on a server, through its SSH session.
pub async fn remote(ssh: &crate::ssh::SshSession, since: i64, until: i64) -> Result<Vec<Session>> {
    let cmd = format!("command -v python3 >/dev/null || {{ echo 'python3 non trovato' >&2; exit 127; }}; python3 - {since} {until}");
    let out = ssh.exec_input(&cmd, Some(SCRIPT.as_bytes())).await?;
    if out.exit_code == Some(127) {
        bail!("sul server manca python3, che serve per leggere le sessioni di Claude Code");
    }
    if out.exit_code != Some(0) {
        bail!("lettura delle sessioni non riuscita: {}", out.stderr.trim().lines().last().unwrap_or("errore sconosciuto"));
    }
    serde_json::from_str(out.stdout.trim()).context("risposta del server non valida")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("connector-worklog-{}", uuid::Uuid::new_v4()));
        let p = root.join("-home-e-projects-shop");
        std::fs::create_dir_all(p.join("s1/subagents")).unwrap();
        let line = |t: &str, ts: &str| format!(r#"{{"type":"{t}","sessionId":"s1","cwd":"/home/e/projects/shop","gitBranch":"feat/x","timestamp":"{ts}","message":{{"content":"ciao"}}}}"#);
        let main = [
            line("user", "2026-11-23T08:00:10.000Z"),
            line("assistant", "2026-11-23T08:00:50.000Z"),
            r#"{"type":"attachment","timestamp":"2026-11-23T08:30:00.000Z"}"#.to_string(),
            r#"{"type":"ai-title","aiTitle":"Carrello lento","sessionId":"s1"}"#.to_string(),
            r#"{"type":"last-prompt","lastPrompt":"perché il carrello è lento?","sessionId":"s1"}"#.to_string(),
            "non json".to_string(),
            line("user", "2026-11-22T08:00:00.000Z"),
        ]
        .join("\n");
        std::fs::write(p.join("s1.jsonl"), main).unwrap();
        std::fs::write(p.join("s1/subagents/agent-a.jsonl"), line("assistant", "2026-11-23T08:05:00.000Z")).unwrap();
        // Skipper's own chat: left out.
        let chat = root.join("-x");
        std::fs::create_dir_all(&chat).unwrap();
        std::fs::write(chat.join("c.jsonl"), r#"{"type":"user","sessionId":"c","cwd":"/Users/e/Library/Caches/skipper/assistente-1","timestamp":"2026-11-23T08:00:00Z"}"#).unwrap();
        root
    }

    fn day() -> (i64, i64) {
        let s = chrono::DateTime::parse_from_rfc3339("2026-11-23T00:00:00Z").unwrap().timestamp();
        (s, s + 86400)
    }

    #[test]
    fn reads_sessions() {
        let root = fixture();
        let (since, until) = day();
        let s = local_in(&root, 0, until);
        // `since` 0 for the mtime of the fixture; the minutes are filtered by the range below.
        assert_eq!(s.len(), 1);
        let s = &local_in(&root, 0, until)[0];
        assert_eq!((s.cwd.as_str(), s.branch.as_str(), s.title.as_str()), ("/home/e/projects/shop", "feat/x", "Carrello lento"));
        assert!(s.prompt.contains("carrello"));
        let m0 = since / 60;
        let in_day: Vec<i64> = s.minutes.iter().filter(|m| **m >= m0).map(|m| m - m0).collect();
        assert_eq!(in_day, vec![480, 485], "08:00 (twice) and the sub-agent at 08:05");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The python script of the servers reads the same as the Rust reader.
    #[test]
    fn script_matches_reader() {
        if std::process::Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let root = fixture();
        let (since, until) = day();
        let out = std::process::Command::new("python3").args(["-c", SCRIPT, &since.to_string(), &until.to_string(), root.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let py: Vec<Session> = serde_json::from_slice(&out.stdout).unwrap();
        // The script filters files by mtime ≥ since: the fixture was just written, so it is in.
        let rs = local_in(&root, since, until);
        assert_eq!(py, rs);
        let _ = std::fs::remove_dir_all(root);
    }
}
