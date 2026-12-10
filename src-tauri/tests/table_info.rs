//! «Info» tab of a table. SQLite always; MySQL / Postgres with CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};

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


async fn check(c: &OpenConnection, schema: &str, created_ddl: &str) {
    sql(c, "DROP TABLE IF EXISTS ti_t").await;
    sql(c, &format!("CREATE TABLE ti_t (id {created_ddl}, name VARCHAR(20), code VARCHAR(20), created_at TIMESTAMP, updated_at TIMESTAMP)")).await;
    sql(c, "CREATE INDEX ti_created ON ti_t (created_at)").await;
    sql(c, "CREATE INDEX ti_code ON ti_t (code)").await;
    sql(c, "INSERT INTO ti_t (name, code, created_at, updated_at) VALUES ('a', 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP), ('b', 'y', CURRENT_TIMESTAMP, NULL)").await;
    let s = c.table_stats(schema, "ti_t", 50 << 20, false).await.unwrap();
    let kind = c.config.kind;
    let size = s.size.as_ref().expect("size");
    assert!(size.total.unwrap_or(0) > 0, "{kind:?} {:?}", s.notes);
    let ai = s.auto_increment.as_ref().unwrap_or_else(|| panic!("{kind:?} auto_increment {:?}", s.notes));
    assert!(ai.current.parse::<u64>().unwrap() >= 2 && ai.max == "2147483647", "{kind:?} {ai:?}");
    let ix = s.indexes.as_ref().expect("indexes");
    assert!(ix.iter().any(|i| i.primary), "{kind:?} {ix:?}");
    assert!(ix.iter().any(|i| i.columns == ["created_at"]), "{kind:?} {ix:?}");
    let r = s.recent.as_ref().expect("recent");
    assert_eq!(r.max_key.as_ref().and_then(|m| m.value.as_deref()), Some("2"), "{kind:?}");
    let created = r.dates.iter().find(|d| d.column == "created_at").expect("created_at");
    assert!(created.indexed && created.value.is_some());
    // Big table (threshold 0): the unindexed updated_at is not read.
    if kind != DbKind::Sqlite {
        let big = c.table_stats(schema, "ti_t", 0, false).await.unwrap();
        assert_eq!(big.recent.unwrap().skipped, vec!["updated_at".to_string()], "{kind:?}");
    }
    let forced = c.table_stats(schema, "ti_t", 0, true).await.unwrap();
    assert!(forced.recent.unwrap().dates.iter().any(|d| d.column == "updated_at"));
    let days = c.daily_counts(schema, "ti_t", "created_at", 30).await.unwrap();
    assert_eq!(days.iter().map(|d| d.1).sum::<u64>(), 2, "{kind:?} {days:?}");
    sql(c, "DROP TABLE ti_t").await;
    eprintln!("{kind:?}: notes {:?} activity {:?} uptime {:?}", s.notes, s.activity.is_some(), s.uptime_secs);
}

#[tokio::test]
async fn sqlite_info() {
    let pool = pool();
    let c = lite(&pool).await;
    check(&c, "main", "INTEGER PRIMARY KEY AUTOINCREMENT").await;
}

#[tokio::test]
async fn mysql_and_postgres_info() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = pool();
    let my = open(&pool, cfg(DbKind::Mysql), "sinlogpw").await;
    check(&my, "sinlog", "INT AUTO_INCREMENT PRIMARY KEY").await;
    let pg = open(&pool, cfg(DbKind::Postgres), "sinlogpw").await;
    check(&pg, "public", "INT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY").await;
    // Epoch integers (Laravel jobs.created_at): shown as dates, counted per day.
    sql(&my, "DROP TABLE IF EXISTS ti_jobs").await;
    sql(&my, "CREATE TABLE ti_jobs (id INT AUTO_INCREMENT PRIMARY KEY, created_at INT UNSIGNED NOT NULL, KEY (created_at))").await;
    sql(&my, "INSERT INTO ti_jobs (created_at) VALUES (UNIX_TIMESTAMP()), (UNIX_TIMESTAMP() - 86400)").await;
    let s = my.table_stats("sinlog", "ti_jobs", 50 << 20, false).await.unwrap();
    let d = s.recent.unwrap().dates.into_iter().find(|d| d.column == "created_at").unwrap();
    assert!(d.epoch && d.value.unwrap().contains('-'));
    assert_eq!(my.daily_counts("sinlog", "ti_jobs", "created_at", 30).await.unwrap().len(), 2);
    // With full privileges: performance_schema, innodb stats and uptime are there.
    let mut rc = cfg(DbKind::Mysql);
    rc.username = "root".into();
    let root = open(&pool, rc, "rootpw").await;
    sql(&root, "SELECT COUNT(*) FROM sinlog.ti_jobs WHERE created_at > 0").await;
    let s = root.table_stats("sinlog", "ti_jobs", 50 << 20, false).await.unwrap();
    eprintln!("root notes {:?} uptime {:?} activity {:?} indexes {:?}", s.notes, s.uptime_secs, s.activity, s.indexes);
    assert!(s.uptime_secs.is_some(), "uptime");
    assert!(s.activity.is_some(), "activity {:?}", s.notes);
    assert!(s.indexes.unwrap().iter().any(|i| i.size.is_some()), "index sizes");
    sql(&my, "DROP TABLE ti_jobs").await;
}
