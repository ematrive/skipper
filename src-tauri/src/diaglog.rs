//! Diagnostic logs (Impostazioni › Diagnostica): off by default. When on, besides stderr (as
//! always), every `log::` line of Skipper at `debug` and of the libraries at `warn` goes to
//! `skipper.log` in the app's log folder (macOS: ~/Library/Logs/<identifier>), so a colleague can
//! export it and send it. One spare file (`skipper.1.log`) when it passes 5 MB.
//!
//! Privacy: lines pass through `redact::redact_secrets`; addresses are logged with [`url`]
//! (parameter names kept, values masked), never whole.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::error::CmdResult;
use crate::manager::AppState;

const SETTING: &str = "diag_log";
const FILE_NAME: &str = "skipper.log";
const SPARE_NAME: &str = "skipper.1.log";
const MAX_BYTES: u64 = 5 * 1024 * 1024;

static ON: AtomicBool = AtomicBool::new(false);
static DIR: OnceLock<PathBuf> = OnceLock::new();
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
/// stderr level (env_logger's filter): the most `log::max_level` goes down to when the file is off.
static BASE: OnceLock<LevelFilter> = OnceLock::new();

struct Sink {
    file: File,
    size: u64,
}

struct Logger {
    inner: env_logger::Logger,
}

/// What the file keeps: Skipper's own lines from `debug`, the libraries' from `warn`.
fn file_wants(m: &Metadata) -> bool {
    let own = m.target().starts_with("connector");
    m.level() <= if own { Level::Debug } else { Level::Warn }
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        self.inner.enabled(m) || (ON.load(Ordering::Relaxed) && file_wants(m))
    }

    fn log(&self, r: &Record) {
        if self.inner.matches(r) {
            self.inner.log(r);
        }
        if ON.load(Ordering::Relaxed) && file_wants(r.metadata()) {
            let text = r.args().to_string();
            let text = mask_urls(&crate::redact::redact_secrets(&text)).into_owned();
            let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            write_line(&format!("{now} {:<5} {}: {text}\n", r.level(), r.target()));
        }
    }

    fn flush(&self) {
        self.inner.flush();
        if let Some(s) = SINK.lock().unwrap().as_mut() {
            let _ = s.file.flush();
        }
    }
}

/// Installs the logger (stderr as before; the file once [`start`] finds the setting on).
pub fn init() {
    let inner = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).build();
    let base = inner.filter();
    let _ = BASE.set(base);
    if log::set_boxed_logger(Box::new(Logger { inner })).is_ok() {
        log::set_max_level(base);
    }
}

/// At startup: the log folder and the saved setting.
pub async fn start(app: &AppHandle, store: &crate::store::Store) {
    if let Ok(dir) = app.path().app_log_dir() {
        let _ = DIR.set(dir);
    }
    if store.get_setting::<bool>(SETTING).await.ok().flatten().unwrap_or(false) {
        switch(app, true);
    }
}

fn dir() -> Option<&'static Path> {
    DIR.get().map(PathBuf::as_path)
}

fn open(dir: &Path) -> std::io::Result<Sink> {
    std::fs::create_dir_all(dir)?;
    let file = OpenOptions::new().create(true).append(true).open(dir.join(FILE_NAME))?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    Ok(Sink { file, size })
}

fn write_line(line: &str) {
    let Some(dir) = dir() else { return };
    let mut guard = SINK.lock().unwrap();
    if guard.is_none() {
        *guard = open(dir).ok();
    }
    let Some(sink) = guard.as_mut() else { return };
    if sink.size + line.len() as u64 > MAX_BYTES {
        let _ = std::fs::rename(dir.join(FILE_NAME), dir.join(SPARE_NAME));
        match open(dir) {
            Ok(s) => *sink = s,
            Err(_) => {
                *guard = None;
                return;
            }
        }
    }
    if sink.file.write_all(line.as_bytes()).is_ok() {
        sink.size += line.len() as u64;
    }
}

/// Turns the file on or off (not saved: see [`diag_log_set`]).
fn switch(app: &AppHandle, on: bool) {
    let was = ON.swap(on, Ordering::Relaxed);
    let base = BASE.get().copied().unwrap_or(LevelFilter::Info);
    log::set_max_level(if on { base.max(LevelFilter::Debug) } else { base });
    if on && !was {
        let info = app.package_info();
        log::info!("log di diagnostica accesi: Skipper {} su {} ({})", info.version, os_version(), std::env::consts::ARCH);
    } else if !on && was {
        write_line(&format!("{} INFO  connector_lib::diaglog: log di diagnostica spenti\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")));
        *SINK.lock().unwrap() = None;
    }
}

fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        let v = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
        if let Some(v) = v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
            return format!("macOS {v}");
        }
    }
    std::env::consts::OS.to_string()
}

/// An address fit for the log: scheme, host and path, the parameters' names with the values
/// masked (they hold tokens: Gmail's `ik`, `attid`…), no fragment; at most 200 characters.
pub fn url(u: &tauri::Url) -> String {
    let mut s = format!("{}://{}{}", u.scheme(), u.host_str().unwrap_or(""), u.path());
    if let Some(port) = u.port() {
        s = format!("{}://{}:{port}{}", u.scheme(), u.host_str().unwrap_or(""), u.path());
    }
    let names: Vec<String> = u.query_pairs().map(|(k, _)| format!("{k}=…")).collect();
    if !names.is_empty() {
        s.push('?');
        s.push_str(&names.join("&"));
    }
    if s.chars().count() > 200 {
        s = s.chars().take(199).collect::<String>() + "…";
    }
    s
}

