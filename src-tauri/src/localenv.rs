//! «Questo Mac»: the user's environment for the local terminal and the local commands.
//!
//! An app started from the Finder doesn't get the shell's PATH (Homebrew's `/opt/homebrew/bin`
//! is missing, so no tmux, php or claude): it is read once from a login shell.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::sync::OnceCell;

/// Name of Skipper's cache folders: `~/.cache/skipper` on the servers, `<cache dir>/skipper` on this Mac
/// (until 1.29 both were «connector»: what was written there stays there).
pub const CACHE_DIR: &str = "skipper";

/// Reserved id of «Questo Mac» for the terminal (`term_*`) and the files (`fs_*`).
pub const LOCAL_ID: &str = "local";

pub fn is_local(id: &str) -> bool {
    id == LOCAL_ID
}

/// The user's login shell.
pub fn user_shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() })
}

pub fn home() -> String {
    std::env::var("HOME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "/".into())
}

static PATH: OnceCell<String> = OnceCell::const_new();
static BIN: OnceLock<PathBuf> = OnceLock::new();

/// PATH of a login shell (`$SHELL -l`), read once; on failure the app's PATH plus Homebrew's folders.
pub async fn login_path() -> String {
    PATH.get_or_init(|| async {
        let current = std::env::var("PATH").unwrap_or_default();
        let out = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::process::Command::new(user_shell()).args(["-l", "-c", "printf '__PATH__%s__PATH__' \"$PATH\""]).stdin(std::process::Stdio::null()).kill_on_drop(true).output(),
        )
        .await;
        let found = out.ok().and_then(|r| r.ok()).and_then(|o| {
            let s = String::from_utf8_lossy(&o.stdout).into_owned();
            let a = s.find("__PATH__")? + 8;
            let b = s[a..].find("__PATH__")? + a;
            Some(s[a..b].to_string()).filter(|p| !p.is_empty())
        });
        found.unwrap_or_else(|| {
            let mut p = current;
            for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
                if !p.split(':').any(|x| x == extra) {
                    p = if p.is_empty() { extra.to_string() } else { format!("{extra}:{p}") };
                }
            }
            p
        })
    })
    .await
    .clone()
}

/// Kept once `claude` is found (otherwise searched again: «Cerca di nuovo» after installing it).
static AGENT_PATH: tokio::sync::Mutex<Option<String>> = tokio::sync::Mutex::const_new(None);

/// `path` plus the `extra` folders it lacks, at the end, without duplicates.
fn join_path(path: &str, extra: impl IntoIterator<Item = String>) -> String {
    let mut parts: Vec<String> = path.split(':').filter(|p| !p.is_empty()).map(str::to_string).collect();
    for e in extra {
        if !e.is_empty() && !parts.contains(&e) {
            parts.push(e);
        }
    }
    parts.join(":")
}

fn has_program(path: &str, name: &str) -> bool {
    path.split(':').filter(|p| !p.is_empty()).any(|d| Path::new(d).join(name).is_file())
}

/// Folders where Claude Code and the other agents usually live (native installer, npm, nvm, bun,
/// volta, Homebrew), the existing ones.
fn agent_dirs(home: &str) -> Vec<String> {
    let mut v: Vec<String> = [".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin"].iter().map(|d| format!("{home}/{d}")).collect();
    v.extend(["/opt/homebrew/bin".to_string(), "/usr/local/bin".to_string()]);
    // nvm: the newest node first (claude installed with npm needs its node).
    if let Ok(rd) = std::fs::read_dir(format!("{home}/.nvm/versions/node")) {
        let mut nodes: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
        nodes.sort();
        nodes.reverse();
        v.extend(nodes.into_iter().map(|p| p.to_string_lossy().into_owned()));
    }
    v.into_iter().filter(|d| Path::new(d).is_dir()).collect()
}

/// PATH for Claude Code (Assistente): the login shell's plus the usual agent folders. zsh reads
/// `~/.zshrc` only when interactive, and that's where the PATH of claude often is: when it's still
/// missing, the PATH of an interactive shell is added too.
pub async fn agent_path() -> String {
    let mut cached = AGENT_PATH.lock().await;
    if let Some(p) = cached.as_ref() {
        return p.clone();
    }
    let p = join_path(&login_path().await, agent_dirs(&home()));
    let p = if has_program(&p, "claude") {
        p
    } else {
        let out = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::process::Command::new(user_shell()).args(["-i", "-l", "-c", "printf '__PATH__%s__PATH__' \"$PATH\""]).stdin(std::process::Stdio::null()).kill_on_drop(true).output(),
        )
        .await;
        let found = out.ok().and_then(|r| r.ok()).and_then(|o| {
            let s = String::from_utf8_lossy(&o.stdout).into_owned();
            let a = s.find("__PATH__")? + 8;
            let b = s[a..].find("__PATH__")? + a;
            Some(s[a..b].to_string())
        });
        match found {
            Some(i) => join_path(&p, i.split(':').map(str::to_string).collect::<Vec<_>>()),
            None => p,
        }
    };
    if has_program(&p, "claude") {
        *cached = Some(p.clone());
    }
    p
}

/// Folder with Skipper's own commands (`cedit`), first in the local terminal's PATH.
pub fn bin_dir() -> Option<&'static Path> {
    BIN.get().map(|p| p.as_path())
}

