//! «Multitasking» (personal option, Impostazioni → Multitasking, off by default; «Progetti» while
//! it was being developed): the projects being developed, a customer's or not (a library, such as the Sinlog core). A project joins its folder on the
//! development server (where the user works in tmux with Claude Code) with its own
//! servers. The list is personal: a setting of this Mac (`projects`; `clients`, its name before
//! «Clienti» became «Progetti», is still read), never shared with the team.
//!
//! `projects_status` reads in one SSH command what is open on the development server: tmux
//! sessions and panes, Claude Code processes (with their folder, tmux session and last activity)
//! and the Git state of the projects' folders. Nothing is changed there: ending a tmux session goes
//! through `tmux_kill`, ending a Claude Code that is in no tmux session through `projects_claude_stop`.
use std::collections::HashMap;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::error::CmdResult;
use crate::manager::AppState;
use crate::term::shell_quote;

const SETTING: &str = "projects";
/// The setting before the rename to «Progetti»: read while `projects` is missing.
const OLD_SETTING: &str = "clients";
/// Folders whose Git state is read in one call.
const MAX_PATHS: usize = 40;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// What it is, shown as a label: «cliente», «libreria» (the core too), «interno» ("" = not said).
    #[serde(default)]
    pub kind: String,
    /// The project's folder on the development server (e.g. ~/projects/sinlog-v4/sinlog-acme).
    #[serde(default)]
    pub dev_path: String,
    /// The project's servers (ids), in the order shown.
    #[serde(default)]
    pub servers: Vec<String>,
    /// Marked as being worked on: first among the projects.
    #[serde(default)]
    pub active: bool,
    /// Unix seconds: when the work was last opened.
    #[serde(default)]
    pub opened_at: i64,
    #[serde(default)]
    pub notes: String,
}

async fn load(state: &AppState) -> Vec<Project> {
    let mut all = match state.store.get_setting::<Vec<Project>>(SETTING).await.ok().flatten() {
        Some(v) => v,
        None => state.store.get_setting::<Vec<Project>>(OLD_SETTING).await.ok().flatten().unwrap_or_default(),
    };
    for c in &mut all {
        c.kind = kind_of(&c.kind);
    }
    all
}

/// The kind as saved: «core» was a kind of its own, now the core is a library like the others.
fn kind_of(kind: &str) -> String {
    match kind.trim().to_lowercase().as_str() {
        "core" => "libreria".into(),
        k => k.to_string(),
    }
}

/// Checks and tidies a project before saving it among `all` (id for a new one, trimmed fields,
/// name not repeated, servers not repeated).
pub fn tidy(mut c: Project, all: &[Project]) -> Result<Project> {
    c.name = c.name.trim().to_string();
    c.kind = kind_of(&c.kind);
    c.dev_path = c.dev_path.trim().trim_end_matches('/').to_string();
    c.notes = c.notes.trim().to_string();
    if c.name.is_empty() {
        bail!("il nome del progetto è obbligatorio");
    }
    if c.id.is_empty() {
        c.id = uuid::Uuid::new_v4().to_string();
    }
    if let Some(o) = all.iter().find(|o| o.id != c.id && o.name.eq_ignore_ascii_case(&c.name)) {
        bail!("c'è già un progetto «{}»", o.name);
    }
    if c.dev_path.chars().any(|ch| ch == '\n' || ch == '\0') {
        bail!("cartella non valida");
    }
    let mut seen = std::collections::HashSet::new();
    c.servers.retain(|s| !s.is_empty() && seen.insert(s.clone()));
    Ok(c)
}

#[tauri::command]
pub async fn projects_list(state: State<'_, AppState>) -> CmdResult<Vec<Project>> {
    Ok(load(&state).await)
}

/// Saves a project (new or changed); returns it as saved.
#[tauri::command]
pub async fn projects_save(state: State<'_, AppState>, project: Project) -> CmdResult<Project> {
    let mut all = load(&state).await;
    let c = tidy(project, &all)?;
    match all.iter_mut().find(|o| o.id == c.id) {
        Some(o) => *o = c.clone(),
        None => all.push(c.clone()),
    }
    all.sort_by_key(|c| c.name.to_lowercase());
    state.store.set_setting(SETTING, Some(&all)).await?;
    Ok(c)
}

#[tauri::command]
pub async fn projects_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let mut all = load(&state).await;
    all.retain(|c| c.id != id);
    state.store.set_setting(SETTING, Some(&all)).await?;
    Ok(())
}

/// A tmux pane of the development server.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pane {
    pub session: String,
    /// Clients attached to the session (a terminal showing it, here or elsewhere).
    pub attached: u32,
    /// Unix seconds of the session's last activity.
    pub activity: i64,
    pub pid: u32,
    pub path: String,
    pub command: String,
}

