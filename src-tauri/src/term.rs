//! Interactive terminals: a pty + login shell on the pooled SSH session of a connection, or
//! on this Mac («Questo Mac», a local pty).
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use russh::client::Msg;
use russh::{ChannelMsg, ChannelWriteHalf};
use serde::Serialize;
use tauri::ipc::Channel;
use tokio::task::JoinHandle;

use crate::ssh::SshSession;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TermEvent {
    /// Output bytes, base64.
    Data { b64: String },
    /// The shell ended.
    Exit { code: Option<u32> },
    /// The connection dropped (or the channel could not be read). `requested`: closed by the
    /// app (tab closed, server disconnected), so the terminal must not reconnect by itself.
    Closed { reason: String, requested: bool },
}

/// A local pty: writer, master (for the size) and a way to end the shell.
pub struct LocalPty {
    writer: StdMutex<Box<dyn Write + Send>>,
    master: StdMutex<Box<dyn portable_pty::MasterPty + Send>>,
    killer: StdMutex<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
}

#[derive(Clone)]
enum TermIo {
    Ssh(Arc<ChannelWriteHalf<Msg>>),
    Local(Arc<LocalPty>),
}

pub struct TermHandle {
    pub conn_id: String,
    io: TermIo,
    /// SSH reader task (a local pty is read by a thread that ends with the shell).
    reader: Option<JoinHandle<()>>,
    /// Recording to a local file (output without ANSI codes).
    record: Arc<StdMutex<Option<std::fs::File>>>,
    /// Set by `close` before the channel ends.
    closing: Arc<std::sync::atomic::AtomicBool>,
    /// The SSH channel has ended (shell exited or connection dropped): no longer counts as open.
    ended: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for TermHandle {
    fn drop(&mut self) {
        if let Some(r) = &self.reader {
            r.abort();
        }
    }
}

#[derive(Default)]
pub struct Terms {
    map: StdMutex<HashMap<String, TermHandle>>,
}

/// POSIX single-quoted string.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// tmux session names chosen by the app: letters, digits, `-` and `_` (tmux rewrites `.` and `:`).
pub fn valid_tmux_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 80 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A session to attach to: also one made by hand on the server (spaces…); always shell-quoted.
pub fn valid_tmux_target(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 200 && !name.chars().any(char::is_control)
}

/// `cedit FILE…`: opens the files in Skipper's editor (OSC 1337;ConnectorEdit=<absolute path>,
/// wrapped for tmux passthrough inside tmux). Defined and exported (`export -f`, bash) before the
/// login shell starts, so nothing is written on the server. Same text in termApi.ts (CEDIT_FN),
/// offered to copy into ~/.bashrc for zsh or a tmux server started elsewhere.
pub const CEDIT_FN: &str = r#"cedit(){ [ $# -gt 0 ] || { echo 'uso: cedit FILE...  (apre i file nell editor di Skipper)' >&2; return 1; }; for f in "$@"; do p=$(readlink -f -- "$f" 2>/dev/null) || p=; [ -n "$p" ] || case $f in /*) p=$f;; *) p=$PWD/$f;; esac; if [ -n "$TMUX" ]; then printf 'Ptmux;]1337;ConnectorEdit=%s\' "$p"; else printf ']1337;ConnectorEdit=%s' "$p"; fi; echo "-> apro $p in Skipper" >&2; done; }"#;

/// The command run in the pty: reports the shell PID (OSC 1337, ignored by terminals),
/// goes to `cwd`, then replaces itself with the user's login shell (same PID) — or, with
/// `tmux`, attaches to that tmux session, creating it if needed (`new-session -A`): closing the
/// terminal or losing the connection only detaches, and opening it again finds it as it was.
/// Without tmux on the server, a normal shell with a notice.
///
/// Sessions of Skipper (`skipper-*`, before 1.36 `connector-*`; not those made by hand) get their own options, only
/// session/window ones so nothing else on the tmux server changes, and the same at every
/// attach (idempotent): `allow-passthrough` on every window, now and later (hook) — notifications
/// and `cedit` inside tmux —, and with `mouse` the wheel scrolls (`mouse on` for the session;
/// otherwise the session's own value is removed and the global one applies).
///
/// Every session, also one made by hand, gets `set-titles` (only for this session: the title of
/// the terminal outside tmux) as «tmux:<session>:<pane title>»: the tab follows a
/// `rename-session`, and sees the title the program inside sets (Claude Code: «◐ …» while it
/// works, «✳ …» when it waits), which tmux would otherwise keep to itself.
pub fn shell_command(cwd: Option<&str>, tmux: Option<&str>, mouse: bool) -> String {
    let cd = match cwd.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => format!("cd -- {} 2>/dev/null; ", shell_quote(c)),
        None => String::new(),
    };
    if let Some(name) = tmux.filter(|n| valid_tmux_target(n)) {
        // A session made by hand gets only the titles; one made or renamed by Skipper (marked
        // `@connector`, see `tmux_new_command`) its options too, whatever its name.
        let pre = if is_skipper_session(name) {
            tmux_session_options(name, mouse)
        } else {
            format!("if tmux show-options -qv -t {} @connector 2>/dev/null | grep -qx 1; then {}else {}fi; ", shell_quote(&format!("={name}:")), tmux_session_options(name, mouse), tmux_titles(name))
        };
        // Without tmux: OSC 1337;ConnectorNoTmux tells the app the tab is a plain shell after all.
        return format!(
            "printf '\\033]1337;ConnectorPid=%s\\007' $$; export COLORTERM=truecolor; {CEDIT_FN}; command export -f cedit 2>/dev/null; {cd}if command -v tmux >/dev/null 2>&1; then {pre}exec tmux new-session -A -s {}; else printf '\\033]1337;ConnectorNoTmux\\007\\033[33mtmux non è installato su questo server: shell normale (la sessione non sopravvive alla chiusura).\\033[0m\\r\\n'; exec \"${{SHELL:-/bin/sh}}\" -l; fi",
            shell_quote(name)
        );
    }
    // xterm.js renders 24-bit colour; sshd does not forward COLORTERM, so it is exported here.
    format!("printf '\\033]1337;ConnectorPid=%s\\007' $$; export COLORTERM=truecolor; {CEDIT_FN}; command export -f cedit 2>/dev/null; {cd}exec \"${{SHELL:-/bin/sh}}\" -l")
}

