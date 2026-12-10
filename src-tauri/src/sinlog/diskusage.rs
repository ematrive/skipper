//! «Spazio su disco»: what fills a disk (the folders of a path, largest first, one level at a time,
//! and the large files in it) and the well-known things that can be freed (Docker build cache,
//! journal, apt cache, old logs and kernels…, or Cargo `target/` and caches on this Mac).
//!
//! Everything here only reads: the cleanup commands are returned to the UI, which types them
//! into a terminal (the user presses Enter) or hands them to an agent. Skipper never runs them.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use serde::Serialize;

use crate::drivers::dump::sh_quote;

/// Folders listed per scan (the rest is counted in `more`).
const MAX_ENTRIES: usize = 200;
/// `du` stops after this many seconds (partial result).
const SCAN_SECS: u32 = 120;
/// Candidates smaller than this are not worth showing.
const MIN_CANDIDATE: u64 = 50 * 1024 * 1024;
/// node_modules shown on this Mac: the largest ones, and only if big (they are needed to work).
const MAX_NODE: usize = 8;
const MIN_NODE: u64 = 150 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub path: String,
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DirScan {
    pub path: String,
    /// The whole folder (on its filesystem only: other mounts below it are not counted).
    pub total: u64,
    /// Sub-folders, largest first (at most `MAX_ENTRIES`).
    pub entries: Vec<DirEntry>,
    /// Sub-folders not listed.
    pub more: usize,
    /// Files directly in the folder (total minus the sub-folders).
    pub here: u64,
    /// Files of 100 MB or more directly in the folder, largest first.
    pub files: Vec<DirEntry>,
    /// Folders `du` could not read (no permission): their size is missing.
    pub denied: Vec<String>,
    /// `du` was stopped by the time limit: sizes are lower than the real ones.
    pub partial: bool,
    pub sudo: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub label: String,
    /// Estimated space freed.
    pub bytes: u64,
    /// What to run, typed into a terminal (never run by Skipper).
    pub command: String,
    /// `sicuro` (regenerated on its own) or `attenzione` (check first).
    pub risk: String,
    pub note: String,
    /// The folder measured, with symlinks resolved ("" = no folder: shown only for the whole disk).
    pub path: String,
}

impl Candidate {
    fn at(mut self, path: &str) -> Self {
        self.path = path.to_string();
        self
    }
}

/// Rejects paths `du` should not get (relative, options, line breaks).
pub fn check_path(path: &str) -> Result<String> {
    let p = path.trim();
    if !p.starts_with('/') || p.contains('\n') || p.contains('\0') {
        bail!("percorso non valido: serve un percorso assoluto");
    }
    let p = if p.len() > 1 { p.trim_end_matches('/') } else { p };
    Ok(if p.is_empty() { "/".into() } else { p.to_string() })
}

/// Script for one folder: `du` one level deep (on its filesystem, low priority, time limit),
/// then the large files. Works with GNU (servers) and BSD (macOS) tools.
pub fn scan_script(path: &str) -> String {
    format!(
        r#"export LC_ALL=C
{LIMIT_FN}
P={p}
N="nice -n 19"; command -v ionice >/dev/null 2>&1 && N="$N ionice -c3"
cd / 2>/dev/null
echo @@du
limit {SCAN_SECS} $N du -x -k -d 1 -- "$P" 2>&1
rc=$?
echo @@rc
echo $rc
echo @@files
limit 30 find "$P" -xdev -maxdepth 1 -type f -size +100M -exec sh -c 'for f; do s=$(stat -c %s "$f" 2>/dev/null || stat -f %z "$f" 2>/dev/null); printf "%s\t%s\n" "$s" "$f"; done' _ {{}} + 2>/dev/null
echo @@end
"#,
        p = sh_quote(path)
    )
}

/// `limit SECS cmd…`: runs `cmd` and stops it (TERM, exit 143) after SECS seconds. Portable:
/// macOS has no `timeout`. The watchdog's output goes to /dev/null so that it does not keep the
/// SSH channel (or the local pipe) open after the command ends.
const LIMIT_FN: &str = r#"limit() { s=$1; shift; "$@" & p=$!; (sleep "$s" && kill "$p") >/dev/null 2>&1 & w=$!; wait "$p"; r=$?; kill "$w" 2>/dev/null; return $r; }"#;

/// The folder `du` could not read, from its error line (GNU: `du: cannot read directory '/root':
/// Permission denied`; BSD: `du: /private/var/db: Permission denied`).
fn denied_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("du: ")?;
    if !rest.contains("Permission denied") && !rest.contains("Operation not permitted") {
        return None;
    }
    if let (Some(a), Some(b)) = (rest.find(['\'', '‘']), rest.rfind(['\'', '’'])) {
        let a = a + rest[a..].chars().next()?.len_utf8();
        if b > a {
            return Some(rest[a..b].to_string());
        }
    }
    rest.rsplit_once(": ").map(|(p, _)| p.to_string())
}

