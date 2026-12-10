//! Git in «File» and «Terminale»: state of the repository of a folder, diffs, history, branches,
//! stash, blame and the actions of the Git panel, on a server (SSH) or on this Mac.
//!
//! Reads run on their own (badge, polling) on customers' servers, so they must leave no trace:
//! `GIT_OPTIONAL_LOCKS=0` (status doesn't rewrite `.git/index`), low priority, a timeout. A repo
//! owned by another user is not read until the user allows it (its config could run commands as
//! the SSH user): only then `-c safe.directory=<top>` is passed.
//! Commands are built here from `GitAction`, never from strings of the frontend: `--` before
//! paths, branch and tag names validated, the commit message on stdin.
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::manager::AppState;
use crate::ssh::ExecOutput;
use crate::term::shell_quote;

/// Largest text shown in a diff or blame.
pub const MAX_TEXT: usize = 1024 * 1024;

const ENV: &str = "export GIT_OPTIONAL_LOCKS=0 LC_ALL=C GIT_PAGER=cat GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=true SSH_ASKPASS=true GIT_EDITOR=true GIT_MERGE_AUTOEDIT=no";
const LOW_PRIO: &str = "renice -n 10 $$ >/dev/null 2>&1; command -v ionice >/dev/null 2>&1 && ionice -c3 -p $$ >/dev/null 2>&1";
const SEP: &str = "__GIT_SEP_7f3a__";

/// Runs `sh -c script` on a connection (`local` = this Mac): stdout and stderr separate.
/// The command is wrapped in `timeout` where it exists, so it also ends on the server (dropping
/// the SSH channel doesn't kill it): the next poll never piles up on a stuck one.
pub async fn exec_on(state: &AppState, conn_id: &str, script: &str, input: Option<Vec<u8>>, secs: u64) -> Result<ExecOutput> {
    let cmd = with_timeout(script, secs);
    let out = if crate::localenv::is_local(conn_id) {
        let (stdout, stderr, code) = crate::localenv::run_full(&cmd, input, secs + 2).await?;
        ExecOutput { stdout, stderr, exit_code: code.map(|c| c as u32) }
    } else {
        let (_, target) = state.ssh_target_agent(conn_id).await?;
        let ssh = state.ssh.get(&target).await?;
        tokio::time::timeout(Duration::from_secs(secs + 2), ssh.exec_input_agent(&format!("sh -c {}", shell_quote(&cmd)), input.as_deref())).await.with_context(|| format!("git: nessuna risposta in {secs} s"))??
    };
    // 124: stopped by `timeout` (git never exits with it).
    if out.exit_code == Some(124) {
        bail!("git: nessuna risposta in {secs} s");
    }
    Ok(out)
}

pub fn with_timeout(script: &str, secs: u64) -> String {
    let q = shell_quote(script);
    format!("if command -v timeout >/dev/null 2>&1; then exec timeout {secs} sh -c {q}; else exec sh -c {q}; fi")
}

/// Beginning of every script: environment, `cd` into `dir`, `g` = git (with the trust for a repo of another user).
fn prelude(dir: &str, trusted: Option<&str>, low: bool) -> String {
    let safe = trusted.map(|t| format!("-c safe.directory={} ", shell_quote(t))).unwrap_or_default();
    format!("{ENV}; {}cd {} 2>/dev/null || {{ echo '__GIT_NODIR__'; exit 0; }}; g() {{ git {safe}\"$@\"; }}; ", if low { format!("{LOW_PRIO}; ") } else { String::new() }, shell_quote(dir))
}

// ---------- status ----------

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    pub path: String,
    /// Old name of a rename.
    pub orig: Option<String>,
    /// Index (staged) letter: M A D R C T, ' ' none, '?' untracked, 'U' conflict.
    pub x: String,
    /// Working tree letter.
    pub y: String,
    pub conflict: bool,
    pub untracked: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// "repo", "none" (not in a repository), "foreign" (owned by another user, not allowed yet),
    /// "nogit" (git missing), "nodir".
    pub kind: String,
    pub top: String,
    pub branch: Option<String>,
    /// Short commit of HEAD, None for a repository without commits.
    pub head: Option<String>,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<GitFile>,
    pub stashes: u32,
    /// Merge/rebase/cherry-pick in progress.
    pub operation: Option<String>,
    pub user_name: String,
    pub user_email: String,
    /// The user running git (SSH user) and the owner of the repository.
    pub ssh_user: String,
    pub owner: String,
    /// First remote ("origin").
    pub remote: Option<String>,
    /// Untracked files listed one by one (otherwise a new folder is one entry).
    pub untracked_all: bool,
}

pub fn status_script(dir: &str, trusted: Option<&str>, untracked_all: bool) -> String {
    let p = prelude(dir, trusted, true);
    let uf = if untracked_all { "all" } else { "normal" };
    format!(
        "{p}command -v git >/dev/null 2>&1 || {{ echo '__GIT_NOGIT__'; exit 0; }}; \
         id -un; echo {SEP}; \
         top=$(g rev-parse --show-toplevel 2>&1); \
         if [ $? -ne 0 ]; then case \"$top\" in *dubious*|*safe.directory*) echo '__GIT_FOREIGN__'; echo \"$top\"; echo {SEP}; \
           d=$(printf '%s' \"$top\" | sed -n \"s/.*repository at '\\(.*\\)'.*/\\1/p\" | head -1); [ -n \"$d\" ] || d=.; stat -c %U \"$d\" 2>/dev/null || stat -f %Su \"$d\" 2>/dev/null; exit 0;; esac; \
           echo '__GIT_NOREPO__'; exit 0; fi; \
         cd \"$top\" || exit 0; echo \"$top\"; echo {SEP}; \
         gd=$(g rev-parse --git-dir 2>/dev/null); \
         if [ -f \"$gd/MERGE_HEAD\" ]; then echo merge; elif [ -d \"$gd/rebase-merge\" ] || [ -d \"$gd/rebase-apply\" ]; then echo rebase; elif [ -f \"$gd/CHERRY_PICK_HEAD\" ]; then echo cherry-pick; elif [ -f \"$gd/REVERT_HEAD\" ]; then echo revert; fi; echo {SEP}; \
         g config user.name; echo {SEP}; g config user.email; echo {SEP}; \
         g stash list 2>/dev/null | wc -l; echo {SEP}; \
         stat -c %U . 2>/dev/null || stat -f %Su . 2>/dev/null; echo {SEP}; \
         g remote 2>/dev/null | head -1; echo {SEP}; \
         g status --porcelain=v2 -z --branch --untracked-files={uf}"
    )
}

pub fn parse_status(out: &str, untracked_all: bool) -> GitStatus {
    let mut s = GitStatus { untracked_all, ..Default::default() };
    let t = out.trim_start();
    if t.starts_with("__GIT_NODIR__") {
        s.kind = "nodir".into();
        return s;
    }
    if t.starts_with("__GIT_NOGIT__") {
        s.kind = "nogit".into();
        return s;
    }
    let parts: Vec<&str> = out.split(&format!("{SEP}\n")).collect();
    s.ssh_user = parts.first().map(|p| p.trim().to_string()).unwrap_or_default();
    let rest = parts.get(1).copied().unwrap_or("").trim_start();
    if rest.starts_with("__GIT_NOREPO__") || parts.len() < 2 {
        s.kind = "none".into();
        return s;
    }
    if let Some(msg) = rest.strip_prefix("__GIT_FOREIGN__") {
        s.kind = "foreign".into();
        s.top = msg.split('\'').nth(1).unwrap_or("").to_string();
        s.owner = parts.get(2).map(|p| p.trim().to_string()).unwrap_or_default();
        return s;
    }
    s.kind = "repo".into();
    s.top = rest.trim().to_string();
    let field = |i: usize| parts.get(i).map(|p| p.trim().to_string()).unwrap_or_default();
    s.operation = Some(field(2)).filter(|o| !o.is_empty());
    s.user_name = field(3);
    s.user_email = field(4);
    s.stashes = field(5).parse().unwrap_or(0);
    s.owner = field(6);
    s.remote = Some(field(7)).filter(|r| !r.is_empty());
    parse_porcelain(parts.get(8).copied().unwrap_or(""), &mut s);
    s
}