/// A new session named by the user, made by Skipper: created detached and marked `@connector`,
/// so the tab that attaches to it sets it up like Skipper's own (see `shell_command`).
pub fn tmux_new_command(name: &str) -> std::result::Result<String, String> {
    if !valid_tmux_name(name) {
        return Err("nome della sessione non valido: solo lettere, cifre, - e _".into());
    }
    let q = shell_quote(name);
    let t = shell_quote(&format!("={name}:"));
    Ok(format!("if tmux has-session -t {t} 2>/dev/null; then echo \"esiste già una sessione {name}\" >&2; exit 3; fi; tmux new-session -d -s {q} && tmux set-option -q -t {t} @connector 1"))
}

/// A session Skipper made (`tmuxName` in termApi.ts): its options are Skipper's to set.
/// `connector-…`: those made before the rename, still open on the servers.
pub fn is_skipper_session(name: &str) -> bool {
    valid_tmux_name(name) && (name.starts_with("skipper-") || name.starts_with("connector-"))
}

/// Options of a Skipper session, as separate commands before attaching: the session is
/// created detached if missing (in the folder of `cd`), then set up. Not chained to
/// `new-session` with `\;`: tmux checks a whole chain first, and an old tmux (no `set-hook`
/// before 2.2, no `allow-passthrough` before 3.3) would refuse it and the tab would not open.
/// Here each command may fail on its own (errors hidden) and the attach stays as it always was.
fn tmux_session_options(name: &str, mouse: bool) -> String {
    let t = shell_quote(&format!("={name}:"));
    let mouse = if mouse { format!("tmux set-option -q -t {t} mouse on") } else { format!("tmux set-option -uq -t {t} mouse") };
    format!(
        "{{ tmux has-session -t {t} || tmux new-session -d -s {}; tmux set-option -q -t {t} @connector 1; {mouse}; tmux list-windows -t {t} -F '#{{window_id}}' | while read -r w; do tmux set-option -wq -t \"$w\" allow-passthrough on; done; tmux set-hook -t {t} after-new-window 'set-option -wq allow-passthrough on'; }} >/dev/null 2>&1; {}",
        shell_quote(name),
        tmux_titles(name)
    )
}

