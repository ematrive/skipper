//! Remote file browsing and transfers (SFTP, S3).
//!
//! A file system is opened per "fs id": a connection id for SFTP / S3 connections, or
//! `ssh:<connection id>` to browse the SSH server of a database connection (same pooled session).
pub mod local;
pub mod macos;
pub mod ops;
pub mod s3;
pub mod sftp;
pub mod transfer;

use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, Result};
use serde::Serialize;
use tokio::io::AsyncRead;
use tokio_util::sync::CancellationToken;

use crate::model::{ConnectionConfig, DbKind, ResolvedSecrets};
use crate::ssh::{SshPool, SshTarget};

/// Prefix of the fs ids that browse the SSH server of a database connection.
pub const SSH_PREFIX: &str = "ssh:";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    /// Directory (also a symlink to a directory): it can be entered.
    pub dir: bool,
    /// The entry itself is a symbolic link (`target` = where it points).
    pub link: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub size: u64,
    /// Unix seconds.
    pub modified: Option<i64>,
    /// Permission bits (`0o7777` part only).
    pub mode: Option<u32>,
    pub owner: Option<String>,
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsInfo {
    pub protocol: &'static str,
    /// Remote home ("" for S3).
    pub home: String,
    /// Where the browser starts.
    pub start: String,
    /// user@host or endpoint/bucket, for the header.
    pub server: String,
    pub can_chmod: bool,
}

pub enum FsHandle {
    Sftp(sftp::SftpFs),
    S3(s3::S3Fs),
    /// «Questo Mac» (fs id `local`).
    Local(local::LocalFs),
}

/// Byte counter + cancellation for a single file copy.
pub struct CopyCtl<'a> {
    pub cancel: &'a CancellationToken,
    pub on_bytes: &'a mut (dyn FnMut(u64) + Send),
}

impl FsHandle {
    pub fn is_closed(&self) -> bool {
        match self {
            FsHandle::Sftp(f) => f.is_closed(),
            // HTTP: nothing to keep alive (the SSH tunnel, if any, reconnects by itself).
            FsHandle::S3(_) | FsHandle::Local(_) => false,
        }
    }

    pub fn info(&self) -> FsInfo {
        match self {
            FsHandle::Sftp(f) => f.info(),
            FsHandle::S3(f) => f.info(),
            FsHandle::Local(f) => f.info(),
        }
    }

    pub async fn list(&self, path: &str) -> Result<Vec<FsEntry>> {
        match self {
            FsHandle::Sftp(f) => f.list(path).await,
            FsHandle::S3(f) => f.list(path).await,
            FsHandle::Local(f) => f.list(path).await,
        }
    }

    /// The entry itself (symlinks not followed); `None` if it does not exist.
    pub async fn stat(&self, path: &str) -> Result<Option<FsEntry>> {
        match self {
            FsHandle::Sftp(f) => f.stat(path).await,
            FsHandle::S3(f) => f.stat(path).await,
            FsHandle::Local(f) => f.stat(path).await,
        }
    }

    /// Like `stat`, but symlinks are followed (S3 has none).
    pub async fn stat_follow(&self, path: &str) -> Result<Option<FsEntry>> {
        match self {
            FsHandle::Sftp(f) => f.stat_follow(path).await,
            FsHandle::S3(f) => f.stat(path).await,
            FsHandle::Local(f) => f.stat_follow(path).await,
        }
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        match self {
            FsHandle::Sftp(f) => f.mkdir(path).await,
            FsHandle::S3(f) => f.mkdir(path).await,
            FsHandle::Local(f) => f.mkdir(path).await,
        }
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        if self.stat(to).await?.is_some() {
            bail!("esiste già: {to}");
        }
        match self {
            FsHandle::Sftp(f) => f.rename(from, to, false).await,
            FsHandle::S3(f) => f.rename(from, to).await,
            FsHandle::Local(f) => f.rename(from, to).await,
        }
    }

    /// Removes a file, a symlink (never its target) or a directory with its content.
    pub async fn remove(&self, path: &str, cancel: &CancellationToken) -> Result<()> {
        match self {
            FsHandle::Sftp(f) => f.remove(path, cancel).await,
            FsHandle::S3(f) => f.remove(path, cancel).await,
            FsHandle::Local(f) => f.remove(path, cancel).await,
        }
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        match self {
            FsHandle::Sftp(f) => f.chmod(path, mode).await,
            FsHandle::Local(f) => f.chmod(path, mode).await,
            FsHandle::S3(_) => {
                let _ = (path, mode);
                bail!("S3 non ha permessi in stile Unix")
            }
        }
    }

    /// First `max` bytes of a file, plus its size.
    pub async fn read_head(&self, path: &str, max: usize) -> Result<(Vec<u8>, u64)> {
        self.read_range(path, false, max).await.map(|(b, size, _)| (b, size))
    }

    /// Up to `max` bytes from the start, or from the end with `tail`: (bytes, size, offset).
    pub async fn read_range(&self, path: &str, tail: bool, max: usize) -> Result<(Vec<u8>, u64, u64)> {
        match self {
            FsHandle::Sftp(f) => f.read_range(path, tail, max).await,
            FsHandle::S3(f) => f.read_range(path, tail, max).await,
            FsHandle::Local(f) => f.read_range(path, tail, max).await,
        }
    }