/// The last two parts of a path (`connector/src-tauri`): enough to recognise a project.
fn short(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

fn name_of(path: &str) -> String {
    path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/").to_string()
}

pub fn parse_scan(path: &str, out: &str) -> Result<DirScan> {
    let s = super::host::sections(out);
    if !s.contains_key("end") {
        bail!("risposta incompleta: {}", out.lines().rev().take(3).collect::<Vec<_>>().join(" · "));
    }
    let mut scan = DirScan { path: path.to_string(), ..Default::default() };
    let mut children = Vec::new();
    for line in s.get("du").into_iter().flatten() {
        if let Some(d) = denied_path(line) {
            scan.denied.push(d);
            continue;
        }
        let Some((kb, p)) = line.split_once('\t') else { continue };
        let Ok(kb) = kb.trim().parse::<u64>() else { continue };
        let p = p.trim_end();
        let bytes = kb * 1024;
        if p == path || (path != "/" && p.trim_end_matches('/') == path) || (path == "/" && p == "/") {
            scan.total = bytes;
        } else {
            children.push(DirEntry { path: p.to_string(), name: name_of(p), bytes });
        }
    }
    let rc = s.get("rc").and_then(|l| l.first()).map(|l| l.trim().to_string()).unwrap_or_default();
    scan.partial = rc == "143" || rc == "124" || rc == "137";
    if scan.total == 0 {
        scan.total = children.iter().map(|c| c.bytes).sum();
    }
    scan.here = scan.total.saturating_sub(children.iter().map(|c| c.bytes).sum());
    children.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    scan.more = children.len().saturating_sub(MAX_ENTRIES);
    children.truncate(MAX_ENTRIES);
    scan.entries = children;
    for line in s.get("files").into_iter().flatten() {
        let Some((n, p)) = line.split_once('\t') else { continue };
        let Ok(bytes) = n.trim().parse::<u64>() else { continue };
        scan.files.push(DirEntry { path: p.to_string(), name: name_of(p), bytes });
    }
    scan.files.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    scan.files.truncate(50);
    scan.denied.sort();
    scan.denied.dedup();
    Ok(scan)
}

// ---------- candidates ----------

/// Needs `LIMIT_FN` (no `timeout` on macOS).
const DOCKER_SECTION: &str = "echo @@docker; command -v docker >/dev/null 2>&1 && limit 20 docker system df --format '{{json .}}' 2>/dev/null";

/// `real DIR`: the folder with symlinks resolved (`/lib` → `/usr/lib`, `/var` → `/private/var`);
/// as given when it cannot be entered (/var/lib/docker without sudo).
const REAL_FN: &str = r#"real() { (cd -P -- "$1" 2>/dev/null && pwd -P) || printf '%s\n' "$1"; }"#;

/// `projects BASE`: Cargo `target/` and `node_modules/` of the projects under BASE (kind, KiB, folder).
const PROJECTS_FN: &str = r#"projects() { limit 45 $N find "$1" -xdev -mindepth 1 -maxdepth 5 \( -name Library -o -name .Trash -o -name .git -o -name .cache -o -name .cargo -o -name .rustup -o -name .npm -o -name .local \) -prune -o -type d \( -name target -o -name node_modules \) -prune -print 2>/dev/null | while IFS= read -r d; do case "$d" in */node_modules/*) continue;; esac; p=${d%/*}; if [ "${d##*/}" = target ]; then [ -f "$p/Cargo.toml" ] || continue; k=cargo; else [ -f "$p/package.json" ] || continue; k=node; fi; printf '%s\t%s\t%s\n' "$k" "$(du -sk "$d" 2>/dev/null | cut -f1)" "$d"; done; }"#;

/// The open folder (`@@base`, resolved) and what is in it: projects and, outside /var/log, old
/// rotated logs (`old KiB`) and logs over 500 MB (`big KiB file`). Nothing without a folder.
fn scope_sections(scope: Option<&str>, home_at_root: bool) -> String {
    let p = scope.and_then(|p| check_path(p).ok()).map(|p| sh_quote(&p)).unwrap_or_else(|| "''".into());
    let fallback = if home_at_root { r#"[ -z "$B" ] && B=$(real "$HOME")"# } else { ":" };
    format!(
        r#"N="nice -n 19"; command -v ionice >/dev/null 2>&1 && N="$N ionice -c3"
{PROJECTS_FN}
S={p}
B=""; [ -n "$S" ] && B=$(real "$S")
echo @@base; echo "$B"
{fallback}
echo @@projects; [ -n "$B" ] && [ "$B" != / ] && projects "$B"
echo @@logs; if [ -n "$S" ] && [ -n "$B" ] && [ "$B" != / ]; then case "$B" in /var/log|/var/log/*|/private/var/log|/private/var/log/*) ;; *) printf 'old\t%s\n' "$(limit 30 $N find "$B" -xdev -maxdepth 6 -type f \( -name '*.log.[0-9]*' -o -name '*.log-[0-9]*' \) -mtime +7 -exec du -k {{}} + 2>/dev/null | awk '{{s+=$1}} END{{print s+0}}')"; limit 30 $N find "$B" -xdev -maxdepth 6 -type f -name '*.log' -size +500M -exec du -k {{}} + 2>/dev/null | head -n 10 | while IFS="$(printf '\t')" read -r k f; do printf 'big\t%s\t%s\n' "$k" "$f"; done;; esac; fi"#
    )
}

/// Fixed folders of a server's candidates, resolved (`@@real`: folder, real folder).
const SERVER_DIRS: &[&str] = &["/var/log/journal", "/var/cache/apt/archives", "/var/log", "/lib/modules", "/var/crash"];

/// Read-only measures of a Linux server (sizes in KiB unless said otherwise). With `scope` (a
/// folder that is not the root of its disk) the candidates are those of that folder.
pub fn server_candidates_script(app_paths: &[String], scope: Option<&str>) -> String {
    let apps = app_paths.iter().filter_map(|p| check_path(p).ok()).map(|p| sh_quote(&format!("{p}/storage/logs"))).collect::<Vec<_>>().join(" ");
    let dirs = SERVER_DIRS.join(" ");
    let scoped = scope_sections(scope, false);
    format!(
        r#"export LC_ALL=C
{LIMIT_FN}
{REAL_FN}
{DOCKER_SECTION}
echo @@dockerroot; command -v docker >/dev/null 2>&1 && d=$(limit 10 docker info -f '{{{{.DockerRootDir}}}}' 2>/dev/null) && [ -n "$d" ] && real "$d"
echo @@real; for d in {dirs} {apps}; do r=$(real "$d") && printf '%s\t%s\n' "$d" "$r"; done
{scoped}
echo @@journal; journalctl --disk-usage 2>/dev/null
echo @@apt; [ -d /var/cache/apt/archives ] && du -sk /var/cache/apt/archives 2>/dev/null | cut -f1
echo @@oldlogs; find /var/log -xdev -type f \( -name '*.gz' -o -name '*.[0-9]' -o -name '*.old' \) -mtime +7 -exec du -k {{}} + 2>/dev/null | awk '{{s+=$1}} END{{print s+0}}'
echo @@kernel; uname -r
echo @@modules; for d in /lib/modules/*; do [ -d "$d" ] && printf '%s\t%s\n' "${{d##*/}}" "$(du -sk "$d" 2>/dev/null | cut -f1)"; done
echo @@crash; du -sk /var/crash /var/lib/systemd/coredump 2>/dev/null | awk '{{s+=$1}} END{{print s+0}}'
echo @@laravel; for d in {apps}; do [ -d "$d" ] || continue; old=$(find "$d" -maxdepth 1 -type f -name '*.log' -mtime +30 -exec du -k {{}} + 2>/dev/null | awk '{{s+=$1}} END{{print s+0}}'); big=$(find "$d" -maxdepth 1 -type f -name 'laravel.log' -size +500M -exec du -k {{}} + 2>/dev/null | awk '{{s+=$1}} END{{print s+0}}'); printf '%s\t%s\t%s\n' "$d" "$old" "$big"; done
echo @@end
"#
    )
}

