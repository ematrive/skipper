//! SFTP on a pooled SSH session: two subsystem channels, one for metadata (raw protocol, so
//! directory listings keep the owner names and `posix-rename` is available) and one for file
//! data (pipelined reads/writes).
use std::path::Path;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::{RawSftpSession, SftpSession};
use russh_sftp::protocol::{FileAttributes, OpenFlags, Packet, StatusCode};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::{base_name, cancelled, join, parent, CopyCtl, FsEntry, FsInfo};
use crate::ssh::{SshPool, SshSession, SshTarget};

const POSIX_RENAME: &str = "posix-rename@openssh.com";
const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;
const S_IFLNK: u32 = 0o120000;
const CHUNK: usize = 256 * 1024;
/// Symlinked directories are followed at most this deep (loops).
pub const MAX_DEPTH: usize = 32;

pub struct SftpFs {
    session: Arc<SshSession>,
    raw: RawSftpSession,
    files: SftpSession,
    posix_rename: bool,
    home: String,
    start: String,
    server: String,
}

#[derive(Serialize)]
struct RenameExt {
    oldpath: String,
    newpath: String,
}

/// Readable message for an SFTP error on `path`.
fn err(e: SftpError, path: &str) -> anyhow::Error {
    match &e {
        SftpError::Status(s) => match s.status_code {
            StatusCode::PermissionDenied => anyhow!("permesso negato: {path} (l'utente SSH non ha accesso)"),
            StatusCode::NoSuchFile => anyhow!("non esiste: {path}"),
            StatusCode::Failure if !s.error_message.is_empty() && s.error_message != "Failure" => anyhow!("{path}: {}", s.error_message),
            StatusCode::Failure => anyhow!("operazione non riuscita su {path} (esiste già, cartella non vuota o disco pieno?)"),
            StatusCode::OpUnsupported => anyhow!("operazione non supportata dal server: {path}"),
            _ => anyhow!("{path}: {e}"),
        },
        SftpError::Timeout => anyhow!("il server SFTP non risponde (timeout) su {path}"),
        _ => anyhow!("{path}: {e}"),
    }
}

fn io_err(e: std::io::Error, path: &str) -> anyhow::Error {
    let msg = e.to_string();
    if e.kind() == std::io::ErrorKind::PermissionDenied || msg.contains("Permission denied") {
        anyhow!("permesso negato: {path} (l'utente SSH non ha accesso)")
    } else if msg.contains("No such file") {
        anyhow!("non esiste: {path}")
    } else {
        anyhow!("{path}: {msg}")
    }
}

fn not_found(e: &SftpError) -> bool {
    matches!(e, SftpError::Status(s) if s.status_code == StatusCode::NoSuchFile)
}

fn status_ok(p: Packet, path: &str) -> Result<()> {
    match p {
        Packet::Status(s) if s.status_code == StatusCode::Ok => Ok(()),
        Packet::Status(s) => Err(err(SftpError::Status(s), path)),
        _ => bail!("{path}: risposta inattesa dal server"),
    }
}

/// Owner and group from an `ls -l` style longname: "-rw-r--r-- 1 www-data www-data 42 …".
fn owner_from_longname(longname: &str) -> (Option<String>, Option<String>) {
    let f: Vec<&str> = longname.split_whitespace().collect();
    if f.len() >= 4 && f[0].len() >= 10 {
        (Some(f[2].to_string()), Some(f[3].to_string()))
    } else {
        (None, None)
    }
}

fn entry(name: String, path: String, a: &FileAttributes, longname: &str) -> FsEntry {
    let perm = a.permissions.unwrap_or(0);
    let (lo, lg) = owner_from_longname(longname);
    FsEntry {
        name,
        path,
        dir: perm & S_IFMT == S_IFDIR,
        link: perm & S_IFMT == S_IFLNK,
        target: None,
        size: a.size.unwrap_or(0),
        modified: a.mtime.map(i64::from),
        mode: a.permissions.map(|p| p & 0o7777),
        owner: a.user.clone().or(lo).or(a.uid.map(|u| u.to_string())),
        group: a.group.clone().or(lg).or(a.gid.map(|g| g.to_string())),
    }
}