/// A Claude Code running on the development server.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeProc {
    pub pid: u32,
    /// Seconds since it started.
    pub elapsed: u64,
    pub cwd: String,
    /// The tmux session it runs in (None: outside tmux, e.g. a plain SSH terminal).
    pub session: Option<String>,
    /// Unix seconds of the last write to its conversation (~/.claude/projects/…/*.jsonl).
    pub last_activity: Option<i64>,
    /// CPU ticks it used during the reading (about three seconds). At work it keeps using some even
    /// when a long command leaves the conversation unwritten for minutes; waiting, none.
    pub cpu: Option<u32>,
    /// A background session of Claude Code (run by its daemon, `claude daemon run`): in no
    /// terminal. The daemon itself and its helpers (`bg-pty-host`, `bg-spare`) are not listed.
    pub background: bool,
    /// The short id Claude Code gives a background session (`claude stop <id>`, `claude attach <id>`).
    pub job: Option<String>,
    /// The name Claude Code gave the session (read from `~/.claude/sessions/<pid>.json`, if there).
    pub name: Option<String>,
}

/// Git state of a project's folder.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepoState {
    /// The folder as asked (`devPath`).
    pub path: String,
    /// The same, absolute (to match panes and Claude Code).
    pub abs: String,
    pub exists: bool,
    pub branch: Option<String>,
    /// Lines of `git status --porcelain` (changed, new, deleted files).
    pub changes: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DevStatus {
    pub now: i64,
    pub tmux: bool,
    pub panes: Vec<Pane>,
    pub claude: Vec<ClaudeProc>,
    pub repos: Vec<RepoState>,
}

/// `~/x` → `"$HOME"/'x'` (expanded by the remote shell), anything else quoted.
fn quote_path(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(rest) => format!("\"$HOME\"/{}", shell_quote(rest)),
        None if p == "~" => "\"$HOME\"".into(),
        None => shell_quote(p),
    }
}

/// The one command run on the development server. Sections start with `@@NAME`; fields are
/// separated by tabs.
pub fn status_script(paths: &[String]) -> String {
    let mut s = String::from(
        "echo @@NOW; date +%s\n\
         echo @@TMUX; command -v tmux >/dev/null 2>&1 && echo yes || echo no\n\
         tmux list-panes -a -F '#{session_name}\t#{session_attached}\t#{session_activity}\t#{pane_pid}\t#{pane_current_path}\t#{pane_current_command}' 2>/dev/null\n\
         echo @@PS; ps -eo pid=,ppid= 2>/dev/null\n\
         echo @@CLAUDE\n\
         C=$(ps -eo pid=,comm=,args= 2>/dev/null | awk '($2==\"claude\" || $3 ~ /\\/claude\\/versions\\// || $0 ~ /@anthropic-ai\\/[c]laude-code/) && $0 !~ / (daemon run|bg-pty-host|bg-spare) / {print $1}')\n\
         for p in $C; do\n\
         c=$(readlink /proc/$p/cwd 2>/dev/null); e=$(printf %s \"$c\" | sed 's#[^A-Za-z0-9]#-#g');\n\
         t=$(ls -t \"$HOME/.claude/projects/$e\"/*.jsonl 2>/dev/null | head -1); m=; [ -n \"$t\" ] && m=$(stat -c %Y \"$t\" 2>/dev/null);\n\
         b=0; ps -o args= -p \"$(ps -o ppid= -p $p 2>/dev/null | tr -d ' ')\" 2>/dev/null | grep -q bg-pty-host && b=1;\n\
         f=\"$HOME/.claude/sessions/$p.json\"; j=; n=; [ -f \"$f\" ] && { j=$(sed -n 's/.*\"jobId\":\"\\([^\"]*\\)\".*/\\1/p' \"$f\" | head -1); n=$(sed -n 's/.*\"name\":\"\\([^\"]*\\)\".*/\\1/p' \"$f\" | head -1 | tr -d '\\t'); };\n\
         printf '%s\\t%s\\t%s\\t%s\\t%s\\t%s\\t%s\\n' \"$p\" \"$(ps -o etimes= -p $p 2>/dev/null | tr -d ' ')\" \"$c\" \"$m\" \"$b\" \"$j\" \"$n\"; done\n\
         echo @@CPU1; for p in $C; do echo \"$p $(cut -d')' -f2- /proc/$p/stat 2>/dev/null | awk '{print $12+$13}')\"; done\n\
         echo @@REPO\n",
    );
    for (i, p) in paths.iter().enumerate() {
        s.push_str(&format!(
            "d={}; if [ -d \"$d\" ]; then a=$(cd \"$d\" && pwd -P); b=$(git -C \"$d\" rev-parse --abbrev-ref HEAD 2>/dev/null); n=$(git -C \"$d\" status --porcelain 2>/dev/null | wc -l); printf '%s\\t1\\t%s\\t%s\\t%s\\n' {i} \"$a\" \"$b\" \"$n\"; else printf '%s\\t0\\t\\t\\t0\\n' {i}; fi\n",
            quote_path(p)
        ));
    }
    // The second reading of the CPU, three seconds after the first: only with a Claude Code open.
    s.push_str("echo @@CPU2; [ -n \"$C\" ] && sleep 3; for p in $C; do echo \"$p $(cut -d')' -f2- /proc/$p/stat 2>/dev/null | awk '{print $12+$13}')\"; done\n");
    s
}

