//! The application's files during an agent session: changes proposed by the agent
//! (`propose_file`, written by Skipper after the user's approval, with a backup) and the
//! files changed since the session started (git), with a way back.
use std::collections::HashMap;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::launch::sh_quote;
use super::secrets::{self, Project};
use crate::files::sftp::SftpFs;
use crate::files::CopyCtl;
use crate::manager::AppState;
use crate::ssh::SshSession;

/// Larger files are not proposed nor compared.
pub const MAX_BYTES: usize = 1_000_000;
pub const MAX_FILES: usize = 10;

/// The application folder of a session, as found when it started.
#[derive(Debug, Clone, Default)]
pub struct Workspace {
    /// As configured on the server (an agent may use it in absolute paths).
    pub configured: String,
    /// Canonical (symlinks resolved, e.g. Deployer's current → releases/N).
    pub root: String,
    pub project: Project,
    pub git: Option<GitSnapshot>,
}

/// The repository's state when the session started.
#[derive(Debug, Clone, Default)]
pub struct GitSnapshot {
    pub top: String,
    /// Files already changed then (relative to `top`) → their content hash (None = deleted).
    pub dirty: HashMap<String, Option<String>>,
}

/// A file written by Skipper after an approval.
#[derive(Debug, Clone)]
pub struct Applied {
    pub abs: String,
    /// Before the first change of the session (None = the file did not exist).
    pub before: Option<String>,
    /// As written the last time.
    pub after: String,
    pub backup: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Edit {
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileRequest {
    pub path: String,
    #[serde(default)]
    pub edits: Option<Vec<Edit>>,
    #[serde(default)]
    pub content: Option<String>,
}

/// The content after the agent's edits; each `old` must be found exactly once.
pub fn apply_edits(path: &str, text: &str, edits: &[Edit]) -> Result<String> {
    let mut out = text.to_string();
    for (i, e) in edits.iter().enumerate() {
        if e.old.is_empty() {
            bail!("{path}, modifica {}: «old» vuoto (per un file nuovo usa «content»)", i + 1);
        }
        match out.matches(e.old.as_str()).count() {
            0 => bail!("{path}, modifica {}: il testo da sostituire non c'è nel file (rileggi il file: deve corrispondere esattamente, spazi compresi)", i + 1),
            1 => out = out.replacen(e.old.as_str(), &e.new, 1),
            n => bail!("{path}, modifica {}: il testo da sostituire compare {n} volte: includi più righe intorno per renderlo unico", i + 1),
        }
    }
    Ok(out)
}

/// An absolute path inside the app folder (as configured or resolved).
pub fn contains(ws: &Workspace, abs: &str) -> bool {
    let under = |root: &str| {
        let r = root.trim_end_matches('/');
        !r.is_empty() && abs.strip_prefix(r).is_some_and(|x| x.starts_with('/'))
    };
    under(&ws.root) || under(&ws.configured)
}

/// `path` (relative to the app folder, or absolute inside it) → relative, normalized.
pub fn relative(ws: &Workspace, path: &str) -> Result<String> {
    let p = path.trim();
    if p.is_empty() {
        bail!("percorso vuoto");
    }
    let rel = if p.starts_with('/') {
        let under = |root: &str| {
            let r = root.trim_end_matches('/');
            p.strip_prefix(r).and_then(|x| x.strip_prefix('/')).map(String::from)
        };
        under(&ws.root).or_else(|| under(&ws.configured)).with_context(|| format!("{p} è fuori dalla cartella dell'app ({}): si possono proporre solo file dell'app", ws.configured))?
    } else {
        p.trim_start_matches("./").to_string()
    };
    let mut parts = vec![];
    for c in rel.split('/') {
        match c {
            "" | "." => {}
            ".." => bail!("{p}: «..» non è ammesso, usa un percorso dentro la cartella dell'app"),
            c => parts.push(c),
        }
    }
    if parts.is_empty() {
        bail!("{p} è la cartella dell'app, non un file");
    }
    let rel = parts.join("/");
    if let Some(g) = secrets::secret(&ws.project, &rel) {
        bail!("{rel} contiene password o token ({g}): gli agenti non lo leggono né lo modificano");
    }
    if let Some(d) = secrets::protected_dir(&rel) {
        bail!("{rel} è in {d}/: dipendenze, dati o file generati non si modificano a mano");
    }
    Ok(rel)
}

pub fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Text of a file (None = it does not exist); refuses binary and large files.
pub async fn read_text(fs: &SftpFs, abs: &str) -> Result<Option<String>> {
    let Some(e) = fs.stat_follow(abs).await? else { return Ok(None) };
    if e.dir {
        bail!("{abs} è una cartella");
    }
    if e.size as usize > MAX_BYTES {
        bail!("{abs} è troppo grande ({} KB, al massimo {} KB)", e.size / 1024, MAX_BYTES / 1024);
    }
    let (bytes, _, _) = fs.read_range(abs, false, MAX_BYTES + 1).await?;
    if bytes.contains(&0) {
        bail!("{abs} non è un file di testo");
    }
    String::from_utf8(bytes).map(Some).map_err(|_| anyhow::anyhow!("{abs} non è testo UTF-8"))
}

/// Writes `text` keeping owner, group and permissions (atomically when possible).
pub async fn write_text(fs: &SftpFs, abs: &str, text: &str) -> Result<()> {
    let cancel = CancellationToken::new();
    let mut on = |_n: u64| {};
    let mut r = std::io::Cursor::new(text.as_bytes().to_vec());
    fs.put(&mut r, abs, CopyCtl { cancel: &cancel, on_bytes: &mut on }).await
}

pub async fn remove(fs: &SftpFs, abs: &str) -> Result<()> {
    fs.remove(abs, &CancellationToken::new()).await
}

/// The absolute path of `rel`, checked to stay inside the app folder once symlinks are resolved.
pub async fn resolve(fs: &SftpFs, ws: &Workspace, rel: &str) -> Result<String> {
    let abs = format!("{}/{rel}", ws.root.trim_end_matches('/'));
    let inside = |real: &str| real == ws.root || real.starts_with(&format!("{}/", ws.root.trim_end_matches('/')));
    if fs.stat(&abs).await?.is_some() {
        let real = fs.realpath(&abs).await?;
        if !inside(&real) {
            bail!("{rel} porta fuori dalla cartella dell'app ({real}): non si modifica");
        }
        // The resolved path must not be a secret either (a link named innocently).
        if let Some(r) = real.strip_prefix(&format!("{}/", ws.root.trim_end_matches('/'))) {
            relative(ws, r)?;
        }
        return Ok(real);
    }
    let dir = abs.rsplit_once('/').map(|(d, _)| d).unwrap_or(&ws.root);
    match fs.stat_follow(dir).await? {
        Some(e) if e.dir => {}
        _ => bail!("la cartella di {rel} non esiste: si possono creare file solo in cartelle esistenti"),
    }
    let real = fs.realpath(dir).await?;
    if !inside(&real) {
        bail!("{rel} porta fuori dalla cartella dell'app ({real})");
    }
    Ok(format!("{real}/{}", abs.rsplit('/').next().unwrap_or("")))
}

pub async fn sftp(state: &AppState, server_id: &str) -> Result<SftpFs> {
    let (_, target) = state.ssh_target(server_id).await?;
    SftpFs::connect(&state.ssh, &target, None).await
}

/// The app folder at the start of a session: canonical path, kind of project, git state.
pub async fn inspect(ssh: &SshSession, app_path: &str) -> Result<Workspace> {
    let configured = app_path.trim().trim_end_matches('/').to_string();
    let script = format!("cd {} || exit 3; pwd -P; echo '--'; {} ; echo '--'; git rev-parse --show-toplevel 2>/dev/null; true", sh_quote(&configured), secrets::DETECT_SCRIPT);
    let out = ssh.exec(&format!("sh -c {}", sh_quote(&script))).await?;
    if out.exit_code == Some(3) {
        bail!("la cartella dell'app {configured} non esiste sul server");
    }
    let mut parts = out.stdout.split("--\n");
    let root = parts.next().unwrap_or("").trim().to_string();
    let project = Project::parse(parts.next().unwrap_or(""));
    let top = parts.next().unwrap_or("").trim().to_string();
    let git = if top.is_empty() { None } else { Some(GitSnapshot { dirty: git_state(ssh, &top).await?.into_iter().collect(), top }) };
    Ok(Workspace { configured, root: if root.is_empty() { app_path.to_string() } else { root }, project, git })
}

/// Files that differ from the last commit (relative to `top`) → content hash, None = deleted.
pub async fn git_state(ssh: &SshSession, top: &str) -> Result<Vec<(String, Option<String>)>> {
    let out = ssh.exec(&format!("git -C {} status --porcelain=v1 -z --untracked-files=all", sh_quote(top))).await?;
    if out.exit_code != Some(0) {
        bail!("git status: {}", out.stderr.trim());
    }
    let mut files: Vec<(String, bool)> = vec![];
    let mut it = out.stdout.split('\0').filter(|s| !s.is_empty());
    while let Some(e) = it.next() {
        if e.len() < 4 {
            continue;
        }
        let (xy, path) = (&e[..2], &e[3..]);
        if xy.starts_with('R') || xy.starts_with('C') {
            it.next(); // the original name
        }
        files.push((path.to_string(), xy.contains('D')));
    }
    let present: Vec<&str> = files.iter().filter(|(_, d)| !d).map(|(p, _)| p.as_str()).collect();
    let mut hashes = HashMap::new();
    if !present.is_empty() {
        let input = present.join("\n") + "\n";
        let h = ssh.exec_input(&format!("cd {} && git hash-object --stdin-paths", sh_quote(top)), Some(input.as_bytes())).await?;
        for (p, line) in present.iter().zip(h.stdout.lines()) {
            hashes.insert(p.to_string(), line.trim().to_string());
        }
    }
    Ok(files.into_iter().map(|(p, del)| (p.clone(), if del { None } else { hashes.get(&p).cloned() })).collect())
}

/// A file changed during the session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    /// Relative to the app folder (or to the repository, outside of it).
    pub rel: String,
    /// `connector`: written by Skipper after an approval; `outside`: changed some other way.
    pub origin: String,
    /// The file did not exist (when the session started / in the last commit).
    pub is_new: bool,
    /// The text before; None when new or not text (binary, too large).
    pub before: Option<String>,
    /// None: the file no longer exists.
    pub after: Option<String>,
    pub note: Option<String>,
    pub revertable: bool,
}

fn display_rel(ws: &Workspace, abs: &str) -> String {
    for base in [ws.root.as_str(), ws.git.as_ref().map(|g| g.top.as_str()).unwrap_or("")] {
        if !base.is_empty()
            && let Some(r) = abs.strip_prefix(&format!("{}/", base.trim_end_matches('/')))
        {
            return r.to_string();
        }
    }
    abs.to_string()
}

/// Whether the last commit has the file (decided by git, not by being able to show it as text).
async fn in_head(ssh: &SshSession, top: &str, rel: &str) -> Result<bool> {
    let out = ssh.exec(&format!("git -C {} cat-file -e {}", sh_quote(top), sh_quote(&format!("HEAD:{rel}")))).await?;
    Ok(out.exit_code == Some(0))
}

/// HEAD's text of a file (None = not in the last commit, or not text).
async fn head_text(ssh: &SshSession, top: &str, rel: &str) -> Option<String> {
    let out = ssh.exec(&format!("git -C {} show {}", sh_quote(top), sh_quote(&format!("HEAD:{rel}")))).await.ok()?;
    (out.exit_code == Some(0) && !out.stdout.contains('\0')).then_some(out.stdout)
}

/// Files changed since the session started: written by Skipper, or (git) changed otherwise.
pub async fn changes(ssh: &SshSession, fs: &SftpFs, ws: &Workspace, applied: &[Applied]) -> Result<Vec<FileChange>> {
    let mut out: Vec<FileChange> = vec![];
    let mut seen = std::collections::HashSet::new();
    for a in applied.iter().rev() {
        if !seen.insert(a.abs.clone()) {
            continue;
        }
        let now = read_text(fs, &a.abs).await.unwrap_or_else(|e| Some(format!("({e:#})")));
        let same = now.as_deref() == Some(a.after.as_str());
        out.push(FileChange {
            path: a.abs.clone(),
            rel: display_rel(ws, &a.abs),
            origin: if same { "connector" } else { "outside" }.into(),
            is_new: a.before.is_none(),
            before: a.before.clone(),
            after: now,
            note: (!same).then(|| "approvato in Skipper, poi cambiato ancora fuori da Skipper".into()),
            revertable: true,
        });
    }
    let Some(git) = &ws.git else { return Ok(out) };
    let top = git.top.trim_end_matches('/');
    let current: HashMap<String, Option<String>> = git_state(ssh, top).await?.into_iter().collect();
    let mut changed: Vec<&String> = current.iter().filter(|(p, h)| git.dirty.get(*p) != Some(*h)).map(|(p, _)| p).collect();
    changed.extend(git.dirty.keys().filter(|p| !current.contains_key(*p)));
    changed.sort();
    for rel in changed {
        let abs = format!("{top}/{rel}");
        if seen.contains(&abs) {
            continue;
        }
        let was_dirty = git.dirty.contains_key(rel);
        let after = match current.get(rel) {
            Some(None) => None,
            _ => match read_text(fs, &abs).await {
                Ok(t) => t,
                Err(e) => Some(format!("({e:#})")),
            },
        };
        let tracked = in_head(ssh, top, rel).await?;
        let before = if tracked { head_text(ssh, top, rel).await } else { None };
        let note = if was_dirty {
            Some("era già modificato prima della sessione: il confronto è con l'ultimo commit".to_string())
        } else if tracked && before.is_none() {
            Some("non è un file di testo: differenze non mostrate".to_string())
        } else {
            None
        };
        out.push(FileChange { path: abs.clone(), rel: display_rel(ws, &abs), origin: "outside".into(), is_new: !tracked, before, after, note, revertable: !was_dirty });
    }
    Ok(out)
}

/// Puts a file back as it was when the session started.
pub async fn revert(ssh: &SshSession, fs: &SftpFs, ws: &Workspace, applied: &[Applied], abs: &str) -> Result<String> {
    if let Some(a) = applied.iter().find(|a| a.abs == abs) {
        match &a.before {
            Some(t) => write_text(fs, abs, t).await?,
            None => remove(fs, abs).await?,
        }
        return Ok(if a.before.is_some() { "ripristinato com'era prima della modifica approvata" } else { "file creato dall'agente: cancellato" }.into());
    }
    let git = ws.git.as_ref().context("senza git non si sa com'era il file: si annullano solo le modifiche approvate in Skipper")?;
    let top = git.top.trim_end_matches('/');
    let rel = abs.strip_prefix(&format!("{top}/")).context("file fuori dal repository")?;
    if git.dirty.contains_key(rel) {
        bail!("{rel} era già modificato prima della sessione: Skipper non sa com'era, ripristinalo a mano");
    }
    // Only a file git says is not in the last commit is deleted; any other is checked out
    // (also binary ones).
    if in_head(ssh, top, rel).await? {
        let out = ssh.exec(&format!("git -C {} checkout HEAD -- {}", sh_quote(top), sh_quote(rel))).await?;
        if out.exit_code != Some(0) {
            bail!("ripristino non riuscito: {}", out.stderr.trim());
        }
        Ok("ripristinato dall'ultimo commit".into())
    } else {
        remove(fs, abs).await?;
        Ok("file nuovo: cancellato".into())
    }
}

/// Saves the old content under ~/.cache/skipper/backup/agent-<id>/ (only the user can read it).
pub async fn backup(ssh: &SshSession, session_id: &str, rel: &str, text: &str) -> Result<String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = format!(".cache/{}/backup/agent-{}/{stamp}/{rel}", crate::localenv::CACHE_DIR, &session_id[..8.min(session_id.len())]);
    let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or(&path);
    let w = ssh.exec_input(&format!("umask 077 && mkdir -p \"$HOME\"/{} && cat > \"$HOME\"/{}", sh_quote(dir), sh_quote(&path)), Some(text.as_bytes())).await?;
    if w.exit_code != Some(0) {
        bail!("copia di sicurezza non riuscita: {}", w.stderr.trim());
    }
    Ok(format!("~/{path}"))
}