impl SftpFs {
    pub async fn connect(pool: &SshPool, target: &SshTarget, start: Option<&str>) -> Result<SftpFs> {
        let session = pool.get(target).await?;
        let raw = RawSftpSession::new(session.subsystem_stream("sftp").await?);
        let version = raw.init().await.map_err(|e| anyhow!("il server non offre SFTP: {e}"))?;
        raw.set_timeout(30);
        let posix_rename = version.extensions.get(POSIX_RENAME).is_some_and(|v| v == "1");
        let files = SftpSession::new(session.subsystem_stream("sftp").await?)
            .await
            .map_err(|e| anyhow!("il server non offre SFTP: {e}"))?;
        files.set_timeout(60);
        let home = Self::realpath_raw(&raw, ".").await.unwrap_or_else(|_| "/".into());
        let mut fs = SftpFs {
            session,
            raw,
            files,
            posix_rename,
            home: home.clone(),
            start: home.clone(),
            server: format!("{}@{}", target.config.user, target.config.host),
        };
        // Start folder: as configured if it is a reachable directory, else the home.
        if let Some(s) = start.map(str::trim).filter(|s| !s.is_empty()) {
            let s = match s.strip_prefix("~/") {
                Some(rest) => join(&home, rest),
                None if s == "~" => home.clone(),
                None => s.to_string(),
            };
            if let Ok(Some(e)) = fs.stat_follow(&s).await
                && e.dir
            {
                fs.start = Self::realpath_raw(&fs.raw, &s).await.unwrap_or(s);
            }
        }
        Ok(fs)
    }

    async fn realpath_raw(raw: &RawSftpSession, path: &str) -> Result<String> {
        let name = raw.realpath(path).await.map_err(|e| err(e, path))?;
        name.files.into_iter().next().map(|f| f.filename).context("realpath vuoto")
    }

    pub fn is_closed(&self) -> bool {
        self.session.is_closed()
    }

    /// Canonical path on the server (symlinks and `..` resolved).
    pub async fn realpath(&self, path: &str) -> Result<String> {
        Self::realpath_raw(&self.raw, path).await
    }

    pub fn info(&self) -> FsInfo {
        FsInfo { protocol: "sftp", home: self.home.clone(), start: self.start.clone(), server: self.server.clone(), can_chmod: true }
    }

    pub async fn list(&self, path: &str) -> Result<Vec<FsEntry>> {
        let handle = self.raw.opendir(path).await.map_err(|e| err(e, path))?.handle;
        let mut out = Vec::new();
        let result: Result<()> = async {
            loop {
                match self.raw.readdir(handle.as_str()).await {
                    Ok(name) => {
                        for f in name.files {
                            if f.filename == "." || f.filename == ".." {
                                continue;
                            }
                            let p = join(path, &f.filename);
                            out.push(entry(f.filename, p, &f.attrs, &f.longname));
                        }
                    }
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => return Ok(()),
                    Err(e) => return Err(err(e, path)),
                }
            }
        }
        .await;
        let _ = self.raw.close(handle).await;
        result?;
        // Symlinks: where they point, and whether that is a directory.
        for e in out.iter_mut().filter(|e| e.link) {
            if let Ok(t) = self.raw.readlink(e.path.as_str()).await {
                e.target = t.files.into_iter().next().map(|f| f.filename);
            }
            if let Ok(a) = self.raw.stat(e.path.as_str()).await {
                e.dir = a.attrs.permissions.unwrap_or(0) & S_IFMT == S_IFDIR;
                if !e.dir {
                    e.size = a.attrs.size.unwrap_or(0);
                }
            }
        }
        Ok(out)
    }

    pub async fn stat(&self, path: &str) -> Result<Option<FsEntry>> {
        match self.raw.lstat(path).await {
            Ok(a) => Ok(Some(entry(base_name(path).to_string(), path.to_string(), &a.attrs, ""))),
            Err(e) if not_found(&e) => Ok(None),
            Err(e) => Err(err(e, path)),
        }
    }

    /// Like `stat`, but a symlink is followed (its `dir` and `size` are the target's).
    pub async fn stat_follow(&self, path: &str) -> Result<Option<FsEntry>> {
        match self.raw.stat(path).await {
            Ok(a) => Ok(Some(entry(base_name(path).to_string(), path.to_string(), &a.attrs, ""))),
            Err(e) if not_found(&e) => Ok(None),
            Err(e) => Err(err(e, path)),
        }
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        if self.stat(path).await?.is_some() {
            bail!("esiste già: {path}");
        }
        self.raw.mkdir(path, FileAttributes::empty()).await.map_err(|e| err(e, path))?;
        Ok(())
    }

    /// `overwrite`: replace an existing file (atomically when the server has posix-rename).
    pub async fn rename(&self, from: &str, to: &str, overwrite: bool) -> Result<()> {
        if overwrite && self.posix_rename {
            let data = russh_sftp::ser::to_bytes(&RenameExt { oldpath: from.into(), newpath: to.into() })?.to_vec();
            let p = self.raw.extended(POSIX_RENAME, data).await.map_err(|e| err(e, to))?;
            return status_ok(p, to);
        }
        if overwrite
            && let Some(e) = self.stat(to).await?
        {
            if e.dir && !e.link {
                bail!("{to} è una cartella: non si sovrascrive con un file");
            }
            self.raw.remove(to).await.map_err(|e| err(e, to))?;
        }
        self.raw.rename(from, to).await.map_err(|e| err(e, to))?;
        Ok(())
    }

