//! Phase 2 tests: queries, metadata, edits. Needs dev/setup.sh and CONNECTOR_IT=1.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use connector_lib::drivers::edit::RowEdit;
use connector_lib::drivers::meta::BrowseOptions;
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn ssh() -> SshConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    SshConfig {
        host: "127.0.0.1".into(),
        port: 2222,
        user: "dev".into(),
        auth: SshAuth::Key { path: key.to_string_lossy().into_owned() },
    }
}

async fn open(kind: DbKind, host: &str) -> Arc<OpenConnection> {
    let kh = std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()));
    let pool = SshPool::new(Some(kh), HostKeyPolicy::AcceptNew);
    let cfg = ConnectionConfig {
        id: String::new(),
        server_id: String::new(),
        server_name: String::new(),
        name: "t".into(),
        kind,
        group: String::new(),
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
    };
    let secrets = ResolvedSecrets { db_password: Some("sinlogpw".into()), ssh_secret: None };
    Arc::new(drivers::open(pool, cfg, secrets).await.unwrap())
}

fn m(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.map(str::to_string))).collect()
}

#[tokio::test]
async fn mysql_values_are_exact() {
    if !enabled() {
        return;
    }
    let c = open(DbKind::Mysql, "mysql").await;
    // The seed of older dev volumes was loaded without utf8mb4: rewrite the value through the app.
    c.fetch("UPDATE sinlog.types_demo SET name = 'àccénto' WHERE big IS NOT NULL".into(), 1).await.unwrap();
    let out = c
        .run_query("s1", Some("sinlog".into()), "SELECT big, amount, flag, name, data, blobby, at, d FROM types_demo ORDER BY id".into(), 100, "q1")
        .await
        .unwrap();
    assert!(out.error.is_none(), "{:?}", out.error);
    let rs = &out.results[0];
    assert_eq!(rs.columns[0].name, "big");
    let r = &rs.rows[0];
    assert_eq!(r[0].as_deref(), Some("18446744073709551615"));
    assert_eq!(r[1].as_deref(), Some("1234.5678"));
    assert_eq!(r[2].as_deref(), Some("1"));
    assert_eq!(r[3].as_deref(), Some("àccénto"));
    assert_eq!(r[4].as_deref(), Some(r#"{"a": 1}"#));
    assert_eq!(r[5].as_deref(), Some("0xDEADBEEF"));
    assert_eq!(r[6].as_deref(), Some("2026-11-05 10:00:00"));
    assert_eq!(r[7].as_deref(), Some("2026-11-05"));
    assert!(rs.rows[1].iter().all(|v| v.is_none()), "second row is all NULL");
}

#[tokio::test]
async fn mysql_session_multi_statement_error_and_truncation() {
    if !enabled() {
        return;
    }
    let c = open(DbKind::Mysql, "mysql").await;
    // Session state persists between runs.
    c.run_query("s", Some("sinlog".into()), "SET @x := 41".into(), 10, "a").await.unwrap();
    let out = c.run_query("s", None, "SELECT @x + 1 AS v; SELECT 'b' AS w".into(), 10, "b").await.unwrap();
    assert_eq!(out.results.len(), 2);
    assert_eq!(out.results[0].rows[0][0].as_deref(), Some("42"));
    assert_eq!(out.results[1].rows[0][0].as_deref(), Some("b"));
    // Error in the 2nd statement keeps the 1st result.
    let out = c.run_query("s", None, "SELECT 1; SELECT * FROM nope; SELECT 3".into(), 10, "c").await.unwrap();
    assert_eq!(out.results.len(), 1);
    assert!(out.error.unwrap().contains("nope"));
    // Truncation.
    let out = c
        .run_query("s", None, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 900) SELECT i FROM n".into(), 100, "d")
        .await
        .unwrap();
    assert!(out.results[0].truncated);
    assert_eq!(out.results[0].rows.len(), 100);
    // Session still usable afterwards (reconnected).
    let out = c.run_query("s", Some("sinlog".into()), "SELECT 7".into(), 10, "e").await.unwrap();
    assert_eq!(out.results[0].rows[0][0].as_deref(), Some("7"));
    // DML reports affected rows.
    let out = c.run_query("s", None, "UPDATE jobs SET attempts = attempts WHERE 1 = 0".into(), 10, "f").await.unwrap();
    assert_eq!(out.results[0].rows_affected, 0);
}

#[tokio::test]
async fn cancel_long_query() {
    if !enabled() {
        return;
    }
    for (kind, host, sleep) in [(DbKind::Mysql, "mysql", "SELECT SLEEP(20)"), (DbKind::Postgres, "postgres", "SELECT pg_sleep(20)")] {
        let c = open(kind, host).await;
        // Warm up the session so the cancel targets a registered query.
        c.run_query("s", None, "SELECT 1".into(), 10, "w").await.unwrap();
        let c2 = c.clone();
        let start = Instant::now();
        let h = tokio::spawn(async move { c2.run_query("s", None, sleep.into(), 10, "long").await });
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(c.cancel_query("long").await.unwrap(), "{kind:?}: query not registered");
        let _ = h.await.unwrap();
        assert!(start.elapsed() < Duration::from_secs(8), "{kind:?}: cancel did not stop the query");
    }
}

#[tokio::test]
async fn mysql_metadata_and_edits() {
    if !enabled() {
        return;
    }
    let c = open(DbKind::Mysql, "mysql").await;
    let schemas = c.list_schemas().await.unwrap();
    assert!(schemas.schemas.contains(&"sinlog".to_string()));
    let objs = c.list_objects("sinlog").await.unwrap();
    assert!(objs.iter().any(|o| o.name == "types_demo" && o.kind == "table"));

    c.fetch("CREATE TABLE IF NOT EXISTS edit_demo (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(50) NOT NULL, note TEXT NULL)".into(), 1).await.unwrap();
    c.fetch("CREATE OR REPLACE VIEW v_demo AS SELECT id, name FROM edit_demo".into(), 1).await.unwrap();
    c.fetch("DELETE FROM edit_demo".into(), 1).await.unwrap();

    let info = c.describe_table("sinlog", "edit_demo").await.unwrap();
    assert!(info.columns[0].primary_key && info.columns[0].auto_increment);
    assert!(!info.columns[1].nullable);
    assert!(c.object_ddl("sinlog", "edit_demo", "table").await.unwrap().starts_with("CREATE TABLE"));
    assert!(c.object_ddl("sinlog", "v_demo", "view").await.unwrap().contains("VIEW"));

    let ins = vec![
        RowEdit::Insert { values: m(&[("name", Some("O'Brien \\ test")), ("note", None)]) },
        RowEdit::Insert { values: m(&[("name", Some("due"))]) },
    ];
    let preview = c.preview_edits("sinlog", "edit_demo", &ins).await.unwrap();
    assert!(preview[0].contains("'O''Brien \\\\ test'"), "{}", preview[0]);
    c.apply_edits("sinlog", "edit_demo", &ins).await.unwrap();

    let b = c.browse_table("sinlog", "edit_demo", &BrowseOptions { order_by: Some("id".into()), ..Default::default() }).await.unwrap();
    assert_eq!(b.result.rows.len(), 2);
    assert_eq!(b.result.rows[0][1].as_deref(), Some("O'Brien \\ test"));
    let id0 = b.result.rows[0][0].clone();
    let id1 = b.result.rows[1][0].clone();

    let r = c
        .apply_edits(
            "sinlog",
            "edit_demo",
            &[
                RowEdit::Update { key: m(&[("id", id0.as_deref())]), values: m(&[("note", Some("nota")), ("name", Some("uno"))]) },
                RowEdit::Delete { key: m(&[("id", id1.as_deref())]) },
            ],
        )
        .await
        .unwrap();
    assert_eq!(r.rows_affected, vec![1, 1]);
    let b = c.browse_table("sinlog", "edit_demo", &BrowseOptions::default()).await.unwrap();
    assert_eq!(b.result.rows.len(), 1);
    assert_eq!(b.result.rows[0][2].as_deref(), Some("nota"));
    assert_eq!(c.count_rows("sinlog", "edit_demo", Some("name = 'uno'")).await.unwrap(), "1");

    // A failing edit rolls back the whole batch.
    let bad = c
        .apply_edits(
            "sinlog",
            "edit_demo",
            &[
                RowEdit::Insert { values: m(&[("name", Some("rollback-me"))]) },
                RowEdit::Insert { values: m(&[("name", None)]) }, // NOT NULL violation
            ],
        )
        .await;
    assert!(bad.is_err());
    assert_eq!(c.count_rows("sinlog", "edit_demo", Some("name = 'rollback-me'")).await.unwrap(), "0");

    // No primary key on views: edits refused with a clear message.
    let err = c.apply_edits("sinlog", "v_demo", &[RowEdit::Delete { key: m(&[("id", Some("1"))]) }]).await.err().unwrap();
    assert!(format!("{err:#}").contains("chiave primaria"), "{err:#}");

    // The sinlog user has no privileges on mysql.user: an error is expected, not a panic.
    let _ = c.list_users().await;
    c.list_processes().await.unwrap();
}

#[tokio::test]
async fn postgres_metadata_and_edits() {
    if !enabled() {
        return;
    }
    let c = open(DbKind::Postgres, "postgres").await;
    c.fetch("CREATE TABLE IF NOT EXISTS edit_demo (id serial PRIMARY KEY, name varchar(50) NOT NULL, qty integer, at timestamp, flag boolean, big numeric(30,0))".into(), 1).await.unwrap();
    c.fetch("TRUNCATE edit_demo".into(), 1).await.unwrap();
    let schemas = c.list_schemas().await.unwrap();
    assert!(schemas.schemas.contains(&"public".to_string()));
    let objs = c.list_objects("public").await.unwrap();
    assert!(objs.iter().any(|o| o.name == "edit_demo"));
    let info = c.describe_table("public", "edit_demo").await.unwrap();
    assert!(info.columns[0].primary_key && info.columns[0].auto_increment);
    let ddl = c.object_ddl("public", "edit_demo", "table").await.unwrap();
    assert!(ddl.contains("PRIMARY KEY"), "{ddl}");

    // Text params are cast to the column types.
    c.apply_edits(
        "public",
        "edit_demo",
        &[RowEdit::Insert {
            values: m(&[("name", Some("pg")), ("qty", Some("5")), ("at", Some("2026-11-05 10:00:00")), ("flag", Some("true")), ("big", Some("123456789012345678901234567890"))]),
        }],
    )
    .await
    .unwrap();
    let b = c.browse_table("public", "edit_demo", &BrowseOptions::default()).await.unwrap();
    let row = &b.result.rows[0];
    assert_eq!(row[2].as_deref(), Some("5"));
    assert_eq!(row[4].as_deref(), Some("t"));
    assert_eq!(row[5].as_deref(), Some("123456789012345678901234567890"));
    let id = row[0].clone();
    c.apply_edits("public", "edit_demo", &[RowEdit::Update { key: m(&[("id", id.as_deref())]), values: m(&[("qty", None)]) }]).await.unwrap();
    let out = c.run_query("s", Some("public".into()), "SELECT qty FROM edit_demo".into(), 10, "q").await.unwrap();
    assert_eq!(out.results[0].rows[0][0], None);
    c.list_users().await.unwrap();
    c.list_processes().await.unwrap();
}