/// Title of the terminal from tmux (see `shell_command`); a missing session or an old tmux: nothing.
fn tmux_titles(name: &str) -> String {
    let t = shell_quote(&format!("={name}:"));
    format!("{{ tmux set-option -q -t {t} set-titles on; tmux set-option -q -t {t} set-titles-string 'tmux:#{{session_name}}:#{{pane_title}}'; }} >/dev/null 2>&1; ")
}

/// Removes ANSI escape sequences and carriage returns (for the recording file).
pub fn strip_ansi(s: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[()][0-9A-B]|\x1b[=>78DEHMc]|\r").unwrap());
    re.replace_all(s, "").into_owned()
}

impl Terms {
    #[allow(clippy::too_many_arguments)]
    pub async fn open(&self, session: &Arc<SshSession>, conn_id: &str, term_id: &str, cols: u32, rows: u32, cwd: Option<&str>, tmux: Option<&str>, tmux_mouse: bool, events: Channel<TermEvent>) -> Result<()> {
        self.close(term_id).await;
        let ch = session.open_pty(cols.max(10), rows.max(2), &shell_command(cwd, tmux, tmux_mouse)).await.context("apertura del terminale")?;
        let (mut rd, wr) = ch.split();
        let record: Arc<StdMutex<Option<std::fs::File>>> = Default::default();
        let rec = record.clone();
        let closing: Arc<std::sync::atomic::AtomicBool> = Default::default();
        let requested = closing.clone();
        let ended: Arc<std::sync::atomic::AtomicBool> = Default::default();
        let done = ended.clone();
        // Held while the terminal is open: the pool does not forget the session (see `SshPool::evict_idle`).
        let held = session.clone();
        let reader = tokio::spawn(async move {
            let _session = held;
            let b64 = base64::engine::general_purpose::STANDARD;
            let mut buf: Vec<u8> = Vec::new();
            let flush = |buf: &mut Vec<u8>| {
                if buf.is_empty() {
                    return;
                }
                if let Some(f) = rec.lock().unwrap().as_mut() {
                    let _ = f.write_all(strip_ansi(&String::from_utf8_lossy(buf)).as_bytes());
                }
                let _ = events.send(TermEvent::Data { b64: b64.encode(&buf) });
                buf.clear();
            };
            let mut code = None;
            loop {
                // Batch bursts (e.g. `cat` of a big file): flush every ~16 ms or 64 KB.
                let msg = if buf.is_empty() {
                    rd.wait().await
                } else {
                    match tokio::time::timeout(Duration::from_millis(16), rd.wait()).await {
                        Ok(m) => m,
                        Err(_) => {
                            flush(&mut buf);
                            continue;
                        }
                    }
                };
                match msg {
                    Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                        buf.extend_from_slice(&data);
                        if buf.len() > 64 * 1024 {
                            flush(&mut buf);
                        }
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                    Some(_) => {}
                    None => break,
                }
            }
            flush(&mut buf);
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = events.send(if code.is_some() { TermEvent::Exit { code } } else { TermEvent::Closed { reason: "connessione chiusa".into(), requested: requested.load(std::sync::atomic::Ordering::SeqCst) } });
        });
        self.map.lock().unwrap().insert(term_id.to_string(), TermHandle { conn_id: conn_id.to_string(), io: TermIo::Ssh(Arc::new(wr)), reader: Some(reader), record, closing, ended });
        Ok(())
    }