    pub async fn remove(&self, path: &str, cancel: &CancellationToken) -> Result<()> {
        let Some(e) = self.stat(path).await? else { return Ok(()) };
        if e.dir && !e.link {
            self.remove_tree(path, cancel).await
        } else {
            self.raw.remove(path).await.map_err(|e| err(e, path))?;
            Ok(())
        }
    }

    async fn remove_tree(&self, dir: &str, cancel: &CancellationToken) -> Result<()> {
        // Depth-first without recursion: directories are removed after their content.
        let mut stack = vec![(dir.to_string(), false)];
        while let Some((d, listed)) = stack.pop() {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            if listed {
                self.raw.rmdir(d.as_str()).await.map_err(|e| err(e, &d))?;
                continue;
            }
            stack.push((d.clone(), true));
            for c in self.list(&d).await? {
                if c.dir && !c.link {
                    stack.push((c.path, false));
                } else {
                    self.raw.remove(c.path.as_str()).await.map_err(|e| err(e, &c.path))?;
                }
            }
        }
        Ok(())
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        let attrs = FileAttributes { permissions: Some(mode & 0o7777), ..FileAttributes::empty() };
        self.raw.setstat(path, attrs).await.map_err(|e| err(e, path))?;
        Ok(())
    }

    /// Up to `max` bytes from the start (or the end, `tail`): (bytes, file size, offset).
    pub async fn read_range(&self, path: &str, tail: bool, max: usize) -> Result<(Vec<u8>, u64, u64)> {
        let size = self.stat_follow(path).await?.with_context(|| format!("non esiste: {path}"))?.size;
        let offset = if tail { size.saturating_sub(max as u64) } else { 0 };
        let mut f = self.files.open(path).await.map_err(|e| err(e, path))?;
        if offset > 0 {
            f.seek(std::io::SeekFrom::Start(offset)).await.map_err(|e| io_err(e, path))?;
        }
        let mut buf = Vec::with_capacity(max.min(size as usize));
        f.take(max as u64).read_to_end(&mut buf).await.map_err(|e| io_err(e, path))?;
        Ok((buf, size, offset))
    }

    /// Runs a command on the SSH server (stdin empty): (stdout, stderr, exit code); `cancel` stops it.
    pub async fn exec(&self, command: &str, cancel: &CancellationToken) -> Result<(String, String, Option<u32>)> {
        let mut out = Vec::new();
        let exit = self
            .session
            .exec_stream(command, std::io::Cursor::new(Vec::new()), |d| {
                if out.len() < 256 * 1024 {
                    out.extend_from_slice(d);
                }
                Ok(())
            }, cancel)
            .await?;
        Ok((String::from_utf8_lossy(&out).into_owned(), exit.stderr, exit.exit_code))
    }

    /// A file opened for reading (a copy on the server itself, without a shell).
    pub async fn open_read(&self, path: &str) -> Result<russh_sftp::client::fs::File> {
        self.files.open(path).await.map_err(|e| err(e, path))
    }

    /// Where a symbolic link points.
    pub async fn readlink(&self, path: &str) -> Result<String> {
        let t = self.raw.readlink(path).await.map_err(|e| err(e, path))?;
        t.files.into_iter().next().map(|f| f.filename).with_context(|| format!("{path}: collegamento senza destinazione"))
    }

    /// Makes the symbolic link `path` → `target`. OpenSSH's sftp-server reads the two arguments
    /// of SSH_FXP_SYMLINK swapped (target first), and nearly every server is OpenSSH.
    pub async fn symlink(&self, target: &str, path: &str) -> Result<()> {
        self.raw.symlink(target, path).await.map_err(|e| err(e, path))?;
        Ok(())
    }

    /// Runs a command on the SSH server with `input` on stdin: (stdout, stderr, exit code).
    pub async fn exec_stdin(&self, command: &str, input: Vec<u8>) -> Result<(String, String, Option<u32>)> {
        let mut out = Vec::new();
        let cancel = CancellationToken::new();
        let exit = self
            .session
            .exec_stream(command, std::io::Cursor::new(input), |d| {
                if out.len() < 256 * 1024 {
                    out.extend_from_slice(d);
                }
                Ok(())
            }, &cancel)
            .await?;
        Ok((String::from_utf8_lossy(&out).into_owned(), exit.stderr, exit.exit_code))
    }

