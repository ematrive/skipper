//! Where the Host and Docker tools run their commands: a server over SSH, or «Questo Mac».
//!
//! Locally the commands get the login shell's PATH (Docker Desktop, OrbStack, Homebrew) and,
//! first, a folder with a `timeout` for macOS, which has none: the scripts written for the
//! servers run unchanged.
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::ssh::{ExecOutput, SshSession, StreamExit};

pub enum Runner {
    Ssh(Arc<SshSession>),
    Local,
}

/// Longest a local command may take (the scripts bound themselves with `timeout`).
const LOCAL_MAX: Duration = Duration::from_secs(600);

static SHIMS: OnceLock<PathBuf> = OnceLock::new();

/// `timeout DURATION COMMAND…`: GNU's if installed (Homebrew coreutils), else an alarm set by perl
/// (always on macOS); 124 when it fires, like GNU's.
const TIMEOUT_SHIM: &str = r#"#!/bin/sh
# timeout for the local commands of Skipper (written by Skipper).
for t in gtimeout /usr/bin/timeout /bin/timeout; do
  if command -v "$t" >/dev/null 2>&1; then exec "$t" "$@"; fi
done
d=$1; shift
case "$d" in *s) d=${d%s};; *m) d=$(( ${d%m} * 60 ));; *h) d=$(( ${d%h} * 3600 ));; esac
exec perl -e '$SIG{ALRM} = sub { kill "TERM", $pid; waitpid($pid, 0); exit 124 }; $pid = fork(); if ($pid == 0) { exec @ARGV[1..$#ARGV] or exit 127 } alarm $ARGV[0]; waitpid($pid, 0); exit($? & 127 ? 128 + ($? & 127) : $? >> 8)' "$d" "$@"
"#;

/// Writes `<data>/shims/timeout` (see `TIMEOUT_SHIM`).
pub fn install_shims(data_dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = data_dir.join("shims");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("timeout");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(TIMEOUT_SHIM) {
        std::fs::write(&file, TIMEOUT_SHIM)?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = SHIMS.set(dir);
    Ok(())
}

/// PATH of the local commands: the shims, then the login shell's.
async fn local_path() -> String {
    let p = crate::localenv::login_path().await;
    match SHIMS.get() {
        Some(d) => format!("{}:{p}", d.display()),
        None => p,
    }
}

async fn local_command(command: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new("/bin/sh");
    c.args(["-c", command]).env("PATH", local_path().await).kill_on_drop(true).process_group(0);
    c
}

/// Stops a local command and what it started (its own process group).
/// With the system call: the `kill` of procps 3.3 (Ubuntu 22.04) misreads `-TERM -<pid>`
/// and also hit the processes around ours (the GitHub runner).
pub(crate) fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|p| libc::pid_t::try_from(p).ok()).filter(|p| *p > 1) {
        unsafe { libc::kill(-pid, libc::SIGTERM) };
    }
}

impl Runner {
    pub fn is_local(&self) -> bool {
        matches!(self, Runner::Local)
    }

    /// Runs `command` with `sh` semantics (over SSH, the user's shell).
    pub async fn exec(&self, command: &str) -> Result<ExecOutput> {
        match self {
            Runner::Ssh(s) => s.exec(command).await,
            Runner::Local => {
                let child = local_command(command).await.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
                let pid = child.id();
                match tokio::time::timeout(LOCAL_MAX, child.wait_with_output()).await {
                    Ok(out) => {
                        let out = out?;
                        Ok(ExecOutput {
                            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                            exit_code: out.status.code().map(|c| c as u32),
                        })
                    }
                    Err(_) => {
                        kill_group(pid);
                        bail!("comando locale: nessuna risposta in {} s", LOCAL_MAX.as_secs())
                    }
                }
            }
        }
    }

    /// Like `SshSession::exec_stream`: stdout into `sink` until the command ends or `cancel`
    /// (then «operazione annullata»).
    pub async fn exec_stream<R, F>(&self, command: &str, stdin: R, sink: F, cancel: &CancellationToken) -> Result<StreamExit>
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
        F: FnMut(&[u8]) -> Result<()>,
    {
        match self {
            Runner::Ssh(s) => s.exec_stream(command, stdin, sink, cancel).await,
            Runner::Local => local_stream(command, stdin, sink, cancel).await,
        }
    }
}

async fn local_stream<R, F>(command: &str, mut stdin: R, mut sink: F, cancel: &CancellationToken) -> Result<StreamExit>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    F: FnMut(&[u8]) -> Result<()>,
{
    let mut child = local_command(command)
        .await
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("comando locale non avviato")?;
    let pid = child.id();
    let mut input = child.stdin.take().expect("stdin");
    let writer = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut stdin, &mut input).await;
        let _ = input.shutdown().await;
    });
    let mut err_pipe = child.stderr.take().expect("stderr");
    let errors = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = (&mut err_pipe).take(64 * 1024).read_to_end(&mut buf).await;
        buf
    });
    let mut out = child.stdout.take().expect("stdout");
    let mut buf = vec![0u8; 64 * 1024];
    let result: Result<()> = async {
        loop {
            let n = tokio::select! {
                n = out.read(&mut buf) => n?,
                _ = cancel.cancelled() => bail!("operazione annullata"),
            };
            if n == 0 {
                break;
            }
            sink(&buf[..n])?;
        }
        Ok(())
    }
    .await;
    writer.abort();
    if result.is_err() {
        kill_group(pid);
    }
    let status = if result.is_err() { child.wait().await.ok() } else { Some(child.wait().await?) };
    let stderr = errors.await.unwrap_or_default();
    result?;
    Ok(StreamExit { stderr: String::from_utf8_lossy(&stderr).into_owned(), exit_code: status.and_then(|s| s.code()).map(|c| c as u32) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_exec_and_stream() {
        let out = Runner::Local.exec("echo ciao; echo errore >&2; exit 3").await.unwrap();
        assert_eq!(out.stdout, "ciao\n");
        assert_eq!(out.stderr, "errore\n");
        assert_eq!(out.exit_code, Some(3));

        let mut got = Vec::new();
        let r = Runner::Local.exec_stream("cat; echo fine", &b"riga\n"[..], |c| {
            got.extend_from_slice(c);
            Ok(())
        }, &CancellationToken::new()).await.unwrap();
        assert_eq!(String::from_utf8(got).unwrap(), "riga\nfine\n");
        assert_eq!(r.exit_code, Some(0));
    }

    #[tokio::test]
    async fn local_stream_cancel() {
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            c2.cancel();
        });
        let r = Runner::Local.exec_stream("while :; do echo x; sleep 0.1; done", tokio::io::empty(), |_| Ok(()), &cancel).await;
        assert!(format!("{}", r.err().unwrap()).contains("annullat"));
    }

    #[tokio::test]
    async fn timeout_shim() {
        let dir = std::env::temp_dir().join(format!("connector-shim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t"), TIMEOUT_SHIM.replace("for t in gtimeout /usr/bin/timeout /bin/timeout", "for t in nessuno")).unwrap();
        let run = |args: &[&str]| std::process::Command::new("/bin/sh").arg(dir.join("t")).args(args).output().unwrap();
        let ok = run(&["5", "sh", "-c", "echo ok; exit 7"]);
        assert_eq!(String::from_utf8_lossy(&ok.stdout), "ok\n");
        assert_eq!(ok.status.code(), Some(7));
        let slow = run(&["1", "sleep", "5"]);
        assert_eq!(slow.status.code(), Some(124));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
