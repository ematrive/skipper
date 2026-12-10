//! «Questo Mac»: local terminal (pty) and local files. Runs on the dev machine (no servers needed).
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use connector_lib::files::local::LocalFs;
use connector_lib::files::{CopyCtl, FsHandle};
use connector_lib::term::Terms;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio_util::sync::CancellationToken;

/// The terminal's events, its output so far and how it ended.
type Collected = (Channel<connector_lib::term::TermEvent>, Arc<Mutex<String>>, Arc<Mutex<Vec<String>>>);

fn collector() -> Collected {
    let out = Arc::new(Mutex::new(String::new()));
    let ends = Arc::new(Mutex::new(Vec::new()));
    let (o, e) = (out.clone(), ends.clone());
    let ch = Channel::new(move |body| {
        let v: serde_json::Value = match body {
            InvokeResponseBody::Json(s) => serde_json::from_str(&s).unwrap(),
            InvokeResponseBody::Raw(b) => serde_json::from_slice(&b).unwrap(),
        };
        match v["type"].as_str() {
            Some("data") => {
                let bytes = base64::engine::general_purpose::STANDARD.decode(v["b64"].as_str().unwrap()).unwrap();
                o.lock().unwrap().push_str(&String::from_utf8_lossy(&bytes));
            }
            Some(t) => e.lock().unwrap().push(t.to_string()),
            None => {}
        }
        Ok(())
    });
    (ch, out, ends)
}

