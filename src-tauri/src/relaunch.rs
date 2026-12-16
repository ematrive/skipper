//! Restart after an update or a restored backup. On macOS Tauri's `restart()` runs `open -n` while
//! this process is still alive (and still cleaning up in `RunEvent::Exit`): the Dock gives the new
//! instance a tile of its own, next to the pinned one, which goes dark when the old one exits.
//! Here a detached waiter opens the bundle (without `-n`) only once this process is gone.

use tauri::AppHandle;

/// Seconds the waiter waits for this process to exit before opening the app anyway.
#[cfg(unix)]
const WAIT_SECS: u32 = 30;

/// Starts a detached `sh` that waits for `pid` to exit (at most [`WAIT_SECS`]), then runs
/// `program args…`. Pid, program and arguments are passed as positional parameters, never
/// interpolated into the script.
#[cfg(unix)]
pub fn spawn_after_exit(pid: u32, program: &str, args: &[&str]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let script = format!(r#"pid=$1; shift; i=0; while kill -0 "$pid" 2>/dev/null && [ $i -lt {} ]; do sleep 0.1; i=$((i+1)); done; exec "$@""#, WAIT_SECS * 10);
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
        match spawn_after_exit(std::process::id(), "/usr/bin/open", &[&bundle.to_string_lossy()]) {
            Ok(()) => {
                app.exit(0);
                return;
            }
            Err(e) => log::error!("riavvio con open non riuscito: {e}"),
        }
    }
    app.restart();
}

#[tauri::command]
pub async fn app_relaunch(app: AppHandle) {
    relaunch(&app);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn runs_only_after_the_process_exits() {
        let mark = std::env::temp_dir().join(format!("skipper-relaunch-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let mut sleeper = std::process::Command::new("sleep").arg("1").spawn().unwrap();
        spawn_after_exit(sleeper.id(), "/usr/bin/touch", &[&mark.to_string_lossy()]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!mark.exists(), "partito prima dell'uscita");
        sleeper.wait().unwrap();
        for _ in 0..50 {
            if mark.exists() {
                let _ = std::fs::remove_file(&mark);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("non partito dopo l'uscita");
    }
}