/// Read-only measures of this Mac (works on Linux too, for development). Without `scope` the
/// projects are looked for in the home folder; with it, in that folder.
pub fn local_candidates_script(scope: Option<&str>) -> String {
    let scoped = scope_sections(scope, true);
    format!(
        r#"export LC_ALL=C
{LIMIT_FN}
{REAL_FN}
{DOCKER_SECTION}
echo @@dockerroot; command -v docker >/dev/null 2>&1 && for d in "$HOME/Library/Containers/com.docker.docker" "$HOME/.orbstack" "$HOME/.colima"; do [ -d "$d" ] && real "$d" && break; done
{scoped}
echo @@paths; for e in "jetbrains|$HOME/Library/Caches/JetBrains" "jetbrains|$HOME/.cache/JetBrains" "npm|$HOME/.npm/_cacache" "pnpm|$HOME/Library/pnpm/store" "pnpm|$HOME/.local/share/pnpm/store" "derived|$HOME/Library/Developer/Xcode/DerivedData" "trash|$HOME/.Trash" "trash|$HOME/.local/share/Trash" "cargoreg|$HOME/.cargo/registry/src"; do k=${{e%%|*}}; d=${{e#*|}}; [ -d "$d" ] && printf '%s\t%s\t%s\n' "$k" "$(du -sk "$d" 2>/dev/null | cut -f1)" "$(real "$d")"; done
echo @@brew; command -v brew >/dev/null 2>&1 && c=$(brew --cache 2>/dev/null) && [ -d "$c" ] && printf '%s\t%s\n' "$(du -sk "$c" 2>/dev/null | cut -f1)" "$(real "$c")"
echo @@playwright; for b in "$HOME/Library/Caches/ms-playwright" "$HOME/.cache/ms-playwright"; do [ -d "$b" ] || continue; b=$(real "$b"); for d in "$b"/*-[0-9]*; do [ -d "$d" ] && printf '%s\t%s\n' "$(du -sk "$d" 2>/dev/null | cut -f1)" "$d"; done; done
echo @@end
"#
    )
}

fn kib(s: &str) -> u64 {
    s.trim().parse::<u64>().unwrap_or(0) * 1024
}

/// `1.2G`, `512.0M`, `30.5K` (journalctl, powers of 1024).
fn human_1024(s: &str) -> u64 {
    let s = s.trim();
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let Ok(n) = s[..i].parse::<f64>() else { return 0 };
    let m = match s[i..].chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('K') => 1024f64,
        Some('M') => 1024f64.powi(2),
        Some('G') => 1024f64.powi(3),
        Some('T') => 1024f64.powi(4),
        _ => 1.0,
    };
    (n * m) as u64
}

fn cand(id: &str, label: &str, bytes: u64, command: &str, safe: bool, note: &str) -> Candidate {
    Candidate { id: id.into(), label: label.into(), bytes, command: command.into(), risk: if safe { "sicuro" } else { "attenzione" }.into(), note: note.into(), path: String::new() }
}

/// Docker's space, at `root` (its data folder; "" when not known: only for the whole disk).
fn docker_candidates(lines: &[String], root: &str, out: &mut Vec<Candidate>) {
    let from = out.len();
    for l in lines {
        let Ok(v) = serde_json::from_str::<HashMap<String, serde_json::Value>>(l) else { continue };
        let g = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let reclaim = g("Reclaimable");
        let bytes = super::docker::parse_size(reclaim.split_whitespace().next().unwrap_or(""));
        match g("Type").as_str() {
            "Build Cache" => out.push(cand("docker-build", "Cache di build Docker", bytes, "docker builder prune -f", true, "Strati intermedi delle build: si ricreano alla prossima build, che sarà più lenta.")),
            "Images" => out.push(cand("docker-images", "Immagini Docker non usate da nessun container", bytes, "docker image prune -a", false, "Toglie anche le immagini tenute per tornare a una versione precedente: andranno riscaricate. Solo le orfane (senza nome): docker image prune.")),
            "Containers" => out.push(cand("docker-containers", "Container Docker fermi", bytes, "docker container ls -a -f status=exited", false, "Il comando li elenca soltanto: controlla che nessuno serva (ambienti di test, container da riavviare) prima di toglierli con docker container prune.")),
            "Local Volumes" => out.push(cand("docker-volumes", "Volumi Docker non collegati a container", bytes, "docker volume ls -f dangling=true", false, "I volumi contengono dati (database, upload): il comando li elenca soltanto. Toglili uno per uno solo se sei sicuro.")),
            _ => {}
        }
    }
    for c in &mut out[from..] {
        c.path = root.to_string();
    }
}

/// The first non-empty line of a section.
fn first(s: &HashMap<String, Vec<String>>, k: &str) -> String {
    s.get(k).and_then(|l| l.iter().find(|x| !x.trim().is_empty())).map(|x| x.trim().to_string()).unwrap_or_default()
}

/// macOS: the user's files are reached both as /Users/… and /System/Volumes/Data/Users/… (a
/// firmlink, not a symlink: `pwd -P` keeps whichever was used). Compared without the prefix.
fn same_volume(p: &str) -> &str {
    match p.strip_prefix("/System/Volumes/Data") {
        Some(r) if r.starts_with('/') => r,
        Some("") => "/",
        _ => p,
    }
}

/// A candidate belongs to the open folder `base` when its folder is inside it or contains it
/// (open /var/log/nginx: the rotated logs of /var/log are still shown).
fn in_scope(path: &str, base: &str) -> bool {
    let (p, b) = (same_volume(path.trim_end_matches('/')), same_volume(base.trim_end_matches('/')));
    if p.is_empty() {
        return false;
    }
    if b.is_empty() || b == "/" {
        return true;
    }
    p == b || p.starts_with(&format!("{b}/")) || b.starts_with(&format!("{p}/")) || p == "/"
}

/// Cargo `target/` and `node_modules/` found by `projects` (`@@projects`), largest first.
fn project_candidates(s: &HashMap<String, Vec<String>>, base: &str, server: bool, c: &mut Vec<Candidate>) {
    let mut node = 0;
    let mut projects: Vec<(&str, &str, u64)> = s
        .get("projects")
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(3, '\t').collect();
            (f.len() == 3).then(|| (f[0], f[2], kib(f[1])))
        })
        // Not in hidden folders (below the folder searched): there node_modules are installed tools (~/.config/opencode…), not projects.
        .filter(|(_, d, _)| !d.strip_prefix(base).filter(|_| !base.is_empty()).unwrap_or(d).split('/').any(|p| p.starts_with('.')))
        .collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.2));
    for (kind, dir, bytes) in projects {
        if kind == "node" {
            node += 1;
            if node > MAX_NODE || bytes < MIN_NODE {
                continue;
            }
        }
        let project = dir.rsplit_once('/').map(|(p, _)| p).unwrap_or(dir);
        if kind == "cargo" {
            c.push(cand(&format!("cargo:{dir}"), &format!("Compilazioni Rust di {}", short(project)), bytes, &format!("cd {} && cargo clean", sh_quote(project)), true, "Cartella target/ di Cargo: la prossima build ricompila tutto da capo.").at(dir));
        } else {
            let note = if server {
                "Su un server può servire all'app in esecuzione (Node): toglilo solo se è di una build o di un progetto non più usato. Si rigenera con npm/pnpm install."
            } else {
                "Si rigenera con npm/pnpm install: toglilo solo dai progetti che non usi da un po'."
            };
            c.push(cand(&format!("node:{dir}"), &format!("node_modules di {}", short(project)), bytes, &format!("rm -rf {}", sh_quote(dir)), false, note).at(dir));
        }
    }
}

/// Old rotated logs and logs over 500 MB in the open folder (`@@logs`), except `skip` (Laravel's, already listed).
fn log_candidates(s: &HashMap<String, Vec<String>>, base: &str, skip: &[String], c: &mut Vec<Candidate>) {
    for l in s.get("logs").into_iter().flatten() {
        let f: Vec<&str> = l.splitn(3, '\t').collect();
        match f.as_slice() {
            ["old", k] => c.push(
                cand(
                    &format!("logs-old:{base}"),
                    &format!("Log ruotati più vecchi di 7 giorni in {base}"),
                    kib(k),
                    &format!("find {} -xdev -maxdepth 6 -type f \\( -name '*.log.[0-9]*' -o -name '*.log-[0-9]*' \\) -mtime +7 -delete", sh_quote(base)),
                    false,
                    "File come app.log.1, app.log.2.gz, app.log-20250101: si perdono i log storici, tienili se servono per un'indagine.",
                )
                .at(base),
            ),
            ["big", k, file] if !skip.iter().any(|d| file.starts_with(&format!("{d}/"))) => c.push(
                cand(&format!("log-big:{file}"), &format!("{} oltre 500 MB", short(file)), kib(k), &format!("truncate -s 0 {}", sh_quote(file)), false, "Svuota il file (chi lo scrive continua a scriverci): prima guarda se servono le righe vecchie, o se manca la rotazione dei log.")
                    .at(file),
            ),
            _ => {}
        }
    }
}

/// The kernels `apt autoremove` would remove: all but the running one and the newest other.
fn old_kernels(running: &str, modules: &[String]) -> (Vec<String>, u64) {
    let mut others: Vec<(String, u64)> = modules
        .iter()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(v, _)| *v != running)
        .map(|(v, k)| (v.to_string(), kib(k)))
        .collect();
    others.sort_by(|a, b| version_cmp(&a.0, &b.0));
    others.pop(); // the newest other one is kept as a fallback
    let bytes = others.iter().map(|o| o.1).sum();
    (others.into_iter().map(|o| o.0).collect(), bytes)
}

/// Compares versions number by number (`5.15.0-91` < `5.15.0-101`).
pub(crate) fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let nums = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    nums(a).cmp(&nums(b))
}

pub fn parse_server_candidates(out: &str) -> Result<Vec<Candidate>> {
    let s = super::host::sections(out);
    if !s.contains_key("end") {
        bail!("risposta incompleta dal server");
    }
    let one = |k: &str| s.get(k).and_then(|l| l.iter().find(|x| !x.trim().is_empty())).cloned().unwrap_or_default();
    let real: HashMap<&str, &str> = s.get("real").into_iter().flatten().filter_map(|l| l.split_once('\t')).collect();
    let at = |p: &str| real.get(p).copied().unwrap_or(p).to_string();
    let base = first(&s, "base");
    let mut c = Vec::new();
    docker_candidates(s.get("docker").map(Vec::as_slice).unwrap_or_default(), &first(&s, "dockerroot"), &mut c);
    let journal = one("journal");
    if let Some(i) = journal.find("take up ") {
        let bytes = human_1024(journal[i + 8..].split_whitespace().next().unwrap_or(""));
        c.push(cand("journal", "Journal di systemd", bytes.saturating_sub(500 * 1024 * 1024), "sudo journalctl --vacuum-size=500M", true, "Tiene gli ultimi 500 MB di log di sistema. Senza sudo si vede solo una parte: la stima può essere più bassa del vero.").at(&at("/var/log/journal")));
    }
    c.push(cand("apt", "Cache dei pacchetti apt", kib(&one("apt")), "sudo apt-get clean", true, "Pacchetti .deb già installati: si riscaricano solo se servono.").at(&at("/var/cache/apt/archives")));
    c.push(cand("oldlogs", "Log ruotati più vecchi di 7 giorni in /var/log", kib(&one("oldlogs")), "sudo find /var/log -xdev -type f \\( -name '*.gz' -o -name '*.[0-9]' -o -name '*.old' \\) -mtime +7 -delete", false, "Si perdono i log storici: tienili se servono per un'indagine o per obblighi di conservazione.").at(&at("/var/log")));
    let (kernels, kbytes) = old_kernels(one("kernel").trim(), s.get("modules").map(Vec::as_slice).unwrap_or_default());
    if !kernels.is_empty() {
        c.push(cand("kernels", &format!("Kernel vecchi ({})", kernels.join(", ")), kbytes, "sudo apt-get autoremove --purge", false, "Tiene il kernel in uso e il precedente. Controlla l'elenco che apt propone prima di confermare: può togliere anche altri pacchetti non più richiesti.").at(&at("/lib/modules")));
    }
    c.push(cand("crash", "Core dump e crash report", kib(&one("crash")), "sudo rm -rf /var/crash/* /var/lib/systemd/coredump/*", false, "Servono solo per capire perché un programma è andato in crash.").at(&at("/var/crash")));
    let mut laravel = Vec::new();
    for l in s.get("laravel").into_iter().flatten() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 3 {
            continue;
        }
        let dir = f[0];
        let real_dir = at(dir);
        c.push(cand(&format!("laravel-old:{dir}"), &format!("Log Laravel più vecchi di 30 giorni in {dir}"), kib(f[1]), &format!("find {} -maxdepth 1 -type f -name '*.log' -mtime +30 -delete", sh_quote(dir)), false, "Server di produzione: tienili se servono per un'indagine aperta.").at(&real_dir));
        c.push(cand(&format!("laravel-big:{dir}"), &format!("laravel.log oltre 500 MB in {dir}"), kib(f[2]), &format!("truncate -s 0 {}", sh_quote(&format!("{dir}/laravel.log"))), false, "Svuota il file in uso (l'app continua a scriverci). Meglio passare al canale «daily» di Laravel, che ruota i log da solo.").at(&format!("{real_dir}/laravel.log")));
        laravel.push(real_dir);
    }
    project_candidates(&s, &base, true, &mut c);
    log_candidates(&s, &base, &laravel, &mut c);
    finish(c, &base)
}

pub fn parse_local_candidates(out: &str) -> Result<Vec<Candidate>> {
    let s = super::host::sections(out);
    if !s.contains_key("end") {
        bail!("risposta incompleta");
    }
    let base = first(&s, "base");
    let mut c = Vec::new();
    docker_candidates(s.get("docker").map(Vec::as_slice).unwrap_or_default(), &first(&s, "dockerroot"), &mut c);
    project_candidates(&s, &base, false, &mut c);
    log_candidates(&s, &base, &[], &mut c);
    for l in s.get("paths").into_iter().flatten() {
        let f: Vec<&str> = l.splitn(3, '\t').collect();
        if f.len() < 3 {
            continue;
        }
        let (dir, bytes) = (f[2], kib(f[1]));
        let q = sh_quote(dir);
        let from = c.len();
        match f[0] {
            "jetbrains" => c.push(cand(&format!("jetbrains:{dir}"), "Cache degli IDE JetBrains", bytes, &format!("rm -rf {q}/*"), false, "Chiudi prima PhpStorm/PyCharm: alla riapertura reindicizzano i progetti. Impostazioni e plugin restano.")),
            "npm" => c.push(cand("npm", "Cache di npm", bytes, "npm cache clean --force", true, "I pacchetti si riscaricano quando servono.")),
            "pnpm" => c.push(cand(&format!("pnpm:{dir}"), "Archivio di pnpm (stima massima)", bytes, "pnpm store prune", true, "La dimensione è quella dell'intero archivio: toglie solo i pacchetti che nessun progetto usa più, quindi libera di meno.")),
            "derived" => c.push(cand("derived", "DerivedData di Xcode", bytes, &format!("rm -rf {q}/*"), true, "Compilazioni di Xcode: si rifanno alla prossima build.")),
            "trash" => c.push(cand(&format!("trash:{dir}"), "Cestino", bytes, &format!("rm -rf {q}/*"), false, "Svuota il cestino: i file non si recuperano più.")),
            "cargoreg" => c.push(cand("cargoreg", "Sorgenti scaricati dei crate Rust", bytes, &format!("rm -rf {q}"), true, "Solo i sorgenti estratti: Cargo li ricrea dagli archivi (in registry/cache) quando servono.")),
            _ => {}
        }
        for x in &mut c[from..] {
            x.path = dir.to_string();
        }
    }
    let brew = first(&s, "brew");
    let (bk, bdir) = brew.split_once('\t').unwrap_or((&brew, ""));
    c.push(cand("brew", "Download di Homebrew", kib(bk), "brew cleanup --prune=all", true, "Pacchetti scaricati e versioni vecchie.").at(bdir));
    // Playwright: every browser in every version; all but the newest of each are left behind by updates.
    let mut newest: HashMap<String, (Vec<u64>, String)> = HashMap::new();
    let mut all = Vec::new();
    for l in s.get("playwright").into_iter().flatten() {
        let Some((k, dir)) = l.split_once('\t') else { continue };
        let name = name_of(dir);
        let Some((browser, ver)) = name.rsplit_once('-') else { continue };
        let v: Vec<u64> = ver.split('.').filter_map(|x| x.parse().ok()).collect();
        all.push((browser.to_string(), dir.to_string(), kib(k)));
        let e = newest.entry(browser.to_string()).or_insert_with(|| (v.clone(), dir.to_string()));
        if v > e.0 {
            *e = (v, dir.to_string());
        }
    }
    let old: Vec<&(String, String, u64)> = all.iter().filter(|(b, d, _)| newest.get(b).is_some_and(|n| &n.1 != d)).collect();
    if !old.is_empty() {
        let cmd = format!("rm -rf {}", old.iter().map(|o| sh_quote(&o.1)).collect::<Vec<_>>().join(" "));
        let root = old[0].1.rsplit_once('/').map(|(p, _)| p).unwrap_or_default();
        c.push(cand("playwright", "Versioni vecchie dei browser di Playwright", old.iter().map(|o| o.2).sum(), &cmd, true, "Restano le versioni più recenti, quelle usate da Playwright aggiornato.").at(root));
    }
    finish(c, &base)
}

/// Large enough, of the open folder `base` ("" = the whole disk), largest first.
fn finish(mut c: Vec<Candidate>, base: &str) -> Result<Vec<Candidate>> {
    c.retain(|x| x.bytes >= MIN_CANDIDATE && (base.is_empty() || in_scope(&x.path, base)));
    c.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    Ok(c)
}

// ---------- running ----------

/// Runs a read-only script on this Mac, with the login PATH and a time limit.
pub async fn run_local(script: &str, secs: u64) -> Result<String> {
    let path = crate::localenv::login_path().await;
    let child = tokio::process::Command::new("/bin/sh")
        .args(["-c", script])
        .env("PATH", path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let pid = child.id();
    let out = match tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await {
        Ok(r) => r?,
        Err(_) => {
            // Its own process group: du/find started by the script stop with it.
            super::runner::kill_group(pid);
            bail!("nessuna risposta in {secs} s");
        }
    };
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(s)
}

pub async fn scan_local(path: &str) -> Result<DirScan> {
    let path = check_path(path)?;
    let t0 = Instant::now();
    let out = run_local(&scan_script(&path), SCAN_SECS as u64 + 30).await?;
    let mut scan = parse_scan(&path, &out)?;
    scan.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(scan)
}

pub async fn candidates_local(scope: Option<&str>) -> Result<Vec<Candidate>> {
    parse_local_candidates(&run_local(&local_candidates_script(scope), 180).await?)
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalDisks {
    pub home: String,
    pub disks: Vec<super::host::Disk>,
}

/// Disks of this Mac worth showing: real devices, not macOS's internal APFS volumes (VM,
/// Preboot, Update…): on APFS "/" is the sealed system, the user's files are on «Data».
pub fn local_disks_filter(disks: Vec<super::host::Disk>) -> Vec<super::host::Disk> {
    disks
        .into_iter()
        .filter(|d| d.filesystem.starts_with("/dev/") && (!d.mount.starts_with("/System/Volumes/") || d.mount == "/System/Volumes/Data") && !d.mount.starts_with("/boot"))
        .collect()
}

pub async fn local_disks() -> Result<LocalDisks> {
    let out = run_local("LC_ALL=C df -P -k", 15).await?;
    let lines: Vec<String> = out.lines().map(str::to_string).collect();
    Ok(LocalDisks { home: crate::localenv::home(), disks: local_disks_filter(super::host::parse_df(&lines)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(check_path("/var/lib/").unwrap(), "/var/lib");
        assert_eq!(check_path("/").unwrap(), "/");
        assert_eq!(check_path(" /srv ").unwrap(), "/srv");
        assert!(check_path("var").is_err());
        assert!(check_path("-rf").is_err());
        assert!(check_path("/a\nb").is_err());
        let s = scan_script("/srv/it's here");
        assert!(s.contains(r#"P='/srv/it'"'"'s here'"#), "{s}");
        assert!(s.contains("du -x -k -d 1 -- \"$P\""));
    }

    #[test]
    fn denied() {
        assert_eq!(denied_path("du: cannot read directory '/root': Permission denied").as_deref(), Some("/root"));
        assert_eq!(denied_path("du: cannot read directory ‘/var/lib/docker’: Permission denied").as_deref(), Some("/var/lib/docker"));
        assert_eq!(denied_path("du: /private/var/db/x: Permission denied").as_deref(), Some("/private/var/db/x"));
        assert_eq!(denied_path("du: /System/Volumes: Operation not permitted").as_deref(), Some("/System/Volumes"));
        assert_eq!(denied_path("du: fts_read: No such file"), None);
    }

    #[test]
    fn scan_gnu() {
        let out = "@@du\n4\t/var/tmp\ndu: cannot read directory '/var/lib/docker': Permission denied\n1048576\t/var/lib\n2048\t/var/log\n1050728\t/var\n@@rc\n1\n@@files\n209715200\t/var/big file.img\n@@end\n";
        let s = parse_scan("/var", out).unwrap();
        assert_eq!(s.total, 1050728 * 1024);
        assert_eq!(s.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["lib", "log", "tmp"]);
        assert_eq!(s.here, (1050728 - 1048576 - 2048 - 4) * 1024);
        assert_eq!(s.denied, ["/var/lib/docker"]);
        assert!(!s.partial);
        assert_eq!(s.files[0].name, "big file.img");
        assert_eq!(s.files[0].bytes, 209715200);
    }

    #[test]
    fn scan_root_and_timeout() {
        let out = "@@du\n10\t/boot\n30\t/usr\n50\t/\n@@rc\n124\n@@files\n@@end\n";
        let s = parse_scan("/", out).unwrap();
        assert_eq!(s.total, 50 * 1024);
        assert_eq!(s.entries.len(), 2);
        assert!(s.partial);
        assert!(parse_scan("/", "@@du\n@@rc\n143\n@@end\n").unwrap().partial);
        assert!(!parse_scan("/", "@@du\n@@rc\n0\n@@end\n").unwrap().partial);
        assert!(parse_scan("/", "@@du\n10\t/boot\n").is_err());
    }

    #[test]
    fn server() {
        let gb = 1024 * 1024;
        let out = format!(
            "@@docker\n{{\"Type\":\"Images\",\"Reclaimable\":\"13.16GB (35%)\"}}\n{{\"Type\":\"Build Cache\",\"Reclaimable\":\"9.979GB\"}}\n{{\"Type\":\"Local Volumes\",\"Reclaimable\":\"0B (0%)\"}}\n@@journal\nArchived and active journals take up 2.5G in the file system.\n@@apt\n{}\n@@oldlogs\n10\n@@kernel\n6.8.0-50-generic\n@@modules\n6.8.0-45-generic\t{gb}\n6.8.0-48-generic\t{gb}\n6.8.0-50-generic\t{gb}\n6.8.0-100-generic\t{gb}\n@@crash\n0\n@@laravel\n/srv/app/storage/logs\t{}\t0\n@@end\n",
            300 * 1024,
            2 * gb
        );
        let c = parse_server_candidates(&out).unwrap();
        let ids: Vec<&str> = c.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["docker-images", "docker-build", "journal", "kernels", "laravel-old:/srv/app/storage/logs", "apt"]);
        let k = c.iter().find(|x| x.id == "kernels").unwrap();
        // running 50, newest other 100 kept: 45 and 48 go.
        assert_eq!(k.label, "Kernel vecchi (6.8.0-45-generic, 6.8.0-48-generic)");
        assert_eq!(k.bytes, 2 * gb * 1024);
        // 2.5 GiB minus the 500 MiB kept.
        assert_eq!(c.iter().find(|x| x.id == "journal").unwrap().bytes, 2684354560 - 500 * gb);
        assert!(c.iter().all(|x| x.risk == "sicuro" || x.risk == "attenzione"));
    }

    #[test]
    fn local() {
        let out = "@@docker\n@@projects\ncargo\t73400320\t/home/u/projects/connector/src-tauri/target\nnode\t1024\t/home/u/p/x/node_modules\n@@paths\njetbrains\t14000000\t/home/u/.cache/JetBrains\n@@brew\n@@playwright\n700000\t/h/ms-playwright/chromium-1247\n800000\t/h/ms-playwright/chromium-1248\n100000\t/h/ms-playwright/ffmpeg-1011\n100000\t/h/ms-playwright/ffmpeg-1013\n@@end\n";
        let c = parse_local_candidates(out).unwrap();
        assert_eq!(c[0].id, "cargo:/home/u/projects/connector/src-tauri/target");
        assert_eq!(c[0].command, "cd '/home/u/projects/connector/src-tauri' && cargo clean");
        assert_eq!(c[0].label, "Compilazioni Rust di connector/src-tauri");
        assert!(c.iter().all(|x| x.id != "node:/home/u/p/x/node_modules"), "too small");
        let out = "@@projects\nnode\t9000000\t/home/u/.config/opencode/node_modules\nnode\t300000\t/home/u/p/a/node_modules\n@@end\n";
        let ids: Vec<String> = parse_local_candidates(out).unwrap().into_iter().map(|x| x.id).collect();
        assert_eq!(ids, ["node:/home/u/p/a/node_modules"]);
        let p = c.iter().find(|x| x.id == "playwright").unwrap();
        assert_eq!(p.bytes, 800000 * 1024);
        assert!(p.command.contains("chromium-1247") && p.command.contains("ffmpeg-1011") && !p.command.contains("1248"));
    }

    #[test]
    fn scope() {
        assert!(in_scope("/var/log", "/var/log/nginx"), "a folder above the open one");
        assert!(in_scope("/home/u/p/x/target", "/home/u/p"));
        assert!(!in_scope("/var/cache/apt/archives", "/home/u"));
        assert!(!in_scope("/home/u/pp", "/home/u/p"));
        assert!(!in_scope("", "/home/u"), "no folder: only for the whole disk");
        assert!(in_scope("/Users/u/.npm/_cacache", "/System/Volumes/Data/Users/u"), "macOS firmlink");
        assert!(in_scope("/System/Volumes/Data/Users/u/p/target", "/Users/u"));
        let s = server_candidates_script(&[], Some("/srv/it's"));
        assert!(s.contains(r#"S='/srv/it'"'"'s'"#), "{s}");
        assert!(s.contains("docker info -f '{{.DockerRootDir}}'"), "{s}");
        assert!(local_candidates_script(None).contains(r#"S=''"#));
    }

    #[test]
    fn server_scoped() {
        let gb = 1024 * 1024;
        let out = format!(
            "@@dockerroot\n/var/lib/docker\n@@real\n/var/log\t/var/log\n/lib/modules\t/usr/lib/modules\n/srv/app/storage/logs\t/srv/app/storage/logs\n@@base\n/usr/lib/modules\n@@projects\n@@logs\n@@docker\n{{\"Type\":\"Build Cache\",\"Reclaimable\":\"9.979GB\"}}\n@@journal\n@@apt\n{gb}\n@@oldlogs\n{gb}\n@@kernel\n6.8.0-50-generic\n@@modules\n6.8.0-45-generic\t{gb}\n6.8.0-48-generic\t{gb}\n6.8.0-50-generic\t{gb}\n@@crash\n0\n@@laravel\n@@end\n"
        );
        let ids: Vec<String> = parse_server_candidates(&out).unwrap().into_iter().map(|x| x.id).collect();
        assert_eq!(ids, ["kernels"], "only the kernels are in /usr/lib/modules (= /lib/modules)");
        let out = format!(
            "@@real\n/srv/app/storage/logs\t/srv/app/storage/logs\n@@base\n/srv/app\n@@projects\nnode\t{}\t/srv/app/node_modules\n@@logs\nold\t{gb}\nbig\t{gb}\t/srv/app/storage/logs/laravel.log\nbig\t{gb}\t/srv/app/var/worker.log\n@@apt\n{gb}\n@@laravel\n/srv/app/storage/logs\t{gb}\t{gb}\n@@end\n",
            300 * 1024
        );
        let c = parse_server_candidates(&out).unwrap();
        let mut ids: Vec<&str> = c.iter().map(|x| x.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["laravel-big:/srv/app/storage/logs", "laravel-old:/srv/app/storage/logs", "log-big:/srv/app/var/worker.log", "logs-old:/srv/app", "node:/srv/app/node_modules"]);
        assert!(c.iter().find(|x| x.id == "node:/srv/app/node_modules").unwrap().note.contains("server"));
    }

    #[test]
    fn local_scoped() {
        let out = "@@base\n/home/u/.config/tools\n@@projects\ncargo\t73400320\t/home/u/.config/tools/a/target\ncargo\t73400320\t/home/u/.config/tools/.b/target\n@@paths\njetbrains\t14000000\t/home/u/.cache/JetBrains\n@@brew\n90000\t/home/u/.cache/Homebrew\n@@end\n";
        let ids: Vec<String> = parse_local_candidates(out).unwrap().into_iter().map(|x| x.id).collect();
        assert_eq!(ids, ["cargo:/home/u/.config/tools/a/target"], "hidden only below the open folder; caches elsewhere left out");
    }

    #[test]
    fn mac_disks() {
        let d = |fs: &str, m: &str| super::super::host::Disk { filesystem: fs.into(), mount: m.into(), size: 1, ..Default::default() };
        let v = local_disks_filter(vec![d("/dev/disk3s1s1", "/"), d("devfs", "/dev"), d("/dev/disk3s6", "/System/Volumes/VM"), d("/dev/disk3s5", "/System/Volumes/Data"), d("/dev/disk5s1", "/Volumes/Backup")]);
        assert_eq!(v.iter().map(|x| x.mount.as_str()).collect::<Vec<_>>(), ["/", "/System/Volumes/Data", "/Volumes/Backup"]);
    }

    #[test]
    fn versions() {
        assert!(version_cmp("5.15.0-91-generic", "5.15.0-101-generic").is_lt());
        assert_eq!(human_1024("1.5G"), 1610612736);
    }
}