    /// Writes `remote` from a reader: a temporary file renamed at the end, so a failure never
    /// leaves a half-written file; an existing file keeps its permissions.
    pub async fn put(&self, reader: &mut (dyn AsyncRead + Unpin + Send), remote: &str, ctl: CopyCtl<'_>) -> Result<()> {
        match self {
            FsHandle::Sftp(f) => f.put(reader, remote, ctl).await,
            FsHandle::S3(f) => f.put(reader, remote, ctl).await,
            FsHandle::Local(f) => f.put(reader, remote, ctl).await,
        }
    }

    /// Downloads `remote` into `local` (through `local.part`).
    pub async fn get(&self, remote: &str, local: &Path, ctl: CopyCtl<'_>) -> Result<()> {
        match self {
            FsHandle::Sftp(f) => f.get(remote, local, ctl).await,
            FsHandle::S3(f) => f.get(remote, local, ctl).await,
            FsHandle::Local(f) => f.get(remote, local, ctl).await,
        }
    }
}

/// Opens the file system of a connection. `via_ssh`: the SSH server of a database connection.
pub async fn open(pool: Arc<SshPool>, config: &ConnectionConfig, secrets: ResolvedSecrets, via_ssh: bool) -> Result<FsHandle> {
    if config.kind == DbKind::S3 && !via_ssh {
        let opts = config.s3.clone().unwrap_or_default();
        let tunnel = config.ssh.clone().map(|c| (pool.clone(), SshTarget { config: c, secret: secrets.ssh_secret.clone(), forward_agent: false }));
        return Ok(FsHandle::S3(s3::S3Fs::connect(&opts, &config.username, secrets.db_password, tunnel).await?));
    }
    let Some(ssh) = config.ssh.clone() else {
        bail!("«{}» non usa SSH: non c'è un server di cui sfogliare i file", config.name);
    };
    let target = SshTarget { config: ssh, secret: secrets.ssh_secret, forward_agent: false };
    let start = if via_ssh { config.app_path.clone() } else { config.start_path.clone() };
    Ok(FsHandle::Sftp(sftp::SftpFs::connect(&pool, &target, start.as_deref()).await?))
}

/// Joins a remote directory and a name with `/`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Parent of a remote path ("/" stays "/").
pub fn parent(path: &str) -> &str {
    let t = path.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) => "/",
        Some(i) => &t[..i],
        None => "",
    }
}

/// Last component of a remote path.
pub fn base_name(path: &str) -> &str {
    let t = path.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or(t)
}

/// "name (2).ext", "name (3).ext"…: the first candidate for which `taken` is false.
pub fn free_name(name: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !taken(c))
        .expect("unbounded")
}

/// Outcome of `php -l` (stdout+stderr, exit code).
pub fn parse_php_lint(output: &str, code: Option<u32>) -> crate::commands::PhpLint {
    use crate::commands::PhpLint;
    let output = output.trim();
    if code == Some(127) || output.contains("command not found") || output.contains("php: not found") {
        return PhpLint { unavailable: true, message: "php non è installato sul server (o non è nel PATH)".into(), ..Default::default() };
    }
    if code == Some(0) {
        return PhpLint { ok: true, message: "nessun errore di sintassi".into(), ..Default::default() };
    }
    // "PHP Parse error:  syntax error, unexpected token "}" in Standard input code on line 3"
    let msg = output
        .lines()
        .find(|l| l.contains("error"))
        .unwrap_or(output)
        .trim_start_matches("PHP ")
        .replace(" in Standard input code", "")
        .replace(" in - ", " ");
    let line = msg.rsplit_once("on line ").and_then(|(_, n)| n.trim().trim_end_matches('.').parse().ok());
    PhpLint { ok: false, unavailable: false, line, message: msg.trim().to_string() }
}

pub fn cancelled() -> anyhow::Error {
    anyhow::anyhow!("annullato")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_lint_output() {
        let r = parse_php_lint("PHP Parse error:  syntax error, unexpected token \"}\" in Standard input code on line 3\nErrors parsing Standard input code", Some(255));
        assert_eq!((r.ok, r.line), (false, Some(3)));
        assert!(r.message.starts_with("Parse error:  syntax error"), "{}", r.message);
        assert!(parse_php_lint("No syntax errors detected in Standard input code", Some(0)).ok);
        assert!(parse_php_lint("sh: php: not found", Some(127)).unavailable);
    }

    #[test]
    fn paths() {
        assert_eq!(join("/var/www", "a.txt"), "/var/www/a.txt");
        assert_eq!(join("/", "etc"), "/etc");
        assert_eq!(parent("/var/www/"), "/var");
        assert_eq!(parent("/var"), "/");
        assert_eq!(base_name("/var/www/"), "www");
        assert_eq!(free_name("a.tar.gz", |c| c == "a.tar (2).gz"), "a.tar (3).gz");
        assert_eq!(free_name(".env", |_| false), ".env (2)");
    }
}
