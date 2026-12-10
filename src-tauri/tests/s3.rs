//! S3 browsing and transfers against dev/ versitygw (127.0.0.1:17070, and s3:7070 from sshd).
//! `docker compose --profile extra up -d --wait sshd s3`, then CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::files::transfer::{self, Conflict, DownloadRequest, UploadRequest};
use connector_lib::files::{self, CopyCtl, FsHandle};
use connector_lib::jobs::Progress;
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(endpoint: &str, bucket: Option<&str>, ssh: bool) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: "s3".into(),
        server_id: String::new(),
        server_name: String::new(),
        name: "s3".into(),
        kind: DbKind::S3,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: String::new(),
        port: 0,
        username: "connector".into(),
        database: None,
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: ssh.then(|| SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
        notes: String::new(),
        app_path: None,
        start_path: None,
        s3: Some(S3Options { endpoint: endpoint.into(), region: "us-east-1".into(), bucket: bucket.map(String::from), path_style: true }),
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

fn secrets() -> ResolvedSecrets {
    ResolvedSecrets { db_password: Some("connector-dev-secret".into()), ssh_secret: None }
}

fn progress() -> Progress {
    Progress::new(Arc::new(|_| {}))
}

async fn put_bytes(fs: &FsHandle, path: &str, data: &[u8]) {
    let cancel = CancellationToken::new();
    let mut r = std::io::Cursor::new(data.to_vec());
    fs.put(&mut r, path, CopyCtl { cancel: &cancel, on_bytes: &mut |_| {} }).await.unwrap();
}

#[tokio::test]
async fn s3_browse_and_transfer() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let fs = files::open(pool.clone(), &cfg("http://127.0.0.1:17070", None, false), secrets(), false).await.unwrap();
    let bucket = format!("it-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let b = format!("/{bucket}");

    // "New folder" at the account root creates a bucket.
    fs.mkdir(&b).await.unwrap();
    assert!(fs.list("/").await.unwrap().iter().any(|e| e.name == bucket && e.dir));

    // Small and multipart (20 MB = 3 parts) uploads, listing, stat, partial read.
    put_bytes(&fs, &format!("{b}/a b+c.txt"), b"ciao S3").await;
    let big: Vec<u8> = (0..20 * 1024 * 1024u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    put_bytes(&fs, &format!("{b}/dir/big.bin"), &big).await;
    let l = fs.list(&b).await.unwrap();
    let names: Vec<_> = l.iter().map(|e| (e.name.as_str(), e.dir)).collect();
    assert!(names.contains(&("a b+c.txt", false)) && names.contains(&("dir", true)), "{names:?}");
    let st = fs.stat(&format!("{b}/dir/big.bin")).await.unwrap().unwrap();
    assert_eq!(st.size, big.len() as u64);
    assert!(fs.stat(&format!("{b}/dir")).await.unwrap().unwrap().dir);
    let (t, _, off) = fs.read_range(&format!("{b}/dir/big.bin"), true, 1000).await.unwrap();
    assert_eq!((t.as_slice(), off), (&big[big.len() - 1000..], big.len() as u64 - 1000));
    assert!(fs.stat(&format!("{b}/missing")).await.unwrap().is_none());
    let (head, size) = fs.read_head(&format!("{b}/a b+c.txt"), 4).await.unwrap();
    assert_eq!((head.as_slice(), size), (&b"ciao"[..], 7));

    // Rename a file (copy + delete) and a folder.
    fs.rename(&format!("{b}/a b+c.txt"), &format!("{b}/renamed.txt")).await.unwrap();
    assert!(fs.stat(&format!("{b}/a b+c.txt")).await.unwrap().is_none());
    fs.mkdir(&format!("{b}/empty")).await.unwrap();
    assert!(fs.list(&format!("{b}/empty")).await.unwrap().is_empty());
    fs.rename(&format!("{b}/dir"), &format!("{b}/dir2")).await.unwrap();
    assert_eq!(fs.list(&format!("{b}/dir2")).await.unwrap()[0].name, "big.bin");

    // Download the folder and compare.
    let local = std::env::temp_dir().join(format!("s3-it-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&local).unwrap();
    let mut p = progress();
    transfer::download(
        &fs,
        DownloadRequest { remote_paths: vec![format!("{b}/dir2")], local_dir: local.to_string_lossy().into(), conflict: Conflict::Overwrite },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    assert!(std::fs::read(local.join("dir2/big.bin")).unwrap() == big);

    // Upload a local folder back.
    std::fs::create_dir_all(local.join("up/sub")).unwrap();
    std::fs::write(local.join("up/sub/x.txt"), b"x").unwrap();
    let mut p = progress();
    transfer::upload(&fs, UploadRequest { local_paths: vec![local.join("up").to_string_lossy().into()], remote_dir: b.clone(), conflict: Conflict::Overwrite }, CancellationToken::new(), &mut p)
        .await
        .unwrap();
    assert_eq!(fs.read_head(&format!("{b}/up/sub/x.txt"), 10).await.unwrap().0, b"x");

    // A cancelled multipart upload leaves nothing behind.
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let mut r = std::io::Cursor::new(big.clone());
    let e = fs
        .put(&mut r, &format!("{b}/cancelled.bin"), CopyCtl { cancel: &cancel, on_bytes: &mut |_| c2.cancel() })
        .await
        .unwrap_err();
    assert!(e.to_string().contains("annullato"), "{e}");
    assert!(fs.stat(&format!("{b}/cancelled.bin")).await.unwrap().is_none());

    // Wrong secret: readable error.
    let bad = files::open(pool.clone(), &cfg("http://127.0.0.1:17070", None, false), ResolvedSecrets { db_password: Some("nope".into()), ssh_secret: None }, false).await.unwrap();
    let e = bad.list("/").await.unwrap_err().to_string();
    assert!(e.contains("secret") || e.contains("permesso"), "{e}");

    // Same storage through the SSH tunnel (endpoint as seen from the SSH server), fixed bucket.
    let tunneled = files::open(pool.clone(), &cfg("http://s3:7070", Some(&bucket), true), secrets(), false).await.unwrap();
    let names: Vec<_> = tunneled.list("/").await.unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"renamed.txt".to_string()), "{names:?}");

    // Copy on the server: an object and a folder; size of a folder and of the whole bucket.
    let cancel = CancellationToken::new();
    fs.copy(&format!("{b}/renamed.txt"), &format!("{b}/renamed copia.txt"), &cancel).await.unwrap();
    assert_eq!(fs.read_head(&format!("{b}/renamed copia.txt"), 20).await.unwrap().0, b"ciao S3");
    fs.copy(&format!("{b}/up"), &format!("{b}/up2"), &cancel).await.unwrap();
    assert_eq!(fs.read_head(&format!("{b}/up2/sub/x.txt"), 10).await.unwrap().0, b"x");
    assert!(fs.copy(&format!("{b}/up"), &format!("{b}/up2"), &cancel).await.unwrap_err().to_string().contains("esiste già"));
    let size = fs.dir_size(&format!("{b}/dir2"), &cancel).await.unwrap();
    assert_eq!((size.bytes, size.files, size.on_disk), (big.len() as u64, 1, false));
    assert!(fs.dir_size(&b, &cancel).await.unwrap().files >= 5);

    // Clean up (folders recursively; the bucket itself stays: versitygw folder, harmless).
    for p in ["dir2", "up", "up2", "empty", "renamed.txt", "renamed copia.txt"] {
        fs.remove(&format!("{b}/{p}"), &CancellationToken::new()).await.unwrap();
    }
    assert!(fs.list(&b).await.unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&local);
}

/// HTTPS against real AWS with a fake key: TLS handshake, platform certificate verifier and
/// error mapping. Needs the internet: CONNECTOR_NET=1.
#[tokio::test]
async fn s3_aws_https_error() {
    if std::env::var("CONNECTOR_NET").is_err() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let mut c = cfg("", None, false);
    c.username = "AKIAIOSFODNN7EXAMPLE".into();
    c.s3.as_mut().unwrap().region = "eu-south-1".into();
    c.s3.as_mut().unwrap().path_style = false;
    let fs = files::open(pool, &c, secrets(), false).await.unwrap();
    let e = fs.list("/").await.unwrap_err().to_string();
    assert!(e.contains("access key ID non riconosciuta"), "{e}");
}