/// Reads the output of `status_script` (pure, tested).
pub fn parse_status(out: &str, paths: &[String]) -> DevStatus {
    let mut st = DevStatus::default();
    let mut section = "";
    let mut parents: HashMap<u32, u32> = HashMap::new();
    let mut claude_raw: Vec<ClaudeProc> = vec![];
    // CPU ticks of each Claude Code at the two readings.
    let mut cpu: [HashMap<u32, u64>; 2] = [HashMap::new(), HashMap::new()];
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("@@") {
            section = match name.trim() {
                "NOW" => "now",
                "TMUX" => "tmux",
                "PS" => "ps",
                "CLAUDE" => "claude",
                "REPO" => "repo",
                "CPU1" => "cpu1",
                "CPU2" => "cpu2",
                _ => "",
            };
            continue;
        }
        match section {
            "now" => st.now = line.trim().parse().unwrap_or(0),
            "tmux" => {
                if line == "yes" {
                    st.tmux = true;
                } else if line == "no" {
                    st.tmux = false;
                } else {
                    let f: Vec<&str> = line.split('\t').collect();
                    if f.len() >= 6 {
                        st.panes.push(Pane {
                            session: f[0].to_string(),
                            attached: f[1].parse().unwrap_or(0),
                            activity: f[2].parse().unwrap_or(0),
                            pid: f[3].parse().unwrap_or(0),
                            path: f[4].to_string(),
                            command: f[5..].join("\t"),
                        });
                    }
                }
            }
            "ps" => {
                let mut it = line.split_whitespace();
                if let (Some(Ok(pid)), Some(Ok(ppid))) = (it.next().map(str::parse::<u32>), it.next().map(str::parse::<u32>)) {
                    parents.insert(pid, ppid);
                }
            }
            "claude" => {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 3
                    && let Ok(pid) = f[0].parse::<u32>()
                {
                    let text = |i: usize| f.get(i).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
                    claude_raw.push(ClaudeProc { pid, elapsed: f[1].parse().unwrap_or(0), cwd: f[2].to_string(), session: None, last_activity: f.get(3).and_then(|m| m.trim().parse().ok()), cpu: None, background: f.get(4).is_some_and(|b| b.trim() == "1"), job: text(5), name: text(6) });
                }
            }
            "cpu1" | "cpu2" => {
                let mut it = line.split_whitespace();
                if let (Some(Ok(pid)), Some(Ok(t))) = (it.next().map(str::parse::<u32>), it.next().map(str::parse::<u64>)) {
                    cpu[usize::from(section == "cpu2")].insert(pid, t);
                }
            }
            "repo" => {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 5
                    && let Ok(i) = f[0].parse::<usize>()
                    && let Some(p) = paths.get(i)
                {
                    st.repos.push(RepoState {
                        path: p.clone(),
                        abs: f[2].to_string(),
                        exists: f[1] == "1",
                        branch: Some(f[3].to_string()).filter(|b| !b.is_empty()),
                        changes: f[4].trim().parse().unwrap_or(0),
                    });
                }
            }
            _ => {}
        }
    }
    // The tmux session of each Claude Code: the pane whose shell is one of its ancestors.
    let pane_of: HashMap<u32, String> = st.panes.iter().map(|p| (p.pid, p.session.clone())).collect();
    for mut c in claude_raw {
        let pid = c.pid;
        let mut session = None;
        let mut cur = pid;
        for _ in 0..64 {
            if let Some(s) = pane_of.get(&cur) {
                session = Some(s.clone());
                break;
            }
            match parents.get(&cur) {
                Some(&p) if p > 1 && p != cur => cur = p,
                _ => break,
            }
        }
        let used = match (cpu[0].get(&pid), cpu[1].get(&pid)) {
            (Some(a), Some(b)) => Some(b.saturating_sub(*a) as u32),
            _ => None,
        };
        c.session = session;
        c.cpu = used;
        st.claude.push(c);
    }
    // Claude Code spawns helpers with the same name: keep the outermost of each chain.
    let pids: std::collections::HashSet<u32> = st.claude.iter().map(|c| c.pid).collect();
    st.claude.retain(|c| parents.get(&c.pid).is_none_or(|pp| !pids.contains(pp)));
    st
}

