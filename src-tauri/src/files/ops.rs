//! Right-click actions done on the server itself, without passing through the Mac: copy (also
//! «Duplica» away from Questo Mac), size of a folder, compress and extract. With a shell (SSH,
//! Questo Mac) they are `cp`, `du`, `tar`, `zip`; without one (an SFTP-only account) copy and size
//! go through SFTP; on S3 copy and size are requests to the bucket.
use std::collections::HashSet;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use super::sftp::SftpFs;
use super::{base_name, cancelled, join, parent, CopyCtl, FsEntry, FsHandle};
use crate::term::shell_quote as q;

/// What a shell command left: stdout, stderr, exit code.
pub struct Shell {
    pub out: String,
    pub err: String,
    pub code: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirSize {
    pub bytes: u64,
    pub files: u64,
    /// Space taken on disk (`du`), not the sum of the files' sizes.
    pub on_disk: bool,
}

/// The archives «Estrai» knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    /// Any tar, compressed or not: `tar -xf` recognises the compression by itself.
    Tar,
    /// A single compressed file (`.gz` that is not a `.tar.gz`).
    Gz,
}

/// (name without the archive's extension, kind), for a name «Estrai» knows.
pub fn archive_kind(name: &str) -> Option<(&str, ArchiveKind)> {
    use ArchiveKind::*;
    const EXTS: &[(&str, ArchiveKind)] = &[(".tar.gz", Tar), (".tar.bz2", Tar), (".tar.xz", Tar), (".tgz", Tar), (".tbz2", Tar), (".txz", Tar), (".tar", Tar), (".zip", Zip), (".gz", Gz)];
    let lower = name.to_ascii_lowercase();
    EXTS.iter().find(|(ext, _)| lower.ends_with(ext) && name.len() > ext.len()).map(|(ext, k)| (&name[..name.len() - ext.len()], *k))
}

