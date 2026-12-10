//! SFTP browsing and transfers against dev/ sshd (127.0.0.1:2222). CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use connector_lib::files::transfer::{self, Conflict, DownloadRequest, UploadRequest};
use connector_lib::files::{self, CopyCtl, FsHandle};
use connector_lib::jobs::{JobEvent, Progress};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(kind: DbKind) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("{kind:?}"),
        server_id: String::new(),
        server_name: String::new(),
        name: format!("{kind:?}"),
        kind,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: "mysql".into(),
        port: 0,
        username: "sinlog".into(),
        database: Some("sinlog".into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
        notes: String::new(),
        app_path: Some("/tmp".into()),
        start_path: Some("~/".into()),
        s3: None,
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

fn progress() -> (Progress, Arc<Mutex<Vec<JobEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let e2 = events.clone();
    (Progress::new(Arc::new(move |e| e2.lock().unwrap().push(e))), events)
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

async fn put_bytes(fs: &FsHandle, path: &str, data: &[u8]) {
    let cancel = CancellationToken::new();
    let mut r = std::io::Cursor::new(data.to_vec());
    fs.put(&mut r, path, CopyCtl { cancel: &cancel, on_bytes: &mut |_| {} }).await.unwrap();
}

#[tokio::test]
async fn sftp_browse_and_transfer() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let fs = files::open(pool.clone(), &cfg(DbKind::Sftp), ResolvedSecrets::default(), false).await.unwrap();
    let info = fs.info();
    assert_eq!(info.home, "/home/dev");
    assert_eq!(info.start, "/home/dev");
    let base = format!("{}/it-{}", info.home, uuid::Uuid::new_v4());
    fs.mkdir(&base).await.unwrap();
    assert!(fs.mkdir(&base).await.unwrap_err().to_string().contains("esiste già"));

    // Write, list, read back.
    put_bytes(&fs, &format!("{base}/a.txt"), b"ciao\n").await;
    let l = fs.list(&base).await.unwrap();
    assert_eq!(l.len(), 1, "no temporary file left: {l:?}");
    assert_eq!((l[0].name.as_str(), l[0].size, l[0].dir), ("a.txt", 5, false));
    assert_eq!(l[0].owner.as_deref(), Some("dev"));
    let (head, size) = fs.read_head(&format!("{base}/a.txt"), 3).await.unwrap();
    assert_eq!((head.as_slice(), size), (&b"cia"[..], 5));

    // Overwrite keeps the permissions of the old file (e.g. a 600 .env).
    fs.chmod(&format!("{base}/a.txt"), 0o600).await.unwrap();
    put_bytes(&fs, &format!("{base}/a.txt"), b"nuovo").await;
    let a = fs.stat(&format!("{base}/a.txt")).await.unwrap().unwrap();
    assert_eq!((a.mode, a.size), (Some(0o600), 5));

    // Rename refuses to replace; delete works recursively.
    put_bytes(&fs, &format!("{base}/b.txt"), b"b").await;
    assert!(fs.rename(&format!("{base}/a.txt"), &format!("{base}/b.txt")).await.is_err());
    fs.rename(&format!("{base}/b.txt"), &format!("{base}/c.txt")).await.unwrap();

    // Permission errors are readable.
    let e = fs.list("/root").await.unwrap_err().to_string();
    assert!(e.contains("permesso negato"), "{e}");
    let e = fs.list(&format!("{base}/missing")).await.unwrap_err().to_string();
    assert!(e.contains("non esiste"), "{e}");

    // Upload a local folder (with a 20 MB file), then download it and compare.
    let local = std::env::temp_dir().join(format!("sftp-it-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(local.join("src/sub")).unwrap();
    let big: Vec<u8> = (0..20 * 1024 * 1024u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    std::fs::write(local.join("src/big.bin"), &big).unwrap();
    std::fs::write(local.join("src/sub/x.txt"), b"x").unwrap();
    let (mut p, _) = progress();
    let t = Instant::now();
    let w = transfer::upload(
        &fs,
        UploadRequest { local_paths: vec![local.join("src").to_string_lossy().into()], remote_dir: base.clone(), conflict: Conflict::Overwrite },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    let up = t.elapsed();
    assert!(w.is_empty(), "{w}");
    assert_eq!((p.rows, p.bytes, p.total), (2, big.len() as u64 + 1, Some(big.len() as u64 + 1)));

    // Same name again with "keep both": src (2).
    let (mut p, _) = progress();
    transfer::upload(
        &fs,
        UploadRequest { local_paths: vec![local.join("src/sub").to_string_lossy().into()], remote_dir: format!("{base}/src"), conflict: Conflict::Rename },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    let names: Vec<_> = fs.list(&format!("{base}/src")).await.unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"sub (2)".to_string()), "{names:?}");

    std::fs::create_dir_all(local.join("dl")).unwrap();
    let (mut p, _) = progress();
    let t = Instant::now();
    transfer::download(
        &fs,
        DownloadRequest { remote_paths: vec![format!("{base}/src")], local_dir: local.join("dl").to_string_lossy().into(), conflict: Conflict::Overwrite },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    let down = t.elapsed();
    assert_eq!(sha(&std::fs::read(local.join("dl/src/big.bin")).unwrap()), sha(&big));
    assert_eq!(std::fs::read(local.join("dl/src/sub (2)/x.txt")).unwrap(), b"x");
    eprintln!("20 MB: upload {up:?}, download {down:?}");

    // Skip leaves the existing local copy alone.
    std::fs::write(local.join("dl/c.txt"), b"locale").unwrap();
    let (mut p, _) = progress();
    let w = transfer::download(
        &fs,
        DownloadRequest { remote_paths: vec![format!("{base}/c.txt")], local_dir: local.join("dl").to_string_lossy().into(), conflict: Conflict::Skip },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    assert!(w.contains("c.txt"));
    assert_eq!(std::fs::read(local.join("dl/c.txt")).unwrap(), b"locale");

    // Cancelled upload: the destination is untouched and no temporary file stays.
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let mut seen = 0u64;
    let mut on_bytes = |n: u64| {
        seen += n;
        if seen > 1024 * 1024 {
            c2.cancel();
        }
    };
    let mut r = std::io::Cursor::new(big.clone());
    let e = fs.put(&mut r, &format!("{base}/c.txt"), CopyCtl { cancel: &cancel, on_bytes: &mut on_bytes }).await.unwrap_err();
    assert!(e.to_string().contains("annullato"));
    let (head, _) = fs.read_head(&format!("{base}/c.txt"), 10).await.unwrap();
    assert_eq!(head, b"b");
    assert!(fs.list(&base).await.unwrap().iter().all(|e| !e.name.contains("connector-part")));

    // The SSH server of a database connection, on the same pooled session.
    let via = files::open(pool.clone(), &cfg(DbKind::Mysql), ResolvedSecrets::default(), true).await.unwrap();
    assert_eq!(via.info().start, "/tmp");
    assert!(via.list(&base).await.unwrap().iter().any(|e| e.name == "src"));

    fs.remove(&base, &CancellationToken::new()).await.unwrap();
    assert!(fs.stat(&base).await.unwrap().is_none());

    // A dead session makes the handle report closed (AppState then reopens it).
    pool.close_all().await;
    for _ in 0..30 {
        if fs.is_closed() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(fs.is_closed());
    let _ = std::fs::remove_dir_all(&local);
}

/// Replacing files owned by other users / groups keeps owner, group and permissions
/// (fixtures in dev/sshd/Dockerfile).
#[tokio::test]
async fn sftp_keeps_ownership() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let fs = files::open(pool.clone(), &cfg(DbKind::Sftp), ResolvedSecrets::default(), false).await.unwrap();
    let owner = |dir: &'static str, name: &'static str| {
        let fs = &fs;
        async move {
            let e = fs.list(dir).await.unwrap().into_iter().find(|e| e.name == name).unwrap();
            (e.owner.unwrap(), e.group.unwrap(), e.mode.unwrap())
        }
    };
    let cases = [
        ("/srv/fx/a", ".env", ("dev", "www", 0o640)),
        ("/srv/fx/b", "shared.txt", ("root", "www", 0o664)),
        ("/srv/fx/c", "other.txt", ("dev", "other", 0o644)),
    ];
    for (dir, name, (u, g, m)) in cases {
        let text = format!("nuovo {}\n", uuid::Uuid::new_v4());
        put_bytes(&fs, &format!("{dir}/{name}"), text.as_bytes()).await;
        assert_eq!(owner(dir, name).await, (u.to_string(), g.to_string(), m), "{dir}/{name}");
        assert_eq!(fs.read_head(&format!("{dir}/{name}"), 100).await.unwrap().0, text.as_bytes(), "{dir}/{name}");
        assert_eq!(fs.list(dir).await.unwrap().len(), 1, "no temporary file left in {dir}");
    }
}

/// End of a large file (logs) and `php -l` on the server.
#[tokio::test]
async fn sftp_tail_and_php_lint() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let fs = files::open(pool.clone(), &cfg(DbKind::Sftp), ResolvedSecrets::default(), false).await.unwrap();
    let path = format!("/home/dev/tail-{}.log", uuid::Uuid::new_v4());
    let text: String = (0..20_000).map(|i| format!("[2026-11-07 10:00:00] local.INFO: riga {i}\n")).collect();
    put_bytes(&fs, &path, text.as_bytes()).await;
    let (bytes, size, offset) = fs.read_range(&path, true, 4096).await.unwrap();
    assert_eq!(size, text.len() as u64);
    assert_eq!(offset, size - 4096);
    assert!(String::from_utf8(bytes).unwrap().ends_with("riga 19999\n"));
    // Modification time (used to detect changes made by others before saving).
    let m1 = fs.stat_follow(&path).await.unwrap().unwrap().modified.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    put_bytes(&fs, &path, b"nuovo").await;
    assert!(fs.stat_follow(&path).await.unwrap().unwrap().modified.unwrap() > m1);
    fs.remove(&path, &CancellationToken::new()).await.unwrap();

    let FsHandle::Sftp(sftp) = &fs else { unreachable!() };
    let lint = |code: &str| {
        let code = code.to_string();
        async move {
            let (out, err, exit) = sftp.exec_stdin("php -n -d display_errors=1 -l 2>&1", code.into_bytes()).await.unwrap();
            files::parse_php_lint(&format!("{out}{err}"), exit)
        }
    };
    assert!(lint("<?php\necho 'ok';\n").await.ok);
    let bad = lint("<?php\nif (true) {\n  echo 'x'\n}\n").await;
    assert!(!bad.ok && !bad.unavailable && bad.line == Some(4), "{:?} {}", bad.line, bad.message);
    let (out, err, exit) = sftp.exec_stdin("PATH=/nonexistent php -l 2>&1", b"<?php".to_vec()).await.unwrap();
    assert!(files::parse_php_lint(&format!("{out}{err}"), exit).unavailable);
}

async fn read_all(fs: &FsHandle, path: &str) -> Vec<u8> {
    fs.read_head(path, 1 << 20).await.unwrap().0
}

/// Copy (with cp and through SFTP alone), size of a folder, compress and extract on the server.
#[tokio::test]
async fn sftp_copy_size_archives() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let fs = files::open(pool.clone(), &cfg(DbKind::Sftp), ResolvedSecrets::default(), false).await.unwrap();
    let cancel = CancellationToken::new();
    let base = format!("{}/it-ops-{}", fs.info().home, uuid::Uuid::new_v4());
    fs.mkdir(&base).await.unwrap();
    let a = format!("{base}/a dir");
    fs.mkdir(&a).await.unwrap();
    fs.mkdir(&format!("{a}/sub")).await.unwrap();
    put_bytes(&fs, &format!("{a}/x.txt"), b"x\n").await;
    put_bytes(&fs, &format!("{a}/sub/y 'q'.txt"), b"y\n").await;
    fs.chmod(&format!("{a}/x.txt"), 0o600).await.unwrap();
    let r = fs.shell(&format!("ln -s x.txt '{a}/link'"), &cancel).await.unwrap().unwrap();
    assert_eq!(r.code, Some(0), "{}", r.err);
    let link_target = |dir: String| {
        let fs = &fs;
        async move { fs.list(&dir).await.unwrap().into_iter().find(|e| e.name == "link").and_then(|e| e.target) }
    };

    // cp on the server: folder with content, permissions kept; never over something that exists.
    fs.copy(&a, &format!("{base}/b"), &cancel).await.unwrap();
    assert_eq!(read_all(&fs, &format!("{base}/b/sub/y 'q'.txt")).await, b"y\n");
    assert_eq!(fs.stat(&format!("{base}/b/x.txt")).await.unwrap().unwrap().mode, Some(0o600));
    assert_eq!(link_target(format!("{base}/b")).await.as_deref(), Some("x.txt"));
    assert!(fs.copy(&a, &format!("{base}/b"), &cancel).await.unwrap_err().to_string().contains("esiste già"));

    // Without a shell: the same through SFTP.
    let FsHandle::Sftp(sftp) = &fs else { panic!("sftp") };
    files::ops::copy_sftp(sftp, &a, &format!("{base}/c"), &cancel).await.unwrap();
    assert_eq!(read_all(&fs, &format!("{base}/c/sub/y 'q'.txt")).await, b"y\n");
    assert_eq!(fs.stat(&format!("{base}/c/x.txt")).await.unwrap().unwrap().mode, Some(0o600));
    // The link made again through SFTP points where the original does (OpenSSH's argument order).
    assert_eq!(link_target(format!("{base}/c")).await.as_deref(), Some("x.txt"));

    let size = fs.dir_size(&a, &cancel).await.unwrap();
    assert_eq!((size.files, size.on_disk), (2, true));
    assert!(size.bytes > 0);

    // tar.gz next to the folder; extracted again it is a single folder: «a dir 2».
    let tgz = fs.compress(&[a.clone()], false, &cancel).await.unwrap();
    assert_eq!(tgz, format!("{base}/a dir.tar.gz"));
    let out = fs.extract(&tgz, &cancel).await.unwrap();
    assert_eq!(out, format!("{base}/a dir 2"));
    assert_eq!(read_all(&fs, &format!("{out}/sub/y 'q'.txt")).await, b"y\n");
    // Several items: «Archivio.tar.gz», extracted into a folder named as the archive.
    let many = fs.compress(&[format!("{base}/b"), format!("{base}/c")], false, &cancel).await.unwrap();
    assert_eq!(many, format!("{base}/Archivio.tar.gz"));
    assert_eq!(fs.extract(&many, &cancel).await.unwrap(), format!("{base}/Archivio"));
    assert!(fs.stat(&format!("{base}/Archivio/c/x.txt")).await.unwrap().is_some());
    // No temporary folder left behind.
    assert!(!fs.list(&base).await.unwrap().iter().any(|e| e.name.starts_with(".skipper-estrai")));

    // zip is not installed on the dev server: a clear error, no archive left.
    let e = fs.compress(&[a.clone()], true, &cancel).await.unwrap_err().to_string();
    assert!(e.contains("zip non è installato"), "{e}");
    assert!(fs.stat(&format!("{base}/a dir.zip")).await.unwrap().is_none());

    // A zip with one file: the file next to it.
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        w.start_file("solo.txt", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut w, b"zip\n").unwrap();
        w.finish().unwrap();
    }
    put_bytes(&fs, &format!("{base}/pacco.zip"), buf.get_ref()).await;
    assert_eq!(fs.extract(&format!("{base}/pacco.zip"), &cancel).await.unwrap(), format!("{base}/solo.txt"));
    assert_eq!(read_all(&fs, &format!("{base}/solo.txt")).await, b"zip\n");

    fs.remove(&base, &cancel).await.unwrap();
}
