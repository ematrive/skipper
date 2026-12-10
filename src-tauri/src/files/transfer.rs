//! Upload / download of files and folders, as jobs (progress in bytes, files in `rows`).
//!
//! Conflicts are decided once for the top-level items (the UI asks before starting):
//! overwrite (folders are merged), skip, or keep both with a new name. A file that fails
//! (e.g. permission denied) does not stop the others: it is reported in the warnings.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use super::sftp::MAX_DEPTH;
use super::{base_name, cancelled, free_name, join, CopyCtl, FsHandle};
use crate::jobs::Progress;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    #[default]
    Overwrite,
    Skip,
    /// Keep both: the new item gets "name (2)".
    Rename,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadRequest {
    pub local_paths: Vec<String>,
    pub remote_dir: String,
    #[serde(default)]
    pub conflict: Conflict,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub remote_paths: Vec<String>,
    pub local_dir: String,
    #[serde(default)]
    pub conflict: Conflict,
}

/// One unit of work: create a directory or copy a file of `size` bytes.
enum Step<S, D> {
    Dir(D),
    File { from: S, to: D, size: u64 },
}

fn summary(warnings: &[String], skipped: &[String]) -> String {
    let mut out = String::new();
    if !skipped.is_empty() {
        out.push_str(&format!("Saltati perché già presenti: {}\n", skipped.join(", ")));
    }
    for w in warnings {
        out.push_str(w);
        out.push('\n');
    }
    out
}

/// Bookkeeping of a run: totals, files done, per-file errors (warnings).
struct Tally {
    files: usize,
    warnings: Vec<String>,
}

impl Tally {
    fn new<S, D>(steps: &[Step<S, D>], p: &mut Progress) -> Self {
        p.total = Some(steps.iter().map(|s| if let Step::File { size, .. } = s { *size } else { 0 }).sum());
        p.send(None);
        Tally { files: steps.iter().filter(|s| matches!(s, Step::File { .. })).count(), warnings: Vec::new() }
    }

    /// Records the outcome of one step; a cancellation stops everything.
    fn record(&mut self, r: Result<()>, label: String, file_size: Option<u64>, before: u64, p: &mut Progress, cancel: &CancellationToken) -> Result<()> {
        match r {
            Ok(()) => {
                if file_size.is_some() {
                    p.rows += 1;
                }
            }
            Err(e) if cancel.is_cancelled() => return Err(e),
            Err(e) => {
                // Keep the bar consistent: the failed file counts as processed.
                p.bytes = before + file_size.unwrap_or(0);
                self.warnings.push(format!("{label}: {e:#}"));
            }
        }
        p.tick();
        Ok(())
    }

    fn finish(self, p: &Progress) -> Result<Vec<String>> {
        if self.files > 0 && p.rows == 0 && !self.warnings.is_empty() {
            bail!("nessun file trasferito:\n{}", self.warnings.join("\n"));
        }
        Ok(self.warnings)
    }
}

// ---------- upload ----------

/// Local tree under `root` (symlinks followed by std::fs metadata; depth limited).
fn walk_local(root: &Path, remote: String, steps: &mut Vec<Step<PathBuf, String>>, depth: usize) -> Result<()> {
    let meta = std::fs::metadata(root).with_context(|| format!("impossibile leggere {}", root.display()))?;
    if !meta.is_dir() {
        steps.push(Step::File { from: root.to_path_buf(), to: remote, size: meta.len() });
        return Ok(());
    }
    if depth > MAX_DEPTH {
        bail!("{}: troppi livelli di cartelle (collegamenti circolari?)", root.display());
    }
    steps.push(Step::Dir(remote.clone()));
    let mut children: Vec<_> = std::fs::read_dir(root)?.filter_map(|e| e.ok()).collect();
    children.sort_by_key(|e| e.file_name());
    for c in children {
        let name = c.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            continue;
        }
        walk_local(&c.path(), join(&remote, &name), steps, depth + 1)?;
    }
    Ok(())
}

pub async fn upload(fs: &FsHandle, req: UploadRequest, cancel: CancellationToken, p: &mut Progress) -> Result<String> {
    let existing: HashSet<String> = fs.list(&req.remote_dir).await?.into_iter().map(|e| e.name).collect();
    let mut taken = existing.clone();
    let mut steps = Vec::new();
    let mut skipped = Vec::new();
    for lp in &req.local_paths {
        let local = PathBuf::from(lp);
        let name = local.file_name().with_context(|| format!("percorso non valido: {lp}"))?.to_string_lossy().into_owned();
        let target_name = if !existing.contains(&name) {
            name.clone()
        } else {
            match req.conflict {
                Conflict::Overwrite => name.clone(),
                Conflict::Skip => {
                    skipped.push(name);
                    continue;
                }
                Conflict::Rename => free_name(&name, |c| taken.contains(c)),
            }
        };
        taken.insert(target_name.clone());
        let local2 = local.clone();
        let remote = join(&req.remote_dir, &target_name);
        let part = tokio::task::spawn_blocking(move || {
            let mut s = Vec::new();
            walk_local(&local2, remote, &mut s, 0).map(|_| s)
        })
        .await??;
        steps.extend(part);
    }
    let mut tally = Tally::new(&steps, p);
    for s in steps {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let before = p.bytes;
        let (label, size, r) = match s {
            Step::Dir(d) => {
                let r = match fs.stat(&d).await {
                    Ok(Some(e)) if e.dir => Ok(()),
                    Ok(Some(_)) => Err(anyhow::anyhow!("esiste già un file con questo nome")),
                    Ok(None) => fs.mkdir(&d).await,
                    Err(e) => Err(e),
                };
                (d, None, r)
            }
            Step::File { from, to, size } => {
                let r = async {
                    let mut f = tokio::fs::File::open(&from).await.with_context(|| format!("impossibile leggere {}", from.display()))?;
                    let mut on_bytes = |n: u64| {
                        p.bytes += n;
                        p.tick();
                    };
                    fs.put(&mut f, &to, CopyCtl { cancel: &cancel, on_bytes: &mut on_bytes }).await
                }
                .await;
                (to, Some(size), r)
            }
        };
        tally.record(r, label, size, before, p, &cancel)?;
    }
    let warnings = tally.finish(p)?;
    Ok(summary(&warnings, &skipped))
}

