//! The git repository of the procedures, cloned on this Mac (address chosen by the user, folder
//! `procedure/` by default). git runs through `git.rs` on «Questo Mac»: the user's keys and ssh-agent,
//! no prompts (a key with a passphrase not in the agent → «apri nel terminale»).
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::format::{self, Procedure};
use crate::localenv::LOCAL_ID;
use crate::manager::AppState;
use crate::term::shell_quote;

pub const SETTINGS_KEY: &str = "procedures.repo";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called at startup: the default clone lives in the app's data folder.
pub fn init(data_dir: &Path) {
    let _ = DATA_DIR.set(data_dir.to_path_buf());
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettings {
    pub url: String,
    pub branch: String,
    /// Folder of the procedures inside the repository.
    pub subdir: String,
    /// Where the clone is; None = `<data>/procedure-repo`. Can be a clone the user already has.
    #[serde(default)]
    pub dir: Option<String>,
}

impl Default for RepoSettings {
    fn default() -> Self {
        Self { url: String::new(), branch: "main".into(), subdir: "procedure".into(), dir: None }
    }
}

/// The `origin` address in a clone's `.git/config` (None without a clone or an origin).
fn origin_url(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(".git").join("config")).ok()?;
    let mut in_origin = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line == r#"[remote "origin"]"#;
        } else if in_origin
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "url"
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Called at startup, after `init`: until 1.46 the address had a built-in default, so a Mac that
/// used it has the clone but no saved settings. The address of that clone becomes the setting.
pub async fn keep_old_default(store: &crate::store::Store) -> Result<()> {
    if store.get_setting::<serde_json::Value>(SETTINGS_KEY).await?.is_some() {
        return Ok(());
    }
    let s = RepoSettings::default();
    if let Some(url) = origin_url(&s.dir()) {
        store.set_setting(SETTINGS_KEY, Some(&RepoSettings { url, ..s })).await?;
    }
    Ok(())
}

impl RepoSettings {
    pub fn dir(&self) -> PathBuf {
        match self.dir.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => expand_home(d),
            None => DATA_DIR.get().cloned().unwrap_or_else(std::env::temp_dir).join("procedure-repo"),
        }
    }
    pub fn folder(&self) -> PathBuf {
        let sub = self.subdir.trim().trim_matches('/');
        if sub.is_empty() {
            self.dir()
        } else {
            self.dir().join(sub)
        }
    }
    fn check(&self) -> Result<()> {
        if self.url.trim().is_empty() {
            bail!("manca l'indirizzo del repository");
        }
        if self.branch.trim().is_empty() || self.branch.starts_with('-') || self.branch.contains("..") {
            bail!("branch non valido");
        }
        if self.subdir.split('/').any(|s| s == "..") {
            bail!("cartella non valida");
        }
        Ok(())
    }
}

fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(p),
    }
}

pub async fn settings(state: &AppState) -> Result<RepoSettings> {
    Ok(state.store.get_setting::<RepoSettings>(SETTINGS_KEY).await?.unwrap_or_default())
}

pub async fn save_settings(state: &AppState, s: &RepoSettings) -> Result<()> {
    s.check()?;
    state.store.set_setting(SETTINGS_KEY, Some(s)).await
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub cloned: bool,
    pub dir: String,
    pub folder: String,
    /// Short commit of HEAD.
    pub sha: Option<String>,
    pub branch: Option<String>,
    /// Files of the procedures folder changed and not committed.
    pub changed: Vec<String>,
    /// Local commits not pushed yet.
    pub ahead: u32,
    /// Output of the last sync, when it failed.
    pub error: Option<String>,
    /// The remote asked for a password / passphrase / host key: run `command` in the terminal.
    pub needs_terminal: bool,
    pub command: Option<String>,
}

impl RepoStatus {
    /// Uncommitted or unpushed procedures.
    pub fn dirty(&self) -> bool {
        !self.changed.is_empty() || self.ahead > 0
    }
}

const ENV: &str = "export LC_ALL=C GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=true SSH_ASKPASS=true GIT_EDITOR=true GIT_PAGER=cat";

pub async fn status(state: &AppState) -> Result<RepoStatus> {
    let s = settings(state).await?;
    let dir = s.dir();
    let mut st = RepoStatus { dir: dir.display().to_string(), folder: s.folder().display().to_string(), ..Default::default() };
    if !dir.join(".git").exists() {
        return Ok(st);
    }
    st.cloned = true;
    let sub = s.subdir.trim().trim_matches('/');
    let script = format!(
        "{ENV}; cd {} || exit 3; git rev-parse --short HEAD 2>/dev/null; echo '--'; git rev-parse --abbrev-ref HEAD 2>/dev/null; echo '--'; \
         git -c core.quotePath=false status --porcelain -- {} 2>/dev/null; echo '--'; git rev-list --count '@{{u}}..HEAD' 2>/dev/null || echo 0",
        shell_quote(&dir.display().to_string()),
        shell_quote(if sub.is_empty() { "." } else { sub })
    );
    let out = crate::git::exec_on(state, LOCAL_ID, &script, None, 20).await?;
    let parts: Vec<&str> = out.stdout.split("--\n").collect();
    st.sha = parts.first().map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    st.branch = parts.get(1).map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    st.changed = parts.get(2).map(|x| x.lines().filter(|l| l.len() > 3).map(|l| l[3..].to_string()).collect()).unwrap_or_default();
    st.ahead = parts.get(3).and_then(|x| x.trim().parse().ok()).unwrap_or(0);
    Ok(st)
}

