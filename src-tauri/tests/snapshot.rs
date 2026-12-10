//! «Annulla in produzione»: rows saved before UPDATE / DELETE are put back (UPDATE or INSERT).
//! SQLite always; MySQL and PostgreSQL with CONNECTOR_IT=1 (dev/).
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::snapshot::{existing_keys, restore_edits, take, targets, Outcome};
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

async fn rows(c: &OpenConnection, q: &str) -> Vec<Vec<Option<String>>> {
    c.fetch(q.into(), 1000).await.unwrap().rows
}

async fn round_trip(c: &OpenConnection, schema: &str, table: &str) {
    let q = |s: &str| s.replace("{t}", table);
    sql(c, &q("CREATE TABLE {t} (id INT PRIMARY KEY, status VARCHAR(20), note VARCHAR(50))")).await;
    sql(c, &q("INSERT INTO {t} (id, status, note) VALUES (1, 'nuovo', 'a'), (2, 'nuovo', NULL), (3, 'spedito', 'c')")).await;
    let before = rows(c, &q("SELECT id, status, note FROM {t} ORDER BY id")).await;

    let change = q("UPDATE {t} SET status = 'perso', note = 'x' WHERE id <= 2; DELETE FROM {t} WHERE id = 3");
    let (found, others) = targets(&change, schema);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(others.is_empty());
    let mut snaps = vec![];
    for (s, t, f) in &found {
        match take(c, s, t, f).await.unwrap() {
            Outcome::Taken(snap) => snaps.push(snap),
            o => panic!("{o:?}"),
        }
    }
    assert_eq!(snaps[0].rows.len(), 2);
    assert_eq!(snaps[0].pk, vec!["id".to_string()]);
    for stmt in change.split(';') {
        sql(c, stmt).await;
    }
    assert_ne!(rows(c, &q("SELECT id, status, note FROM {t} ORDER BY id")).await, before);

    // Restore: rows 1 and 2 still exist (UPDATE), row 3 was deleted (INSERT).
    let cols = c.columns(schema, table).await.unwrap();
    for s in &snaps {
        let present = existing_keys(c, s).await.unwrap();
        let edits = restore_edits(s, &cols, |k| present.contains(k)).unwrap();
        c.apply_edits(schema, table, &edits).await.unwrap();
    }
    assert_eq!(rows(c, &q("SELECT id, status, note FROM {t} ORDER BY id")).await, before);

    // No primary key: not undoable.
    sql(c, &q("CREATE TABLE {t}_nopk (a INT)")).await;
    assert!(matches!(take(c, schema, &format!("{table}_nopk"), "a = 1").await.unwrap(), Outcome::NotUndoable(_)));
    assert_eq!(take(c, schema, table, "id = 999").await.unwrap(), Outcome::Empty);
    sql(c, &q("DROP TABLE {t}_nopk")).await;
    sql(c, &q("DROP TABLE {t}")).await;
}

#[tokio::test]
async fn undo_sqlite() {
    let pool = pool();
    let c = lite(&pool).await;
    round_trip(&c, "main", "orders_undo").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_mysql_postgres() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = pool();
    for (kind, schema) in [(DbKind::Mysql, "sinlog"), (DbKind::Postgres, "public")] {
        let c = open(&pool, cfg(kind), "sinlogpw").await;
        let table = format!("undo_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        round_trip(&c, schema, &table).await;
    }
}
