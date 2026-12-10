//! Actions on the server's systemd services (start, stop, restart…), the unit file editor and
//! `daemon-reload`. They need root: Skipper tries `sudo -n` first (a NOPASSWD rule, brave mode),
//! then the sudo password the user typed, kept in memory only, per server, for 15 minutes.
use std::collections::HashMap;
use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde::Serialize;

use crate::drivers::dump::sh_quote;
use crate::error::AppError;
use crate::ssh::{ExecOutput, SshSession};

/// How long a typed sudo password is remembered.
pub const SUDO_TTL: Duration = Duration::from_secs(15 * 60);

/// Sudo passwords typed by the user, in memory only (never on disk or in the keychain).
#[derive(Default)]
pub struct SudoCache(StdMutex<HashMap<String, (String, Instant)>>);

impl SudoCache {
    pub fn get(&self, server: &str) -> Option<String> {
        let mut m = self.0.lock().unwrap();
        match m.get(server) {
            Some((pw, at)) if at.elapsed() < SUDO_TTL => Some(pw.clone()),
            Some(_) => {
                m.remove(server);
                None
            }
            None => None,
        }
    }
    pub fn put(&self, server: &str, pw: &str) {
        self.0.lock().unwrap().insert(server.to_string(), (pw.to_string(), Instant::now()));
    }
    pub fn forget(&self, server: &str) {
        self.0.lock().unwrap().remove(server);
    }
}

/// What sudo answered, when it did not run the command.
#[derive(Debug, PartialEq)]
enum SudoFail {
    NeedsPassword,
    WrongPassword,
    Other(String),
}

fn sudo_fail(stderr: &str) -> Option<SudoFail> {
    let e = stderr.trim();
    if e.contains("password is required") || e.contains("a terminal is required") {
        Some(SudoFail::NeedsPassword)
    } else if e.contains("incorrect password") || e.contains("Sorry, try again") || e.contains("no password was provided") {
        Some(SudoFail::WrongPassword)
    } else if e.contains("not in the sudoers") || e.contains("is not allowed to execute") || e.contains("may not run sudo") {
        Some(SudoFail::Other("questo utente non può usare sudo per questo comando sul server: serve una regola in sudoers".into()))
    } else if e.contains("must have a tty") {
        Some(SudoFail::Other("il server vuole un terminale per sudo (Defaults requiretty): usa il Terminale".into()))
    } else {
        None
    }
}

/// Keychain kind of the sudo password a user chose to remember for a server (`<server>:sudo`).
pub const SUDO_SECRET: &str = "sudo";

/// Runs `script` as root. Without `password`: `sudo -n`, then the password remembered for the server
/// (only after Touch ID for `reason`; cancelled = no sudo), then the one typed in the last 15
/// minutes. A typed password that works is kept 15 minutes, and saved for good with `remember`.
/// Errors with `AppError::SudoPassword` when the user must type it.
pub async fn sudo_run(cache: &SudoCache, server: &str, ssh: &SshSession, script: &str, password: Option<&str>, remember: bool, reason: &str) -> Result<ExecOutput, AppError> {
    let with_pw = |pw: String| async move { ssh.exec_input(&format!("LC_ALL=C sudo -S -k -p '' sh -c {}", sh_quote(script)), Some(format!("{pw}\n").as_bytes())).await };
    let mut stored_used = false;
    let (out, used) = match password {
        Some(pw) => (with_pw(pw.to_string()).await?, Some(pw.to_string())),
        None => {
            let out = ssh.exec(&format!("LC_ALL=C sudo -n sh -c {}", sh_quote(script))).await?;
            if sudo_fail(&out.stderr) == Some(SudoFail::NeedsPassword) {
                if let Some(pw) = crate::secrets::get(server, SUDO_SECRET).await.ok().flatten() {
                    crate::auth::confirm_or_recent(&format!("sudo:{server}"), reason.to_string(), SUDO_TTL).await.map_err(|e| AppError::other(format!("{e:#}")))?;
                    stored_used = true;
                    (with_pw(pw).await?, None)
                } else if let Some(pw) = cache.get(server) {
                    (with_pw(pw.clone()).await?, Some(pw))
                } else {
                    (out, None)
                }
            } else {
                (out, None)
            }
        }
    };
    if out.exit_code != Some(0) {
        match sudo_fail(&out.stderr) {
            Some(SudoFail::NeedsPassword) => return Err(AppError::SudoPassword { message: "serve la password sudo".into(), wrong: false }),
            Some(SudoFail::WrongPassword) => {
                cache.forget(server);
                if stored_used {
                    // A remembered password that no longer works (changed on the server) is dropped.
                    let _ = crate::secrets::delete(server, SUDO_SECRET).await;
                }
                return Err(AppError::SudoPassword { message: if stored_used { "la password sudo salvata non è più valida".into() } else { "password sudo errata".into() }, wrong: true });
            }
            Some(SudoFail::Other(m)) => return Err(AppError::other(m)),
            None => {}
        }
    }
    if let Some(pw) = used {
        cache.put(server, &pw);
        if remember && password.is_some() {
            crate::secrets::set(server, SUDO_SECRET, &pw).await.map_err(|e| AppError::other(format!("password sudo non salvata: {e:#}")))?;
        }
    }
    Ok(out)
}