/// `git status --porcelain=v2 -z --branch`.
pub fn parse_porcelain(text: &str, s: &mut GitStatus) {
    let mut it = text.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = it.next() {
        if let Some(h) = e.strip_prefix("# ") {
            let (k, v) = h.split_once(' ').unwrap_or((h, ""));
            match k {
                "branch.oid" => s.head = (v != "(initial)").then(|| v.chars().take(9).collect()),
                "branch.head" => {
                    s.detached = v == "(detached)";
                    s.branch = (!s.detached).then(|| v.to_string());
                }
                "branch.upstream" => s.upstream = Some(v.to_string()),
                "branch.ab" => {
                    for n in v.split_whitespace() {
                        if let Some(a) = n.strip_prefix('+') {
                            s.ahead = a.parse().unwrap_or(0);
                        } else if let Some(b) = n.strip_prefix('-') {
                            s.behind = b.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = e.as_bytes()[0];
        let f = |n: usize| e.splitn(n, ' ').collect::<Vec<_>>();
        match kind {
            b'1' => {
                let v = f(9);
                if v.len() == 9 {
                    s.files.push(file(v[1], v[8], None, false));
                }
            }
            b'2' => {
                let v = f(10);
                if v.len() == 10 {
                    let orig = it.next().map(str::to_string);
                    s.files.push(file(v[1], v[9], orig, false));
                }
            }
            b'u' => {
                let v = f(11);
                if v.len() == 11 {
                    s.files.push(file(v[1], v[10], None, true));
                }
            }
            b'?' => s.files.push(GitFile { path: e[2..].to_string(), x: "?".into(), y: "?".into(), untracked: true, ..Default::default() }),
            _ => {}
        }
    }
}

fn file(xy: &str, path: &str, orig: Option<String>, conflict: bool) -> GitFile {
    let mut c = xy.chars().map(|c| if c == '.' { ' ' } else { c });
    GitFile { path: path.to_string(), orig, x: c.next().unwrap_or(' ').to_string(), y: c.next().unwrap_or(' ').to_string(), conflict, untracked: false }
}

pub async fn status(state: &AppState, conn_id: &str, dir: &str, trusted: Option<&str>, untracked_all: bool) -> Result<GitStatus> {
    let out = exec_on(state, conn_id, &status_script(dir, trusted, untracked_all), None, 10).await?;
    Ok(parse_status(&out.stdout, untracked_all))
}

// ---------- texts (diff) ----------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitText {
    pub text: String,
    pub binary: bool,
    pub too_big: bool,
    /// The file doesn't exist in that version (added, deleted).
    pub missing: bool,
}

/// `rev`: a commit, "" = the index, None = the file on disk. `path` relative to `top`.
pub fn blob_script(top: &str, trusted: Option<&str>, rev: Option<&str>, path: &str) -> Result<String> {
    check_path(path)?;
    let p = prelude(top, trusted, false);
    let read = match rev {
        None => format!("[ -f {q} ] || {{ echo '__GIT_MISSING__' >&2; exit 0; }}; head -c {} < {q}", MAX_TEXT + 1, q = shell_quote(path)),
        Some(r) => {
            if !r.is_empty() {
                check_rev(r)?;
            }
            let spec = shell_quote(&format!("{r}:{path}"));
            format!("g cat-file -e {spec} 2>/dev/null || {{ echo '__GIT_MISSING__' >&2; exit 0; }}; g cat-file -p {spec} | head -c {}", MAX_TEXT + 1)
        }
    };
    Ok(format!("{p}{read}"))
}

pub fn text_from(out: &ExecOutput) -> GitText {
    if out.stderr.contains("__GIT_MISSING__") {
        return GitText { missing: true, ..Default::default() };
    }
    if out.stdout.len() > MAX_TEXT {
        return GitText { too_big: true, ..Default::default() };
    }
    if out.stdout.as_bytes()[..out.stdout.len().min(8000)].contains(&0) {
        return GitText { binary: true, ..Default::default() };
    }
    GitText { text: out.stdout.clone(), ..Default::default() }
}

pub async fn text(state: &AppState, conn_id: &str, top: &str, trusted: Option<&str>, rev: Option<&str>, path: &str) -> Result<GitText> {
    let out = exec_on(state, conn_id, &blob_script(top, trusted, rev, path)?, None, 20).await?;
    if out.stdout.contains("__GIT_NODIR__") && out.stdout.len() < 20 {
        bail!("la cartella {top} non esiste più");
    }
    Ok(text_from(&out))
}

// ---------- history ----------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommit {
    pub hash: String,
    pub short: String,
    pub author: String,
    pub email: String,
    /// Unix seconds.
    pub time: i64,
    pub parents: Vec<String>,
    /// Branches and tags pointing here ("HEAD -> main, origin/main, tag: v1").
    pub refs: String,
    pub subject: String,
}

pub fn log_script(top: &str, trusted: Option<&str>, all: bool, limit: u32, path: Option<&str>) -> Result<String> {
    log_script_with(top, trusted, all, limit, path, &[], &[])
}

/// `refs`: only these branches (instead of HEAD or --all); `authors`: only these (fixed strings,
/// e.g. the email; more than one = any of them).
pub fn log_script_with(top: &str, trusted: Option<&str>, all: bool, limit: u32, path: Option<&str>, refs: &[String], authors: &[String]) -> Result<String> {
    let p = prelude(top, trusted, true);
    let mut sel = String::new();
    if !authors.is_empty() {
        sel.push_str("--fixed-strings ");
        for a in authors {
            if a.is_empty() || a.contains('\0') {
                bail!("autore non valido");
            }
            sel.push_str(&format!("--author={} ", shell_quote(a)));
        }
    }
    let revs = if refs.is_empty() {
        if all { "--all ".to_string() } else { String::new() }
    } else {
        let mut r = String::new();
        for x in refs {
            check_ref(x)?;
            r.push_str(&format!("{} ", shell_quote(x)));
        }
        r
    };
    let file = match path {
        Some(f) => {
            check_path(f)?;
            format!(" -- {}", shell_quote(f))
        }
        None => String::new(),
    };
    // --date-order: a commit always after its children (the History draws the branch graph).
    // Without a path, `--` keeps a branch name from being read as a file.
    let file = if file.is_empty() { " --".to_string() } else { file };
    Ok(format!("{p}g log --date-order {sel}-n {} --format='%H%x1f%h%x1f%an%x1f%ae%x1f%at%x1f%P%x1f%D%x1f%s%x1e' {revs}{file} 2>&1", limit.clamp(1, 2000)))
}

pub fn parse_log(out: &str) -> Vec<GitCommit> {
    out.split('\x1e')
        .filter_map(|r| {
            let f: Vec<&str> = r.trim_start_matches('\n').split('\x1f').collect();
            (f.len() == 8).then(|| GitCommit {
                hash: f[0].into(),
                short: f[1].into(),
                author: f[2].into(),
                email: f[3].into(),
                time: f[4].parse().unwrap_or(0),
                parents: f[5].split_whitespace().map(str::to_string).collect(),
                refs: f[6].into(),
                subject: f[7].into(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitChange {
    /// A M D R C T.
    pub status: String,
    pub path: String,
    pub orig: Option<String>,
}

/// Files of a commit against its first parent (the first commit against the empty tree).
/// The whole message of a commit (subject and body).
pub fn body_script(top: &str, trusted: Option<&str>, hash: &str) -> Result<String> {
    check_rev(hash)?;
    Ok(format!("{}g log -1 --format=%B {} 2>&1", prelude(top, trusted, true), shell_quote(hash)))
}

pub fn show_script(top: &str, trusted: Option<&str>, hash: &str, parent: Option<&str>) -> Result<String> {
    check_rev(hash)?;
    let p = prelude(top, trusted, false);
    Ok(match parent {
        Some(par) => {
            check_rev(par)?;
            format!("{p}g diff-tree -r -z -M --name-status {} {} 2>&1", shell_quote(par), shell_quote(hash))
        }
        None => format!("{p}g diff-tree -r -z -M --root --name-status {} 2>&1", shell_quote(hash)),
    })
}

pub fn parse_name_status(out: &str) -> Vec<GitChange> {
    let mut v = vec![];
    let mut it = out.split('\0').filter(|e| !e.is_empty());
    while let Some(st) = it.next() {
        // diff-tree with one commit prints the commit first.
        if st.len() >= 7 && st.chars().all(|c| c.is_ascii_hexdigit() || c == '\n') {
            continue;
        }
        let code = st.trim().chars().next().unwrap_or('?').to_string();
        if code == "R" || code == "C" {
            let orig = it.next().map(str::to_string);
            if let Some(p) = it.next() {
                v.push(GitChange { status: code, path: p.into(), orig });
            }
        } else if let Some(p) = it.next() {
            v.push(GitChange { status: code, path: p.into(), orig: None });
        }
    }
    v
}

// ---------- branches, stash ----------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRef {
    /// "local", "remote", "tag".
    pub kind: String,
    pub name: String,
    pub commit: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// The upstream branch was deleted on the remote.
    pub gone: bool,
    pub time: i64,
    pub current: bool,
    pub subject: String,
}

pub fn refs_script(top: &str, trusted: Option<&str>) -> String {
    let p = prelude(top, trusted, true);
    format!("{p}g for-each-ref --sort=-committerdate --format='%(refname)%1f%(refname:short)%1f%(objectname:short)%1f%(upstream:short)%1f%(upstream:track)%1f%(committerdate:unix)%1f%(HEAD)%1f%(subject)' refs/heads refs/remotes refs/tags 2>&1")
}

pub fn parse_refs(out: &str) -> Vec<GitRef> {
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            if f.len() != 8 {
                return None;
            }
            let kind = if f[0].starts_with("refs/heads/") {
                "local"
            } else if f[0].starts_with("refs/remotes/") {
                if f[0].ends_with("/HEAD") {
                    return None;
                }
                "remote"
            } else {
                "tag"
            };
            let track = f[4];
            let num = |k: &str| track.split(k).nth(1).and_then(|r| r.trim_start().split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or(0);
            Some(GitRef {
                kind: kind.into(),
                name: f[1].into(),
                commit: f[2].into(),
                upstream: Some(f[3].to_string()).filter(|u| !u.is_empty()),
                ahead: num("ahead"),
                behind: num("behind"),
                gone: track.contains("gone"),
                time: f[5].parse().unwrap_or(0),
                current: f[6] == "*",
                subject: f[7].into(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStash {
    pub index: u32,
    pub time: i64,
    pub message: String,
}

pub fn stash_script(top: &str, trusted: Option<&str>) -> String {
    let p = prelude(top, trusted, true);
    format!("{p}g stash list --format='%gd%x1f%at%x1f%gs' 2>&1")
}

pub fn parse_stashes(out: &str) -> Vec<GitStash> {
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            let idx = f.first()?.strip_prefix("stash@{")?.strip_suffix('}')?.parse().ok()?;
            Some(GitStash { index: idx, time: f.get(1).and_then(|t| t.parse().ok()).unwrap_or(0), message: f.get(2).unwrap_or(&"").to_string() })
        })
        .collect()
}

// ---------- blame ----------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameLine {
    pub hash: String,
    pub author: String,
    pub time: i64,
    pub summary: String,
    pub text: String,
}

pub fn blame_script(top: &str, trusted: Option<&str>, path: &str) -> Result<String> {
    check_path(path)?;
    let p = prelude(top, trusted, true);
    let q = shell_quote(path);
    Ok(format!("{p}s=$(wc -c < {q} 2>/dev/null || echo 0); [ \"$s\" -gt {MAX_TEXT} ] && {{ echo '__GIT_TOOBIG__'; exit 0; }}; g blame --porcelain -- {q} 2>&1"))
}

pub fn parse_blame(out: &str) -> Result<Vec<BlameLine>> {
    if out.starts_with("__GIT_TOOBIG__") {
        bail!("file troppo grande per il blame (oltre 1 MB)");
    }
    let mut info: std::collections::HashMap<String, (String, i64, String)> = Default::default();
    let mut lines = vec![];
    let mut cur = String::new();
    for l in out.lines() {
        if let Some(text) = l.strip_prefix('\t') {
            let (a, t, s) = info.get(&cur).cloned().unwrap_or_default();
            lines.push(BlameLine { hash: cur.clone(), author: a, time: t, summary: s, text: text.into() });
            continue;
        }
        let mut w = l.splitn(2, ' ');
        let k = w.next().unwrap_or("");
        let v = w.next().unwrap_or("");
        if k.len() == 40 && k.chars().all(|c| c.is_ascii_hexdigit()) {
            cur = k.to_string();
            info.entry(cur.clone()).or_default();
        } else if let Some(e) = info.get_mut(&cur) {
            match k {
                "author" => e.0 = v.into(),
                "author-time" => e.1 = v.parse().unwrap_or(0),
                "summary" => e.2 = v.into(),
                _ => {}
            }
        }
    }
    if lines.is_empty() && !out.trim().is_empty() && !out.contains('\t') {
        bail!("{}", out.trim());
    }
    Ok(lines)
}

// ---------- actions ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitAction {
    Stage { paths: Vec<String> },
    /// Untracked files into Git without staging them (`add -N`): they go in Changes as new files.
    AddIntent { paths: Vec<String> },
    Unstage { paths: Vec<String> },
    /// Back to the last commit (staged and unstaged changes of tracked files).
    Discard { paths: Vec<String> },
    /// `paths`: files staged first, in the same command (the ticked ones).
    Commit {
        message: String,
        amend: bool,
        #[serde(default)]
        paths: Vec<String>,
    },
    Fetch,
    Pull,
    /// `git pull --rebase`: local commits replayed on top of the remote ones.
    PullRebase,
    /// A new commit with the changes of `hash` on the current branch. `mainline`: parent for a merge.
    CherryPick { hash: String, mainline: Option<u32> },
    /// A new commit that undoes `hash`.
    Revert { hash: String, mainline: Option<u32> },
    /// `op`: "rebase", "cherry-pick" or "revert" stopped by conflicts.
    OpContinue { op: String },
    OpAbort { op: String },
    /// `branch`: push with `-u remote branch` (no upstream yet).
    Push { remote: Option<String>, branch: Option<String> },
    /// `kind`: "branch", "remote" (creates the local branch tracking it), "commit" (detached HEAD).
    Checkout { target: String, kind: String },
    CreateBranch { name: String, start: Option<String>, checkout: bool },
    DeleteBranch { name: String, force: bool },
    Merge { name: String },
    MergeAbort,
    Tag { name: String, target: Option<String> },
    StashPush { message: Option<String>, untracked: bool },
    StashApply { index: u32 },
    StashPop { index: u32 },
    StashDrop { index: u32 },
}

impl GitAction {
    /// git arguments and stdin.
    pub fn args(&self) -> Result<(Vec<String>, Option<String>)> {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let with_paths = |mut a: Vec<String>, paths: &[String]| -> Result<Vec<String>> {
            if paths.is_empty() {
                bail!("nessun file scelto");
            }
            a.push("--".into());
            for p in paths {
                check_path(p)?;
                a.push(p.clone());
            }
            Ok(a)
        };
        Ok(match self {
            GitAction::Stage { paths } => (with_paths(s(&["add", "-A"]), paths)?, None),
            GitAction::AddIntent { paths } => (with_paths(s(&["add", "-N"]), paths)?, None),
            GitAction::Unstage { paths } => (with_paths(s(&["reset", "-q"]), paths)?, None),
            GitAction::Discard { paths } => (with_paths(s(&["checkout", "HEAD"]), paths)?, None),
            GitAction::Commit { message, amend, .. } => {
                let msg = message.trim();
                match (msg.is_empty(), amend) {
                    (true, false) => bail!("scrivi il messaggio del commit"),
                    (true, true) => (s(&["commit", "--amend", "--no-edit"]), None),
                    (false, true) => (s(&["commit", "--amend", "-F", "-"]), Some(format!("{msg}\n"))),
                    (false, false) => (s(&["commit", "-F", "-"]), Some(format!("{msg}\n"))),
                }
            }
            GitAction::Fetch => (s(&["fetch", "--prune"]), None),
            GitAction::Pull => (s(&["pull", "--ff-only"]), None),
            GitAction::PullRebase => (s(&["pull", "--rebase"]), None),
            // GIT_EDITOR=true (ENV): the message of the replayed commit is kept.
            GitAction::CherryPick { hash, mainline } | GitAction::Revert { hash, mainline } => {
                check_rev(hash)?;
                let mut a = if matches!(self, GitAction::CherryPick { .. }) { s(&["cherry-pick"]) } else { s(&["revert", "--no-edit"]) };
                if let Some(m) = mainline {
                    a.push("-m".into());
                    a.push(m.to_string());
                }
                a.push(hash.clone());
                (a, None)
            }
            GitAction::OpContinue { op } => (vec![sequencer(op)?.into(), "--continue".into()], None),
            GitAction::OpAbort { op } => (vec![sequencer(op)?.into(), "--abort".into()], None),
            GitAction::Push { remote, branch } => match branch {
                Some(b) => {
                    check_ref(b)?;
                    let r = remote.as_deref().unwrap_or("origin");
                    check_ref(r)?;
                    (s(&["push", "-u", r, b]), None)
                }
                None => (s(&["push"]), None),
            },
            GitAction::Checkout { target, kind } => match kind.as_str() {
                "branch" => {
                    check_ref(target)?;
                    (s(&["checkout", target, "--"]), None)
                }
                "remote" => {
                    check_ref(target)?;
                    (s(&["checkout", "--track", target]), None)
                }
                "commit" => {
                    check_rev(target)?;
                    (s(&["checkout", "--detach", target]), None)
                }
                _ => bail!("checkout: tipo sconosciuto"),
            },
            GitAction::CreateBranch { name, start, checkout } => {
                check_ref(name)?;
                let mut a = if *checkout { s(&["checkout", "-b", name]) } else { s(&["branch", name]) };
                if let Some(st) = start.as_deref().filter(|x| !x.is_empty()) {
                    check_rev(st)?;
                    a.push(st.into());
                }
                (a, None)
            }
            GitAction::DeleteBranch { name, force } => {
                check_ref(name)?;
                (s(&["branch", if *force { "-D" } else { "-d" }, name]), None)
            }
            GitAction::Merge { name } => {
                check_rev(name)?;
                (s(&["merge", "--no-edit", name]), None)
            }
            GitAction::MergeAbort => (s(&["merge", "--abort"]), None),
            GitAction::Tag { name, target } => {
                check_ref(name)?;
                let mut a = s(&["tag", name]);
                if let Some(t) = target.as_deref().filter(|x| !x.is_empty()) {
                    check_rev(t)?;
                    a.push(t.into());
                }
                (a, None)
            }
            GitAction::StashPush { message, untracked } => {
                let mut a = s(&["stash", "push"]);
                if *untracked {
                    a.push("-u".into());
                }
                if let Some(m) = message.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
                    a.push("-m".into());
                    a.push(m.replace('\n', " "));
                }
                (a, None)
            }
            GitAction::StashApply { index } => (vec!["stash".into(), "apply".into(), format!("stash@{{{index}}}")], None),
            GitAction::StashPop { index } => (vec!["stash".into(), "pop".into(), format!("stash@{{{index}}}")], None),
            GitAction::StashDrop { index } => (vec!["stash".into(), "drop".into(), format!("stash@{{{index}}}")], None),
        })
    }

    pub fn is_remote(&self) -> bool {
        matches!(self, GitAction::Fetch | GitAction::Pull | GitAction::PullRebase | GitAction::Push { .. })
    }

    /// `git add` before the command (a commit of the ticked files).
    pub fn stage_first(&self) -> Result<Option<Vec<String>>> {
        match self {
            GitAction::Commit { paths, .. } if !paths.is_empty() => Ok(Some(GitAction::Stage { paths: paths.clone() }.args()?.0)),
            _ => Ok(None),
        }
    }

    /// The shell body: `g …`, with `g add … &&` first when needed; output and errors together.
    pub fn script(&self) -> Result<(String, Option<String>)> {
        let q = |a: &[String]| a.iter().map(|x| shell_quote(x)).collect::<Vec<_>>().join(" ");
        let (args, input) = self.args()?;
        Ok(match self.stage_first()? {
            Some(add) => (format!("{{ g {} && g {}; }} 2>&1", q(&add), q(&args)), input),
            None => (format!("g {} 2>&1", q(&args)), input),
        })
    }

    /// The command as shown in the confirmation box.
    pub fn preview(&self) -> Result<String> {
        let (args, input) = self.args()?;
        let pretty = |a: &[String]| a.iter().map(|x| pretty_quote(x)).collect::<Vec<_>>().join(" ");
        let mut s = match self.stage_first()? {
            Some(add) => format!("git {} && git {}", pretty(&add), pretty(&args)),
            None => format!("git {}", pretty(&args)),
        };
        if let Some(m) = input {
            s.push_str(&format!("   # messaggio: {}", m.trim().lines().next().unwrap_or("")));
        }
        Ok(s)
    }
}

/// The git command of an operation that can stop on conflicts.
fn sequencer(op: &str) -> Result<&'static str> {
    Ok(match op {
        "rebase" => "rebase",
        "cherry-pick" => "cherry-pick",
        "revert" => "revert",
        _ => bail!("operazione sconosciuta: {op}"),
    })
}

/// Quotes only when needed (for reading).
fn pretty_quote(a: &str) -> String {
    if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./@{}:+=,".contains(c)) {
        a.to_string()
    } else {
        shell_quote(a)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRunResult {
    pub ok: bool,
    pub output: String,
    /// The remote asked for a password, a passphrase or a host key: run it in the terminal.
    pub needs_terminal: bool,
    /// user.name / user.email missing.
    pub no_identity: bool,
    /// The command, ready for the terminal.
    pub command: String,
}

pub async fn run(state: &AppState, conn_id: &str, top: &str, trusted: Option<&str>, action: &GitAction) -> Result<GitRunResult> {
    let (body, input) = action.script()?;
    // No prompts from ssh (password, passphrase, host key), keeping the repository's own ssh command (deploy keys).
    let ssh = if action.is_remote() { "sc=$(g config core.sshCommand 2>/dev/null); export GIT_SSH_COMMAND=\"${sc:-ssh} -o BatchMode=yes\"; " } else { "" };
    let script = format!("{}{ssh}{body}", prelude(top, trusted, false));
    let secs = if action.is_remote() { 120 } else { 30 };
    let out = exec_on(state, conn_id, &script, input.map(String::into_bytes), secs).await?;
    let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
    if text.starts_with("__GIT_NODIR__") {
        bail!("la cartella {top} non esiste più");
    }
    let ok = out.exit_code == Some(0);
    let low = text.to_lowercase();
    let needs_terminal = !ok
        && action.is_remote()
        && ["could not read username", "could not read password", "terminal prompts disabled", "permission denied (publickey", "host key verification failed", "authentication failed", "passphrase"].iter().any(|k| low.contains(k));
    let no_identity = !ok && (low.contains("please tell me who you are") || low.contains("unable to auto-detect email"));
    let command = format!("cd {} && {}", pretty_quote(top), action.preview()?.split("   # messaggio").next().unwrap_or_default());
    Ok(GitRunResult { ok, output: text, needs_terminal, no_identity, command })
}

// ---------- context for the Assistente (ai.rs) ----------

/// Largest output of each part of the context (the Assistente sends at most `ai::MAX_CONTEXT`).
const AI_PART: usize = 200 * 1024;

/// What the Assistente needs from a repository.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AiSource {
    /// The next commit: the stage, plus `paths` (ticked, not staged yet: diff or new file); with
    /// `amend` also the last commit, which is replaced.
    Commit { paths: Vec<String>, amend: bool },
    /// One commit (Spiega).
    Show { rev: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiContextText {
    pub text: String,
    /// Longer than what the Assistente sends.
    pub truncated: bool,
}

pub fn ai_script(top: &str, trusted: Option<&str>, src: &AiSource) -> Result<String> {
    // `q`: git with names as they are (no "caff\303\250.md"), so the secrets check and the read loop see them.
    let p = format!("{}q() {{ g -c core.quotePath=false \"$@\"; }}; ", prelude(top, trusted, false));
    Ok(match src {
        AiSource::Commit { paths, amend } => {
            for x in paths {
                check_path(x)?;
            }
            let mut s = format!("{p}echo '### Commit recenti (per lingua e stile)'; g log -12 --format='- %s' 2>/dev/null; ");
            if *amend {
                s.push_str(&format!("echo; echo '### Ultimo commit (viene sostituito con amend)'; q show --no-color --stat --patch --format='%B' HEAD 2>/dev/null | head -c {AI_PART}; "));
            }
            s.push_str(&format!("echo; echo '### Stage'; q diff --cached --no-color --stat; q diff --cached --no-color | head -c {AI_PART}; "));
            if !paths.is_empty() {
                let q = paths.iter().map(|x| shell_quote(x)).collect::<Vec<_>>().join(" ");
                // New files as added lines («+»): no line of theirs can look like a header.
                s.push_str(&format!(
                    "echo; echo '### File scelti per il commit, non ancora in stage'; q diff --no-color -- {q} | head -c {AI_PART}; \
                     q ls-files -o --exclude-standard -- {q} | head -n 300 | while IFS= read -r f; do echo \"diff --git a/$f b/$f\"; echo 'nuovo file (untracked)'; \
                     if [ -s \"$f\" ] && ! grep -Iq . \"$f\"; then echo '(file binario)'; else head -c 20000 \"$f\" | sed 's/^/+/'; echo; fi; done | head -c {AI_PART}; "
                ));
            }
            s.push_str("true");
            s
        }
        AiSource::Show { rev } => {
            check_rev(rev)?;
            format!("{p}q show --no-color --stat --patch --format='commit %H%nAutore: %an <%ae>%nData: %ad%n%n%B' {} -- | head -c {AI_PART}", shell_quote(rev))
        }
    })
}

/// Replaces the content of files with secrets (`.env`, keys, Laravel's config cache…) in diffs:
/// only their name reaches the Assistente.
pub fn hide_secrets(text: &str) -> String {
    let project = crate::mcp::secrets::Project::default();
    let mut out = String::with_capacity(text.len());
    let mut hiding = false;
    for line in text.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            let path = rest.trim_end().rsplit_once(" b/").map(|(_, b)| b).unwrap_or(rest.trim_end());
            hiding = crate::mcp::secrets::secret(&project, path).is_some();
            out.push_str(line);
            if hiding {
                out.push_str("[contenuto nascosto: file con segreti]\n");
            }
            continue;
        }
        if line.starts_with("### ") {
            hiding = false;
        }
        if !hiding {
            out.push_str(line);
        }
    }
    out
}

pub async fn ai_context(state: &AppState, conn_id: &str, top: &str, trusted: Option<&str>, src: &AiSource) -> Result<AiContextText> {
    let out = exec_on(state, conn_id, &ai_script(top, trusted, src)?, None, 30).await?;
    if out.stdout.contains("__GIT_NODIR__") && out.stdout.len() < 20 {
        bail!("la cartella {top} non esiste più");
    }
    if out.stdout.trim().is_empty() && !out.stderr.trim().is_empty() {
        bail!("{}", out.stderr.trim());
    }
    let text = hide_secrets(&out.stdout);
    Ok(AiContextText { truncated: text.len() > crate::ai::MAX_CONTEXT, text })
}

// ---------- validation ----------

/// A path from the status, relative to the top of the repository.
fn check_path(p: &str) -> Result<()> {
    if p.is_empty() || p.contains('\0') || p.starts_with('/') {
        bail!("percorso non valido: {p:?}");
    }
    Ok(())
}

/// Branch, tag or remote name (rules of `git check-ref-format`; never an option).
pub fn check_ref(n: &str) -> Result<()> {
    let bad = n.is_empty()
        || n.starts_with('-')
        || n.starts_with('/')
        || n.ends_with('/')
        || n.ends_with('.')
        || n.ends_with(".lock")
        || n.contains("..")
        || n.contains("@{")
        || n.contains("//")
        || n == "@"
        || n.chars().any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        || n.split('/').any(|c| c.starts_with('.'));
    if bad {
        bail!("nome non valido: «{n}»");
    }
    Ok(())
}

/// A commit (hash) or a ref name.
fn check_rev(r: &str) -> Result<()> {
    if r.len() >= 4 && r.len() <= 64 && r.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(());
    }
    check_ref(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_context() {
        let s = ai_script("/srv/app", None, &AiSource::Commit { paths: vec!["a b.php".into(), "new/".into()], amend: false }).unwrap();
        assert!(s.contains("q diff --cached --no-color") && s.contains("-- 'a b.php' 'new/'"), "{s}");
        assert!(!s.contains("HEAD"), "no last commit without amend");
        assert!(ai_script("/srv/app", None, &AiSource::Commit { paths: vec![], amend: true }).unwrap().contains("q show --no-color --stat --patch --format='%B' HEAD"));
        assert!(ai_script("/", None, &AiSource::Commit { paths: vec!["/etc/passwd".into()], amend: false }).is_err());
        assert!(ai_script("/", None, &AiSource::Show { rev: "--output=/tmp/x".into() }).is_err());
        assert!(ai_script("/", None, &AiSource::Show { rev: "abc1234".into() }).unwrap().contains("'abc1234' --"));

        let diff = "### Stage\ndiff --git a/.env b/.env\n+DB_PASSWORD=segreto\ndiff --git a/app/x.php b/app/x.php\n+ok\ndiff --git a/config/.env.example b/config/.env.example\n+DB_PASSWORD=\n### File scelti\ndiff --git a/storage/oauth-private.key b/storage/oauth-private.key\nnuovo file (untracked)\n-----BEGIN\n";
        let h = hide_secrets(diff);
        assert!(!h.contains("segreto") && !h.contains("BEGIN"), "{h}");
        assert!(h.contains("diff --git a/.env b/.env\n[contenuto nascosto: file con segreti]\n"));
        assert!(h.contains("+ok") && h.contains("### File scelti") && h.contains("config/.env.example b/config/.env.example\n+DB_PASSWORD="));
    }

    /// Runs the real script on a throw-away repository (needs git and sh).
    #[test]
    fn ai_context_runs() {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("connector-ai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nuova")).unwrap();
        let sh = |c: &str| assert!(Command::new("sh").arg("-c").arg(c).current_dir(&dir).status().unwrap().success(), "{c}");
        sh("git init -q && git config user.email t@example.com && git config user.name T && git config commit.gpgsign false");
        std::fs::write(dir.join("app.php"), "<?php\necho 1;\n").unwrap();
        sh("git add app.php && git commit -qm 'feat: primo'");
        std::fs::write(dir.join("app.php"), "<?php\necho 2;\n").unwrap();
        sh("git add app.php");
        std::fs::write(dir.join("caffè è.md"), "# Caffè\n").unwrap();
        std::fs::write(dir.join("nuova/x.txt"), "ciao\n").unwrap();
        std::fs::write(dir.join("nuova/img.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
        std::fs::write(dir.join(".env"), "### Database\nDB_PASSWORD=segretissimo\n").unwrap();
        let src = AiSource::Commit { paths: vec!["caffè è.md".into(), "nuova/".into(), ".env".into()], amend: false };
        let out = Command::new("sh").arg("-c").arg(ai_script(dir.to_str().unwrap(), None, &src).unwrap()).output().unwrap();
        let text = hide_secrets(&String::from_utf8_lossy(&out.stdout));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(text.contains("- feat: primo"), "{text}");
        assert!(text.contains("-echo 1;") && text.contains("+echo 2;"), "stage diff: {text}");
        assert!(text.contains("diff --git a/caffè è.md b/caffè è.md") && text.contains("+# Caffè"), "accented name: {text}");
        assert!(text.contains("diff --git a/nuova/x.txt b/nuova/x.txt") && text.contains("+ciao"), "new folder expanded: {text}");
        assert!(text.contains("nuova/img.bin") && text.contains("(file binario)"), "{text}");
        assert!(text.contains("diff --git a/.env b/.env\n[contenuto nascosto: file con segreti]"), "{text}");
        assert!(!text.contains("segretissimo"), "a «###» line in a secret file must not end the hiding: {text}");
    }

    #[test]
    fn porcelain_v2() {
        let text = "# branch.oid 0123456789abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
            1 .M N... 100644 100644 100644 aaa aaa src/a b.php\0\
            1 A. N... 000000 100644 100644 000 bbb nuovo.txt\0\
            2 R. N... 100644 100644 100644 ccc ccc R100 dopo.txt\0prima.txt\0\
            u UU N... 100644 100644 100644 100644 d1 d2 d3 conflitto.php\0\
            ? caffè è.md\0";
        let mut s = GitStatus::default();
        parse_porcelain(text, &mut s);
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!(s.head.as_deref(), Some("012345678"));
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.ahead, s.behind), (2, 1));
        assert_eq!(s.files.len(), 5);
        assert_eq!(s.files[0], GitFile { path: "src/a b.php".into(), x: " ".into(), y: "M".into(), ..Default::default() });
        assert_eq!(s.files[1].x, "A");
        assert_eq!(s.files[2].path, "dopo.txt");
        assert_eq!(s.files[2].orig.as_deref(), Some("prima.txt"));
        assert!(s.files[3].conflict);
        assert!(s.files[4].untracked);
        assert_eq!(s.files[4].path, "caffè è.md");
    }

    #[test]
    fn detached_and_initial() {
        let mut s = GitStatus::default();
        parse_porcelain("# branch.oid (initial)\0# branch.head (detached)\0", &mut s);
        assert!(s.detached);
        assert_eq!(s.branch, None);
        assert_eq!(s.head, None);
        assert_eq!(s.upstream, None);
    }

    #[test]
    fn status_output() {
        let out = format!("deploy\n{SEP}\n/var/www/app\n{SEP}\nmerge\n{SEP}\nMario\n{SEP}\nm@x.it\n{SEP}\n       2\n{SEP}\nwww-data\n{SEP}\norigin\n{SEP}\n# branch.oid abc\0# branch.head main\0? x\0");
        let s = parse_status(&out, false);
        assert_eq!(s.kind, "repo");
        assert_eq!(s.top, "/var/www/app");
        assert_eq!(s.operation.as_deref(), Some("merge"));
        assert_eq!(s.user_email, "m@x.it");
        assert_eq!(s.stashes, 2);
        assert_eq!(s.owner, "www-data");
        assert_eq!(s.ssh_user, "deploy");
        assert_eq!(s.remote.as_deref(), Some("origin"));
        assert_eq!(s.files.len(), 1);
    }

    #[test]
    fn foreign_and_none() {
        let out = format!("deploy\n{SEP}\n__GIT_FOREIGN__\nfatal: detected dubious ownership in repository at '/var/www/app'\nTo add an exception...\n{SEP}\nwww-data\n");
        let s = parse_status(&out, false);
        assert_eq!(s.kind, "foreign");
        assert_eq!(s.top, "/var/www/app");
        assert_eq!(s.owner, "www-data");
        assert_eq!(parse_status(&format!("deploy\n{SEP}\n__GIT_NOREPO__\n"), false).kind, "none");
        assert_eq!(parse_status("__GIT_NOGIT__\n", false).kind, "nogit");
        assert_eq!(parse_status("__GIT_NODIR__\n", false).kind, "nodir");
    }

    #[test]
    fn actions_quote_and_validate() {
        let a = GitAction::Stage { paths: vec!["a b.php".into(), "-rf".into()] };
        assert_eq!(a.preview().unwrap(), "git add -A -- 'a b.php' -rf");
        assert!(GitAction::Stage { paths: vec![] }.args().is_err());
        assert_eq!(GitAction::AddIntent { paths: vec!["nuova/".into()] }.args().unwrap().0, ["add", "-N", "--", "nuova/"]);
        assert!(GitAction::Stage { paths: vec!["/etc/passwd".into()] }.args().is_err());
        assert!(GitAction::Checkout { target: "-f".into(), kind: "branch".into() }.args().is_err());
        assert!(GitAction::CreateBranch { name: "a..b".into(), start: None, checkout: true }.args().is_err());
        assert!(GitAction::CreateBranch { name: "feature/x".into(), start: Some("abc1234".into()), checkout: true }.args().is_ok());
        assert!(GitAction::Merge { name: "--no-ff".into() }.args().is_err());
        let (args, input) = GitAction::Commit { message: " ciao\n".into(), amend: false, paths: vec![] }.args().unwrap();
        assert_eq!(args, vec!["commit", "-F", "-"]);
        assert_eq!(input.as_deref(), Some("ciao\n"));
        assert!(GitAction::Commit { message: "  ".into(), amend: false, paths: vec![] }.args().is_err());
        let c = GitAction::Commit { message: "uno".into(), amend: false, paths: vec!["a b.txt".into(), "c".into()] };
        assert_eq!(c.preview().unwrap(), "git add -A -- 'a b.txt' c && git commit -F -   # messaggio: uno");
        assert!(c.script().unwrap().0.starts_with("{ g 'add' '-A' '--' 'a b.txt' 'c' && g 'commit' "), "{:?}", c.script());
        assert!(GitAction::Commit { message: "uno".into(), amend: false, paths: vec!["/etc/passwd".into()] }.preview().is_err());
        assert_eq!(GitAction::PullRebase.preview().unwrap(), "git pull --rebase");
        let op = |o: &str| o.to_string();
        assert!(GitAction::PullRebase.is_remote() && !GitAction::OpAbort { op: op("rebase") }.is_remote());
        assert_eq!(GitAction::OpContinue { op: op("rebase") }.preview().unwrap(), "git rebase --continue");
        assert_eq!(GitAction::OpAbort { op: op("cherry-pick") }.preview().unwrap(), "git cherry-pick --abort");
        assert!(GitAction::OpAbort { op: op("merge; rm") }.args().is_err());
        assert_eq!(GitAction::CherryPick { hash: "abc1234".into(), mainline: None }.preview().unwrap(), "git cherry-pick abc1234");
        assert_eq!(GitAction::Revert { hash: "abc1234".into(), mainline: Some(1) }.preview().unwrap(), "git revert --no-edit -m 1 abc1234");
        assert!(GitAction::Revert { hash: "--hard".into(), mainline: None }.args().is_err());
        assert_eq!(GitAction::Push { remote: None, branch: Some("main".into()) }.preview().unwrap(), "git push -u origin main");
        assert_eq!(GitAction::StashPop { index: 2 }.preview().unwrap(), "git stash pop stash@{2}");
        assert!(check_ref("v1.0").is_ok());
        assert!(check_ref("feat x").is_err());
        assert!(check_ref(".hidden").is_err());
    }

    #[test]
    fn log_refs_stash_blame() {
        let c = parse_log("aaaa\x1faa\x1fMario\x1fm@x\x1f1700000000\x1fp1 p2\x1fHEAD -> main\x1fMerge\x1e\nbbbb\x1fbb\x1fAnna\x1fa@x\x1f1600000000\x1f\x1f\x1fPrimo\x1e\n");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].parents.len(), 2);
        assert!(c[1].parents.is_empty());
        let r = parse_refs("refs/heads/main\x1fmain\x1fabc\x1forigin/main\x1f[ahead 2, behind 3]\x1f1\x1f*\x1fmsg\nrefs/remotes/origin/HEAD\x1forigin\x1fabc\x1f\x1f\x1f1\x1f \x1fmsg\nrefs/tags/v1\x1fv1\x1fabc\x1f\x1f\x1f1\x1f \x1fmsg\n");
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].ahead, r[0].behind, r[0].current), (2, 3, true));
        assert_eq!(r[1].kind, "tag");
        let st = parse_stashes("stash@{0}\x1f1700000000\x1fWIP on main: abc msg\n");
        assert_eq!(st[0].index, 0);
        let h = "a".repeat(40);
        let b = parse_blame(&format!("{h} 1 1 2\nauthor Mario\nauthor-time 1700000000\nsummary Primo\nfilename x\n\triga uno\n{h} 2 2\n\triga due\n")).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].author, "Mario");
        assert_eq!(b[1].text, "riga due");
        let ns = parse_name_status("M\0a.txt\0R100\0vecchio\0nuovo\0");
        assert_eq!(ns.len(), 2);
        assert_eq!(ns[1].orig.as_deref(), Some("vecchio"));
    }

    #[test]
    fn texts() {
        let o = |s: &str, e: &str| ExecOutput { stdout: s.into(), stderr: e.into(), exit_code: Some(0) };
        assert!(text_from(&o("", "__GIT_MISSING__\n")).missing);
        assert!(text_from(&o("a\0b", "")).binary);
        assert!(text_from(&o(&"x".repeat(MAX_TEXT + 1), "")).too_big);
        assert_eq!(text_from(&o("ciao", "")).text, "ciao");
        // Byte 8000 inside a multi-byte character (lossy binaries, accented text).
        let accents = format!("a{}", "è".repeat(5000));
        assert_eq!(text_from(&o(&accents, "")).text, accents);
        assert!(!text_from(&o(&"\u{FFFD}".repeat(4000), "")).binary);
    }

    #[test]
    fn actions_from_the_frontend() {
        let a: GitAction = serde_json::from_str(r#"{"type":"stashPush","message":null,"untracked":true}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git stash push -u");
        let a: GitAction = serde_json::from_str(r#"{"type":"push","remote":"origin","branch":"main"}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git push -u origin main");
        let a: GitAction = serde_json::from_str(r#"{"type":"createBranch","name":"x","start":null,"checkout":true}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git checkout -b x");
        let a: GitAction = serde_json::from_str(r#"{"type":"deleteBranch","name":"x","force":true}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git branch -D x");
        let a: GitAction = serde_json::from_str(r#"{"type":"mergeAbort"}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git merge --abort");
        let a: GitAction = serde_json::from_str(r#"{"type":"checkout","target":"origin/f","kind":"remote"}"#).unwrap();
        assert_eq!(a.preview().unwrap(), "git checkout --track origin/f");
    }

    #[tokio::test]
    async fn timeout_ends_the_command() {
        let t0 = std::time::Instant::now();
        let (_, _, code) = crate::localenv::run_full(&with_timeout("sleep 30; echo fine", 1), None, 10).await.unwrap();
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
        if std::process::Command::new("timeout").arg("--version").output().is_ok() {
            assert_eq!(code, Some(124));
        }
    }

    /// The real scripts against a real repository on this machine (sh + git).
    #[tokio::test]
    async fn scripts_on_a_real_repo() {
        if std::process::Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("connector-git-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let d = dir.to_string_lossy().to_string();
        let sh = |c: String| async move { crate::localenv::run_full(&c, None, 20).await.unwrap() };
        sh(format!("cd {} && git init -q -b main && git config user.name T && git config user.email t@x && printf 'a\\n' > 'a b.txt' && git add . && git commit -qm primo", shell_quote(&d))).await;
        // Not a repository.
        let out = sh(status_script("/", None, false)).await;
        assert_eq!(parse_status(&out.0, false).kind, "none", "{out:?}");
        let out = sh(status_script("/nonexistent-dir-xyz", None, false)).await;
        assert_eq!(parse_status(&out.0, false).kind, "nodir");
        // Clean, from a subfolder.
        let sub = format!("{d}/sub");
        let st = parse_status(&sh(status_script(&sub, None, true)).await.0, true);
        assert_eq!(st.kind, "repo");
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert!(st.files.is_empty());
        assert_eq!(st.user_email, "t@x");
        // Through the timeout wrapper (nested sh -c quoting).
        let st = parse_status(&sh(with_timeout(&status_script(&sub, None, true), 10)).await.0, true);
        assert_eq!(st.kind, "repo");
        // Changes; status leaves the index alone.
        std::fs::write(dir.join("a b.txt"), "a\nb\n").unwrap();
        std::fs::write(dir.join("sub/nuovo.txt"), "n\n").unwrap();
        let index = dir.join(".git/index");
        let before = std::fs::metadata(&index).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let st = parse_status(&sh(status_script(&sub, None, true)).await.0, true);
        assert_eq!(std::fs::metadata(&index).unwrap().modified().unwrap(), before, "status rewrote the index");
        let top = st.top.clone();
        assert_eq!(st.files.len(), 2, "{:?}", st.files);
        assert!(st.files.iter().any(|f| f.path == "sub/nuovo.txt" && f.untracked));
        // Texts: HEAD, index, disk, missing.
        let t = |rev: Option<&str>, p: &str| blob_script(&top, None, rev, p).unwrap();
        let run_t = |c: String| async move {
            let (o, e, code) = crate::localenv::run_full(&c, None, 20).await.unwrap();
            text_from(&ExecOutput { stdout: o, stderr: e, exit_code: code.map(|c| c as u32) })
        };
        assert_eq!(run_t(t(Some("HEAD"), "a b.txt")).await.text, "a\n");
        assert_eq!(run_t(t(Some(""), "a b.txt")).await.text, "a\n");
        assert_eq!(run_t(t(None, "a b.txt")).await.text, "a\nb\n");
        assert!(run_t(t(Some("HEAD"), "sub/nuovo.txt")).await.missing);
        // Actions: stage, commit (message on stdin), log, refs, blame, branch, stash.
        let act = |a: GitAction| {
            let top = top.clone();
            async move {
                let (body, input) = a.script().unwrap();
                crate::localenv::run_full(&format!("{}{body}", prelude(&top, None, false)), input.map(String::into_bytes), 20).await.unwrap()
            }
        };
        assert_eq!(act(GitAction::Stage { paths: vec!["a b.txt".into(), "sub/nuovo.txt".into()] }).await.2, Some(0));
        let r = act(GitAction::Commit { message: "secondo «è»".into(), amend: false, paths: vec![] }).await;
        assert_eq!(r.2, Some(0), "{r:?}");
        let log = parse_log(&sh(log_script(&top, None, false, 10, None).unwrap()).await.0);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "secondo «è»");
        assert_eq!(sh(body_script(&top, None, &log[0].hash).unwrap()).await.0.trim(), "secondo «è»");
        assert!(body_script(&top, None, "--all").is_err());
        // Filters: an author (fixed string), a branch.
        let only = |refs: &[&str], authors: &[&str]| log_script_with(&top, None, false, 10, None, &refs.iter().map(|x| x.to_string()).collect::<Vec<_>>(), &authors.iter().map(|x| x.to_string()).collect::<Vec<_>>()).unwrap();
        assert_eq!(parse_log(&sh(only(&[], &["t@x"])).await.0).len(), 2);
        assert_eq!(parse_log(&sh(only(&[], &["nessuno@x", "t@x"])).await.0).len(), 2, "more authors: any of them");
        assert_eq!(parse_log(&sh(only(&[], &["nessuno@x"])).await.0).len(), 0);
        assert_eq!(parse_log(&sh(only(&["main"], &[])).await.0).len(), 2);
        assert!(log_script_with(&top, None, false, 10, None, &["--all".into()], &[]).is_err());
        let files = parse_name_status(&sh(show_script(&top, None, &log[0].hash, Some(&log[1].hash)).unwrap()).await.0);
        assert_eq!(files.len(), 2, "{files:?}");
        let root = parse_name_status(&sh(show_script(&top, None, &log[1].hash, None).unwrap()).await.0);
        assert_eq!(root.len(), 1, "{root:?}");
        assert_eq!(act(GitAction::CreateBranch { name: "feature/x".into(), start: None, checkout: false }).await.2, Some(0));
        let refs = parse_refs(&sh(refs_script(&top, None)).await.0);
        assert!(refs.iter().any(|r| r.name == "feature/x" && r.kind == "local" && !r.current));
        assert!(refs.iter().any(|r| r.name == "main" && r.current));
        let b = parse_blame(&sh(blame_script(&top, None, "a b.txt").unwrap()).await.0).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].summary, "secondo «è»");
        std::fs::write(dir.join("a b.txt"), "c\n").unwrap();
        assert_eq!(act(GitAction::StashPush { message: Some("prova".into()), untracked: false }).await.2, Some(0));
        let st = parse_stashes(&sh(stash_script(&top, None)).await.0);
        assert_eq!(st.len(), 1);
        assert!(st[0].message.contains("prova"));
        assert_eq!(act(GitAction::StashPop { index: 0 }).await.2, Some(0));
        assert_eq!(act(GitAction::Discard { paths: vec!["a b.txt".into()] }).await.2, Some(0));
        assert_eq!(std::fs::read_to_string(dir.join("a b.txt")).unwrap(), "a\nb\n");
        // Commit of ticked files, nothing staged: a changed and a new file in one commit.
        std::fs::write(dir.join("a b.txt"), "a\nb\nc\n").unwrap();
        std::fs::write(dir.join("terzo.txt"), "t\n").unwrap();
        let r = act(GitAction::Commit { message: "spuntati".into(), amend: false, paths: vec!["a b.txt".into(), "terzo.txt".into()] }).await;
        assert_eq!(r.2, Some(0), "{r:?}");
        let log = parse_log(&sh(log_script(&top, None, false, 10, None).unwrap()).await.0);
        let files = parse_name_status(&sh(show_script(&top, None, &log[0].hash, Some(&log[1].hash)).unwrap()).await.0);
        assert_eq!((log[0].subject.as_str(), files.len()), ("spuntati", 2), "{files:?}");
        // Revert of that commit, then cherry-pick of it again: the file comes and goes.
        let spuntati = log[0].hash.clone();
        let r = act(GitAction::Revert { hash: spuntati.clone(), mainline: None }).await;
        assert_eq!(r.2, Some(0), "{r:?}");
        assert!(!dir.join("terzo.txt").exists());
        let r = act(GitAction::CherryPick { hash: spuntati, mainline: None }).await;
        assert_eq!(r.2, Some(0), "{r:?}");
        assert!(dir.join("terzo.txt").exists());
        let log = parse_log(&sh(log_script(&top, None, false, 10, None).unwrap()).await.0);
        assert!(log[1].subject.starts_with("Revert \"spuntati\""), "{log:?}");
        // Pull with rebase: a clone with its own commit goes on top of a new commit of the origin.
        let clone = dir.with_extension("clone");
        let git = |args: &str| {
            let c = format!("{} {args}", "git -c user.name=T -c user.email=t@x -c init.defaultBranch=main");
            async move { crate::localenv::run_full(&c, None, 20).await.unwrap() }
        };
        let (cq, tq) = (shell_quote(&clone.to_string_lossy()), shell_quote(&top));
        assert_eq!(git(&format!("clone -q {tq} {cq}")).await.2, Some(0));
        std::fs::write(dir.join("origine.txt"), "o\n").unwrap();
        assert_eq!(act(GitAction::Commit { message: "remoto".into(), amend: false, paths: vec!["origine.txt".into()] }).await.2, Some(0));
        std::fs::write(clone.join("locale.txt"), "l\n").unwrap();
        assert_eq!(git(&format!("-C {cq} add locale.txt")).await.2, Some(0));
        assert_eq!(git(&format!("-C {cq} commit -qm locale")).await.2, Some(0));
        let ctop = clone.to_string_lossy().to_string();
        let (body, _) = GitAction::PullRebase.script().unwrap();
        let r = crate::localenv::run_full(&format!("{}git config user.name T; git config user.email t@x; {body}", prelude(&ctop, None, false)), None, 30).await.unwrap();
        assert_eq!(r.2, Some(0), "{r:?}");
        let log = parse_log(&sh(log_script(&ctop, None, false, 10, None).unwrap()).await.0);
        assert_eq!((log[0].subject.as_str(), log[1].subject.as_str()), ("locale", "remoto"), "{log:?}");
        let _ = std::fs::remove_dir_all(&clone);
        // A repository of another user: not read until trusted, then read with safe.directory.
        // Without the global configuration: a `safe.directory = *` there (as on the CI runners) trusts everything.
        let fake = "export GIT_TEST_ASSUME_DIFFERENT_OWNER=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1; ";
        let st = parse_status(&sh(format!("{fake}{}", status_script(&sub, None, false))).await.0, false);
        assert_eq!(st.kind, "foreign");
        assert_eq!(st.top, top);
        let st = parse_status(&sh(format!("{fake}{}", status_script(&sub, Some(&top), false))).await.0, false);
        assert_eq!(st.kind, "repo");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