    /// Writes `remote`. A new file, or one whose owner, group and permissions can be carried
    /// over, goes through a temporary file renamed at the end (an interrupted transfer leaves
    /// the old file intact). Otherwise (e.g. a `640 dev:www-data` .env when the user
    /// is not in www-data, or a folder the user cannot write) the file is rewritten in place,
    /// which keeps owner, group and permissions but is not atomic.
    pub async fn put(&self, reader: &mut (dyn AsyncRead + Unpin + Send), remote: &str, ctl: CopyCtl<'_>) -> Result<()> {
        if self.stat_follow(remote).await?.is_some_and(|e| e.dir) {
            bail!("{remote} è una cartella: non si sovrascrive con un file");
        }
        // A symlink is written through: the file it points to is replaced, the link stays.
        let remote = match self.stat(remote).await? {
            Some(e) if e.link => Self::realpath_raw(&self.raw, remote).await?,
            _ => remote.to_string(),
        };
        let original = match self.raw.lstat(remote.as_str()).await {
            Ok(a) => Some(a.attrs),
            Err(e) if not_found(&e) => None,
            Err(e) => return Err(err(e, &remote)),
        };
        let part = join(parent(&remote), &format!(".{}.skipper-part", base_name(&remote)));
        let f = match self.files.create(part.as_str()).await {
            Ok(f) => f,
            Err(e) if original.is_some() && matches!(&e, SftpError::Status(s) if s.status_code == StatusCode::PermissionDenied) => {
                return self.write_in_place(reader, &remote, ctl).await;
            }
            Err(e) => return Err(err(e, &part)),
        };
        if let Some(o) = &original {
            // Same permissions, owner and group as the file being replaced, before any data.
            let attrs = FileAttributes { permissions: o.permissions.map(|p| p & 0o7777), uid: o.uid, gid: o.gid, ..FileAttributes::empty() };
            let _ = self.raw.setstat(part.as_str(), attrs).await;
            let same = match self.raw.lstat(part.as_str()).await {
                Ok(a) => a.attrs.uid == o.uid && a.attrs.gid == o.gid,
                Err(_) => false,
            };
            if !same {
                drop(f);
                let _ = self.raw.remove(part.as_str()).await;
                return self.write_in_place(reader, &remote, ctl).await;
            }
        }
        if let Err(e) = Self::copy_into(f, reader, &part, ctl).await {
            let _ = self.raw.remove(part.as_str()).await;
            return Err(e);
        }
        if let Err(e) = self.rename(&part, &remote, true).await {
            let _ = self.raw.remove(part.as_str()).await;
            return Err(e);
        }
        Ok(())
    }

    async fn write_in_place(&self, reader: &mut (dyn AsyncRead + Unpin + Send), remote: &str, ctl: CopyCtl<'_>) -> Result<()> {
        let f = self
            .files
            .open_with_flags(remote, OpenFlags::WRITE | OpenFlags::TRUNCATE)
            .await
            .map_err(|e| err(e, remote))?;
        Self::copy_into(f, reader, remote, ctl).await
    }

    async fn copy_into(mut f: russh_sftp::client::fs::File, reader: &mut (dyn AsyncRead + Unpin + Send), path: &str, ctl: CopyCtl<'_>) -> Result<()> {
        let mut buf = vec![0u8; CHUNK];
        loop {
            if ctl.cancel.is_cancelled() {
                return Err(cancelled());
            }
            let n = reader.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).await.map_err(|e| io_err(e, path))?;
            (ctl.on_bytes)(n as u64);
        }
        f.shutdown().await.map_err(|e| io_err(e, path))?;
        Ok(())
    }

    pub async fn get(&self, remote: &str, local: &Path, ctl: CopyCtl<'_>) -> Result<()> {
        let name = local.file_name().context("percorso locale non valido")?.to_string_lossy();
        let part = local.with_file_name(format!("{name}.part"));
        let result: Result<()> = async {
            let mut src = self.files.open(remote).await.map_err(|e| err(e, remote))?;
            let mut dst = tokio::fs::File::create(&part).await.with_context(|| format!("impossibile scrivere {}", part.display()))?;
            let mut buf = vec![0u8; CHUNK];
            loop {
                if ctl.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let n = src.read(&mut buf).await.map_err(|e| io_err(e, remote))?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).await?;
                (ctl.on_bytes)(n as u64);
            }
            dst.flush().await?;
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e);
        }
        tokio::fs::rename(&part, local).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longname_owner() {
        assert_eq!(
            owner_from_longname("-rw-r--r--    1 www-data www-data     1234 Nov  7 10:00 .env"),
            (Some("www-data".into()), Some("www-data".into()))
        );
        assert_eq!(owner_from_longname(""), (None, None));
    }
}
