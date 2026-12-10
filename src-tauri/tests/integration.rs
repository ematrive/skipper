//! Integration tests against the docker environment in ../dev (run `dev/setup.sh` first).
//! Enabled only with CONNECTOR_IT=1:  CONNECTOR_IT=1 cargo test --test integration
use std::path::PathBuf;

use connector_lib::drivers::{self, DbHandle};
use connector_lib::error::AppError;
use connector_lib::model::*;
use connector_lib::secrets;
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn key_path() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../dev/ssh/id_ed25519")
        .canonicalize()
        .expect("run dev/setup.sh first")
        .to_string_lossy()
        .into_owned()
}

fn ssh_cfg() -> SshConfig {
    SshConfig {
        host: "127.0.0.1".into(),
        port: 2222,
        user: "dev".into(),
        auth: SshAuth::Key { path: key_path() },
    }
}

fn temp_known_hosts() -> PathBuf {
    let p = std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_file(&p);
    p
}

fn conn(kind: DbKind, host: &str, user: &str) -> ConnectionConfig {
    ConnectionConfig {
        id: String::new(),
        server_id: String::new(),
        server_name: String::new(),
        name: format!("{kind:?}"),
        kind,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: host.into(),
        port: 0,
        username: user.into(),
        database: Some("sinlog".into()),
        sqlite_path: None,
        redis_db: Some(0),
        tls_insecure: None,
        ssh: Some(ssh_cfg()),
        notes: String::new(),
        app_path: None,
        start_path: None,
        s3: None,
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

fn pw(p: &str) -> ResolvedSecrets {
    ResolvedSecrets { db_password: Some(p.into()), ssh_secret: None }
}

#[tokio::test]
async fn mysql_postgres_redis_through_ssh() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(temp_known_hosts()), HostKeyPolicy::AcceptNew);

    let my = drivers::open(pool.clone(), conn(DbKind::Mysql, "mysql", "sinlog"), pw("sinlogpw")).await.unwrap();
    assert!(my.server_version.starts_with("MySQL 8.4"), "{}", my.server_version);
    if let DbHandle::Mysql(p) = &my.handle {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM types_demo").fetch_one(p).await.unwrap();
        assert_eq!(n, 2);
    }

    let pg = drivers::open(pool.clone(), conn(DbKind::Postgres, "postgres", "sinlog"), pw("sinlogpw")).await.unwrap();
    assert!(pg.server_version.starts_with("PostgreSQL 16"), "{}", pg.server_version);

    let mut rc = conn(DbKind::Redis, "redis", "");
    rc.database = None;
    let rd = drivers::open(pool.clone(), rc, pw("redispw")).await.unwrap();
    assert!(rd.server_version.starts_with("Redis 8"), "{}", rd.server_version);
    if let DbHandle::Redis(h) = &rd.handle {
        let pong: String = h.query(0, &redis::cmd("PING")).await.unwrap();
        assert_eq!(pong, "PONG");
    }

    // Wrong password gives an error, not a hang.
    let bad = drivers::open(pool.clone(), conn(DbKind::Mysql, "mysql", "sinlog"), pw("nope")).await;
    assert!(bad.is_err());

    // Unreachable remote host behind SSH: clear error.
    let err = drivers::open(pool.clone(), conn(DbKind::Mysql, "doesnotexist", "x"), pw("x"))
        .await
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("non riesce a raggiungere"), "{err:#}");
}