/// Whether a sudo password is remembered for the server.
pub async fn sudo_saved(server: &str) -> bool {
    crate::secrets::get(server, SUDO_SECRET).await.ok().flatten().is_some()
}

pub const ACTIONS: &[&str] = &["start", "stop", "restart", "reload", "enable", "disable", "reset-failed"];

pub fn unit_ok(unit: &str) -> Result<()> {
    if unit.is_empty() || unit.starts_with('-') || !unit.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:\\".contains(c)) {
        bail!("nome del servizio non valido: {unit}");
    }
    Ok(())
}

/// Italian label of an action, for the log and the messages.
pub fn label(action: &str) -> &'static str {
    match action {
        "start" => "avviato",
        "stop" => "fermato",
        "restart" => "riavviato",
        "reload" => "ricaricato",
        "enable" => "abilitato all'avvio",
        "disable" => "disabilitato all'avvio",
        "reset-failed" => "errori reimpostati",
        _ => "?",
    }
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnitState {
    pub active: String,
    pub sub: String,
    pub enabled: Option<String>,
}

pub async fn state(ssh: &SshSession, unit: &str) -> Result<UnitState> {
    unit_ok(unit)?;
    let out = ssh.exec(&format!("systemctl show -p ActiveState,SubState,UnitFileState --no-pager -- {}", sh_quote(unit))).await?;
    let get = |k: &str| out.stdout.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    Ok(UnitState { active: get("ActiveState=").unwrap_or_default(), sub: get("SubState=").unwrap_or_default(), enabled: get("UnitFileState=").filter(|v| !v.is_empty()) })
}

