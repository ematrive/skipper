//! SQL Server through the dev SSH tunnel. Needs CONNECTOR_IT=1 and
//! `docker compose --profile extra up -d --wait sshd mssql` in dev/.
//! Works in its own database (connector_it), recreated at every run.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use connector_lib::drivers::edit::RowEdit;
use connector_lib::drivers::meta::BrowseOptions;
use connector_lib::drivers::search::{search, search_structure, SearchEvent, SearchRequest};
use connector_lib::drivers::stream::{spawn_reader, ReadMsg, Val};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

const DB: &str = "connector_it";

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(database: Option<&str>, user: &str) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    ConnectionConfig {
        id: String::new(),
        server_id: String::new(),
        server_name: String::new(),
        name: "mssql".into(),
        kind: DbKind::Mssql,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: "mssql".into(),
        port: 0,
        username: user.into(),
        database: database.map(String::from),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig {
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

async fn open(pool: &Arc<SshPool>, database: Option<&str>) -> Arc<OpenConnection> {
    open_as(pool, database, "sa").await
}

async fn open_as(pool: &Arc<SshPool>, database: Option<&str>, user: &str) -> Arc<OpenConnection> {
    let s = ResolvedSecrets { db_password: Some("Connector-Dev1".into()), ssh_secret: None };
    Arc::new(drivers::open(pool.clone(), cfg(database, user), s).await.unwrap())
}

async fn run(c: &OpenConnection, session: &str, q: &str) -> connector_lib::drivers::sql::QueryOutput {
    c.run_query(session, None, q.into(), 1000, &format!("q-{}", uuid::Uuid::new_v4())).await.unwrap()
}

async fn ok(c: &OpenConnection, q: &str) {
    let out = run(c, "setup", q).await;
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

async fn one(c: &OpenConnection, q: &str) -> Option<String> {
    c.fetch(q.into(), 10).await.unwrap().rows.first().and_then(|r| r.first().cloned().flatten())
}

fn edits(v: serde_json::Value) -> Vec<RowEdit> {
    serde_json::from_value(v).unwrap()
}

async fn setup(pool: &Arc<SshPool>) -> Arc<OpenConnection> {
    let master = open(pool, None).await;
    assert!(master.server_version.starts_with("SQL Server "), "{}", master.server_version);
    ok(&master, &format!("IF DB_ID('{DB}') IS NOT NULL BEGIN ALTER DATABASE [{DB}] SET SINGLE_USER WITH ROLLBACK IMMEDIATE; DROP DATABASE [{DB}] END")).await;
    ok(&master, &format!("CREATE DATABASE [{DB}]")).await;
    // A login whose language is Italian (DATEFORMAT dmy): dates must not depend on it.
    ok(&master, "IF SUSER_ID('it_user') IS NOT NULL DROP LOGIN it_user").await;
    ok(&master, "CREATE LOGIN it_user WITH PASSWORD = 'Connector-Dev1', CHECK_POLICY = OFF, DEFAULT_LANGUAGE = Italiano").await;
    master.close().await;
    let c = open(pool, Some(DB)).await;
    ok(
        &c,
        "CREATE SCHEMA app
GO
CREATE TABLE app.items (
  id int IDENTITY(1,1) PRIMARY KEY,
  name nvarchar(50) NOT NULL,
  price decimal(12,4) NULL,
  seen datetime NULL,
  at2 datetime2(3) NULL,
  data varbinary(16) NULL,
  big bigint NULL,
  note ntext NULL,
  created_at datetime2 NOT NULL DEFAULT SYSDATETIME()
)
GO
EXEC sp_addextendedproperty 'MS_Description', N'Articoli', 'SCHEMA', 'app', 'TABLE', 'items'
GO
CREATE TABLE app.lines (
  item_id int NOT NULL REFERENCES app.items(id),
  n int NOT NULL,
  qty int NOT NULL,
  PRIMARY KEY (item_id, n)
)
GO
CREATE INDEX ix_items_name ON app.items(name)
GO
CREATE VIEW app.v_items AS SELECT id, name FROM app.items
GO
CREATE PROCEDURE app.touch AS UPDATE app.items SET big = big
GO
CREATE TRIGGER app.tr_items ON app.items AFTER UPDATE AS SET NOCOUNT ON
GO
CREATE TABLE app.audit (id int IDENTITY PRIMARY KEY, what nvarchar(20))
GO
-- Without SET NOCOUNT ON its row counts reach the client (typical of ERP schemas).
CREATE TRIGGER app.tr_items_audit ON app.items AFTER UPDATE, DELETE AS
  INSERT INTO app.audit (what) SELECT 'row' FROM deleted;
  INSERT INTO app.audit (what) VALUES ('a'), ('b')
GO
CREATE USER it_user FOR LOGIN it_user
GO
ALTER ROLE db_owner ADD MEMBER it_user
GO
INSERT INTO app.items (name, price, seen, at2, data, big, note) VALUES
  (N'alpha', 1.5, '2024-02-29 13:14:15.123', '2024-02-29 13:14:15.5', 0xDEADBEEF, 9223372036854775807, N'nota ✓'),
  (N'日本語 ✓', NULL, NULL, NULL, NULL, NULL, NULL),
  (N'gamma', 3, NULL, NULL, NULL, NULL, NULL)
GO
INSERT INTO app.lines VALUES (1, 1, 10), (1, 2, 20)",
    )
    .await;
    c
}

#[tokio::test(flavor = "multi_thread")]
async fn mssql_core() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let c = setup(&pool).await;

    // Tree.
    let schemas = c.list_schemas().await.unwrap();
    assert!(schemas.schemas.contains(&"app".to_string()) && schemas.schemas.contains(&"dbo".to_string()), "{:?}", schemas.schemas);
    assert!(!schemas.schemas.iter().any(|s| s.starts_with("db_") || s == "sys"), "{:?}", schemas.schemas);
    assert_eq!(schemas.current.as_deref(), Some("dbo"));
    let objs = c.list_objects("app").await.unwrap();
    let find = |n: &str| objs.iter().find(|o| o.name == n).unwrap_or_else(|| panic!("{n} missing: {objs:?}"));
    assert_eq!(find("items").kind, "table");
    assert_eq!(find("items").row_estimate.as_deref(), Some("3"));
    assert_eq!(find("items").comment.as_deref(), Some("Articoli"));
    assert_eq!(find("v_items").kind, "view");
    assert_eq!(find("touch").kind, "procedure");
    assert_eq!(find("tr_items").kind, "trigger");

    // Columns and structure.
    let cols = c.columns("app", "items").await.unwrap();
    let col = |n: &str| cols.iter().find(|c| c.name == n).unwrap();
    assert!(col("id").primary_key && col("id").auto_increment && !col("id").nullable);
    assert_eq!(col("name").data_type, "nvarchar(50)");
    assert_eq!(col("price").data_type, "decimal(12,4)");
    assert!(col("created_at").default.as_deref().is_some_and(|d| d.contains("sysdatetime")));
    let lines = c.columns("app", "lines").await.unwrap();
    assert_eq!(lines.iter().filter(|c| c.primary_key).count(), 2);
    let info = c.describe_table("app", "lines").await.unwrap();
    assert!(info.foreign_keys.rows.iter().any(|r| r.iter().flatten().any(|v| v == "app.items(id)")), "{:?}", info.foreign_keys.rows);
    let info = c.describe_table("app", "items").await.unwrap();
    assert!(info.indexes.rows.iter().any(|r| r.first().cloned().flatten().as_deref() == Some("ix_items_name")));
    let ddl = c.object_ddl("app", "items", "table").await.unwrap();
    assert!(ddl.contains("CREATE TABLE [app].[items]") && ddl.contains("[id] int IDENTITY NOT NULL") && ddl.contains("CREATE INDEX [ix_items_name]"), "{ddl}");
    let ddl = c.object_ddl("app", "lines", "table").await.unwrap();
    assert!(ddl.contains("FOREIGN KEY ([item_id]) REFERENCES app.items(id)"), "{ddl}");
    let view = c.object_ddl("app", "v_items", "view").await.unwrap();
    assert!(view.contains("CREATE VIEW app.v_items"), "{view}");
    let ac = c.schema_columns("app").await.unwrap();
    assert!(ac["items"].contains(&"price".to_string()));

    // Grid: paging, order, filter, values.
    let b = c.browse_table("app", "items", &BrowseOptions { limit: Some(2), offset: Some(1), order_by: Some("id".into()), ..Default::default() }).await.unwrap();
    assert!(b.sql.ends_with("ORDER BY [id] ASC OFFSET 1 ROWS FETCH NEXT 2 ROWS ONLY"), "{}", b.sql);
    assert_eq!(b.result.rows.len(), 2);
    assert_eq!(b.result.rows[0][1].as_deref(), Some("日本語 ✓"));
    let b = c.browse_table("app", "items", &BrowseOptions { filter: Some("id = 1".into()), ..Default::default() }).await.unwrap();
    let r = &b.result.rows[0];
    let colv = |n: &str| r[b.result.columns.iter().position(|c| c.name == n).unwrap()].clone();
    assert_eq!(colv("price").as_deref(), Some("1.5000"));
    assert_eq!(colv("seen").as_deref(), Some("2024-02-29 13:14:15.123"));
    assert_eq!(colv("at2").as_deref(), Some("2024-02-29 13:14:15.5"));
    assert_eq!(colv("data").as_deref(), Some("0xDEADBEEF"));
    assert_eq!(colv("big").as_deref(), Some("9223372036854775807"));
    assert_eq!(c.count_rows("app", "items", Some("price IS NOT NULL")).await.unwrap(), "2");
    let empty = c.browse_table("app", "items", &BrowseOptions { filter: Some("1 = 0".into()), ..Default::default() }).await.unwrap();
    assert_eq!(empty.result.columns.len(), 9);

    // Grid edits: values written back exactly as the grid shows them.
    let e = edits(serde_json::json!([
        {"op": "update", "key": {"id": "2"}, "values": {"seen": "2024-02-29 13:14:15.123", "data": "0xCAFE", "price": "2.25", "note": "x"}},
        {"op": "insert", "values": {"name": "δέλτα", "big": "-5"}},
        {"op": "delete", "key": {"id": "3"}},
    ]));
    let preview = c.preview_edits("app", "items", &e).await.unwrap();
    assert!(preview[0].contains("[seen] = N'2024-02-29 13:14:15.123'"), "{preview:?}");
    let res = c.apply_edits("app", "items", &e).await.unwrap();
    assert_eq!(res.rows_affected, vec![1, 1, 1]);
    let r = c.fetch("SELECT CONVERT(varchar(23), seen, 121), data, price FROM app.items WHERE id = 2".into(), 1).await.unwrap().rows.remove(0);
    assert_eq!(r, vec![Some("2024-02-29 13:14:15.123".into()), Some("0xCAFE".into()), Some("2.2500".into())]);
    assert_eq!(one(&c, "SELECT name FROM app.items WHERE big = -5").await.as_deref(), Some("δέλτα"));
    // A failing edit rolls back the ones before it.
    let e = edits(serde_json::json!([
        {"op": "update", "key": {"id": "1"}, "values": {"name": "changed"}},
        {"op": "update", "key": {"id": "2"}, "values": {"name": null}},
    ]));
    assert!(c.apply_edits("app", "items", &e).await.is_err());
    assert_eq!(one(&c, "SELECT name FROM app.items WHERE id = 1").await.as_deref(), Some("alpha"));
    assert!(one(&c, "SELECT COUNT(*) FROM app.audit").await.unwrap().parse::<u32>().unwrap() >= 3, "the audit trigger ran");
    // Italian login: filters as the grid builds them, and edits, read dates the same way.
    let it = open_as(&pool, Some(DB), "it_user").await;
    assert_eq!(run(&it, "lang", "SELECT @@LANGUAGE").await.results[0].rows[0][0].as_deref(), Some("Italiano"));
    let e = edits(serde_json::json!([{"op": "update", "key": {"id": "2"}, "values": {"seen": "2024-03-05 10:11:12.000"}}]));
    assert_eq!(it.apply_edits("app", "items", &e).await.unwrap().rows_affected, vec![1]);
    let f = |v: &str| BrowseOptions { filter: Some(format!("[seen] = CONVERT(datetime, N'{v}', 121)")), ..Default::default() };
    let b = it.browse_table("app", "items", &f("2024-03-05 10:11:12.000")).await.unwrap();
    assert_eq!(b.result.rows.len(), 1);
    assert_eq!(b.result.rows[0][0].as_deref(), Some("2"));
    assert_eq!(it.browse_table("app", "items", &f("2024-02-29 13:14:15.123")).await.unwrap().result.rows.len(), 1);
    it.close().await;
    // Composite key.
    let e = edits(serde_json::json!([{"op": "update", "key": {"item_id": "1", "n": "2"}, "values": {"qty": "21"}}]));
    assert_eq!(c.apply_edits("app", "lines", &e).await.unwrap().rows_affected, vec![1]);

    // A pooled connection killed on the server is replaced transparently.
    let spid = one(&c, "SELECT @@SPID").await.unwrap();
    ok(&c, &format!("KILL {spid}")).await;
    assert_eq!(one(&c, "SELECT 'pool ok'").await.as_deref(), Some("pool ok"));

    // Editor: GO batches, rows affected, errors, session state.
    let out = run(&c, "s1", "SELECT 1 AS a\nGO\nUPDATE app.items SET big = big WHERE id IN (1, 2)\nGO\nSELECT N'x' AS b, 2 AS c").await;
    assert!(out.error.is_none(), "{:?}", out.error);
    assert_eq!(out.results.len(), 3);
    assert_eq!(out.results[1].rows_affected, 2);
    assert_eq!(out.results[2].columns[0].type_name, "nvarchar");
    let out = run(&c, "s1", "SELECT 1 AS ok\nGO\nSELECT 1/0\nGO\nSELECT 'never'").await;
    assert!(out.error.as_deref().is_some_and(|e| e.contains("Divide by zero")), "{:?}", out.error);
    assert!(!out.results.iter().any(|r| r.rows.iter().flatten().flatten().any(|v| v == "never")));
    ok(&c, "SELECT 1").await;
    run(&c, "s2", "SET LANGUAGE Italiano; BEGIN TRANSACTION; UPDATE app.items SET big = 1 WHERE id = 1").await;
    let out = run(&c, "s2", "SELECT @@TRANCOUNT, @@LANGUAGE").await;
    assert_eq!(out.results[0].rows[0], vec![Some("1".into()), Some("Italiano".into())]);
    run(&c, "s2", "ROLLBACK").await;
    assert_eq!(one(&c, "SELECT big FROM app.items WHERE id = 1").await.as_deref(), Some("9223372036854775807"));

    // Truncated result: the session is replaced and keeps working.
    let out = c.run_query("s3", None, "SELECT TOP 5000 a.object_id FROM sys.all_objects a CROSS JOIN sys.all_objects b".into(), 10, "trunc").await.unwrap();
    assert!(out.results[0].truncated && out.results[0].rows.len() == 10);
    assert_eq!(run(&c, "s3", "SELECT 'again'").await.results[0].rows[0][0].as_deref(), Some("again"));

    // Cancel: the session is dropped and the server stops the request.
    let c2 = c.clone();
    let t = Instant::now();
    let h = tokio::spawn(async move { c2.run_query("s4", None, "WAITFOR DELAY '00:00:20'; SELECT 1".into(), 10, "long").await });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(c.cancel_query("long").await.unwrap());
    let out = h.await.unwrap().unwrap();
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert!(out.error.as_deref().is_some_and(|e| e.contains("annullata")), "{:?}", out.error);
    assert_eq!(run(&c, "s4", "SELECT 'after cancel'").await.results[0].rows[0][0].as_deref(), Some("after cancel"));
    assert!(!c.cancel_query("long").await.unwrap());

    // Streaming read (export).
    let mut rx = spawn_reader(c.clone(), Some("app".into()), "SELECT id, data FROM app.items ORDER BY id".into(), 2, CancellationToken::new());
    let mut n = 0;
    let mut saw_bytes = false;
    while let Some(m) = rx.recv().await {
        match m.unwrap() {
            ReadMsg::Columns(cols) => assert_eq!(cols[1].type_name, "varbinary"),
            ReadMsg::Rows(rows) => {
                n += rows.len();
                saw_bytes |= rows.iter().any(|r| r[1] == Val::Bytes(vec![0xDE, 0xAD, 0xBE, 0xEF]));
            }
        }
    }
    assert_eq!(n, 3);
    assert!(saw_bytes);

    // Search: data (also in ntext) and structure.
    let req = SearchRequest { schema: "app".into(), term: "日本".into(), exact: false, limit_per_table: Some(10) };
    let found = std::sync::Mutex::new(vec![]);
    search(&c, &req, CancellationToken::new(), |e| {
        if let SearchEvent::Match { table, columns, .. } = e {
            found.lock().unwrap().push((table, columns));
        }
    })
    .await
    .unwrap();
    assert!(found.lock().unwrap().iter().any(|(t, _)| t == "items"), "{:?}", found.lock().unwrap());
    let st = search_structure(&c, "app", "price").await.unwrap();
    assert!(st.matches.iter().any(|m| m.kind == "column" && m.object == "items"), "{:?}", st);
    assert!(st.warnings.is_empty(), "{:?}", st.warnings);

    // «Info» tab.
    let stats = c.table_stats("app", "items", 50 << 20, false).await.unwrap();
    assert!(stats.indexes.as_ref().is_some_and(|ix| ix.iter().any(|i| i.primary)), "{:?}", stats.notes);
    assert_eq!(stats.auto_increment.as_ref().map(|a| a.current.as_str()), Some("4"));
    assert!(stats.size.as_ref().and_then(|s| s.total).is_some(), "{:?}", stats.notes);
    assert!(c.daily_counts("app", "items", "created_at", 7).await.unwrap().iter().map(|d| d.1).sum::<u64>() >= 3);
    let procs = c.list_processes().await.unwrap();
    assert!(!procs.columns.is_empty());

    c.close().await;
}