/// Clones the repository if missing, else switches to the branch of the settings (when the
/// clone is on another one) and pulls (fast-forward only: local work is never touched).
pub async fn sync(state: &AppState) -> Result<RepoStatus> {
    let s = settings(state).await?;
    s.check()?;
    let dir = s.dir();
    let ssh = "export GIT_SSH_COMMAND=\"ssh -o BatchMode=yes\"";
    let (script, command) = if dir.join(".git").exists() {
        let d = shell_quote(&dir.display().to_string());
        let b = shell_quote(s.branch.trim());
        // The branch of the settings may have changed since the clone: fetch it and switch to
        // it (git refuses if local changes would be lost), then fast-forward.
        let c = format!(
            "cd {d} && if [ \"$(git rev-parse --abbrev-ref HEAD)\" != {b} ]; then git fetch origin {b} && {{ git switch {b} 2>/dev/null || git switch -c {b} --track origin/{b}; }}; fi && git pull --ff-only"
        );
        (format!("{ENV}; {ssh}; {c}"), c)
    } else {
        if dir.exists() && std::fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(false) {
            bail!("la cartella {} esiste e non è un repository git: scegline un'altra con l'ingranaggio di Procedure", dir.display());
        }
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("cartella {} non creata", parent.display()))?;
        }
        let c = format!("git clone --branch {} -- {} {}", shell_quote(s.branch.trim()), shell_quote(s.url.trim()), shell_quote(&dir.display().to_string()));
        (format!("{ENV}; {ssh}; {c}"), c)
    };
    let out = crate::git::exec_on(state, LOCAL_ID, &script, None, 300).await?;
    let mut st = status(state).await?;
    if out.exit_code != Some(0) {
        let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
        let low = text.to_lowercase();
        st.needs_terminal = ["could not read username", "could not read password", "terminal prompts disabled", "permission denied (publickey", "host key verification failed", "authentication failed", "passphrase"]
            .iter()
            .any(|k| low.contains(k));
        st.command = Some(command);
        st.error = Some(if text.is_empty() { "git non riuscito".into() } else { text });
    }
    Ok(st)
}

/// A procedure file of the repository, or why it can't be used.
pub struct RepoFile {
    pub id: String,
    /// Folder inside the procedures folder, with `/` (empty = at the top).
    pub folder: String,
    pub path: PathBuf,
    pub text: String,
    pub parsed: Result<Procedure>,
}

/// The `.toml` files under `root`, in sub-folders too (hidden folders skipped): (folder, path).
fn walk(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(String::new(), root.to_path_buf())];
    while let Some((rel, dir)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push((if rel.is_empty() { name } else { format!("{rel}/{name}") }, path));
            } else if path.extension().and_then(|x| x.to_str()) == Some("toml") {
                out.push((rel.clone(), path));
            }
        }
    }
    out
}

pub async fn list(state: &AppState) -> Result<Vec<RepoFile>> {
    let root = settings(state).await?.folder();
    let mut out: Vec<RepoFile> = walk(&root)
        .into_iter()
        .map(|(folder, path)| {
            let id = path.file_stem().and_then(|x| x.to_str()).unwrap_or_default().to_string();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let parsed = format::parse(&text).and_then(|p| {
                if p.id != id {
                    bail!("l'id «{}» non corrisponde al nome del file ({id}.toml)", p.id);
                }
                Ok(p)
            });
            RepoFile { id, folder, path, text, parsed }
        })
        .collect();
    // The id is the procedure's name everywhere (history, Claude Code): unique in the whole tree.
    let mut seen: std::collections::HashMap<String, Vec<String>> = Default::default();
    for f in &out {
        seen.entry(f.id.clone()).or_default().push(if f.folder.is_empty() { "(radice)".into() } else { f.folder.clone() });
    }
    for f in &mut out {
        if let Some(where_) = seen.get(&f.id).filter(|w| w.len() > 1) {
            f.parsed = Err(anyhow::anyhow!("id «{}» usato in più cartelle: {}", f.id, where_.join(", ")));
        }
    }
    out.sort_by(|a, b| (a.folder.as_str(), a.id.as_str()).cmp(&(b.folder.as_str(), b.id.as_str())));
    Ok(out)
}

/// A folder inside the procedures folder: lowercase letters, digits, `-` and `_`, levels with `/`.
pub fn check_folder(folder: &str) -> Result<String> {
    let f = folder.trim().trim_matches('/');
    if f.is_empty() {
        return Ok(String::new());
    }
    for seg in f.split('/') {
        if seg.is_empty() || seg.len() > 60 || !seg.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') || seg.starts_with('-') {
            bail!("cartella «{f}» non valida: minuscole, cifre, - e _, livelli separati da /");
        }
    }
    Ok(f.to_string())
}

