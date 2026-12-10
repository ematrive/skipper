//! Dump / restore / export / copy against dev/ through sshd. Enabled with CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use connector_lib::drivers::copy::{copy, Anon, ColumnMap, CopyRequest};
use connector_lib::drivers::dump::{dump, restore, DumpFormat, DumpMode, DumpRequest, RestoreRequest};
use connector_lib::drivers::export::export_tables_zip;
use connector_lib::drivers::export::{export, ExportFormat, ExportRequest};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::jobs::{JobEvent, Progress};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn ssh() -> SshConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }
}

fn cfg(kind: DbKind, host: &str) -> ConnectionConfig {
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
        username: "sinlog".into(),
        database: Some("sinlog".into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(ssh()),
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

fn pool() -> Arc<SshPool> {
    SshPool::new(Some(std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew)
}

fn progress() -> (Progress, Arc<Mutex<Vec<JobEvent>>>) {
    let ev: Arc<Mutex<Vec<JobEvent>>> = Default::default();
    let e = ev.clone();
    (Progress::new(Arc::new(move |x| e.lock().unwrap().push(x))), ev)
}

fn tmp(name: &str) -> String {
    std::env::temp_dir().join(format!("connector-{}-{name}", uuid::Uuid::new_v4().simple())).to_string_lossy().into_owned()
}

async fn sql(c: &OpenConnection, q: &str) {
    let out = c.run_query("t", None, q.into(), 100, "q").await.unwrap();
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

async fn rows(c: &OpenConnection, q: &str) -> Vec<Vec<Option<String>>> {
    c.fetch(q.into(), 1000).await.unwrap().rows
}

#[tokio::test]
async fn mysql_dump_restore_export_copy() {
    if !enabled() {
        return;
    }
    let pool = pool();
    let my = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql"), pw("sinlogpw")).await.unwrap());
    sql(&my, "DROP TABLE IF EXISTS p4_src").await;
    sql(&my, "CREATE TABLE p4_src (id INT PRIMARY KEY, email VARCHAR(100), note TEXT, data BLOB) DEFAULT CHARSET=utf8mb4").await;
    sql(&my, "INSERT INTO p4_src VALUES (1,'mario@x.it','àccénto, \"virgolette\"\nriga',X'FF00'),(2,'luca@x.it',NULL,NULL)").await;
    let mut ins = String::from("INSERT INTO p4_src (id, email) VALUES ");
    ins.push_str(&(3..=1200).map(|i| format!("({i},'u{i}@x.it')")).collect::<Vec<_>>().join(","));
    sql(&my, &ins).await;

    // Dump through SSH (tool on the server), gzip on the wire.
    let path = tmp("dump.sql.gz");
    let req = DumpRequest {
        format: DumpFormat::SqlGz,
        separator: None,
        schema: "sinlog".into(),
        tables: vec!["p4_src".into()],
        mode: DumpMode::Full,
        container: None,
        routines: false,
        path: path.clone(),
    };
    let (mut p, ev) = progress();
    let warn = dump(&pool, &my, &pw("sinlogpw"), &req, CancellationToken::new(), &mut p).await.unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..2], &[0x1f, 0x8b], "gzip; warnings: {warn}");
    assert!(p.bytes as usize == bytes.len());
    assert!(!PathBuf::from(format!("{path}.part")).exists());
    let _ = ev;

    // Same dump uncompressed: decompressed locally while downloading.
    let plain = tmp("dump.sql");
    let (mut pp, _) = progress();
    dump(&pool, &my, &pw("sinlogpw"), &DumpRequest { format: DumpFormat::Sql, path: plain.clone(), ..req.clone() }, CancellationToken::new(), &mut pp)
        .await
        .unwrap();
    let text = std::fs::read_to_string(&plain).unwrap();
    assert!(text.contains("CREATE TABLE `p4_src`") && text.contains("u1200@x.it"), "{}", &text[..text.len().min(300)]);

    // Tables as a .zip of CSV / JSON (data only).
    for (f, ext) in [(ExportFormat::Csv, "csv"), (ExportFormat::Json, "json")] {
        let zpath = tmp(&format!("tables.{ext}.zip"));
        let (mut pz, _) = progress();
        export_tables_zip(my.clone(), "sinlog", &["p4_src".into()], f, ";", &zpath, CancellationToken::new(), &mut pz).await.unwrap();
        assert_eq!(pz.rows, 1200);
        assert!(!PathBuf::from(format!("{zpath}.part")).exists());
        let mut ar = zip::ZipArchive::new(std::fs::File::open(&zpath).unwrap()).unwrap();
        assert_eq!(ar.len(), 1);
        let mut body = String::new();
        std::io::Read::read_to_string(&mut ar.by_name(&format!("p4_src.{ext}")).unwrap(), &mut body).unwrap();
        if ext == "csv" {
            assert!(body.starts_with("\u{feff}id;email;note;data\r\n1;mario@x.it;\"àccénto, \"\"virgolette\"\"\nriga\";0xff00\r\n"), "{}", &body[..200]);
        } else {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(v.as_array().unwrap().len(), 1200);
        }
    }
    let missing = tmp("missing.zip");
    let (mut pm, _) = progress();
    assert!(export_tables_zip(my.clone(), "sinlog", &["no_such_table".into()], ExportFormat::Csv, ",", &missing, CancellationToken::new(), &mut pm).await.is_err());
    assert!(!PathBuf::from(&missing).exists() && !PathBuf::from(format!("{missing}.part")).exists());

    // Wrong password: error, no file left behind.
    let bad_path = tmp("bad.sql.gz");
    let (mut p2, _) = progress();
    let err = dump(&pool, &my, &pw("nope"), &DumpRequest { path: bad_path.clone(), ..req.clone() }, CancellationToken::new(), &mut p2)
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("dump"), "{err:#}");
    assert!(!PathBuf::from(&bad_path).exists());
    assert!(!PathBuf::from(format!("{bad_path}.part")).exists());

    // Restore after dropping the table.
    sql(&my, "DROP TABLE p4_src").await;
    let (mut p3, _) = progress();
    restore(&pool, &my, &pw("sinlogpw"), &RestoreRequest { schema: "sinlog".into(), container: None, path: path.clone() }, CancellationToken::new(), &mut p3)
        .await
        .unwrap();
    assert_eq!(p3.total, Some(bytes.len() as u64));
    let r = rows(&my, "SELECT COUNT(*), MAX(id) FROM p4_src").await;
    assert_eq!(r[0], vec![Some("1200".into()), Some("1200".into())]);
    let r = rows(&my, "SELECT note, HEX(data) FROM p4_src WHERE id=1").await;
    assert_eq!(r[0], vec![Some("àccénto, \"virgolette\"\nriga".into()), Some("FF00".into())]);

    // A broken SQL file makes the restore fail.
    let broken = tmp("broken.sql");
    std::fs::write(&broken, "SELECT 1;\nTHIS IS NOT SQL;\n").unwrap();
    let (mut p4, _) = progress();
    assert!(restore(&pool, &my, &pw("sinlogpw"), &RestoreRequest { schema: "sinlog".into(), container: None, path: broken }, CancellationToken::new(), &mut p4)
        .await
        .is_err());

    // Export: CSV / JSON / SQL.
    for (fmt, ext) in [(ExportFormat::Csv, "csv"), (ExportFormat::Json, "json"), (ExportFormat::Sql, "sql")] {
        let out = tmp(&format!("export.{ext}"));
        let (mut p, _) = progress();
        export(
            my.clone(),
            ExportRequest {
                schema: Some("sinlog".into()),
                sql: "SELECT id, email, note, data FROM p4_src ORDER BY id".into(),
                format: fmt,
                path: out.clone(),
                table_name: Some("p4_src".into()),
                separator: None,
            },
            CancellationToken::new(),
            &mut p,
        )
        .await
        .unwrap();
        assert_eq!(p.rows, 1200);
        let text = std::fs::read_to_string(&out).unwrap();
        match fmt {
            ExportFormat::Csv => assert!(text.starts_with("\u{feff}id,email,note,data\r\n1,mario@x.it,\"àccénto, \"\"virgolette\"\"\nriga\",0xff00\r\n"), "{}", &text[..120]),
            ExportFormat::Json => {
                let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                assert_eq!(v.as_array().unwrap().len(), 1200);
                assert_eq!(v[0]["id"], 1);
            }
            ExportFormat::Sql => {
                assert_eq!(text.matches("INSERT INTO").count(), 12);
                assert!(text.contains("X'ff00'"));
            }
        }
    }

    // Copy MySQL → Postgres with anonymisation, truncating the target.
    let pg = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres"), pw("sinlogpw")).await.unwrap());
    sql(&pg, "DROP TABLE IF EXISTS p4_dst").await;
    sql(&pg, "CREATE TABLE p4_dst (id integer PRIMARY KEY, email text, note text, data bytea)").await;
    sql(&pg, "INSERT INTO p4_dst VALUES (9999, 'old', NULL, NULL)").await;
    let m = |s: &str, rule: Anon| ColumnMap { source: s.into(), target: s.into(), rule };
    let (mut p, _) = progress();
    let n = copy(
        my.clone(),
        pg.clone(),
        CopyRequest {
            source_schema: "sinlog".into(),
            source_table: "p4_src".into(),
            filter: Some("id <= 1000".into()),
            target_schema: "public".into(),
            target_table: "p4_dst".into(),
            columns: vec![m("id", Anon::None), m("email", Anon::Email), m("note", Anon::None), m("data", Anon::None)],
            truncate: true,
            disable_fk: false,
            batch: Some(300),
            ..Default::default()
        },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    assert_eq!(n, 1000);
    assert_eq!(p.total, Some(1000));
    let r = rows(&pg, "SELECT COUNT(*), MIN(id), MAX(id) FROM p4_dst").await;
    assert_eq!(r[0], vec![Some("1000".into()), Some("1".into()), Some("1000".into())]);
    let r = rows(&pg, "SELECT email, note, encode(data, 'hex') FROM p4_dst WHERE id = 1").await;
    assert!(r[0][0].as_deref().unwrap().ends_with("@example.invalid"));
    assert_eq!(r[0][1].as_deref(), Some("àccénto, \"virgolette\"\nriga"));
    assert_eq!(r[0][2].as_deref(), Some("ff00"));

    // Postgres dump + restore through SSH.
    let pg_path = tmp("pg.sql.gz");
    let (mut p, _) = progress();
    dump(
        &pool,
        &pg,
        &pw("sinlogpw"),
        &DumpRequest { format: DumpFormat::SqlGz, separator: None, schema: "public".into(), tables: vec!["p4_dst".into()], mode: DumpMode::Full, container: None, routines: false, path: pg_path.clone() },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    sql(&pg, "DROP TABLE p4_dst").await;
    let (mut p, _) = progress();
    restore(&pool, &pg, &pw("sinlogpw"), &RestoreRequest { schema: "public".into(), container: None, path: pg_path }, CancellationToken::new(), &mut p)
        .await
        .unwrap();
    let r = rows(&pg, "SELECT COUNT(*) FROM p4_dst").await;
    assert_eq!(r[0][0].as_deref(), Some("1000"));

    // Copy into a local SQLite file, then snapshot it with VACUUM INTO.
    let db = tmp("copy.db");
    std::fs::File::create(&db).unwrap();
    let mut sc = cfg(DbKind::Sqlite, "");
    sc.ssh = None;
    sc.sqlite_path = Some(db.clone());
    let lite = Arc::new(drivers::open(pool.clone(), sc, pw("")).await.unwrap());
    sql(&lite, "CREATE TABLE p4_lite (id INTEGER PRIMARY KEY, email TEXT, data BLOB)").await;
    let (mut p, _) = progress();
    copy(
        my.clone(),
        lite.clone(),
        CopyRequest {
            source_schema: "sinlog".into(),
            source_table: "p4_src".into(),
            filter: None,
            target_schema: "main".into(),
            target_table: "p4_lite".into(),
            columns: vec![m("id", Anon::None), m("email", Anon::Null), m("data", Anon::None)],
            truncate: false,
            disable_fk: true,
            batch: None,
            ..Default::default()
        },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    let r = rows(&lite, "SELECT COUNT(*), COUNT(email) FROM p4_lite").await;
    assert_eq!(r[0], vec![Some("1200".into()), Some("0".into())]);
    let r = rows(&lite, "SELECT hex(data) FROM p4_lite WHERE id = 1").await;
    assert_eq!(r[0][0].as_deref(), Some("FF00"));
    let snap = tmp("snap.db");
    let (mut p, _) = progress();
    dump(
        &pool,
        &lite,
        &pw(""),
        &DumpRequest { format: DumpFormat::SqlGz, separator: None, schema: "main".into(), tables: vec![], mode: DumpMode::Full, container: None, routines: false, path: snap.clone() },
        CancellationToken::new(),
        &mut p,
    )
    .await
    .unwrap();
    assert!(std::fs::metadata(&snap).unwrap().len() > 0);

    // Cancellation stops a running copy.
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (mut p, _) = progress();
    let err = copy(
        my.clone(),
        pg.clone(),
        CopyRequest {
            source_schema: "sinlog".into(),
            source_table: "p4_src".into(),
            filter: None,
            target_schema: "public".into(),
            target_table: "p4_dst".into(),
            columns: vec![m("id", Anon::None)],
            truncate: false,
            disable_fk: false,
            batch: None,
            ..Default::default()
        },
        cancel,
        &mut p,
    )
    .await
    .unwrap_err();
    assert!(format!("{err:#}").contains("annullat"), "{err:#}");

    sql(&my, "DROP TABLE p4_src").await;
    sql(&pg, "DROP TABLE p4_dst").await;
}

/// The production path: Oracle's MySQL 8.4 tools via `docker exec` (here run locally
/// against the dev container — never the user's own `mysql` container).
#[tokio::test]
async fn docker_mode_with_mysql84_tools() {
    if !enabled() {
        return;
    }
    const C: &str = "connector-dev-mysql-1";
    let pool = pool();
    let mut my = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql"), pw("sinlogpw")).await.unwrap();
    // Queries still go through the SSH tunnel; dump/restore commands run on this machine.
    my.ssh = None;
    sql(&my, "DROP TABLE IF EXISTS p4_docker").await;
    sql(&my, "CREATE TABLE p4_docker (id INT PRIMARY KEY, v VARCHAR(20)) DEFAULT CHARSET=utf8mb4").await;
    sql(&my, "INSERT INTO p4_docker VALUES (1, 'perché')").await;

    let path = tmp("docker.sql.gz");
    let req = DumpRequest {
        format: DumpFormat::SqlGz,
        separator: None,
        schema: "sinlog".into(),
        tables: vec!["p4_docker".into()],
        mode: DumpMode::Full,
        container: Some(C.into()),
        routines: true,
        path: path.clone(),
    };
    let (mut p, _) = progress();
    dump(&pool, &my, &pw("sinlogpw"), &req, CancellationToken::new(), &mut p).await.unwrap();
    let text = String::from_utf8(std::process::Command::new("gzip").arg("-dc").arg(&path).output().unwrap().stdout).unwrap();
    assert!(text.contains("CREATE TABLE `p4_docker`"), "{}", &text[..text.len().min(500)]);
    assert!(text.contains("perché"));
    assert!(!text.contains("GTID_PURGED"), "GTID statements must be disabled");
    let top = String::from_utf8(std::process::Command::new("docker").args(["exec", C, "sh", "-c", "ls /tmp"]).output().unwrap().stdout).unwrap();
    assert!(!top.contains("connector-"), "pid file left behind: {top}");

    sql(&my, "DROP TABLE p4_docker").await;
    let (mut p, _) = progress();
    restore(&pool, &my, &pw("sinlogpw"), &RestoreRequest { schema: "sinlog".into(), container: Some(C.into()), path }, CancellationToken::new(), &mut p)
        .await
        .unwrap();
    let r = rows(&my, "SELECT v FROM p4_docker WHERE id = 1").await;
    assert_eq!(r[0][0].as_deref(), Some("perché"));

    // Cancelling must stop the tool inside the container too.
    let slow = tmp("slow.sql");
    std::fs::write(&slow, "SELECT SLEEP(60);\n").unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        c2.cancel();
    });
    let (mut p, _) = progress();
    let started = std::time::Instant::now();
    let err = restore(&pool, &my, &pw("sinlogpw"), &RestoreRequest { schema: "sinlog".into(), container: Some(C.into()), path: slow }, cancel, &mut p)
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("annullat"), "{err:#}");
    assert!(started.elapsed().as_secs() < 30);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let ps = String::from_utf8(std::process::Command::new("docker").args(["top", C]).output().unwrap().stdout).unwrap();
    assert!(!ps.contains("--default-character-set"), "mysql client survived the cancel:\n{ps}");

    // Wrong password through docker: clear failure.
    let (mut p, _) = progress();
    let err = dump(&pool, &my, &pw("nope"), &DumpRequest { path: tmp("bad.sql.gz"), ..req }, CancellationToken::new(), &mut p).await.unwrap_err();
    assert!(format!("{err:#}").contains("Access denied"), "{err:#}");
    sql(&my, "DROP TABLE p4_docker").await;
}