/// Writes `<data>/bin/cedit` (same logic as the function defined in the SSH shells).
pub fn install_bin(data_dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = data_dir.join("bin");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("cedit");
    let script = format!("#!/bin/sh\n# Opens files in Skipper's editor (written by Skipper).\n{}\ncedit \"$@\"\n", crate::term::CEDIT_FN);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(script.as_str()) {
        std::fs::write(&file, &script)?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = BIN.set(dir);
    Ok(())
}

/// PATH for the local terminal: Skipper's commands, then the login shell's.
pub async fn terminal_path() -> String {
    let p = login_path().await;
    match bin_dir() {
        Some(b) => format!("{}:{p}", b.display()),
        None => p,
    }
}

/// Runs `sh -c command` on this Mac with the login PATH: (stdout, exit code). 15 s at most.
pub async fn run(command: &str) -> Result<(String, Option<i32>)> {
    run_in(command, login_path().await).await
}

/// Like `run`, with the PATH of Claude Code (`agent_path`).
pub async fn run_agent(command: &str) -> Result<(String, Option<i32>)> {
    run_in(command, agent_path().await).await
}

async fn run_in(command: &str, path: String) -> Result<(String, Option<i32>)> {
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::process::Command::new("/bin/sh").args(["-c", command]).env("PATH", path).stdin(std::process::Stdio::null()).kill_on_drop(true).output(),
    )
    .await
    .context("comando locale: nessuna risposta in 15 s")??;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((s, out.status.code()))
}

/// Runs `sh -c command` with the login PATH, optional `input` on stdin, at most `secs` seconds:
/// (stdout, stderr, exit code) kept apart (git).
pub async fn run_full(command: &str, input: Option<Vec<u8>>, secs: u64) -> Result<(String, String, Option<i32>)> {
    use tokio::io::AsyncWriteExt;
    let path = login_path().await;
    let mut child = tokio::process::Command::new("/bin/sh")
        .args(["-c", command])
        .env("PATH", path)
        .stdin(if input.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let (Some(mut stdin), Some(data)) = (child.stdin.take(), input) {
        stdin.write_all(&data).await?;
    }
    let out = tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await.with_context(|| format!("comando locale: nessuna risposta in {secs} s"))??;
    Ok((String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code()))
}

/// Runs `claude …` (the agents' PATH) with optional `input` on stdin, at most `secs` seconds:
/// (output, exit code). A secret goes on stdin, never on the command line.
pub async fn run_agent_with(command: &str, input: Option<Vec<u8>>, secs: u64) -> Result<(String, Option<i32>)> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("/bin/sh")
        .args(["-c", command])
        .env("PATH", agent_path().await)
        .stdin(if input.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let (Some(mut stdin), Some(data)) = (child.stdin.take(), input) {
        stdin.write_all(&data).await?;
    }
    let out = tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await.with_context(|| format!("comando locale: nessuna risposta in {secs} s"))??;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((s, out.status.code()))
}

/// Runs a command with `input` on stdin (php -l): (output, exit code).
pub async fn run_stdin(command: &str, input: Vec<u8>) -> Result<(String, Option<i32>)> {
    use tokio::io::AsyncWriteExt;
    let path = login_path().await;
    let mut child = tokio::process::Command::new("/bin/sh")
        .args(["-c", command])
        .env("PATH", path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&input).await?;
    }
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output()).await.context("nessuna risposta in 30 s")??;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((s, out.status.code()))
}

/// Current folder of a local process: `lsof` on macOS (no /proc), /proc elsewhere.
pub async fn cwd_of(pid: u32) -> Result<String> {
    if cfg!(target_os = "macos") {
        let (out, _) = run(&format!("lsof -a -p {pid} -d cwd -Fn 2>/dev/null")).await?;
        match parse_lsof_cwd(&out) {
            Some(d) => Ok(d),
            None => bail!("cartella corrente non disponibile"),
        }
    } else {
        Ok(tokio::fs::read_link(format!("/proc/{pid}/cwd")).await.context("cartella corrente non disponibile")?.to_string_lossy().into_owned())
    }
}

/// `lsof -Fn` output: the `n<path>` line.
pub fn parse_lsof_cwd(out: &str) -> Option<String> {
    out.lines().find_map(|l| l.strip_prefix('n')).map(str::to_string).filter(|p| p.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_join() {
        assert_eq!(join_path("/usr/bin:/bin", ["/a".to_string(), "/bin".to_string(), "".to_string(), "/a".to_string()]), "/usr/bin:/bin:/a");
        assert_eq!(join_path("", ["/a".to_string()]), "/a");
    }

    #[test]
    fn program_in_path() {
        let d = std::env::temp_dir().join(format!("connector-path-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("claude"), "").unwrap();
        let p = format!("/nonexistent:{}", d.display());
        assert!(has_program(&p, "claude"));
        assert!(!has_program("/nonexistent", "claude"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn lsof() {
        assert_eq!(parse_lsof_cwd("p4242\nfcwd\nn/Users/ema/progetti\n"), Some("/Users/ema/progetti".into()));
        assert_eq!(parse_lsof_cwd("p1\n"), None);
    }
}