    /// A terminal on this Mac: the same start-up command as over SSH (PID, cd, cedit, login shell
    /// or tmux) run by /bin/sh in a local pty, with the login shell's PATH (`path`).
    #[allow(clippy::too_many_arguments)]
    pub fn open_local(&self, conn_id: &str, term_id: &str, cols: u32, rows: u32, cwd: Option<&str>, tmux: Option<&str>, tmux_mouse: bool, path: &str, events: Channel<TermEvent>) -> Result<()> {
        use portable_pty::{native_pty_system, CommandBuilder, PtySize};
        let size = PtySize { rows: rows.max(2) as u16, cols: cols.max(10) as u16, pixel_width: 0, pixel_height: 0 };
        let pair = native_pty_system().openpty(size).context("apertura del terminale locale")?;
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.arg("-c");
        cmd.arg(shell_command(cwd, tmux, tmux_mouse));
        cmd.cwd(crate::localenv::home());
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("PATH", path);
        cmd.env("SHELL", crate::localenv::user_shell());
        // Apps started from the Finder have no locale: UTF-8 for accents and symbols.
        if std::env::var("LANG").map(|l| l.is_empty()).unwrap_or(true) {
            cmd.env("LANG", "it_IT.UTF-8");
        }
        let mut child = pair.slave.spawn_command(cmd).context("avvio della shell locale")?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let killer = child.clone_killer();
        let record: Arc<StdMutex<Option<std::fs::File>>> = Default::default();
        let rec = record.clone();
        let closing: Arc<std::sync::atomic::AtomicBool> = Default::default();
        let requested = closing.clone();
        std::thread::Builder::new().name(format!("pty-{term_id}")).spawn(move || {
            let b64 = base64::engine::general_purpose::STANDARD;
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match std::io::Read::read(&mut reader, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Some(f) = rec.lock().unwrap().as_mut() {
                            let _ = f.write_all(strip_ansi(&String::from_utf8_lossy(&buf[..n])).as_bytes());
                        }
                        let _ = events.send(TermEvent::Data { b64: b64.encode(&buf[..n]) });
                    }
                }
            }
            let code = child.wait().ok().map(|s| s.exit_code());
            let _ = events.send(if requested.load(std::sync::atomic::Ordering::SeqCst) { TermEvent::Closed { reason: "chiuso".into(), requested: true } } else { TermEvent::Exit { code } });
        })?;
        let pty = LocalPty { writer: StdMutex::new(writer), master: StdMutex::new(pair.master), killer: StdMutex::new(killer) };
        self.map.lock().unwrap().insert(term_id.to_string(), TermHandle { conn_id: conn_id.to_string(), io: TermIo::Local(Arc::new(pty)), reader: None, record, closing, ended: Default::default() });
        Ok(())
    }

    fn io(&self, term_id: &str) -> Result<TermIo> {
        self.map.lock().unwrap().get(term_id).map(|t| t.io.clone()).context("terminale chiuso")
    }

    pub async fn write(&self, term_id: &str, data: &str) -> Result<()> {
        match self.io(term_id)? {
            TermIo::Ssh(w) => w.data_bytes(data.as_bytes().to_vec()).await.context("terminale chiuso")?,
            TermIo::Local(p) => {
                let mut w = p.writer.lock().unwrap();
                w.write_all(data.as_bytes()).context("terminale chiuso")?;
                w.flush()?;
            }
        }
        Ok(())
    }

    pub async fn resize(&self, term_id: &str, cols: u32, rows: u32) -> Result<()> {
        match self.io(term_id)? {
            TermIo::Ssh(w) => w.window_change(cols.max(10), rows.max(2), 0, 0).await?,
            TermIo::Local(p) => p.master.lock().unwrap().resize(portable_pty::PtySize { rows: rows.max(2) as u16, cols: cols.max(10) as u16, pixel_width: 0, pixel_height: 0 })?,
        }
        Ok(())
    }

    pub async fn close(&self, term_id: &str) {
        let t = self.map.lock().unwrap().remove(term_id);
        if let Some(t) = t {
            t.closing.store(true, std::sync::atomic::Ordering::SeqCst);
            match &t.io {
                TermIo::Ssh(w) => {
                    let _ = w.eof().await;
                    let _ = w.close().await;
                }
                // SIGHUP: the shell ends; a tmux client detaches and the session stays.
                TermIo::Local(p) => {
                    let _ = p.killer.lock().unwrap().kill();
                }
            }
        }
    }

    /// Connections (servers) with at least one terminal open.
    pub fn conn_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.map.lock().unwrap().values().filter(|t| !t.ended.load(std::sync::atomic::Ordering::SeqCst)).map(|t| t.conn_id.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// Closes every terminal of a connection (disconnect).
    pub async fn close_conn(&self, conn_id: &str) {
        let ids: Vec<String> = self.map.lock().unwrap().iter().filter(|(_, t)| t.conn_id == conn_id).map(|(k, _)| k.clone()).collect();
        for id in ids {
            self.close(&id).await;
        }
    }

    /// Starts (append) or stops recording the output to a local text file.
    pub fn record(&self, term_id: &str, path: Option<&str>, header: &str) -> Result<()> {
        let map = self.map.lock().unwrap();
        let t = map.get(term_id).context("terminale chiuso")?;
        let mut rec = t.record.lock().unwrap();
        *rec = match path {
            Some(p) => {
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).with_context(|| format!("impossibile scrivere {p}"))?;
                writeln!(f, "\n===== {header} =====")?;
                Some(f)
            }
            None => None,
        };
        Ok(())
    }
}