/// Every address in a line (an error of reqwest quotes the whole URL, a webhook's token
/// included) as [`url`] makes it.
fn mask_urls(text: &str) -> std::borrow::Cow<'_, str> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"\b(?:https?|wss?)://[^\s"'<>()\[\]]+"#).expect("valid url regex"));
    RE.replace_all(text, |c: &regex::Captures| url_str(&c[0]))
}

/// Same as [`url`] for an address as text (unparseable: only its length).
pub fn url_str(u: &str) -> String {
    tauri::Url::parse(u).map(|u| url(&u)).unwrap_or_else(|_| format!("<indirizzo di {} caratteri>", u.len()))
}

#[derive(Serialize)]
pub struct DiagState {
    on: bool,
    path: String,
    size: u64,
}

fn state() -> DiagState {
    let path = dir().map(|d| d.join(FILE_NAME)).unwrap_or_default();
    let size = [FILE_NAME, SPARE_NAME].iter().filter_map(|n| dir().and_then(|d| std::fs::metadata(d.join(n)).ok())).map(|m| m.len()).sum();
    DiagState { on: ON.load(Ordering::Relaxed), path: path.to_string_lossy().into_owned(), size }
}

#[tauri::command]
pub async fn diag_log_get() -> CmdResult<DiagState> {
    Ok(state())
}

#[tauri::command]
pub async fn diag_log_set(app: AppHandle, state: State<'_, AppState>, on: bool) -> CmdResult<DiagState> {
    state.store.set_setting(SETTING, Some(&on)).await?;
    switch(&app, on);
    Ok(self::state())
}

/// Both files, oldest first, in one text file in ~/Downloads; returns its path.
#[tauri::command]
pub async fn diag_log_export() -> CmdResult<String> {
    let d = dir().ok_or_else(|| anyhow::anyhow!("cartella dei log non trovata"))?;
    if let Some(s) = SINK.lock().unwrap().as_mut() {
        let _ = s.file.flush();
    }
    let mut text = Vec::new();
    for n in [SPARE_NAME, FILE_NAME] {
        if let Ok(b) = std::fs::read(d.join(n)) {
            text.extend_from_slice(&b);
        }
    }
    if text.is_empty() {
        return Err(anyhow::anyhow!("nessun log da esportare: accendi i log e ripeti l'operazione che non va").into());
    }
    let downloads = dirs::download_dir().ok_or_else(|| anyhow::anyhow!("cartella Download non trovata"))?;
    let out = downloads.join(format!("skipper-log-{}.txt", chrono::Local::now().format("%Y-%m-%d-%H%M")));
    std::fs::write(&out, text).map_err(anyhow::Error::from)?;
    Ok(out.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn diag_log_clear() -> CmdResult<DiagState> {
    if let Some(d) = dir() {
        let mut guard = SINK.lock().unwrap();
        *guard = None;
        for n in [FILE_NAME, SPARE_NAME] {
            let _ = std::fs::remove_file(d.join(n));
        }
    }
    Ok(state())
}

/// A line from the interface (errors, failed actions): only when the logs are on.
#[tauri::command]
pub async fn diag_log_write(level: String, msg: String) -> CmdResult<()> {
    if !ON.load(Ordering::Relaxed) {
        return Ok(());
    }
    let level = match level.as_str() {
        "error" => Level::Error,
        "warn" => Level::Warn,
        "debug" => Level::Debug,
        _ => Level::Info,
    };
    let msg: String = msg.chars().take(2000).collect();
    log::log!(target: "connector_lib::ui", level, "{msg}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_masks_values() {
        let u = tauri::Url::parse("https://mail.google.com/mail/u/0/?ui=2&ik=abc123&attid=0.1&disp=safe#inbox").unwrap();
        assert_eq!(url(&u), "https://mail.google.com/mail/u/0/?ui=…&ik=…&attid=…&disp=…");
        let u = tauri::Url::parse("http://localhost:8080/a").unwrap();
        assert_eq!(url(&u), "http://localhost:8080/a");
        assert!(url_str("non un url").starts_with("<indirizzo"));
        let long = format!("https://x.it/{}", "a".repeat(400));
        assert_eq!(url_str(&long).chars().count(), 200);
        assert_eq!(mask_urls("error sending request for url (https://chat.googleapis.com/v1/spaces/A/messages?key=K&token=T)"), "error sending request for url (https://chat.googleapis.com/v1/spaces/A/messages?key=…&token=…)");
        assert_eq!(mask_urls("nessun indirizzo"), "nessun indirizzo");
    }

    #[test]
    fn file_keeps_own_debug_and_others_warn() {
        let m = |t: &'static str, l| Metadata::builder().target(t).level(l).build();
        assert!(file_wants(&m("connector_lib::webpages", Level::Debug)));
        assert!(!file_wants(&m("connector_lib::webpages", Level::Trace)));
        assert!(!file_wants(&m("hyper::client", Level::Info)));
        assert!(file_wants(&m("hyper::client", Level::Warn)));
    }
}
