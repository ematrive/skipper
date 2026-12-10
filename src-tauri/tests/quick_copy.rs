//! Quick copy (drag & drop / context menu): selected keys, conflict modes, table creation.
//! The SQLite part always runs; MySQL / Postgres need dev/ (CONNECTOR_IT=1).
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::copy::{quick_copy, OnConflict, QuickCopyRequest, QuickItem};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::jobs::Progress;
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn cfg(kind: DbKind) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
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
        host: match kind {
            DbKind::Mysql => "mysql".into(),
            _ => "postgres".into(),
        },
        port: 0,
        username: "sinlog".into(),
        database: Some("sinlog".into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: (kind != DbKind::Sqlite).then(|| SshConfig {
            host: "127.0.0.1".into(),
            port: 2222,
            user: "dev".into(),
            auth: SshAuth::Key { path: key.to_string_lossy().into_owned() },
        }),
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

fn pool() -> Arc<SshPool> {
    SshPool::new(Some(std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew)
}

fn progress() -> Progress {
    Progress::new(Arc::new(|_| {}))
}

async fn open(pool: &Arc<SshPool>, c: ConnectionConfig, pw: &str) -> Arc<OpenConnection> {
    Arc::new(drivers::open(pool.clone(), c, ResolvedSecrets { db_password: Some(pw.into()), ssh_secret: None }).await.unwrap())
}

async fn lite(pool: &Arc<SshPool>) -> Arc<OpenConnection> {
    let path = std::env::temp_dir().join(format!("connector-qc-{}.db", uuid::Uuid::new_v4().simple()));
    std::fs::File::create(&path).unwrap();
    let mut c = cfg(DbKind::Sqlite);
    c.sqlite_path = Some(path.to_string_lossy().into_owned());
    open(pool, c, "").await
}

async fn sql(c: &OpenConnection, q: &str) {
    let out = c.run_query("t", None, q.into(), 100, "q").await.unwrap();
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

async fn rows(c: &OpenConnection, q: &str) -> Vec<Vec<Option<String>>> {
    c.fetch(q.into(), 1000).await.unwrap().rows
}

fn key(id: &str) -> BTreeMap<String, Option<String>> {
    BTreeMap::from([("id".to_string(), Some(id.to_string()))])
}

fn req(schema: &str, items: Vec<QuickItem>, on: OnConflict, create: bool) -> QuickCopyRequest {
    QuickCopyRequest {
        source_schema: schema.into(),
        target_schema: schema.into(),
        items,
        on_conflict: on,
        create_if_missing: create,
        truncate: false,
        disable_fk: false,
    }
}

fn item(src: &str, dst: &str, keys: Option<Vec<BTreeMap<String, Option<String>>>>) -> QuickItem {
    QuickItem { source_table: src.into(), target_table: dst.into(), keys }
}

#[tokio::test]
async fn sqlite_keys_conflicts_and_create() {
    let pool = pool();
    let (src, dst) = (lite(&pool).await, lite(&pool).await);
    sql(&src, "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL DEFAULT 'x', extra TEXT)").await;
    sql(&src, "INSERT INTO t VALUES (1, 'a', 'e1'), (2, 'b', 'e2'), (3, 'c', NULL)").await;
    sql(&dst, "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT)").await;
    sql(&dst, "INSERT INTO t VALUES (1, 'old')").await;
    let go = |r| {
        let (s, d) = (src.clone(), dst.clone());
        async move { quick_copy(s, d, r, CancellationToken::new(), &mut progress()).await }
    };

    // Only the selected row; the column missing in the target is reported.
    let notes = go(req("main", vec![item("t", "t", Some(vec![key("2")]))], OnConflict::Update, false)).await.unwrap();
    assert!(notes.contains("extra"), "{notes}");
    assert_eq!(rows(&dst, "SELECT id, name FROM t ORDER BY id").await.len(), 2);

    // Duplicates: error, skip, update.
    assert!(go(req("main", vec![item("t", "t", None)], OnConflict::Error, false)).await.is_err());
    go(req("main", vec![item("t", "t", None)], OnConflict::Skip, false)).await.unwrap();
    assert_eq!(rows(&dst, "SELECT name FROM t WHERE id = 1").await[0][0].as_deref(), Some("old"));
    assert_eq!(rows(&dst, "SELECT COUNT(*) FROM t").await[0][0].as_deref(), Some("3"));
    go(req("main", vec![item("t", "t", None)], OnConflict::Update, false)).await.unwrap();
    assert_eq!(rows(&dst, "SELECT name FROM t WHERE id = 1").await[0][0].as_deref(), Some("a"));

    // Missing table: refused without the option, created with it (under another name too).
    assert!(go(req("main", vec![item("t", "t_copy", None)], OnConflict::Update, false)).await.is_err());
    let notes = go(req("main", vec![item("t", "t_copy", None)], OnConflict::Update, true)).await.unwrap();
    assert!(notes.contains("creata"), "{notes}");
    assert_eq!(rows(&dst, "SELECT COUNT(*), COUNT(extra) FROM t_copy").await[0], vec![Some("3".into()), Some("2".into())]);
    let pk = rows(&dst, "SELECT name FROM pragma_table_info('t_copy') WHERE pk = 1").await;
    assert_eq!(pk[0][0].as_deref(), Some("id"));

    // No primary key in the target: "update" falls back to plain inserts and says so.
    sql(&dst, "CREATE TABLE nopk (id INTEGER, name TEXT)").await;
    for _ in 0..2 {
        let notes = go(req("main", vec![item("t", "nopk", None)], OnConflict::Update, false)).await.unwrap();
        assert!(notes.contains("senza chiave primaria"), "{notes}");
    }
    assert_eq!(rows(&dst, "SELECT COUNT(*) FROM nopk").await[0][0].as_deref(), Some("6"));
}

/// MySQL → MySQL and Postgres → Postgres: create from the source DDL, then upsert.
#[tokio::test]
async fn mysql_and_postgres_create_and_upsert() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = pool();
    for (kind, schema, pw) in [(DbKind::Mysql, "sinlog", "sinlogpw"), (DbKind::Postgres, "public", "sinlogpw")] {
        let src = open(&pool, cfg(kind), pw).await;
        let dst = open(&pool, cfg(kind), pw).await;
        sql(&src, "DROP TABLE IF EXISTS qc_src").await;
        sql(&src, "DROP TABLE IF EXISTS qc_dst").await;
        let ddl = if kind == DbKind::Mysql {
            "CREATE TABLE qc_src (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(50) NOT NULL, n INT DEFAULT 0)"
        } else {
            "CREATE TABLE qc_src (id SERIAL PRIMARY KEY, name VARCHAR(50) NOT NULL, n INT DEFAULT 0)"
        };
        sql(&src, ddl).await;
        sql(&src, "INSERT INTO qc_src (name, n) VALUES ('a', 1), ('b', 2), ('c', 3)").await;

        let one = req(schema, vec![item("qc_src", "qc_dst", Some(vec![key("1"), key("3")]))], OnConflict::Update, true);
        quick_copy(src.clone(), dst.clone(), one, CancellationToken::new(), &mut progress()).await.unwrap();
        assert_eq!(rows(&dst, "SELECT COUNT(*) FROM qc_dst").await[0][0].as_deref(), Some("2"), "{kind:?}");

        sql(&src, "UPDATE qc_src SET name = 'A' WHERE id = 1").await;
        let all = req(schema, vec![item("qc_src", "qc_dst", None)], OnConflict::Update, true);
        quick_copy(src.clone(), dst.clone(), all, CancellationToken::new(), &mut progress()).await.unwrap();
        let r = rows(&dst, "SELECT name FROM qc_dst ORDER BY id").await;
        assert_eq!(r, vec![vec![Some("A".into())], vec![Some("b".into())], vec![Some("c".into())]], "{kind:?}");

        // The identity / auto increment continues after the copied ids.
        sql(&dst, "INSERT INTO qc_dst (name) VALUES ('d')").await;
        assert_eq!(rows(&dst, "SELECT MAX(id) FROM qc_dst").await[0][0].as_deref(), Some("4"), "{kind:?}");

        sql(&src, "DROP TABLE qc_src").await;
        sql(&dst, "DROP TABLE qc_dst").await;
    }
}

/// MySQL: creating a table whose foreign key points to a table missing in the target.
#[tokio::test]
async fn mysql_create_with_foreign_key_to_missing_table() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = pool();
    let src = open(&pool, cfg(DbKind::Mysql), "sinlogpw").await;
    let mut rc = cfg(DbKind::Mysql);
    rc.username = "root".into();
    rc.database = None;
    let dst = open(&pool, rc, "rootpw").await;
    sql(&dst, "DROP DATABASE IF EXISTS qc_target").await;
    sql(&dst, "CREATE DATABASE qc_target").await;
    sql(&src, "DROP TABLE IF EXISTS qc_child").await;
    sql(&src, "DROP TABLE IF EXISTS qc_parent").await;
    sql(&src, "CREATE TABLE qc_parent (id INT PRIMARY KEY)").await;
    sql(&src, "CREATE TABLE qc_child (id INT PRIMARY KEY, parent_id INT, FOREIGN KEY (parent_id) REFERENCES qc_parent (id))").await;
    sql(&src, "INSERT INTO qc_parent VALUES (1)").await;
    sql(&src, "INSERT INTO qc_child VALUES (10, 1)").await;
    let mk = |disable_fk| QuickCopyRequest {
        source_schema: "sinlog".into(),
        target_schema: "qc_target".into(),
        items: vec![item("qc_child", "qc_child", None)],
        on_conflict: OnConflict::Update,
        create_if_missing: true,
        truncate: false,
        disable_fk,
    };
    // Checks on: the table is created anyway, the row is refused (parent missing).
    let err = quick_copy(src.clone(), dst.clone(), mk(false), CancellationToken::new(), &mut progress()).await.unwrap_err();
    assert!(format!("{err:#}").to_lowercase().contains("foreign key"), "{err:#}");
    let ddl = rows(&dst, "SHOW CREATE TABLE qc_target.qc_child").await;
    assert!(ddl[0][1].as_deref().unwrap_or_default().contains("FOREIGN KEY"));
    // Checks off: the row goes in.
    quick_copy(src.clone(), dst.clone(), mk(true), CancellationToken::new(), &mut progress()).await.unwrap();
    assert_eq!(rows(&dst, "SELECT COUNT(*) FROM qc_target.qc_child").await[0][0].as_deref(), Some("1"));

    sql(&dst, "DROP DATABASE qc_target").await;
    sql(&src, "DROP TABLE qc_child").await;
    sql(&src, "DROP TABLE qc_parent").await;
}