fn file_in(root: &Path, folder: &str, id: &str) -> Result<PathBuf> {
    if !format::valid_id(id) {
        bail!("id «{id}» non valido");
    }
    let dir = if folder.is_empty() { root.to_path_buf() } else { root.join(folder) };
    Ok(dir.join(format!("{id}.toml")))
}

/// The file of procedure `id`, wherever it is in the tree.
async fn path_of(state: &AppState, id: &str) -> Result<PathBuf> {
    if !format::valid_id(id) {
        bail!("id «{id}» non valido");
    }
    let root = settings(state).await?.folder();
    walk(&root).into_iter().map(|(_, p)| p).find(|p| p.file_stem().and_then(|x| x.to_str()) == Some(id)).with_context(|| format!("procedura {id} non trovata nel repository"))
}

pub async fn read(state: &AppState, id: &str) -> Result<String> {
    let f = path_of(state, id).await?;
    std::fs::read_to_string(&f).with_context(|| format!("procedura {id} non trovata nel repository"))
}

/// Writes a procedure into the clone (not committed: «Pubblica…» does that). A new file goes in
/// `folder`; an edited one stays where it is (renamed in place when its id changes).
pub async fn write(state: &AppState, text: &str, replaces: Option<&str>, folder: Option<&str>) -> Result<Procedure> {
    let s = settings(state).await?;
    if !s.dir().join(".git").exists() {
        bail!("il repository delle procedure non è ancora scaricato: «Aggiorna» nella lista");
    }
    let p = format::parse(text)?;
    let root = s.folder();
    let old = match replaces {
        Some(r) => path_of(state, r).await.ok(),
        None => None,
    };
    let target = match &old {
        Some(o) => o.with_file_name(format!("{}.toml", p.id)),
        None => file_in(&root, &check_folder(folder.unwrap_or(""))?, &p.id)?,
    };
    if replaces != Some(p.id.as_str()) && path_of(state, &p.id).await.is_ok() {
        bail!("esiste già una procedura «{}» nel repository", p.id);
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&target, text)?;
    if let Some(o) = old.filter(|o| *o != target) {
        let _ = std::fs::remove_file(o);
    }
    Ok(p)
}

pub async fn delete(state: &AppState, id: &str) -> Result<()> {
    let f = path_of(state, id).await?;
    std::fs::remove_file(&f).with_context(|| format!("{} non eliminato", f.display()))?;
    prune_empty(&settings(state).await?.folder(), f.parent());
    Ok(())
}

/// Moves procedure `id` into `folder` (created if missing): `git mv` when git tracks the file, so
/// that the commit shows a rename; folders left empty go.
pub async fn move_to(state: &AppState, id: &str, folder: &str) -> Result<String> {
    let s = settings(state).await?;
    let folder = check_folder(folder)?;
    let root = s.folder();
    let from = path_of(state, id).await?;
    let to = file_in(&root, &folder, id)?;
    if from == to {
        return Ok(folder);
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let dir = s.dir();
    let rel = |p: &Path| p.strip_prefix(&dir).map(|r| r.display().to_string()).unwrap_or_else(|_| p.display().to_string());
    let script = format!(
        "{ENV}; cd {} || exit 3; if git ls-files --error-unmatch -- {f} >/dev/null 2>&1; then git mv -- {f} {t}; else mv -- {f} {t}; fi",
        shell_quote(&dir.display().to_string()),
        f = shell_quote(&rel(&from)),
        t = shell_quote(&rel(&to)),
    );
    let out = crate::git::exec_on(state, LOCAL_ID, &script, None, 30).await?;
    if out.exit_code != Some(0) {
        bail!("spostamento non riuscito: {}", format!("{}{}", out.stdout, out.stderr).trim());
    }
    prune_empty(&root, from.parent());
    Ok(folder)
}

/// Removes the empty folders from `dir` up to `root` (excluded).
fn prune_empty(root: &Path, mut dir: Option<&Path>) {
    while let Some(d) = dir {
        if d == root || !d.starts_with(root) || std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_of_a_clone() {
        let dir = std::env::temp_dir().join(format!("skipper-origin-{}", uuid::Uuid::new_v4().simple()));
        assert_eq!(origin_url(&dir), None);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let config = "[core]\n\turl = no\n[remote \"upstream\"]\n\turl = git@example.com:a/up.git\n[remote \"origin\"]\n\turl = git@example.com:team/procedure.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";
        std::fs::write(dir.join(".git").join("config"), config).unwrap();
        assert_eq!(origin_url(&dir).as_deref(), Some("git@example.com:team/procedure.git"));
        std::fs::write(dir.join(".git").join("config"), "[remote \"upstream\"]\n\turl = x\n").unwrap();
        assert_eq!(origin_url(&dir), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
