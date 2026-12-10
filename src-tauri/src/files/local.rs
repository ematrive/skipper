//! Files of this Mac («Questo Mac»): the same operations as SFTP, on the local file system.
use std::collections::HashMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::{base_name, join, parent, CopyCtl, FsEntry, FsInfo};

const CHUNK: usize = 256 * 1024;

pub struct LocalFs {
    home: String,
    names: Mutex<HashMap<(bool, u32), Option<String>>>,
}

fn cancelled() -> anyhow::Error {
    anyhow::anyhow!("annullato")
}

fn io(e: std::io::Error, path: &str) -> anyhow::Error {
    match e.kind() {
        std::io::ErrorKind::NotFound => anyhow::anyhow!("non esiste: {path}"),
        std::io::ErrorKind::PermissionDenied => anyhow::anyhow!("permesso negato: {path} (su macOS può servire consentire l'accesso a Skipper in Impostazioni di Sistema → Privacy e sicurezza)"),
        _ => anyhow::anyhow!("{path}: {e}"),
    }
}

/// User or group name of an id (getpwuid_r / getgrgid_r).
fn lookup_name(group: bool, id: u32) -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 4096];
    unsafe {
        if group {
            let mut g: libc::group = std::mem::zeroed();
            let mut out: *mut libc::group = std::ptr::null_mut();
            if libc::getgrgid_r(id, &mut g, buf.as_mut_ptr(), buf.len(), &mut out) == 0 && !out.is_null() {
                return Some(std::ffi::CStr::from_ptr(g.gr_name).to_string_lossy().into_owned());
            }
        } else {
            let mut p: libc::passwd = std::mem::zeroed();
            let mut out: *mut libc::passwd = std::ptr::null_mut();
            if libc::getpwuid_r(id, &mut p, buf.as_mut_ptr(), buf.len(), &mut out) == 0 && !out.is_null() {
                return Some(std::ffi::CStr::from_ptr(p.pw_name).to_string_lossy().into_owned());
            }
        }
    }
    None
}

impl Default for LocalFs {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalFs {
    pub fn new() -> Self {
        let home = std::env::var("HOME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "/".into());
        Self { home, names: Mutex::new(HashMap::new()) }
    }

    pub fn info(&self) -> FsInfo {
        FsInfo { protocol: "local", home: self.home.clone(), start: self.home.clone(), server: "Questo Mac".into(), can_chmod: true }
    }

    fn name(&self, group: bool, id: u32) -> Option<String> {
        self.names.lock().unwrap().entry((group, id)).or_insert_with(|| lookup_name(group, id)).clone()
    }

    /// Entry from the link's own metadata; a symlink to a directory is a directory (it can be entered).
    async fn entry(&self, path: &str, meta: std::fs::Metadata) -> FsEntry {
        let link = meta.file_type().is_symlink();
        let (target, followed) = if link {
            (tokio::fs::read_link(path).await.ok().map(|p| p.to_string_lossy().into_owned()), tokio::fs::metadata(path).await.ok())
        } else {
            (None, None)
        };
        let m = followed.as_ref().unwrap_or(&meta);
        FsEntry {
            name: base_name(path).to_string(),
            path: path.to_string(),
            dir: m.is_dir(),
            link,
            target,
            size: if m.is_dir() { 0 } else { m.len() },
            modified: Some(meta.mtime()),
            mode: Some(meta.mode() & 0o7777),
            owner: self.name(false, meta.uid()),
            group: self.name(true, meta.gid()),
        }
    }

    pub async fn list(&self, path: &str) -> Result<Vec<FsEntry>> {
        let mut rd = tokio::fs::read_dir(path).await.map_err(|e| io(e, path))?;
        let mut out = Vec::new();
        while let Some(d) = rd.next_entry().await.map_err(|e| io(e, path))? {
            let p = join(path, &d.file_name().to_string_lossy());
            if let Ok(meta) = tokio::fs::symlink_metadata(&p).await {
                out.push(self.entry(&p, meta).await);
            }
        }
        Ok(out)
    }

    pub async fn stat(&self, path: &str) -> Result<Option<FsEntry>> {
        match tokio::fs::symlink_metadata(path).await {
            Ok(meta) => Ok(Some(self.entry(path, meta).await)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(e, path)),
        }
    }

    pub async fn stat_follow(&self, path: &str) -> Result<Option<FsEntry>> {
        match tokio::fs::metadata(path).await {
            Ok(meta) => {
                let mut e = self.entry(path, meta).await;
                e.link = false;
                Ok(Some(e))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(e, path)),
        }
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        tokio::fs::create_dir(path).await.map_err(|e| io(e, path))
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        tokio::fs::rename(from, to).await.map_err(|e| io(e, to))
    }

    /// Moves to the Trash of the Mac (the system's trash elsewhere): a file, a symlink (never
    /// its target) or a folder with its content. It can be put back from the Finder.
    pub async fn remove(&self, path: &str, cancel: &CancellationToken) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if self.stat(path).await?.is_none() {
            return Ok(());
        }
        let p = path.to_string();
        tokio::task::spawn_blocking(move || trash::delete(&p)).await?.map_err(|e| anyhow::anyhow!("{path}: non spostato nel Cestino ({e})"))
    }