/// What is open on the development server, and the Git state of `paths` (the projects' folders).
#[tauri::command]
pub async fn projects_status(state: State<'_, AppState>, server_id: String, paths: Vec<String>) -> CmdResult<DevStatus> {
    let paths: Vec<String> = paths.into_iter().filter(|p| !p.trim().is_empty()).take(MAX_PATHS).collect();
    let script = status_script(&paths);
    let out = if crate::localenv::is_local(&server_id) {
        crate::localenv::run(&script).await?.0
    } else {
        let (_, target) = state.ssh_target(&server_id).await?;
        state.ssh.get(&target).await?.exec(&script).await?.stdout
    };
    Ok(parse_status(&out, &paths))
}

/// The command that ends the Claude Code with process `pid` on the development server: a background
/// session with `claude stop <id>` (its daemon would otherwise count it as crashed), any other with
/// SIGTERM, as closing its terminal would. Checked there first that `pid` still is a Claude Code:
/// the state read may be half a minute old. Prints `@@GONE` when the process is no longer there.
pub fn claude_stop_script(pid: u32) -> String {
    format!(
        "p={pid}; PATH=\"$HOME/.local/bin:$PATH\"\n\
         a=$(ps -o comm=,args= -p $p 2>/dev/null)\n\
         [ -n \"$a\" ] || {{ echo @@GONE; exit 0; }}\n\
         printf '%s\\n' \"$a\" | awk '($1==\"claude\" || $2 ~ /\\/claude\\/versions\\// || $0 ~ /@anthropic-ai\\/claude-code/) && $0 !~ / (daemon run|bg-pty-host|bg-spare) / {{f=1}} END {{exit !f}}' || {{ echo \"il processo $p non è un Claude Code\"; exit 3; }}\n\
         j=; if ps -o args= -p \"$(ps -o ppid= -p $p 2>/dev/null | tr -d ' ')\" 2>/dev/null | grep -q bg-pty-host; then j=$(sed -n 's/.*\"jobId\":\"\\([A-Za-z0-9_-]*\\)\".*/\\1/p' \"$HOME/.claude/sessions/$p.json\" 2>/dev/null | head -1); fi\n\
         if [ -n \"$j\" ] && command -v claude >/dev/null 2>&1; then claude stop \"$j\" 2>&1 || exit 4; else kill -TERM $p 2>&1 || exit 4; fi\n"
    )
}

/// Ends a Claude Code that is in no tmux session (a background session, or one in a plain terminal).
#[tauri::command]
pub async fn projects_claude_stop(state: State<'_, AppState>, server_id: String, pid: u32) -> CmdResult<()> {
    let script = claude_stop_script(pid);
    let (out, code) = if crate::localenv::is_local(&server_id) {
        crate::localenv::run(&script).await?
    } else {
        let (_, target) = state.ssh_target(&server_id).await?;
        let o = state.ssh.get(&target).await?.exec(&script).await?;
        (o.stdout, o.exit_code.map(|c| c as i32))
    };
    if code != Some(0) {
        return Err(crate::error::AppError::other(format!("Claude Code non chiuso: {}", out.trim())));
    }
    Ok(())
}

/// Git repositories under ~/projects on the development server (up to three levels down), to
/// suggest a new project's folder: paths starting with `~/`.
#[tauri::command]
pub async fn projects_repos(state: State<'_, AppState>, server_id: String) -> CmdResult<Vec<String>> {
    let cmd = "cd \"$HOME\" && find projects -maxdepth 4 -name .git -not -path '*/node_modules/*' -not -path '*/vendor/*' 2>/dev/null | sed 's#/\\.git$##' | sort | head -500";
    let out = if crate::localenv::is_local(&server_id) {
        crate::localenv::run(cmd).await?.0
    } else {
        let (_, target) = state.ssh_target(&server_id).await?;
        state.ssh.get(&target).await?.exec(cmd).await?.stdout
    };
    Ok(out.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("~/{l}")).collect())
}

/// Runs `script` on the development server (this Mac when it is «Questo Mac»), returning stdout.
async fn dev_run(state: &AppState, server_id: &str, script: &str) -> Result<String, crate::error::AppError> {
    Ok(if crate::localenv::is_local(server_id) {
        crate::localenv::run(script).await?.0
    } else {
        let (_, target) = state.ssh_target(server_id).await?;
        state.ssh.get(&target).await?.exec(script).await?.stdout
    })
}

/// Files listed by the editor of «Prompt» (`@` completion) at most.
const MAX_FILES: usize = 20_000;
/// CLAUDE.md sent as context of a prompt at most (bytes).
const MAX_CLAUDE_MD: usize = 20_000;

/// The files of a project's Git repository (tracked and new, without the ignored ones).
pub fn files_script(path: &str) -> String {
    format!("cd {} 2>/dev/null && git ls-files --cached --others --exclude-standard 2>/dev/null | head -{MAX_FILES}", quote_path(path))
}