/// The changed part of a text, in a few lines (production log, replies to the agent).
pub fn compact_diff(old: &str, new: &str, max: usize) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let mut s = format!("@@ riga {}\n", pre + 1);
    for l in &a[pre..a.len() - suf] {
        s.push_str(&format!("- {l}\n"));
    }
    for l in &b[pre..b.len() - suf] {
        s.push_str(&format!("+ {l}\n"));
    }
    if s.chars().count() > max {
        s = s.chars().take(max).collect::<String>() + "\n…";
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> Workspace {
        Workspace { configured: "/srv/app/current".into(), root: "/srv/app/releases/7".into(), project: Project { laravel: true, ..Default::default() }, git: None }
    }

    #[test]
    fn edits() {
        let e = |o: &str, n: &str| Edit { old: o.into(), new: n.into() };
        assert_eq!(apply_edits("f", "a\nb\nc\n", &[e("b", "B")]).unwrap(), "a\nB\nc\n");
        assert!(apply_edits("f", "x x", &[e("x", "y")]).unwrap_err().to_string().contains("2 volte"));
        assert!(apply_edits("f", "abc", &[e("z", "y")]).unwrap_err().to_string().contains("non c'è"));
        assert!(apply_edits("f", "abc", &[e("", "y")]).is_err());
        // In order: the second edit sees the first.
        assert_eq!(apply_edits("f", "ab", &[e("a", "x"), e("xb", "z")]).unwrap(), "z");
    }

    #[test]
    fn paths() {
        let w = ws();
        assert_eq!(relative(&w, "app/Models/Order.php").unwrap(), "app/Models/Order.php");
        assert_eq!(relative(&w, "./resources//js/App.vue").unwrap(), "resources/js/App.vue");
        assert_eq!(relative(&w, "/srv/app/current/app/X.php").unwrap(), "app/X.php");
        assert_eq!(relative(&w, "/srv/app/releases/7/app/X.php").unwrap(), "app/X.php");
        for bad in ["../shared/x", "/etc/passwd", ".env", "config/../.env", "auth.json", "bootstrap/cache/config.php", "vendor/a/b.php", "node_modules/x.js", ".git/config", ""] {
            assert!(relative(&w, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn diff() {
        let d = compact_diff("a\nb\nc\n", "a\nB\nc\n", 1000);
        assert_eq!(d, "@@ riga 2\n- b\n+ B\n");
        assert!(compact_diff("", "x", 1000).contains("+ x"));
    }
}
