//! SinLog tools against dev/ (sshd has fake systemctl/journalctl). CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::sinlog::{diff, host, multi};
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(kind: DbKind, host: &str, user: &str, db: &str) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("{kind:?}-{user}"),
        server_id: String::new(),
        server_name: String::new(),
        name: format!("{kind:?} {user}"),
        kind,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec!["sinlog".into()],
        host: host.into(),
        port: 0,
        username: user.into(),
        database: Some(db.into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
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

async fn sql(c: &OpenConnection, q: &str) {
    let out = c.run_query("t", None, q.into(), 100, "q").await.unwrap();
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

/// SinLog v6 (core on PostgreSQL): host overview, journal, Laravel queues, read-only multi-customer
/// query and the dashboard check.
#[tokio::test]
async fn sinlog_tools() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let pg = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", "sinlog", "sinlog"), pw("sinlogpw")).await.unwrap());

    // Server overview (read-only commands over SSH).
    let o = host::overview(&pool, pg.ssh.as_ref().unwrap()).await.unwrap();
    assert!(!o.hostname.is_empty());
    assert!(o.cpus >= 1 && o.mem_total > 0, "{o:?}");
    assert!(!o.disks.is_empty(), "{o:?}");
    assert!(o.systemd);
    assert_eq!(o.failed_units(), ["sinlog-core-mqtt.service"]);
    let q = o.services.iter().find(|s| s.unit == "sinlog-queue@default.service").unwrap();
    assert!(q.relevant && q.pid == Some(100) && q.memory == Some(52428800));

    // Journal streaming: initial lines, live lines, clean stop on cancel.
    let lines: Arc<Mutex<Vec<String>>> = Default::default();
    let l2 = lines.clone();
    let cmd = host::log_command(&host::LogSource::Unit { unit: "sinlog-core-mqtt.service".into() }, None, 50).unwrap();
    let cancel = CancellationToken::new();
    let runner = connector_lib::sinlog::runner::Runner::Ssh(pool.get(pg.ssh.as_ref().unwrap()).await.unwrap());
    let task = tokio::spawn(host::stream_logs(runner, cmd, cancel.clone(), move |b| {
        l2.lock().unwrap().extend(b);
        true
    }));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap();
    let got = lines.lock().unwrap().clone();
    assert!(got.iter().any(|l| l.contains("riga 1")), "{got:?}");
    assert!(got.iter().any(|l| l.contains("live")), "{got:?}");

    // Laravel queues as in SinLog v6 (public schema), in a dedicated database.
    sql(&pg, "DROP DATABASE IF EXISTS p5q WITH (FORCE)").await;
    sql(&pg, "CREATE DATABASE p5q").await;
    let my = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", "sinlog", "p5q"), pw("sinlogpw")).await.unwrap());
    sql(&my, "CREATE TABLE jobs (id BIGSERIAL PRIMARY KEY, queue VARCHAR(255) NOT NULL, payload TEXT NOT NULL, attempts SMALLINT NOT NULL, reserved_at INTEGER NULL, available_at INTEGER NOT NULL, created_at INTEGER NOT NULL)").await;
    sql(&my, "CREATE TABLE failed_jobs (id BIGSERIAL PRIMARY KEY, uuid VARCHAR(255) UNIQUE, connection TEXT NOT NULL, queue TEXT NOT NULL, payload TEXT NOT NULL, exception TEXT NOT NULL, failed_at TIMESTAMP(0) NOT NULL DEFAULT CURRENT_TIMESTAMP)").await;
    sql(&my, "INSERT INTO jobs (queue, payload, attempts, available_at, created_at) VALUES ('default', '{}', 0, 1, 1), ('mqtt', '{}', 1, 1, 1)").await;
    sql(&my, r#"INSERT INTO failed_jobs (uuid, connection, queue, payload, exception) VALUES
        ('u1', 'database', 'default', '{"displayName":"App\\Jobs\\SyncOrders","attempts":3,"data":{"command":"O:8:\"x\":0:{}"}}', E'Exception: timeout\n#0 stack'),
        ('u2', 'database', 'default', '{"displayName":"App\\Jobs\\SyncOrders","attempts":1}', 'Exception: boom'),
        ('u3', 'redis', 'mqtt', '{"displayName":"App\\Jobs\\Mqtt"}', 'Error: x')"#)
        .await;
    let s = my.queue_summary("public").await.unwrap();
    assert_eq!((s.failed_total, s.failed_24h), (3, 3));
    assert_eq!(s.queues.rows.len(), 2);
    assert_eq!(s.failed_by_class.rows[0][0].as_deref(), Some("App\\Jobs\\SyncOrders"));
    let page = my.failed_jobs("public", Some("App\\Jobs\\SyncOrders"), 10, 0).await.unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.jobs[1].exception_head, "Exception: timeout");
    assert!(page.jobs.iter().all(|j| j.retryable));
    let redis_job = my.failed_jobs("public", None, 10, 0).await.unwrap().jobs.into_iter().find(|j| j.connection == "redis").unwrap();
    assert!(!redis_job.retryable);
    assert!(my.retry_failed("public", &[redis_job.id.parse().unwrap()]).await.is_err());
    let first: i64 = page.jobs[1].id.parse().unwrap();
    assert_eq!(my.retry_failed("public", &[first]).await.unwrap(), 1);
    let r = my.fetch("SELECT queue, attempts, payload::json->>'attempts', payload::json->'data'->>'command' FROM jobs ORDER BY id DESC LIMIT 1".into(), 1).await.unwrap();
    assert_eq!(r.rows[0][..3], [Some("default".into()), Some("0".into()), Some("0".into())]);
    assert_eq!(r.rows[0][3].as_deref(), Some("O:8:\"x\":0:{}"), "serialized command kept intact");
    assert_eq!(my.forget_failed("public", &[redis_job.id.parse().unwrap()]).await.unwrap(), 1);
    assert_eq!(my.queue_summary("public").await.unwrap().failed_total, 1);

    // Multi-customer read-only query.
    let m = multi::multi_query(vec![pg.clone(), my.clone()], "SELECT 1 AS n, 'x' AS s", 10).await;
    assert_eq!(m.result.rows.len(), 2);
    assert_eq!(m.result.columns[0].name, "cliente");
    assert!(m.per_connection.iter().all(|p| p.error.is_none()), "{:?}", m.per_connection);
    // Writes are refused by the keyword check…
    assert!(multi::read_only_query(&my, "DELETE FROM jobs", 10).await.is_err());
    // …and by the server's READ ONLY transaction when they hide in a CTE.
    let e = multi::read_only_query(&my, "WITH d AS (DELETE FROM jobs RETURNING *) SELECT * FROM d", 10).await.unwrap_err();
    assert!(format!("{e:#}").to_lowercase().contains("read-only"), "{e:#}");

    // Dashboard: the queues of SinLog v6 are read from `public`.
    let d = multi::dashboard_check(&pool, &my, 1, true).await;
    assert!(d.ok, "{:?}", d.error);
    assert_eq!(d.jobs_pending, Some(2 + 1));
    assert_eq!(d.failed_total, Some(1));
    assert_eq!(d.host.as_ref().unwrap().failed_units, ["sinlog-core-mqtt.service"]);
    drop(my);
    sql(&pg, "DROP DATABASE p5q WITH (FORCE)").await;
}

/// SinLog v5 customers (MySQL): queues, replica status and schema diff. Needs the dev MySQL
/// (`docker compose up -d mysql` in dev/), so it runs only with CONNECTOR_IT_MYSQL=1.
#[tokio::test]
async fn sinlog_tools_v5_mysql() {
    if !enabled() || std::env::var("CONNECTOR_IT_MYSQL").is_err() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let my = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "sinlog", "sinlog"), pw("sinlogpw")).await.unwrap());

    // Laravel queues, in a dedicated database (sinlog.jobs belongs to the dev seed).
    let root = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "root", "sinlog"), pw("rootpw")).await.unwrap();
    sql(&root, "DROP DATABASE IF EXISTS p5q").await;
    sql(&root, "CREATE DATABASE p5q").await;
    let q = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "root", "p5q"), pw("rootpw")).await.unwrap());
    let my_ = my.clone();
    let my = q.clone();
    sql(&my, "CREATE TABLE jobs (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, queue VARCHAR(255) NOT NULL, payload LONGTEXT NOT NULL, attempts TINYINT UNSIGNED NOT NULL, reserved_at INT UNSIGNED NULL, available_at INT UNSIGNED NOT NULL, created_at INT UNSIGNED NOT NULL)").await;
    sql(&my, "CREATE TABLE failed_jobs (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, uuid VARCHAR(255) UNIQUE, connection TEXT NOT NULL, queue TEXT NOT NULL, payload LONGTEXT NOT NULL, exception LONGTEXT NOT NULL, failed_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP)").await;
    sql(&my, "INSERT INTO jobs (queue, payload, attempts, available_at, created_at) VALUES ('default', '{}', 0, 1, 1), ('mqtt', '{}', 1, 1, 1)").await;
    sql(&my, r#"INSERT INTO failed_jobs (uuid, connection, queue, payload, exception) VALUES
        ('u1', 'database', 'default', '{"displayName":"App\\\\Jobs\\\\SyncOrders","attempts":3,"data":{"command":"O:8:\\"x\\":0:{}"}}', 'Exception: timeout\n#0 stack'),
        ('u2', 'database', 'default', '{"displayName":"App\\\\Jobs\\\\SyncOrders","attempts":1}', 'Exception: boom'),
        ('u3', 'redis', 'mqtt', '{"displayName":"App\\\\Jobs\\\\Mqtt"}', 'Error: x')"#)
        .await;
    let s = my.queue_summary("p5q").await.unwrap();
    assert_eq!((s.failed_total, s.failed_24h), (3, 3));
    assert_eq!(s.queues.rows.len(), 2);
    assert_eq!(s.failed_by_class.rows[0][0].as_deref(), Some("App\\Jobs\\SyncOrders"));
    let page = my.failed_jobs("p5q", Some("App\\Jobs\\SyncOrders"), 10, 0).await.unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.jobs[1].exception_head, "Exception: timeout");
    assert!(page.jobs.iter().all(|j| j.retryable));
    let redis_job = my.failed_jobs("p5q", None, 10, 0).await.unwrap().jobs.into_iter().find(|j| j.connection == "redis").unwrap();
    assert!(!redis_job.retryable);
    assert!(my.retry_failed("p5q", &[redis_job.id.parse().unwrap()]).await.is_err());
    let first: i64 = page.jobs[1].id.parse().unwrap();
    assert_eq!(my.retry_failed("p5q", &[first]).await.unwrap(), 1);
    let r = my.fetch("SELECT queue, attempts, JSON_EXTRACT(payload, '$.attempts'), JSON_UNQUOTE(JSON_EXTRACT(payload, '$.data.command')) FROM jobs ORDER BY id DESC LIMIT 1".into(), 1).await.unwrap();
    assert_eq!(r.rows[0][..3], [Some("default".into()), Some("0".into()), Some("0".into())]);
    assert_eq!(r.rows[0][3].as_deref(), Some("O:8:\"x\":0:{}"), "serialized command kept intact");
    assert_eq!(my.forget_failed("p5q", &[redis_job.id.parse().unwrap()]).await.unwrap(), 1);
    assert_eq!(my.queue_summary("p5q").await.unwrap().failed_total, 1);

    // Multi-customer read-only query (MySQL + Postgres).
    let pg = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", "sinlog", "sinlog"), pw("sinlogpw")).await.unwrap());
    sql(&pg, "CREATE TABLE IF NOT EXISTS p5_t (id int)").await;
    let m = multi::multi_query(vec![my_.clone(), pg.clone()], "SELECT 1 AS n, 'x' AS s", 10).await;
    assert_eq!(m.result.rows.len(), 2);
    assert_eq!(m.result.columns[0].name, "cliente");
    assert!(m.per_connection.iter().all(|p| p.error.is_none()), "{:?}", m.per_connection);
    // Writes are refused by the keyword check…
    assert!(multi::read_only_query(&my_, "DELETE FROM jobs", 10).await.is_err());
    // …and by the server's READ ONLY transaction when they hide in a CTE.
    let e = multi::read_only_query(&pg, "WITH d AS (DELETE FROM p5_t RETURNING *) SELECT * FROM d", 10).await.unwrap_err();
    assert!(format!("{e:#}").to_lowercase().contains("read-only"), "{e:#}");
    sql(&pg, "DROP TABLE p5_t").await;

    // Replica status: clear message without privilege.
    let e = multi::replica_status(&my_).await.unwrap_err();
    assert!(format!("{e:#}").contains("REPLICATION"), "{e:#}");

    // Dashboard.
    let d = multi::dashboard_check(&pool, &my, 1, true).await;
    assert!(d.ok, "{:?}", d.error);
    assert_eq!(d.jobs_pending, Some(2 + 1));
    assert_eq!(d.failed_total, Some(1));
    assert_eq!(d.host.as_ref().unwrap().failed_units, ["sinlog-core-mqtt.service"]);

    // Schema diff (root can create a second database).
    sql(&root, "DROP DATABASE IF EXISTS p5diff").await;
    sql(&root, "CREATE DATABASE p5diff").await;
    sql(&root, "CREATE TABLE p5diff.jobs (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, queue VARCHAR(100) NOT NULL, extra INT)").await;
    // On a non-replica (with privileges): empty, no error.
    assert!(multi::replica_status(&root).await.unwrap().channels.is_empty());
    let same = diff::schema_diff(&root, "sinlog", &root, "sinlog").await.unwrap();
    assert!(same.changed.is_empty() && same.only_in_a.is_empty(), "{:?}", same.changed);
    let dd = diff::schema_diff(&root, "sinlog", &root, "p5diff").await.unwrap();
    assert!(dd.only_in_a.contains(&"failed_jobs".to_string()));
    let j = dd.changed.iter().find(|t| t.table == "jobs").unwrap();
    assert!(j.columns.iter().any(|c| c.column == "queue" && c.change == "changed"));
    assert!(j.columns.iter().any(|c| c.column == "extra" && c.change == "extra"));
    assert!(dd.script.contains("MODIFY COLUMN `queue` varchar(255) NOT NULL"), "{}", dd.script);
    sql(&root, "DROP DATABASE p5diff").await;
    sql(&root, "DROP DATABASE p5q").await;
}
