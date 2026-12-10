//! Data diff between connections. SQLite always; MySQL ↔ Postgres with CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::datadiff::{data_diff, DataDiff, DataDiffRequest, DiffKind};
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

fn req(a: &str, b: &str, filter: Option<&str>, limit: usize) -> DataDiffRequest {
    DataDiffRequest { a_schema: a.into(), a_table: "t".into(), b_schema: b.into(), b_table: "t".into(), filter: filter.map(String::from), limit: Some(limit) }
}

async fn diff(a: &Arc<OpenConnection>, b: &Arc<OpenConnection>, r: DataDiffRequest) -> DataDiff {
    data_diff(a.clone(), b.clone(), r, CancellationToken::new(), &mut progress()).await.unwrap()
}

#[tokio::test]
async fn sqlite_diff() {
    let pool = pool();
    let (a, b) = (lite(&pool).await, lite(&pool).await);
    sql(&a, "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT, n INTEGER, only_a TEXT)").await;
    sql(&b, "CREATE TABLE t (id INTEGER PRIMARY KEY, NAME TEXT, n INTEGER, only_b TEXT)").await;
    sql(&a, "INSERT INTO t VALUES (1, 'a', 1, 'x'), (2, 'b', 2, 'x'), (3, 'c', NULL, 'x'), (4, 'd', 4, 'x')").await;
    sql(&b, "INSERT INTO t VALUES (1, 'a', 1, 'y'), (2, 'B', 2, 'y'), (3, 'c', 3, 'y'), (5, 'e', 5, 'y')").await;
    let d = diff(&a, &b, req("main", "main", None, 100)).await;
    assert_eq!((d.rows_a, d.rows_b, d.identical, d.different, d.only_a, d.only_b), (4, 4, 1, 2, 1, 1));
    assert_eq!(d.columns, vec!["name", "n"]);
    assert_eq!((d.only_a_columns.clone(), d.only_b_columns.clone()), (vec!["only_a".to_string()], vec!["only_b".to_string()]));
    let row = |id: &str| d.rows.iter().find(|r| r.key[0].as_deref() == Some(id)).unwrap();
    assert_eq!(row("4").kind, DiffKind::OnlyA);
    assert_eq!(row("5").kind, DiffKind::OnlyB);
    assert_eq!((row("2").changed.clone(), row("2").a.clone(), row("2").b.clone()), (vec!["name".to_string()], vec![Some("b".into())], vec![Some("B".into())]));
    assert_eq!((row("3").changed.clone(), row("3").a.clone()), (vec!["n".to_string()], vec![None]));
    assert!(!d.truncated);

    // Filter on both sides, and the list limit (counts stay exact).
    let d = diff(&a, &b, req("main", "main", Some("id <= 2"), 100)).await;
    assert_eq!((d.identical, d.different, d.only_a, d.only_b), (1, 1, 0, 0));
    let d = diff(&a, &b, req("main", "main", None, 1)).await;
    assert_eq!((d.different, d.rows.len(), d.truncated), (2, 3, true));
}

/// Same data on MySQL and Postgres: integers and text compare equal across engines.
#[tokio::test]
async fn mysql_vs_postgres_diff() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = pool();
    let my = open(&pool, cfg(DbKind::Mysql), "sinlogpw").await;
    let pg = open(&pool, cfg(DbKind::Postgres), "sinlogpw").await;
    for c in [&my, &pg] {
        sql(c, "DROP TABLE IF EXISTS dd_t").await;
        sql(c, "CREATE TABLE dd_t (id INT PRIMARY KEY, name VARCHAR(20), n INT)").await;
    }
    sql(&my, "INSERT INTO dd_t VALUES (1, 'a', 1), (2, 'b', 2), (3, 'c', 3)").await;
    sql(&pg, "INSERT INTO dd_t VALUES (1, 'a', 1), (2, 'x', 2), (4, 'd', 4)").await;
    let r = DataDiffRequest { a_schema: "sinlog".into(), a_table: "dd_t".into(), b_schema: "public".into(), b_table: "dd_t".into(), filter: None, limit: None };
    let d = diff(&my, &pg, r).await;
    assert_eq!((d.identical, d.different, d.only_a, d.only_b), (1, 1, 1, 1));
    for c in [&my, &pg] {
        sql(c, "DROP TABLE dd_t").await;
    }
}