/// A tmux session on the server (`tmux ls`).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TmuxSession {
    pub name: String,
    pub windows: u32,
    /// Clients attached right now (another terminal, another person).
    pub attached: u32,
    /// Unix seconds of the last activity.
    pub activity: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TmuxList {
    pub installed: bool,
    pub sessions: Vec<TmuxSession>,
}

pub const TMUX_LIST: &str = "command -v tmux >/dev/null 2>&1 || { echo __NO_TMUX__; exit 0; }; tmux ls -F '#{session_name}|#{session_windows}|#{session_attached}|#{session_activity}' 2>/dev/null; true";

pub fn parse_tmux_list(out: &str) -> TmuxList {
    if out.contains("__NO_TMUX__") {
        return TmuxList { installed: false, sessions: vec![] };
    }
    let sessions = out
        .lines()
        .filter_map(|l| {
            let mut p = l.rsplitn(4, '|');
            let activity = p.next()?.trim().parse().ok()?;
            let attached = p.next()?.trim().parse().ok()?;
            let windows = p.next()?.trim().parse().ok()?;
            Some(TmuxSession { name: p.next()?.to_string(), windows, attached, activity })
        })
        .collect();
    TmuxList { installed: true, sessions }
}

/// Folder of the active pane of a session (the OSC 1337 PID is the tmux client's, not the shell's).
pub fn tmux_cwd_command(name: &str) -> String {
    // `=name:` = exactly that session, its current window and pane (a bare `=name` is not a pane target).
    format!("tmux display-message -p -t {} '#{{pane_current_path}}'", shell_quote(&format!("={name}:")))
}

/// A window of a tmux session (`list-windows`).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TmuxWindow {
    pub index: u32,
    pub name: String,
    pub active: bool,
    pub panes: u32,
}

/// Windows of a session; the name last, as it may contain `|`.
pub fn tmux_windows_command(name: &str) -> String {
    format!("tmux list-windows -t {} -F '#{{window_index}}|#{{window_active}}|#{{window_panes}}|#{{window_name}}'", shell_quote(&format!("={name}:")))
}

pub fn parse_tmux_windows(out: &str) -> Vec<TmuxWindow> {
    out.lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, '|');
            let index = p.next()?.trim().parse().ok()?;
            let active = p.next()?.trim() == "1";
            let panes = p.next()?.trim().parse().ok()?;
            Some(TmuxWindow { index, active, panes, name: p.next()?.to_string() })
        })
        .collect()
}

/// What the app can ask tmux to do in a session: a closed list, no free commands.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TmuxAction {
    SelectWindow { index: u32 },
    /// In the folder of the active pane.
    NewWindow,
    RenameWindow { index: u32, name: String },
    KillWindow { index: u32 },
    /// Active pane split side by side (`vertical: false`) or one above the other.
    Split { vertical: bool },
    /// Active pane full window and back (`resize-pane -Z`).
    Zoom,
    /// Every other client of the session detached; `pid` is this tab's tmux client.
    DetachOthers { pid: u32 },
    /// New name of the session (letters, digits, - and _); one of Skipper's stays Skipper's.
    RenameSession { name: String },
}

impl TmuxAction {
    /// Text for the production log.
    pub fn label(&self) -> String {
        match self {
            Self::SelectWindow { index } => format!("finestra {index}"),
            Self::NewWindow => "nuova finestra".into(),
            Self::RenameWindow { index, name } => format!("finestra {index} rinominata in «{name}»"),
            Self::KillWindow { index } => format!("finestra {index} chiusa"),
            Self::Split { vertical } => if *vertical { "pannello diviso sotto" } else { "pannello diviso accanto" }.into(),
            Self::Zoom => "zoom del pannello".into(),
            Self::DetachOthers { .. } => "altri client staccati".into(),
            Self::RenameSession { name } => format!("sessione rinominata in «{name}»"),
        }
    }
}

