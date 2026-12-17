//! Restart after an update or a restored backup. On macOS Tauri's `restart()` runs `open -n` while
//! this process is still alive (and still cleaning up in `RunEvent::Exit`): the Dock gives the new
//! instance a tile of its own, next to the pinned one. Here a detached waiter opens the bundle
//! (without `-n`) only once this process is gone, ending it if it hangs.

use tauri::{AppHandle, Manager};

/// Seconds the waiter waits for this process to exit before ending it (TERM, then KILL).
#[cfg(target_os = "macos")]
const WAIT_SECS: u32 = 15;

/// Starts a detached `sh` that waits for `pid` to exit (at most `wait_secs`, then TERM, 3 s, KILL,
/// at most 5 s more), then runs `program args…`. Pid, program and arguments are passed as
/// positional parameters, never interpolated into the script.
#[cfg(unix)]
pub fn spawn_after_exit(pid: u32, wait_secs: u32, program: &str, args: &[&str]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let script = format!(
        r#"pid=$1; shift
alive() {{ kill -0 "$pid" 2>/dev/null; }}
wait_for() {{ n=0; while alive && [ $n -lt $1 ]; do sleep 0.1; n=$((n+1)); done; }}
wait_for {wait}
if alive; then kill -TERM "$pid" 2>/dev/null; wait_for 30; fi
if alive; then kill -KILL "$pid" 2>/dev/null; wait_for 50; fi
exec "$@"
"#,
        wait = wait_secs * 10
    );
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(pid.to_string())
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
    #[cfg(target_os = "macos")]
    if let Some(bundle) = bundle_path() {
        match spawn_after_exit(std::process::id(), WAIT_SECS, "/usr/bin/open", &[&bundle.to_string_lossy()]) {
            Ok(()) => {
                app.exit(0);
                return;
            }
            Err(e) => log::error!("riavvio con open non riuscito: {e}"),
        }
    }
    app.restart();
}

/// At startup: the restart trace that 1.52.1 wrote in the log folder, no longer used.
pub fn remove_old_trace(app: &AppHandle) {
    if let Ok(dir) = app.path().app_log_dir() {
        let _ = std::fs::remove_file(dir.join("riavvio.log"));
    }
}

#[tauri::command]
pub async fn app_relaunch(app: AppHandle) {
    relaunch(&app);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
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
        let mark = temp("mark");
        let mut sleeper = std::process::Command::new("sleep").arg("1").spawn().unwrap();
        spawn_after_exit(sleeper.id(), 30, "/usr/bin/touch", &[&mark.to_string_lossy()]).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(!mark.exists(), "partito prima dell'uscita");
        sleeper.wait().unwrap();
        assert!(wait_for(&mark, 5), "non partito dopo l'uscita");
        let _ = std::fs::remove_file(&mark);
    }

    #[test]
    fn ends_a_process_that_does_not_exit() {
        let mark = temp("mark-kill");
        let mut sleeper = std::process::Command::new("sleep").arg("100").spawn().unwrap();
        let pid = sleeper.id();
        // Reaped here, or as a zombie `kill -0` would keep finding it.
        let reaper = std::thread::spawn(move || sleeper.wait());
        spawn_after_exit(pid, 1, "/usr/bin/touch", &[&mark.to_string_lossy()]).unwrap();
        assert!(wait_for(&mark, 10), "non partito dopo la terminazione");
        assert!(!reaper.join().unwrap().unwrap().success());
        let _ = std::fs::remove_file(&mark);
    }
}