/// Splits «nome.ext» into («nome», «.ext»); folders, dotfiles and names without a dot have no extension.
pub fn split_ext(name: &str, dir: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if !dir && i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// «base ext», then «base 2 ext», «base 3 ext»…: the first not in `taken`.
pub fn numbered_name(base: &str, ext: &str, taken: &HashSet<String>) -> String {
    (1..)
        .map(|n| if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") })
        .find(|c| !taken.contains(c))
        .expect("unbounded")
}

/// «Duplica» as the Finder names it: «nome copia.ext», «nome copia 2.ext»…
pub fn copy_name(name: &str, dir: bool, taken: &HashSet<String>) -> String {
    let (stem, ext) = split_ext(name, dir);
    numbered_name(&format!("{stem} copia"), ext, taken)
}

fn names(entries: Vec<FsEntry>) -> HashSet<String> {
    entries.into_iter().map(|e| e.name).collect()
}

/// A failed command: what it wrote on stderr (the last lines), or that it is not installed.
fn check(r: &Shell, tool: &str) -> Result<()> {
    if r.code == Some(0) {
        return Ok(());
    }
    if r.code == Some(127) {
        bail!("{tool} non è installato (comando non trovato)");
    }
    let lines: Vec<&str> = r.err.trim().lines().collect();
    let msg = lines[lines.len().saturating_sub(5)..].join("\n");
    if msg.is_empty() {
        bail!("{tool}: non riuscito (codice {})", r.code.map_or("?".into(), |c| c.to_string()));
    }
    bail!("{tool}: {msg}")
}

impl FsHandle {
    /// A shell command where the files are (the SSH server, the Mac); `None` on S3.
    pub async fn shell(&self, command: &str, cancel: &CancellationToken) -> Result<Option<Shell>> {
        match self {
            FsHandle::Sftp(f) => {
                let (out, err, code) = f.exec(command, cancel).await?;
                Ok(Some(Shell { out, err, code }))
            }
            FsHandle::Local(_) => {
                let mut out = Vec::new();
                let exit = crate::ssh::local_exec_stream(
                    command,
                    tokio::io::empty(),
                    |d| {
                        if out.len() < 256 * 1024 {
                            out.extend_from_slice(d);
                        }
                        Ok(())
                    },
                    cancel,
                )
                .await?;
                Ok(Some(Shell { out: String::from_utf8_lossy(&out).into_owned(), err: exit.stderr, code: exit.exit_code }))
            }
            FsHandle::S3(_) => Ok(None),
        }
    }

    /// Copies a file or a folder (with its content) to `to`, which must not exist.
    pub async fn copy(&self, from: &str, to: &str, cancel: &CancellationToken) -> Result<()> {
        if self.stat(to).await?.is_some() {
            bail!("esiste già: {to}");
        }
        match self {
            FsHandle::S3(f) => f.copy(from, to, cancel).await,
            FsHandle::Local(_) => {
                // An APFS clone on the Mac, as the Finder's «Duplica».
                let clone = if cfg!(target_os = "macos") { "-c " } else { "" };
                let r = self.shell(&format!("cp {clone}-pR -- {} {}", q(from), q(to)), cancel).await?.context("nessuna shell")?;
                check(&r, "cp")
            }
            FsHandle::Sftp(f) => {
                // Decided by the outcome: an account without a shell (nologin, /bin/false, «only
                // SFTP» messages, or a command taken and not run) leaves nothing at `to`.
                match self.shell(&format!("cp -pR -- {} {}", q(from), q(to)), cancel).await {
                    Ok(Some(r)) if self.stat(to).await?.is_some() => return check(&r, "cp"),
                    Err(e) if cancel.is_cancelled() => return Err(e),
                    _ => {}
                }
                copy_sftp(f, from, to, cancel).await
            }
        }
    }

    /// Bytes and files under a folder: `du` and `find` with a shell, otherwise visiting it.
    pub async fn dir_size(&self, path: &str, cancel: &CancellationToken) -> Result<DirSize> {
        if let FsHandle::S3(f) = self {
            let (bytes, files) = f.dir_size(path, cancel).await?;
            return Ok(DirSize { bytes, files, on_disk: false });
        }
        let p = q(path);
        if let Ok(Some(r)) = self.shell(&format!("du -sk {p} 2>/dev/null | cut -f1; find {p} -type f 2>/dev/null | wc -l"), cancel).await {
            let nums: Vec<u64> = r.out.split_whitespace().filter_map(|s| s.parse().ok()).collect();
            if let [kb, files] = nums[..] {
                return Ok(DirSize { bytes: kb * 1024, files, on_disk: true });
            }
        }
        let (mut bytes, mut files) = (0, 0);
        let mut stack = vec![path.to_string()];
        while let Some(d) = stack.pop() {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            for e in self.list(&d).await? {
                if e.link {
                    continue;
                }
                if e.dir {
                    stack.push(e.path);
                } else {
                    bytes += e.size;
                    files += 1;
                }
            }
        }
        Ok(DirSize { bytes, files, on_disk: false })
    }

    /// Compresses items of the same folder into «nome.zip» / «nome.tar.gz» (several: «Archivio…»)
    /// next to them. Returns the archive's path.
    pub async fn compress(&self, paths: &[String], zip: bool, cancel: &CancellationToken) -> Result<String> {
        if matches!(self, FsHandle::S3(_)) {
            bail!("su S3 non si comprime");
        }
        let first = paths.first().context("nessun elemento")?;
        let dir = parent(first).to_string();
        if paths.iter().any(|p| parent(p) != dir) {
            bail!("gli elementi devono stare nella stessa cartella");
        }
        let taken = names(self.list(&dir).await?);
        let base = if paths.len() == 1 { base_name(first).to_string() } else { "Archivio".into() };
        let out = join(&dir, &numbered_name(&base, if zip { ".zip" } else { ".tar.gz" }, &taken));
        // «./name»: a name that starts with «-» is not taken for an option.
        let items = paths.iter().map(|p| q(&format!("./{}", base_name(p)))).collect::<Vec<_>>().join(" ");
        let (tool, cmd) = if zip { ("zip", format!("zip -qry {} {items}", q(&out))) } else { ("tar", format!("tar -czf {} {items}", q(&out))) };
        let r = self.shell(&format!("cd {} && {cmd}", q(&dir)), cancel).await?.context("nessuna shell")?;
        if let Err(e) = check(&r, tool) {
            let _ = self.shell(&format!("rm -f -- {}", q(&out)), &CancellationToken::new()).await;
            return Err(e);
        }
        if self.stat(&out).await?.is_none() {
            bail!("il server non esegue comandi (accesso solo SFTP): non si può comprimere qui");
        }
        Ok(out)
    }

    /// Extracts an archive next to it: what it holds, if it is a single file or folder, otherwise a
    /// folder named as the archive (never over existing files: «nome 2»…). Returns the new path.
    pub async fn extract(&self, path: &str, cancel: &CancellationToken) -> Result<String> {
        if matches!(self, FsHandle::S3(_)) {
            bail!("su S3 non si estrae");
        }
        let name = base_name(path);
        let Some((stem, kind)) = archive_kind(name) else { bail!("«{name}» non è un archivio che Skipper sa estrarre") };
        let dir = parent(path).to_string();
        let tmp = join(&dir, &format!(".skipper-estrai-{}", uuid::Uuid::new_v4().simple()));
        self.mkdir(&tmp).await?;
        let (a, t) = (q(path), q(&tmp));
        let (tool, cmd) = match kind {
            // ditto as the Finder: no «__MACOSX» folder, resource forks kept.
            ArchiveKind::Zip if cfg!(target_os = "macos") && matches!(self, FsHandle::Local(_)) => ("ditto", format!("ditto -x -k {a} {t}")),
            ArchiveKind::Zip => ("unzip", format!("unzip -q {a} -d {t} && rm -rf -- {}", q(&join(&tmp, "__MACOSX")))),
            ArchiveKind::Tar => ("tar", format!("tar -xf {a} -C {t}")),
            ArchiveKind::Gz => ("gunzip", format!("gunzip -c {a} > {}", q(&join(&tmp, stem)))),
        };
        let result: Result<String> = async {
            let r = self.shell(&cmd, cancel).await?.context("nessuna shell")?;
            check(&r, tool)?;
            let inside = self.list(&tmp).await?;
            let taken = names(self.list(&dir).await?);
            match inside.as_slice() {
                [] => bail!("non è uscito nulla: l'archivio è vuoto, o il server non esegue comandi (accesso solo SFTP)"),
                [one] => {
                    let (s, ext) = split_ext(&one.name, one.dir);
                    let to = join(&dir, &numbered_name(s, ext, &taken));
                    self.rename(&one.path, &to).await?;
                    let _ = self.shell(&format!("rmdir -- {t}"), &CancellationToken::new()).await;
                    Ok(to)
                }
                _ => {
                    let to = join(&dir, &numbered_name(stem, "", &taken));
                    self.rename(&tmp, &to).await?;
                    Ok(to)
                }
            }
        }
        .await;
        if result.is_err() {
            let _ = self.shell(&format!("rm -rf -- {t}"), &CancellationToken::new()).await;
        }
        // Still there (no shell to remove it): through the file system.
        if self.stat(&tmp).await.ok().flatten().is_some() {
            let _ = self.remove(&tmp, &CancellationToken::new()).await;
        }
        result
    }
}

/// Copy through SFTP alone (an account without a shell): folders made again, files streamed
/// from the server back to it, symbolic links recreated, permissions carried over.
pub async fn copy_sftp(f: &SftpFs, from: &str, to: &str, cancel: &CancellationToken) -> Result<()> {
    let mut stack = vec![(from.to_string(), to.to_string())];
    // Folders get their permissions at the end: a read-only one could not be filled.
    let mut dirs = Vec::new();
    while let Some((src, dst)) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let e = f.stat(&src).await?.with_context(|| format!("non esiste: {src}"))?;
        if e.link {
            f.symlink(&f.readlink(&src).await?, &dst).await?;
        } else if e.dir {
            f.mkdir(&dst).await?;
            for c in f.list(&src).await? {
                stack.push((c.path, join(&dst, &c.name)));
            }
            dirs.push((dst, e.mode));
        } else {
            let mut r = f.open_read(&src).await?;
            f.put(&mut r, &dst, CopyCtl { cancel, on_bytes: &mut |_| {} }).await?;
            if let Some(m) = e.mode {
                let _ = f.chmod(&dst, m).await;
            }
        }
    }
    for (d, mode) in dirs.into_iter().rev() {
        if let Some(m) = mode {
            let _ = f.chmod(&d, m).await;
        }
    }
    Ok(())
}