#[tokio::test]
async fn ssh_exec_and_unknown_host_key() {
    if !enabled() {
        return;
    }
    let kh = temp_known_hosts();
    let target = SshTarget { config: ssh_cfg(), secret: None, forward_agent: false };

    // Ask policy: unknown host is rejected with a fingerprint...
    let ask = SshPool::new(Some(kh.clone()), HostKeyPolicy::Ask);
    let err = ask.get(&target).await.err().expect("must fail");
    match err.downcast::<AppError>().expect("AppError") {
        AppError::HostKeyUnknown { fingerprint, .. } => assert!(fingerprint.starts_with("SHA256:")),
        other => panic!("unexpected {other:?}"),
    }
    // ...then trusted, and the next connection works.
    ask.trust_pending("127.0.0.1", 2222).unwrap();
    let s = ask.get(&target).await.unwrap();
    let out = s.exec("echo hello; echo oops >&2; exit 3").await.unwrap();
    assert_eq!(out.stdout.trim(), "hello");
    assert_eq!(out.stderr.trim(), "oops");
    assert_eq!(out.exit_code, Some(3));

    // Tampered known_hosts: changed key is detected.
    let content = std::fs::read_to_string(&kh).unwrap();
    let tampered: String = content
        .lines()
        .map(|l| {
            let mut parts: Vec<&str> = l.split(' ').collect();
            if parts.len() >= 3 {
                // Same algorithm, different key.
                parts[2] = "AAAAC3NzaC1lZDI1NTE5AAAAIGjfDwmSaYjRUOdlTD3wUFxrQ1xG/nIvWgjX1lJOk5bF";
            }
            parts.join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&kh, tampered).unwrap();
    let fresh = SshPool::new(Some(kh), HostKeyPolicy::Ask);
    let err = fresh.get(&target).await.err().expect("must fail");
    assert!(
        matches!(err.downcast::<AppError>().unwrap(), AppError::HostKeyChanged { .. }),
        "changed key not detected"
    );
}

#[tokio::test]
async fn keychain_roundtrip() {
    if !enabled() {
        return;
    }
    let id = format!("test-{}", uuid::Uuid::new_v4());
    assert_eq!(secrets::get(&id, secrets::DB_PASSWORD).await.unwrap(), None);
    secrets::set(&id, secrets::DB_PASSWORD, "s3cr3t").await.unwrap();
    assert_eq!(secrets::get(&id, secrets::DB_PASSWORD).await.unwrap().as_deref(), Some("s3cr3t"));
    secrets::delete(&id, secrets::DB_PASSWORD).await.unwrap();
    assert_eq!(secrets::get(&id, secrets::DB_PASSWORD).await.unwrap(), None);
}

/// Opt-in (CONNECTOR_IT_AGENT=1): needs an ssh-agent with dev/ssh/id_ed25519 loaded (see README).
#[tokio::test]
async fn ssh_agent_auth() {
    if !enabled() || std::env::var("CONNECTOR_IT_AGENT").is_err() {
        return;
    }
    let pool = SshPool::new(Some(temp_known_hosts()), HostKeyPolicy::AcceptNew);
    let mut c = conn(DbKind::Mysql, "mysql", "sinlog");
    c.ssh.as_mut().unwrap().auth = SshAuth::Agent;
    let my = drivers::open(pool, c, pw("sinlogpw")).await.unwrap();
    assert!(my.server_version.starts_with("MySQL"));
}

#[tokio::test]
async fn sqlite_local_file_with_space() {
    if !enabled() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector sqlite {}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("my db #1.sqlite");
    {
        let opts = sqlx::sqlite::SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let p = sqlx::SqlitePool::connect_with(opts).await.unwrap();
        sqlx::query("CREATE TABLE t(x)").execute(&p).await.unwrap();
        p.close().await;
    }
    let mut c = conn(DbKind::Sqlite, "", "");
    c.ssh = None;
    c.sqlite_path = Some(path.to_string_lossy().into_owned());
    let s = drivers::open(SshPool::new(None, HostKeyPolicy::Ask), c, ResolvedSecrets::default()).await.unwrap();
    assert!(s.server_version.starts_with("SQLite"));
    // Missing file is an error, not a silently created empty DB.
    let mut missing = conn(DbKind::Sqlite, "", "");
    missing.ssh = None;
    missing.sqlite_path = Some(dir.join("nope.sqlite").to_string_lossy().into_owned());
    assert!(drivers::open(SshPool::new(None, HostKeyPolicy::Ask), missing, ResolvedSecrets::default()).await.is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// A host that accepts TCP but never answers must not block sessions to other hosts.
#[tokio::test]
async fn slow_host_does_not_block_pool() {
    if !enabled() {
        return;
    }
    let blackhole = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bport = blackhole.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut keep = vec![];
        loop {
            let (s, _) = blackhole.accept().await.unwrap();
            keep.push(s);
        }
    });
    let pool = SshPool::new(Some(temp_known_hosts()), HostKeyPolicy::AcceptNew);
    let mut slow_cfg = ssh_cfg();
    slow_cfg.port = bport;
    let slow = SshTarget { config: slow_cfg, secret: None, forward_agent: false };
    let p2 = pool.clone();
    tokio::spawn(async move {
        let _ = p2.get(&slow).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let start = std::time::Instant::now();
    pool.get(&SshTarget { config: ssh_cfg(), secret: None, forward_agent: false }).await.unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(2), "blocked by the slow host");
}