async fn wait_for(out: &Arc<Mutex<String>>, needle: &str) -> String {
    let start = Instant::now();
    loop {
        let s = out.lock().unwrap().clone();
        if s.contains(needle) {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timeout waiting for {needle:?}; got:\n{s}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn local_terminal() {
    let dir = std::env::temp_dir().join(format!("conn-local-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    // A fake cedit folder first in the PATH, as the app does.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    connector_lib::localenv::install_bin(&dir).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());

    let terms = Terms::default();
    let (ch, out, ends) = collector();
    terms.open_local("local", "l1", 80, 24, Some(dir.to_str().unwrap()), None, false, &path, ch).unwrap();
    let s = wait_for(&out, "ConnectorPid=").await;
    let pid: u32 = s.split("ConnectorPid=").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap();

    terms.write("l1", "cd sub; echo LOCALE-$((20+22)) $COLORTERM; cedit nuovo.txt\n").await.unwrap();
    wait_for(&out, "LOCALE-42 truecolor").await;
    let target = dir.canonicalize().unwrap().join("sub/nuovo.txt");
    wait_for(&out, &format!("]1337;ConnectorEdit={}\x07", target.display())).await;
    let cwd = connector_lib::localenv::cwd_of(pid).await.unwrap();
    assert_eq!(std::path::Path::new(&cwd).canonicalize().unwrap(), dir.canonicalize().unwrap().join("sub"));

    terms.resize("l1", 120, 40).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    terms.write("l1", "stty size\n").await.unwrap();
    wait_for(&out, "40 120").await;

    terms.write("l1", "exit 3\n").await.unwrap();
    let start = Instant::now();
    while ends.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(ends.lock().unwrap().as_slice(), ["exit"]);

    // Closed by the app: «requested», no exit.
    let (ch, out, ends) = collector();
    terms.open_local("local", "l2", 80, 24, None, None, false, &path, ch).unwrap();
    wait_for(&out, "ConnectorPid=").await;
    terms.close("l2").await;
    let start = Instant::now();
    while ends.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(ends.lock().unwrap().as_slice(), ["closed"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_files() {
    let dir = std::env::temp_dir().join(format!("conn-fs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap().to_string();
    let fs = FsHandle::Local(LocalFs::new());
    assert_eq!(fs.info().protocol, "local");

    fs.mkdir(&format!("{d}/cartella")).await.unwrap();
    let cancel = CancellationToken::new();
    let mut n = 0u64;
    let mut on = |b: u64| n += b;
    let file = format!("{d}/cartella/note.txt");
    fs.put(&mut std::io::Cursor::new(b"ciao\n".to_vec()), &file, CopyCtl { cancel: &cancel, on_bytes: &mut on }).await.unwrap();
    assert_eq!(n, 5);
    let (bytes, size, _) = fs.read_range(&file, false, 1024).await.unwrap();
    assert_eq!((bytes.as_slice(), size), (&b"ciao\n"[..], 5));

    let list = fs.list(&format!("{d}/cartella")).await.unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].owner.is_some() && list[0].mode.is_some() && !list[0].dir);

    fs.rename(&file, &format!("{d}/cartella/note2.txt")).await.unwrap();
    assert!(fs.stat(&file).await.unwrap().is_none());
    fs.chmod(&format!("{d}/cartella/note2.txt"), 0o600).await.unwrap();
    assert_eq!(fs.stat(&format!("{d}/cartella/note2.txt")).await.unwrap().unwrap().mode, Some(0o600));

    // Rewriting keeps the permissions.
    let mut on = |_| {};
    fs.put(&mut std::io::Cursor::new(b"nuovo".to_vec()), &format!("{d}/cartella/note2.txt"), CopyCtl { cancel: &cancel, on_bytes: &mut on }).await.unwrap();
    assert_eq!(fs.stat(&format!("{d}/cartella/note2.txt")).await.unwrap().unwrap().mode, Some(0o600));

    fs.remove(&format!("{d}/cartella"), &cancel).await.unwrap();
    assert!(fs.list(&d).await.unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Copy, size, zip and extract on this machine (cp, du, zip, unzip / ditto).
#[tokio::test]
async fn local_copy_and_archives() {
    let dir = std::env::temp_dir().join(format!("conn-ops-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("a/sub")).unwrap();
    std::fs::write(dir.join("a/x.txt"), "x\n").unwrap();
    std::fs::write(dir.join("a/sub/y.txt"), "y\n").unwrap();
    let d = dir.to_str().unwrap().to_string();
    let fs = FsHandle::Local(LocalFs::new());
    let cancel = CancellationToken::new();
    fs.copy(&format!("{d}/a"), &format!("{d}/a copia"), &cancel).await.unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a copia/sub/y.txt")).unwrap(), "y\n");
    let size = fs.dir_size(&format!("{d}/a"), &cancel).await.unwrap();
    assert_eq!(size.files, 2);
    let zip = fs.compress(&[format!("{d}/a")], true, &cancel).await.unwrap();
    assert_eq!(zip, format!("{d}/a.zip"));
    assert_eq!(fs.extract(&zip, &cancel).await.unwrap(), format!("{d}/a 2"));
    assert_eq!(std::fs::read_to_string(dir.join("a 2/x.txt")).unwrap(), "x\n");
    assert!(!std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".skipper-estrai")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Names of copies and archives (pure functions of files::ops).
#[test]
fn copy_and_archive_names() {
    use connector_lib::files::ops::{archive_kind, copy_name, numbered_name, ArchiveKind};
    use std::collections::HashSet;
    assert_eq!(archive_kind("app.tar.gz"), Some(("app", ArchiveKind::Tar)));
    assert_eq!(archive_kind("App.TGZ"), Some(("App", ArchiveKind::Tar)));
    assert_eq!(archive_kind("dump.sql.gz"), Some(("dump.sql", ArchiveKind::Gz)));
    assert_eq!(archive_kind("foto.zip"), Some(("foto", ArchiveKind::Zip)));
    assert_eq!(archive_kind("b.tar.xz"), Some(("b", ArchiveKind::Tar)));
    assert_eq!(archive_kind(".zip"), None);
    assert_eq!(archive_kind("note.txt"), None);
    let mut taken: HashSet<String> = ["a.txt".to_string()].into();
    assert_eq!(copy_name("a.txt", false, &taken), "a copia.txt");
    taken.insert("a copia.txt".into());
    assert_eq!(copy_name("a.txt", false, &taken), "a copia 2.txt");
    assert_eq!(copy_name("cartella.d", true, &taken), "cartella.d copia");
    assert_eq!(copy_name(".env", false, &taken), ".env copia");
    assert_eq!(numbered_name("Archivio", ".zip", &taken), "Archivio.zip");
    taken.insert("Archivio.zip".into());
    assert_eq!(numbered_name("Archivio", ".zip", &taken), "Archivio 2.zip");
}