/// Paths of the files of the project in `path` (relative to it), for `@` in «Prompt».
#[tauri::command]
pub async fn projects_files(state: State<'_, AppState>, server_id: String, path: String) -> CmdResult<Vec<String>> {
    let out = dev_run(&state, &server_id, &files_script(&path)).await?;
    Ok(out.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
}

/// What a prompt's assistant knows of its project: Git state and the project's CLAUDE.md.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub branch: String,
    /// `git status --short`, at most 60 lines.
    pub status: String,
    /// `git log -5 --oneline`.
    pub log: String,
    /// The project's CLAUDE.md, cut at about 20 KB ("" when missing).
    pub claude_md: String,
}

pub fn brief_script(path: &str) -> String {
    format!(
        "cd {} 2>/dev/null || exit 0\n\
         echo @@BRANCH; git rev-parse --abbrev-ref HEAD 2>/dev/null\n\
         echo @@STATUS; git status --short 2>/dev/null | head -60\n\
         echo @@LOG; git log -5 --oneline 2>/dev/null\n\
         echo @@CLAUDE; head -c {MAX_CLAUDE_MD} CLAUDE.md 2>/dev/null\n",
        quote_path(path)
    )
}

pub fn parse_brief(out: &str) -> Brief {
    let mut b = Brief::default();
    let mut cur: Option<&mut String> = None;
    for line in out.lines() {
        match line {
            "@@BRANCH" => cur = Some(&mut b.branch),
            "@@STATUS" => cur = Some(&mut b.status),
            "@@LOG" => cur = Some(&mut b.log),
            "@@CLAUDE" => cur = Some(&mut b.claude_md),
            _ => {
                if let Some(c) = cur.as_deref_mut() {
                    c.push_str(line);
                    c.push('\n');
                }
            }
        }
    }
    for f in [&mut b.branch, &mut b.status, &mut b.log, &mut b.claude_md] {
        *f = f.trim_end().to_string();
    }
    b
}

/// Git state and CLAUDE.md of the project in `path`, as context of its prompts.
#[tauri::command]
pub async fn projects_brief(state: State<'_, AppState>, server_id: String, path: String) -> CmdResult<Brief> {
    Ok(parse_brief(&dev_run(&state, &server_id, &brief_script(&path)).await?))
}

/// The active pane of a tmux session, read just before pasting a prompt into it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivePane {
    /// `pane_current_command`: what runs in front in the pane.
    pub command: String,
    /// In copy mode (scrolling back): a paste would not reach the program.
    pub in_mode: bool,
    /// Claude Code's input is in shell mode (`!`): what is pasted there would run as a command on
    /// Enter. Read from the bottom of the screen («! for shell mode», Claude Code 2.1).
    pub shell_mode: bool,
}

pub fn pane_script(session: &str) -> String {
    let t = shell_quote(&format!("={session}:"));
    format!("tmux display-message -p -t {t} '#{{pane_current_command}}\t#{{pane_in_mode}}' 2>/dev/null || exit 0\necho @@SCREEN; tmux capture-pane -p -t {t} 2>/dev/null | grep -v '^[[:space:]]*$' | tail -n 4")
}

pub fn parse_pane(out: &str) -> Option<ActivePane> {
    let (head, screen) = out.split_once("@@SCREEN").unwrap_or((out, ""));
    let line = head.lines().map(str::trim_end).find(|l| !l.is_empty())?;
    let (command, mode) = line.split_once('\t').unwrap_or((line, "0"));
    let shell_mode = screen.lines().any(|l| l.trim_start().starts_with("! for shell mode"));
    Some(ActivePane { command: command.trim().to_string(), in_mode: mode.trim() == "1", shell_mode })
}

/// What runs in the active pane of tmux session `session` now (None: no such session).
#[tauri::command]
pub async fn projects_active_pane(state: State<'_, AppState>, server_id: String, session: String) -> CmdResult<Option<ActivePane>> {
    if !crate::term::valid_tmux_name(&session) {
        return Err(crate::error::AppError::other("sessione tmux non valida"));
    }
    Ok(parse_pane(&dev_run(&state, &server_id, &pane_script(&session)).await?))
}

/// The program in front in the terminal of shell `pid` (a tab of Questo Mac without tmux): the
/// foreground process group of its tty (`tpgid`), as the name of its leader.
pub fn foreground_script(pid: u32) -> String {
    format!("g=$(ps -o tpgid= -p {pid} 2>/dev/null | tr -d ' '); [ -n \"$g\" ] && [ \"$g\" != -1 ] && ps -o comm= -p \"$g\" 2>/dev/null")
}

/// The last part of the path `ps` gives (macOS: the whole path; Linux: the name).
pub fn parse_foreground(out: &str) -> Option<String> {
    let line = out.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.rsplit('/').next().unwrap_or(line).trim_start_matches('-').to_string())
}