/// `systemctl <action> <unit>` as root; the output of systemctl when it fails.
pub fn action_script(unit: &str, action: &str) -> Result<String> {
    unit_ok(unit)?;
    if !ACTIONS.contains(&action) {
        bail!("azione non prevista: {action}");
    }
    // `--now` would also start/stop: enable/disable only change the boot behaviour.
    Ok(format!("systemctl {action} -- {} 2>&1", sh_quote(unit)))
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DropIn {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnitFile {
    pub unit: String,
    /// The file systemd loads the unit from.
    pub path: String,
    /// Installed by a package (/lib, /usr/lib): an upgrade overwrites it, an override is better.
    pub packaged: bool,
    pub content: String,
    pub dropins: Vec<DropIn>,
    /// Where «Crea override» writes (`/etc/systemd/system/<unit>.d/override.conf`).
    pub override_path: String,
    pub enabled: Option<String>,
    pub can_reload: bool,
    pub need_reload: bool,
}

pub fn override_path(unit: &str) -> String {
    format!("/etc/systemd/system/{unit}.d/override.conf")
}

fn packaged(path: &str) -> bool {
    path.starts_with("/lib/") || path.starts_with("/usr/lib/")
}

/// The unit file and its drop-ins, read as the SSH user (unit files are world-readable).
pub async fn unit_file(ssh: &SshSession, unit: &str) -> Result<UnitFile> {
    unit_ok(unit)?;
    let u = sh_quote(unit);
    let script = format!(
        "p=$(systemctl show -p FragmentPath --value --no-pager -- {u}); echo \"@@FRAG $p\"; [ -n \"$p\" ] && cat -- \"$p\"; \
         for d in $(systemctl show -p DropInPaths --value --no-pager -- {u}); do echo \"@@DROP $d\"; cat -- \"$d\"; done; \
         echo @@PROPS; systemctl show -p UnitFileState,CanReload,NeedDaemonReload --no-pager -- {u}"
    );
    let out = ssh.exec(&format!("sh -c {}", sh_quote(&script))).await?;
    let f = parse_unit_file(unit, &out.stdout);
    if f.path.is_empty() {
        bail!("systemd non ha un file per «{unit}» (unità generata o inesistente)");
    }
    Ok(f)
}

fn parse_unit_file(unit: &str, out: &str) -> UnitFile {
    let mut f = UnitFile { unit: unit.to_string(), override_path: override_path(unit), ..Default::default() };
    // 0 = main file, 1 = a drop-in, 2 = properties.
    let mut part = 0;
    for l in out.lines() {
        if let Some(p) = l.strip_prefix("@@FRAG ") {
            f.path = p.trim().to_string();
            part = 0;
        } else if let Some(p) = l.strip_prefix("@@DROP ") {
            f.dropins.push(DropIn { path: p.trim().to_string(), content: String::new() });
            part = 1;
        } else if l == "@@PROPS" {
            part = 2;
        } else {
            match part {
                0 => {
                    f.content.push_str(l);
                    f.content.push('\n');
                }
                1 => {
                    let d = f.dropins.last_mut().unwrap();
                    d.content.push_str(l);
                    d.content.push('\n');
                }
                _ => match l.split_once('=') {
                    Some(("UnitFileState", v)) if !v.is_empty() => f.enabled = Some(v.to_string()),
                    Some(("CanReload", v)) => f.can_reload = v == "yes",
                    Some(("NeedDaemonReload", v)) => f.need_reload = v == "yes",
                    _ => {}
                },
            }
        }
    }
    f.packaged = packaged(&f.path);
    f
}

/// Files the editor may write for `unit`: its own file (as systemd reports it now) or a drop-in of
/// it under /etc/systemd/system.
pub fn writable(unit: &str, path: &str, fragment: &str) -> Result<()> {
    unit_ok(unit)?;
    if path.contains("/../") || path.contains("/./") || path.contains("//") || !path.starts_with('/') {
        bail!("percorso non valido: {path}");
    }
    let dropin_dir = format!("/etc/systemd/system/{unit}.d/");
    let own = !fragment.is_empty() && path == fragment && (fragment.starts_with("/etc/systemd/system/") || packaged(fragment));
    let dropin = path.starts_with(&dropin_dir) && path.ends_with(".conf") && !path[dropin_dir.len()..].contains('/');
    if !own && !dropin {
        bail!("Skipper scrive solo il file di «{unit}» o un suo override in {dropin_dir}");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub path: String,
    /// Copy of the previous version, when there was one.
    pub backup: Option<String>,
    /// What `systemd-analyze verify` said (empty = nothing to report).
    pub warnings: String,
    pub state: UnitState,
}

/// Uploads `content` to a temporary file of the SSH user; returns its path.
pub async fn upload_tmp(ssh: &SshSession, content: &str) -> Result<String> {
    let out = ssh.exec_input("sh -c 'umask 077; t=$(mktemp /tmp/skipper-unit-XXXXXX) && cat > \"$t\" && echo \"$t\"'", Some(content.as_bytes())).await?;
    let t = out.stdout.trim().to_string();
    if out.exit_code != Some(0) || !t.starts_with("/tmp/skipper-unit-") {
        bail!("file temporaneo non creato: {}", out.stderr.trim());
    }
    Ok(t)
}

/// Root script installing `tmp` at `path` (backup of the old one first), then daemon-reload and,
/// if asked, a restart. Prints `@@BAK <path>` when a backup was made.
pub fn save_script(unit: &str, path: &str, tmp: &str, restart: bool, stamp: &str) -> Result<String> {
    unit_ok(unit)?;
    let name = tmp.strip_prefix("/tmp/skipper-unit-").unwrap_or("");
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
        bail!("file temporaneo non valido");
    }
    let (p, t) = (sh_quote(path), sh_quote(tmp));
    let bak = sh_quote(&format!("{path}.skipper-{stamp}.bak"));
    let restart = if restart { format!(" && systemctl restart -- {}", sh_quote(unit)) } else { String::new() };
    Ok(format!(
        "set -e; if [ -e {p} ]; then cp -p -- {p} {bak}; echo \"@@BAK \"{bak}; fi; install -D -m 0644 -- {t} {p}; rm -f -- {t}; systemctl daemon-reload{restart}"
    ))
}

pub async fn verify(ssh: &SshSession, fragment: &str) -> String {
    let cmd = format!("timeout 10 systemd-analyze verify -- {} 2>&1 | head -20", sh_quote(fragment));
    ssh.exec(&cmd).await.map(|o| o.stdout.trim().to_string()).unwrap_or_default()
}

pub fn backup_of(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|l| l.strip_prefix("@@BAK ")).map(|s| s.trim().to_string())
}

/// The error text of a failed root command (systemctl prints on stdout with 2>&1).
pub fn failure(out: &ExecOutput) -> anyhow::Error {
    let msg = [out.stdout.trim(), out.stderr.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    anyhow!("{}", if msg.is_empty() { format!("uscito con codice {:?}", out.exit_code) } else { msg })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sudo_answers() {
        assert_eq!(sudo_fail("sudo: a password is required"), Some(SudoFail::NeedsPassword));
        assert_eq!(sudo_fail("Sorry, try again.\nsudo: no password was provided"), Some(SudoFail::WrongPassword));
        assert!(matches!(sudo_fail("dev is not in the sudoers file."), Some(SudoFail::Other(_))));
        assert_eq!(sudo_fail("Job for x.service failed"), None);
    }

    #[test]
    fn cache_expires_and_forgets() {
        let c = SudoCache::default();
        c.put("s", "pw");
        assert_eq!(c.get("s").as_deref(), Some("pw"));
        c.0.lock().unwrap().get_mut("s").unwrap().1 = Instant::now() - SUDO_TTL - Duration::from_secs(1);
        assert_eq!(c.get("s"), None);
        c.put("s", "pw");
        c.forget("s");
        assert_eq!(c.get("s"), None);
    }

    #[test]
    fn units_and_actions() {
        assert!(action_script("php8.3-fpm.service", "restart").unwrap().contains("systemctl restart -- 'php8.3-fpm.service'"));
        assert!(action_script("x.service", "mask").is_err());
        assert!(action_script("x; reboot", "restart").is_err());
        assert!(action_script("--help", "restart").is_err());
        assert!(unit_ok("sinlog-queue@default.service").is_ok());
    }

    #[test]
    fn writable_paths() {
        let frag = "/lib/systemd/system/mysql.service";
        assert!(writable("mysql.service", frag, frag).is_ok());
        assert!(writable("mysql.service", "/etc/systemd/system/mysql.service.d/override.conf", frag).is_ok());
        assert!(writable("mysql.service", "/etc/passwd", frag).is_err());
        assert!(writable("mysql.service", "/etc/systemd/system/mysql.service.d/../../../passwd.conf", frag).is_err());
        assert!(writable("mysql.service", "/etc/systemd/system/mysql.service.d/x/y.conf", frag).is_err());
        assert!(writable("mysql.service", "/etc/systemd/system/redis.service", frag).is_err());
        assert!(writable("x.service", "/home/u/x.service", "/home/u/x.service").is_err());
    }

    #[test]
    fn parses_unit_file() {
        let out = "@@FRAG /lib/systemd/system/mysql.service\n[Unit]\nDescription=MySQL\n\n[Service]\nExecStart=/usr/sbin/mysqld\n@@DROP /etc/systemd/system/mysql.service.d/override.conf\n[Service]\nLimitNOFILE=65535\n@@PROPS\nUnitFileState=enabled\nCanReload=no\nNeedDaemonReload=yes\n";
        let f = parse_unit_file("mysql.service", out);
        assert_eq!(f.path, "/lib/systemd/system/mysql.service");
        assert!(f.packaged && f.need_reload && !f.can_reload);
        assert_eq!(f.enabled.as_deref(), Some("enabled"));
        assert!(f.content.starts_with("[Unit]\n") && f.content.contains("ExecStart"));
        assert_eq!(f.dropins, vec![DropIn { path: "/etc/systemd/system/mysql.service.d/override.conf".into(), content: "[Service]\nLimitNOFILE=65535\n".into() }]);
        assert_eq!(f.override_path, "/etc/systemd/system/mysql.service.d/override.conf");
    }

    #[test]
    fn save_script_backs_up_and_reloads() {
        let s = save_script("mysql.service", "/etc/systemd/system/mysql.service.d/override.conf", "/tmp/skipper-unit-Ab12Cd", true, "20261110-1200").unwrap();
        assert!(s.contains("cp -p -- '/etc/systemd/system/mysql.service.d/override.conf' '/etc/systemd/system/mysql.service.d/override.conf.skipper-20261110-1200.bak'"), "{s}");
        assert!(s.contains("install -D -m 0644 -- '/tmp/skipper-unit-Ab12Cd'") && s.contains("systemctl daemon-reload && systemctl restart -- 'mysql.service'"), "{s}");
        assert!(save_script("mysql.service", "/x", "/etc/passwd", false, "x").is_err());
    }
}