// ---------- download ----------

/// A name sent by the server (SFTP, S3 keys, FTP) used as one component of a local path: with `/`,
/// `..` or an absolute path a hostile server could write outside the chosen folder.
fn safe_name(name: &str) -> Result<&str> {
    // `\` is a separator only on Windows: on the Mac it is an ordinary character of a name.
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) || (cfg!(windows) && name.contains('\\')) {
        bail!("nome non valido ricevuto dal server: {name:?}");
    }
    Ok(name)
}

/// Remote tree under `path` (symlinked directories followed, depth limited).
async fn walk_remote(fs: &FsHandle, root: &str, local_root: PathBuf, steps: &mut Vec<Step<String, PathBuf>>, cancel: &CancellationToken) -> Result<()> {
    let top = fs.stat_follow(root).await?.with_context(|| format!("non esiste: {root}"))?;
    if !top.dir {
        steps.push(Step::File { from: root.to_string(), to: local_root, size: top.size });
        return Ok(());
    }
    let mut stack = vec![(root.to_string(), local_root, 0usize)];
    while let Some((dir, local, depth)) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if depth > MAX_DEPTH {
            bail!("{dir}: troppi livelli di cartelle (collegamenti circolari?)");
        }
        steps.push(Step::Dir(local.clone()));
        let mut children = fs.list(&dir).await?;
        children.sort_by(|a, b| b.name.cmp(&a.name));
        for c in children {
            let l = local.join(safe_name(&c.name)?);
            if c.dir {
                stack.push((c.path, l, depth + 1));
            } else {
                steps.push(Step::File { from: c.path, to: l, size: c.size });
            }
        }
    }
    Ok(())
}

pub async fn download(fs: &FsHandle, req: DownloadRequest, cancel: CancellationToken, p: &mut Progress) -> Result<String> {
    let dir = PathBuf::from(&req.local_dir);
    if !dir.is_dir() {
        bail!("la cartella locale non esiste: {}", dir.display());
    }
    let mut taken = HashSet::new();
    let mut steps = Vec::new();
    let mut skipped = Vec::new();
    for rp in &req.remote_paths {
        let name = safe_name(base_name(rp))?.to_string();
        let exists = |n: &str| dir.join(n).exists();
        let target_name = if !exists(&name) && !taken.contains(&name) {
            name.clone()
        } else {
            match req.conflict {
                Conflict::Overwrite => name.clone(),
                Conflict::Skip => {
                    skipped.push(name);
                    continue;
                }
                Conflict::Rename => free_name(&name, |c| taken.contains(c) || exists(c)),
            }
        };
        taken.insert(target_name.clone());
        walk_remote(fs, rp, dir.join(&target_name), &mut steps, &cancel).await?;
    }
    let mut tally = Tally::new(&steps, p);
    for s in steps {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let before = p.bytes;
        let (label, size, r) = match s {
            Step::Dir(d) => {
                let r = if d.is_file() {
                    Err(anyhow::anyhow!("esiste già un file con questo nome"))
                } else {
                    tokio::fs::create_dir_all(&d).await.map_err(Into::into)
                };
                (d, None, r)
            }
            Step::File { from, to, size } => {
                let r = if to.is_dir() {
                    Err(anyhow::anyhow!("esiste già una cartella con questo nome"))
                } else {
                    let mut on_bytes = |n: u64| {
                        p.bytes += n;
                        p.tick();
                    };
                    fs.get(&from, &to, CopyCtl { cancel: &cancel, on_bytes: &mut on_bytes }).await
                };
                (to, Some(size), r)
            }
        };
        tally.record(r, label.display().to_string(), size, before, p, &cancel)?;
    }
    let warnings = tally.finish(p)?;
    Ok(summary(&warnings, &skipped))
}

#[cfg(test)]
mod tests {
    use super::safe_name;

    #[test]
    fn names_from_the_server_stay_in_the_folder() {
        for ok in ["a.txt", "..a", "a..", "file con spazi", ".env", "a\\b"] {
            assert_eq!(safe_name(ok).unwrap(), ok);
        }
        for bad in ["", ".", "..", "a/../../x", "/Users/u/.zshrc", "../x", "a\0b"] {
            assert!(safe_name(bad).is_err(), "{bad:?}");
        }
    }
}
