//! Restart after an update or a restored backup. On macOS Tauri's `restart()` runs `open -n` while
//! this process is still alive (and still cleaning up in `RunEvent::Exit`): the Dock gives the new
//! instance a tile of its own, next to the pinned one, which goes dark when the old one exits.
//! Here a detached waiter opens the bundle (without `-n`) only once this process is gone, ending
//! it if it hangs. Every restart leaves a trace in `riavvio.log` (the app's log folder, written
//! even with the diagnostic logs off) to tell why the Dock could still show two Skippers.

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Seconds the waiter waits for this process to exit before ending it (TERM, then KILL).
#[cfg(target_os = "macos")]
const WAIT_SECS: u32 = 15;
/// The trace of the last restart, in the app's log folder.
const TRACE_NAME: &str = "riavvio.log";
/// A trace this recent means the starting instance is the one the restart opened.
const FRESH_SECS: u64 = 120;

/// The Skipper processes with start time and path: the old one still alive, or a copy of the
/// app run from elsewhere (the updater's temp folder), shows here.
#[cfg(unix)]
const PS: &str = "ps -axo pid,lstart,command | grep '[S]kipper.app/Contents/MacOS'";

fn now() -> String {
    chrono::Local::now().format("%H:%M:%S%.3f").to_string()
}

fn trace_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_log_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(TRACE_NAME))
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{text}");
    }
}

/// Starts a detached `sh` that waits for `pid` to exit (at most `wait_secs`, then TERM, 3 s, KILL,
/// at most 5 s more), then runs `program args…` and lists the Skipper processes before and ~3 s
/// after. Each step goes to `trace` with the time. Pid, trace, program and arguments are passed as
/// positional parameters, never interpolated into the script.
#[cfg(unix)]
pub fn spawn_after_exit(pid: u32, wait_secs: u32, trace: &Path, program: &str, args: &[&str]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let script = format!(
        r#"pid=$1; log=$2; shift 2
say() {{ echo "$(date '+%H:%M:%S') $*" >> "$log"; }}
alive() {{ kill -0 "$pid" 2>/dev/null; }}
wait_for() {{ n=0; while alive && [ $n -lt $1 ]; do sleep 0.1; n=$((n+1)); done; }}
wait_for {wait}
if alive; then
  say "pid $pid ancora vivo dopo {secs} s: TERM"; kill -TERM "$pid" 2>/dev/null; wait_for 30
  if alive; then say "pid $pid ancora vivo: KILL"; kill -KILL "$pid" 2>/dev/null; wait_for 50; fi
  if alive; then say "pid $pid non si chiude: apro lo stesso"; else say "pid $pid terminato"; fi
else
  say "pid $pid uscito dopo $n decimi"
fi
say "processi Skipper prima di aprire:"; {ps} >> "$log" 2>&1
say "apro: $*"; "$@" >> "$log" 2>&1; say "esito: $?"
sleep 3; say "processi Skipper 3 s dopo:"; {ps} >> "$log" 2>&1
"#,
        wait = wait_secs * 10,
        secs = wait_secs,
        ps = PS
    );
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(pid.to_string())
        .arg(trace)
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
}

/// The `.app` bundle the running binary belongs to (`X.app/Contents/MacOS/bin` → `X.app`).
#[cfg(target_os = "macos")]
fn bundle_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// Quits and starts Skipper again; on macOS the new instance takes the same Dock tile.
pub fn relaunch(app: &AppHandle) {
    let trace = trace_path(app);
    if let Some(t) = &trace {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let _ = std::fs::write(t, format!("{} riavvio da v{}, pid {}, eseguibile {exe}\n", now(), app.package_info().version, std::process::id()));
    }
    let note = |s: &str| {
        log::info!("riavvio: {s}");
        if let Some(t) = &trace {
            append(t, &format!("{} {s}", now()));
        }
    };
    #[cfg(target_os = "macos")]
    if let (Some(bundle), Some(t)) = (bundle_path(), &trace) {
        let bundle = bundle.to_string_lossy();
        match spawn_after_exit(std::process::id(), WAIT_SECS, t, "/usr/bin/open", &[&bundle]) {
            Ok(()) => {
                note(&format!("esco, poi open {bundle}"));
                app.exit(0);
                return;
            }
            Err(e) => {
                log::error!("riavvio con open non riuscito: {e}");
                note(&format!("sh non avviato ({e})"));
            }
        }
    }
    note("ripiego su restart() di Tauri");
    app.restart();
}

/// At startup: when a restart just happened, the new instance adds itself and the Skipper
/// processes it sees, so a duplicate born after `open` shows in the trace too.
pub fn note_started(app: &AppHandle) {
    let Some(t) = trace_path(app) else { return };
    let fresh = std::fs::metadata(&t).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|e| e.as_secs() < FRESH_SECS);
    if !fresh {
        return;
    }
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    append(&t, &format!("{} avviata v{}, pid {}, eseguibile {exe}", now(), app.package_info().version, std::process::id()));
    #[cfg(unix)]
    if let Ok(out) = std::process::Command::new("/bin/sh").arg("-c").arg(PS).output() {
        append(&t, &format!("{} processi Skipper all'avvio:\n{}", now(), String::from_utf8_lossy(&out.stdout).trim_end()));
    }
}

#[tauri::command]
pub async fn app_relaunch(app: AppHandle) {
    relaunch(&app);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("skipper-relaunch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    fn wait_for(mark: &Path, secs: u64) -> bool {
        for _ in 0..secs * 10 {
            if mark.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    #[test]
    fn runs_only_after_the_process_exits() {
        let (mark, trace) = (temp("mark"), temp("trace"));
        let mut sleeper = std::process::Command::new("sleep").arg("1").spawn().unwrap();
        spawn_after_exit(sleeper.id(), 30, &trace, "/usr/bin/touch", &[&mark.to_string_lossy()]).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(!mark.exists(), "partito prima dell'uscita");
        sleeper.wait().unwrap();
        assert!(wait_for(&mark, 5), "non partito dopo l'uscita");
        let log = std::fs::read_to_string(&trace).unwrap();
        assert!(log.contains("uscito dopo"), "{log}");
        let _ = std::fs::remove_file(&mark);
        let _ = std::fs::remove_file(&trace);
    }

    #[test]
    fn ends_a_process_that_does_not_exit() {
        let (mark, trace) = (temp("mark-kill"), temp("trace-kill"));
        let mut sleeper = std::process::Command::new("sleep").arg("100").spawn().unwrap();
        let pid = sleeper.id();
        // Reaped here, or as a zombie `kill -0` would keep finding it.
        let reaper = std::thread::spawn(move || sleeper.wait());
        spawn_after_exit(pid, 1, &trace, "/usr/bin/touch", &[&mark.to_string_lossy()]).unwrap();
        assert!(wait_for(&mark, 10), "non partito dopo la terminazione");
        assert!(!reaper.join().unwrap().unwrap().success());
        let log = std::fs::read_to_string(&trace).unwrap();
        assert!(log.contains("TERM") && log.contains("terminato"), "{log}");
        let _ = std::fs::remove_file(&mark);
        let _ = std::fs::remove_file(&trace);
    }
}