/// Shell command for an action on session `name` (all arguments quoted).
pub fn tmux_action_command(name: &str, action: &TmuxAction) -> std::result::Result<String, String> {
    let s = shell_quote(&format!("={name}:"));
    let w = |i: &u32| shell_quote(&format!("={name}:{i}"));
    Ok(match action {
        TmuxAction::SelectWindow { index } => format!("tmux select-window -t {}", w(index)),
        TmuxAction::NewWindow => format!("tmux new-window -t {s} -c '#{{pane_current_path}}'"),
        TmuxAction::RenameWindow { index, name: n } => {
            let n = n.trim();
            if n.is_empty() || n.len() > 100 || n.chars().any(char::is_control) {
                return Err("nome della finestra non valido".into());
            }
            format!("tmux rename-window -t {} -- {}", w(index), shell_quote(n))
        }
        TmuxAction::KillWindow { index } => format!("tmux kill-window -t {}", w(index)),
        TmuxAction::RenameSession { name: n } => {
            if !valid_tmux_name(n) {
                return Err("nome della sessione non valido: solo lettere, cifre, - e _".into());
            }
            let mark = if is_skipper_session(name) { format!(" && tmux set-option -q -t {} @connector 1", shell_quote(&format!("={n}:"))) } else { String::new() };
            format!("tmux rename-session -t {s} -- {}{mark}", shell_quote(n))
        }
        TmuxAction::Split { vertical } => format!("tmux split-window {} -t {s} -c '#{{pane_current_path}}'", if *vertical { "-v" } else { "-h" }),
        TmuxAction::Zoom => format!("tmux resize-pane -Z -t {s}"),
        // Only when this tab's client is among them: otherwise every client, this one too, would go.
        TmuxAction::DetachOthers { pid } => format!(
            "c=$(tmux list-clients -t {s} -F '#{{client_pid}} #{{client_name}}') || exit 1; printf '%s\\n' \"$c\" | grep -q '^{pid} ' || {{ echo 'il terminale di questa scheda non risulta collegato alla sessione' >&2; exit 3; }}; printf '%s\\n' \"$c\" | while read -r p n; do [ \"$p\" = {pid} ] || tmux detach-client -t \"$n\"; done"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_ansi() {
        assert_eq!(shell_quote("/var/www/it's"), "'/var/www/it'\\''s'");
        let c = shell_command(Some("/tmp"), None, true);
        assert!(c.contains("cd -- '/tmp'") && c.ends_with("exec \"${SHELL:-/bin/sh}\" -l"), "{c}");
        assert!(!shell_command(None, None, true).contains("cd "));
        let t = shell_command(Some("/srv/app"), Some("skipper-ab12-prod_1"), true);
        assert!(t.contains("cd -- '/srv/app'") && t.contains("; exec tmux new-session -A -s 'skipper-ab12-prod_1'; else") && t.contains("else printf"), "{t}");
        assert!(
            t.contains("then { tmux has-session -t '=skipper-ab12-prod_1:' || tmux new-session -d -s 'skipper-ab12-prod_1'; tmux set-option -q -t '=skipper-ab12-prod_1:' @connector 1; tmux set-option -q -t '=skipper-ab12-prod_1:' mouse on; tmux list-windows -t '=skipper-ab12-prod_1:' -F '#{window_id}' | while read -r w; do tmux set-option -wq -t \"$w\" allow-passthrough on; done; tmux set-hook -t '=skipper-ab12-prod_1:' after-new-window 'set-option -wq allow-passthrough on'; } >/dev/null 2>&1; { tmux"),
            "{t}"
        );
        let off = shell_command(None, Some("skipper-ab12-prod_1"), false);
        assert!(off.contains("tmux set-option -uq -t '=skipper-ab12-prod_1:' mouse;") && !off.contains("mouse on"), "{off}");
        assert!(t.contains("ConnectorNoTmux"), "{t}");
        // Sessions made before the rename (`connector-…`) are still Skipper's: options, no check.
        let old = shell_command(None, Some("connector-ab12-prod_1"), true);
        assert!(old.contains("then { tmux has-session -t '=connector-ab12-prod_1:'") && !old.contains("show-options"), "{old}");
        assert!(is_skipper_session("skipper-a") && is_skipper_session("connector-a") && !is_skipper_session("deploy") && !is_skipper_session("skipper.a"));
        for cmd in [&c, &t] {
            assert!(cmd.contains("cedit(){") && cmd.contains("; command export -f cedit 2>/dev/null;"), "{cmd}");
        }
        // A session made by hand (any name) is quoted: nothing injected.
        // …and gets no options from Skipper (they are the owner's), but the title of the terminal.
        let hand = shell_command(None, Some("x; rm -rf /"), true);
        assert!(hand.contains("then if tmux show-options -qv -t '=x; rm -rf /:' @connector 2>/dev/null | grep -qx 1; then { tmux has-session"), "{hand}");
        assert!(hand.contains("else { tmux set-option -q -t '=x; rm -rf /:' set-titles on; tmux set-option -q -t '=x; rm -rf /:' set-titles-string 'tmux:#{session_name}:#{pane_title}'; } >/dev/null 2>&1; fi; exec tmux new-session -A -s 'x; rm -rf /';"), "{hand}");
        assert!(t.contains("after-new-window 'set-option -wq allow-passthrough on'; } >/dev/null 2>&1; { tmux set-option -q -t '=skipper-ab12-prod_1:' set-titles on;"), "{t}");
        assert!(!shell_command(None, Some("a\nb"), true).contains("new-session") && !valid_tmux_target(" "));
        assert!(valid_tmux_name("connector-a_b-1") && !valid_tmux_name("a.b") && !valid_tmux_name("a:b") && !valid_tmux_name(""));
        assert!(c.contains("export COLORTERM=truecolor;"), "{c}");
        let l = parse_tmux_list("connector-ab-prod|2|1|1762430000\nmio|lavoro|1|0|1762420000\n");
        assert_eq!(l.sessions.len(), 2);
        assert_eq!(l.sessions[1], TmuxSession { name: "mio|lavoro".into(), windows: 1, attached: 0, activity: 1762420000 });
        assert!(!parse_tmux_list("__NO_TMUX__\n").installed);
        assert_eq!(tmux_cwd_command("connector-a"), "tmux display-message -p -t '=connector-a:' '#{pane_current_path}'");
        assert_eq!(tmux_windows_command("connector-a"), "tmux list-windows -t '=connector-a:' -F '#{window_index}|#{window_active}|#{window_panes}|#{window_name}'");
        assert_eq!(
            parse_tmux_windows("0|0|1|bash\n1|1|2|log|laravel\nrotta\n"),
            vec![TmuxWindow { index: 0, name: "bash".into(), active: false, panes: 1 }, TmuxWindow { index: 1, name: "log|laravel".into(), active: true, panes: 2 }]
        );
        let a = |x: TmuxAction| tmux_action_command("connector-a", &x).unwrap();
        assert_eq!(a(TmuxAction::SelectWindow { index: 2 }), "tmux select-window -t '=connector-a:2'");
        assert_eq!(a(TmuxAction::NewWindow), "tmux new-window -t '=connector-a:' -c '#{pane_current_path}'");
        assert_eq!(a(TmuxAction::RenameWindow { index: 1, name: "it's; rm".into() }), "tmux rename-window -t '=connector-a:1' -- 'it'\\''s; rm'");
        assert!(tmux_action_command("connector-a", &TmuxAction::RenameWindow { index: 1, name: "a\nb".into() }).is_err());
        assert_eq!(a(TmuxAction::Split { vertical: false }), "tmux split-window -h -t '=connector-a:' -c '#{pane_current_path}'");
        assert_eq!(a(TmuxAction::Zoom), "tmux resize-pane -Z -t '=connector-a:'");
        assert_eq!(a(TmuxAction::RenameSession { name: "deploy".into() }), "tmux rename-session -t '=connector-a:' -- 'deploy' && tmux set-option -q -t '=deploy:' @connector 1");
        assert_eq!(tmux_action_command("mia", &TmuxAction::RenameSession { name: "lavoro_2".into() }).unwrap(), "tmux rename-session -t '=mia:' -- 'lavoro_2'");
        assert!(tmux_action_command("mia", &TmuxAction::RenameSession { name: "a b".into() }).is_err());
        assert!(tmux_new_command("x;y").is_err());
        assert!(tmux_new_command("deploy").unwrap().ends_with("tmux new-session -d -s 'deploy' && tmux set-option -q -t '=deploy:' @connector 1"));
        let d = a(TmuxAction::DetachOthers { pid: 4242 });
        assert!(d.contains("grep -q '^4242 '") && d.contains("[ \"$p\" = 4242 ] || tmux detach-client -t \"$n\""), "{d}");
        assert_eq!(strip_ansi("\x1b[1;32muser@host\x1b[0m:\x1b]0;title\x07~$ ls\r\n"), "user@host:~$ ls\n");
    }
}