/// What runs in front in the local terminal whose shell is `pid` (None: nothing, or gone).
#[tauri::command]
pub async fn local_foreground(pid: u32) -> CmdResult<Option<String>> {
    Ok(parse_foreground(&crate::localenv::run(&foreground_script(pid)).await?.0))
}

/// Definitions listed for `@` in «Prompt» at most.
const MAX_SYMBOLS: usize = 30_000;

/// A function, class or type defined in the project (for `@` in «Prompt»).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Symbol {
    pub name: String,
    /// function, class, interface, trait, struct, enum, type.
    pub kind: String,
    pub file: String,
    pub line: u32,
}

/// The lines of the project's tracked files that define something (POSIX ERE for `git grep -E`).
pub fn symbols_script(path: &str) -> String {
    let re = "(^|[^A-Za-z0-9_])(function|class|interface|trait|struct|enum|def|fn|type)[[:space:]]+[A-Za-z_]|(const|let)[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*=[[:space:]]*(async[[:space:]]*)?(\\(|function)";
    format!(
        "cd {} 2>/dev/null && git grep -nIE '{re}' -- '*.php' '*.ts' '*.tsx' '*.js' '*.jsx' '*.vue' '*.rs' '*.py' '*.go' ':!vendor' ':!node_modules' ':!*.min.js' ':!dist' 2>/dev/null | head -60000",
        quote_path(path)
    )
}