    /// Permanent removal (not used by the browser: kept for internal temporary files).
    #[allow(dead_code)]
    async fn remove_permanently(&self, path: &str, cancel: &CancellationToken) -> Result<()> {
        let Some(e) = self.stat(path).await? else { return Ok(()) };
        if !(e.dir && !e.link) {
            return tokio::fs::remove_file(path).await.map_err(|e| io(e, path));
        }
        // Depth-first, checking the cancel between entries.
        let mut stack = vec![(path.to_string(), false)];
        while let Some((d, listed)) = stack.pop() {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            if listed {
                tokio::fs::remove_dir(&d).await.map_err(|e| io(e, &d))?;
                continue;
            }
            stack.push((d.clone(), true));
            for c in self.list(&d).await? {
                if c.dir && !c.link {
                    stack.push((c.path, false));
                } else {
                    tokio::fs::remove_file(&c.path).await.map_err(|e| io(e, &c.path))?;
                }
            }
        }
        Ok(())
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o7777)).await.map_err(|e| io(e, path))
    }

    pub async fn read_range(&self, path: &str, tail: bool, max: usize) -> Result<(Vec<u8>, u64, u64)> {
        let mut f = tokio::fs::File::open(path).await.map_err(|e| io(e, path))?;
        let size = f.metadata().await.map_err(|e| io(e, path))?.len();
        let offset = if tail { size.saturating_sub(max as u64) } else { 0 };
        if offset > 0 {
            f.seek(std::io::SeekFrom::Start(offset)).await.map_err(|e| io(e, path))?;
        }
        let mut buf = Vec::with_capacity(max.min(size as usize));
        f.take(max as u64).read_to_end(&mut buf).await.map_err(|e| io(e, path))?;
        Ok((buf, size, offset))
    }

    /// Writes through a temporary file renamed at the end; an existing file keeps its
    /// permissions, and a symlink is written through (the link stays).
    pub async fn put(&self, reader: &mut (dyn AsyncRead + Unpin + Send), remote: &str, ctl: CopyCtl<'_>) -> Result<()> {
        if self.stat_follow(remote).await?.is_some_and(|e| e.dir) {
            bail!("{remote} è una cartella: non si sovrascrive con un file");
        }
        let remote = match self.stat(remote).await? {
            Some(e) if e.link => tokio::fs::canonicalize(remote).await.map_err(|e| io(e, remote))?.to_string_lossy().into_owned(),
            _ => remote.to_string(),
        };
        let original = tokio::fs::metadata(&remote).await.ok();
        let part = join(parent(&remote), &format!(".{}.skipper-part", base_name(&remote)));
        let result: Result<()> = async {
            let mut dst = tokio::fs::File::create(&part).await.map_err(|e| io(e, &part))?;
            if let Some(o) = &original {
                let _ = dst.set_permissions(std::fs::Permissions::from_mode(o.mode() & 0o7777)).await;
            }
            let mut buf = vec![0u8; CHUNK];
            loop {
                if ctl.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let n = reader.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).await.map_err(|e| io(e, &part))?;
                (ctl.on_bytes)(n as u64);
            }
            dst.flush().await?;
            dst.sync_all().await?;
            tokio::fs::rename(&part, &remote).await.map_err(|e| io(e, &remote))
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        result
    }

    /// Copies `remote` (a local path too) into `local` (through `local.part`).
    pub async fn get(&self, remote: &str, local: &Path, ctl: CopyCtl<'_>) -> Result<()> {
        let mut src = tokio::fs::File::open(remote).await.map_err(|e| io(e, remote))?;
        let name = local.file_name().context("percorso locale non valido")?.to_string_lossy();
        let part = local.with_file_name(format!("{name}.part"));
        let result: Result<()> = async {
            let mut dst = tokio::fs::File::create(&part).await.with_context(|| format!("impossibile scrivere {}", part.display()))?;
            let mut buf = vec![0u8; CHUNK];
            loop {
                if ctl.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let n = src.read(&mut buf).await.map_err(|e| io(e, remote))?;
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