static DEF: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\b(function|class|interface|trait|struct|enum|def|fn|type)\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap());
static ARROW: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\b(?:const|let)\s+([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(?:async\s*)?(?:\(|function)").unwrap());

/// `file:line:text` lines of `git grep -n` → the definitions, once per name and file.
pub fn parse_symbols(out: &str) -> Vec<Symbol> {
    let mut seen = std::collections::HashSet::new();
    let mut list = vec![];
    for l in out.lines() {
        let Some((file, rest)) = l.split_once(':') else { continue };
        let Some((line, text)) = rest.split_once(':') else { continue };
        let Ok(line) = line.parse::<u32>() else { continue };
        let t = text.trim_start();
        // Comments, and imports (`import { type X }`, `use a::{fn}`) that only name what is elsewhere.
        if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") || t.starts_with('#') || ["import ", "use ", "pub use ", "from ", "export {", "export type {", "export * "].iter().any(|p| t.starts_with(p)) {
            continue;
        }
        let (name, kind) = if let Some(c) = ARROW.captures(t) {
            (c[1].to_string(), "function".to_string())
        } else if let Some(c) = DEF.captures(t) {
            let k = match &c[1] {
                "def" | "fn" => "function",
                k => k,
            };
            (c[2].to_string(), k.to_string())
        } else {
            continue;
        };
        if seen.insert((name.clone(), file.to_string())) {
            list.push(Symbol { name, kind, file: file.to_string(), line });
            if list.len() >= MAX_SYMBOLS {
                break;
            }
        }
    }
    list
}

/// Functions, classes and types defined in the project in `path`, for `@` in «Prompt».
#[tauri::command]
pub async fn projects_symbols(state: State<'_, AppState>, server_id: String, path: String) -> CmdResult<Vec<Symbol>> {
    Ok(parse_symbols(&dev_run(&state, &server_id, &symbols_script(&path)).await?))
}

/// Appends `rules` as points to the project's CLAUDE.md (created if missing), under a «## Regole»
/// title added when the file has none. Only appends: nothing there can be lost. Prints `@@OK`.
pub fn append_rules_script(path: &str, rules: &[String]) -> Result<String> {
    let rules: Vec<&str> = rules.iter().map(|r| r.trim()).filter(|r| !r.is_empty()).collect();
    if rules.is_empty() {
        bail!("nessuna regola da aggiungere");
    }
    if rules.iter().any(|r| r.chars().any(|c| c.is_control())) || rules.iter().map(|r| r.len()).sum::<usize>() > 10_000 {
        bail!("regole non valide");
    }
    use base64::Engine;
    let text: String = rules.iter().map(|r| format!("- {r}\n")).collect();
    let b64 = base64::engine::general_purpose::STANDARD.encode(text);
    Ok(format!(
        "cd {} || exit 3\n\
         f=CLAUDE.md\n\
         if [ -s \"$f\" ] && [ -n \"$(tail -c1 \"$f\")\" ]; then echo >> \"$f\" || exit 4; fi\n\
         if ! grep -q '^## Regole' \"$f\" 2>/dev/null; then if [ -s \"$f\" ]; then printf '\\n## Regole\\n\\n' >> \"$f\"; else printf '## Regole\\n\\n' >> \"$f\"; fi || exit 4; fi\n\
         printf %s '{b64}' | base64 -d >> \"$f\" || exit 4\n\
         echo @@OK\n",
        quote_path(path)
    ))
}

/// Adds rules repeated in the project's prompts to its CLAUDE.md, on the development server.
#[tauri::command]
pub async fn projects_append_claude_md(state: State<'_, AppState>, server_id: String, path: String, rules: Vec<String>) -> CmdResult<()> {
    let out = dev_run(&state, &server_id, &append_rules_script(&path, &rules)?).await?;
    if !out.contains("@@OK") {
        return Err(crate::error::AppError::other(format!("CLAUDE.md non aggiornato: {}", out.trim())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_checks_names_and_servers() {
        let a = tidy(Project { name: " Acme ".into(), dev_path: "~/projects/sinlog-v4/sinlog-acme/".into(), servers: vec!["s1".into(), "s1".into(), "".into(), "s2".into()], ..Default::default() }, &[]).unwrap();
        assert_eq!((a.name.as_str(), a.dev_path.as_str(), a.servers.len()), ("Acme", "~/projects/sinlog-v4/sinlog-acme", 2));
        assert!(!a.id.is_empty());
        assert!(tidy(Project { name: "acme".into(), ..Default::default() }, std::slice::from_ref(&a)).is_err());
        assert!(tidy(Project { id: a.id.clone(), name: "acme".into(), ..Default::default() }, std::slice::from_ref(&a)).is_ok(), "the same project renamed");
        assert!(tidy(Project { name: "  ".into(), ..Default::default() }, &[]).is_err());
        assert_eq!(tidy(Project { name: "Core".into(), kind: " Core ".into(), ..Default::default() }, &[]).unwrap().kind, "libreria", "the core is a library");
    }

    #[test]
    fn paths_are_quoted_for_the_remote_shell() {
        assert_eq!(quote_path("~/projects/a b"), "\"$HOME\"/'projects/a b'");
        assert_eq!(quote_path("/srv/x'y"), shell_quote("/srv/x'y"));
        let s = status_script(&["~/projects/x".into()]);
        assert!(s.contains("d=\"$HOME\"/'projects/x';") && s.contains("@@REPO"));
    }

    #[test]
    fn prompt_context_scripts() {
        assert!(files_script("~/projects/a b").starts_with("cd \"$HOME\"/'projects/a b' 2>/dev/null && git ls-files"));
        assert!(brief_script("/srv/x'y").starts_with(&format!("cd {} 2>/dev/null || exit 0", shell_quote("/srv/x'y"))));
        let b = parse_brief("@@BRANCH\nmain\n@@STATUS\n M src/a.ts\n?? b.rs\n@@LOG\nabc Uno\n@@CLAUDE\n# Regole\n\n- una\n");
        assert_eq!((b.branch.as_str(), b.status.as_str(), b.log.as_str()), ("main", " M src/a.ts\n?? b.rs", "abc Uno"));
        assert_eq!(b.claude_md, "# Regole\n\n- una");
        assert_eq!(parse_brief(""), Brief::default(), "no folder: nothing");
        assert!(pane_script("progetto-a'b").starts_with("tmux display-message -p -t '=progetto-a'\\''b:' '#{pane_current_command}\t#{pane_in_mode}' 2>/dev/null || exit 0\necho @@SCREEN; tmux capture-pane -p -t '=progetto-a'\\''b:'"));
        assert_eq!(parse_pane("claude\t0\n@@SCREEN\n❯ Try \"fix\"\n  ⏵⏵ auto mode on (shift+tab to cycle)\n"), Some(ActivePane { command: "claude".into(), in_mode: false, shell_mode: false }));
        assert_eq!(parse_pane("claude\t0\n@@SCREEN\n!  ls\n  ! for shell mode\n").map(|p| p.shell_mode), Some(true));
        assert_eq!(parse_pane("zsh\t1"), Some(ActivePane { command: "zsh".into(), in_mode: true, shell_mode: false }));
        assert_eq!(parse_pane(""), None);
        assert_eq!(parse_pane("@@SCREEN\n"), None, "no such session");
    }

    #[test]
    fn foreground_of_a_local_terminal() {
        let s = foreground_script(4242);
        assert!(s.contains("ps -o tpgid= -p 4242") && s.contains("ps -o comm= -p \"$g\""), "{s}");
        assert_eq!(parse_foreground("/Users/x/.local/share/claude/versions/2.1.337\n").as_deref(), Some("2.1.337"));
        assert_eq!(parse_foreground("  claude \n").as_deref(), Some("claude"));
        assert_eq!(parse_foreground("-zsh\n").as_deref(), Some("zsh"));
        assert_eq!(parse_foreground("\n"), None);
    }

    #[test]
    fn symbols_and_rules() {
        let s = symbols_script("~/projects/a b");
        assert!(s.starts_with("cd \"$HOME\"/'projects/a b' 2>/dev/null && git grep -nIE '") && s.contains("':!vendor'"));
        let out = "app/Models/Client.php:12:class Client extends Model\n\
                   app/Models/Client.php:30:    public function scopeArchived($q)\n\
                   src/ClientList.tsx:5:export function ClientList() {\n\
                   src/ClientList.tsx:9:  const loadClients = async () => {\n\
                   src/types.ts:3:export interface ClientRow {\n\
                   src/lib.rs:7:pub fn parse_status(out: &str) -> DevStatus {\n\
                   src/lib.rs:8:// fn commented() {}\n\
                   src/a.ts:1:import { linter, type Diagnostic } from \"x\";\n\
                   tools/x.py:1:def main():\n\
                   src/ClientList.tsx:40:export function ClientList() {\n\
                   broken line\n";
        let v = parse_symbols(out);
        let names: Vec<(&str, &str, u32)> = v.iter().map(|x| (x.name.as_str(), x.kind.as_str(), x.line)).collect();
        assert_eq!(names, vec![("Client", "class", 12), ("scopeArchived", "function", 30), ("ClientList", "function", 5), ("loadClients", "function", 9), ("ClientRow", "interface", 3), ("parse_status", "function", 7), ("main", "function", 1)]);
        let a = append_rules_script("~/p", &["usa pnpm, non npm".into(), " ".into()]).unwrap();
        assert!(a.starts_with("cd \"$HOME\"/'p' || exit 3\n") && a.ends_with("echo @@OK\n"));
        use base64::Engine;
        assert!(a.contains(&base64::engine::general_purpose::STANDARD.encode("- usa pnpm, non npm\n")));
        assert!(append_rules_script("~/p", &[" ".into()]).is_err());
        assert!(append_rules_script("~/p", &["a\nrm -rf".into()]).is_err());
    }

    #[test]
    fn claude_is_stopped_by_pid_after_checking_it() {
        let s = claude_stop_script(475688);
        assert!(s.starts_with("p=475688; ") && s.contains("echo @@GONE; exit 0;"), "{s}");
        assert!(s.contains("claude stop \"$j\"") && s.contains("else kill -TERM $p"), "{s}");
        assert!(s.contains(r#"sed -n 's/.*"jobId":"\([A-Za-z0-9_-]*\)".*/\1/p' "$HOME/.claude/sessions/$p.json""#), "{s}");
        assert!(status_script(&[]).contains(r#"n=$(sed -n 's/.*"name":"\([^"]*\)".*/\1/p' "$f" | head -1 | tr -d '\t')"#));
    }

    #[test]
    fn status_is_parsed_and_claude_matched_to_tmux() {
        let out = "@@NOW\n1700000000\n@@TMUX\nyes\n\
                   progetto-acme\t1\t1699999990\t100\t/home/m/projects/sinlog-v4/sinlog-acme\tclaude\n\
                   skipper-ab-dev-1\t0\t1699990000\t200\t/home/m\tbash\n\
                   @@PS\n  100     1\n  101   100\n  102   101\n  300     1\n\
                   @@CLAUDE\n101\t3600\t/home/m/projects/sinlog-v4/sinlog-acme\t1699999999\t0\n102\t3000\t/home/m/projects/sinlog-v4/sinlog-acme\t\n300\t60\t/home/m/tmp\t\t1\t9f8b3339\tanalisi specifiche\n\
                   @@CPU1\n101 5000\n300 70\n\
                   @@REPO\n0\t1\t/home/m/projects/sinlog-v4/sinlog-acme\tmain\t3\n1\t0\t\t\t0\n\
                   @@CPU2\n101 5006\n300 70\n";
        let paths = vec!["~/projects/sinlog-v4/sinlog-acme".to_string(), "~/projects/gone".to_string()];
        let st = parse_status(out, &paths);
        assert_eq!(st.now, 1_700_000_000);
        assert!(st.tmux);
        assert_eq!(st.panes.len(), 2);
        assert_eq!(st.panes[0].attached, 1);
        // 102 is a helper of 101: only the outer one is listed.
        assert_eq!(st.claude.len(), 2, "{:?}", st.claude);
        assert_eq!(st.claude[0].session.as_deref(), Some("progetto-acme"));
        assert_eq!(st.claude[0].last_activity, Some(1_699_999_999));
        assert_eq!(st.claude[1].session, None);
        assert_eq!((st.claude[0].cpu, st.claude[1].cpu), (Some(6), Some(0)));
        assert_eq!((st.claude[0].background, st.claude[1].background), (false, true));
        assert_eq!((st.claude[1].job.as_deref(), st.claude[1].name.as_deref()), (Some("9f8b3339"), Some("analisi specifiche")));
        assert_eq!((st.claude[0].job.as_deref(), st.claude[0].name.as_deref()), (None, None));
        assert_eq!(st.repos[0].branch.as_deref(), Some("main"));
        assert_eq!(st.repos[0].changes, 3);
        assert!(st.repos[0].exists && !st.repos[1].exists);
        assert_eq!(st.repos[1].path, "~/projects/gone");
    }
}
