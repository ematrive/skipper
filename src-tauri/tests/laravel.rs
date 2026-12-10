//! Laravel integrations against the fake app in dev/sshd (/srv/app: .env, artisan,
//! database/migrations) and the dev MySQL. Needs dev/setup.sh and CONNECTOR_IT=1.
use std::path::PathBuf;

use connector_lib::drivers;
use connector_lib::model::*;
use connector_lib::sinlog::laravel;
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn ssh() -> SshConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519");
    SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }
}

#[tokio::test]
async fn env_artisan_and_migrations() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let t = SshTarget { config: ssh(), secret: None, forward_agent: false };

    // .env → resources (passwords included).
    let vars = laravel::read_env(&pool, &t, "/srv/app/").await.unwrap();
    let found = laravel::resources_from_env(&vars);
    let kinds: Vec<DbKind> = found.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec![DbKind::Mysql, DbKind::Redis, DbKind::Mqtt]);
    assert_eq!(found[0].password.as_deref(), Some("sinlogpw"));
    assert!(laravel::read_env(&pool, &t, "/srv/nope").await.is_err());

    // artisan
    let list = laravel::artisan(&pool, &t, "/srv/app", "list --format=json").await.unwrap();
    assert!(list.ok, "{}", list.output);
    let cmds = laravel::parse_artisan_list(&list.output).unwrap();
    assert!(cmds.iter().any(|c| c.name == "queue:retry" && c.options.iter().any(|o| o.name == "queue")));
    let s = laravel::artisan(&pool, &t, "/srv/app", "schedule:list").await.unwrap();
    assert!(s.ok && s.output.contains("sinlog:sync"));
    let bad = laravel::artisan(&pool, &t, "/srv/app", "nope").await.unwrap();
    assert!(!bad.ok && bad.output.contains("not defined"));
    // The fake app is up with Horizon running.
    let st = laravel::app_state(&pool, &t, "/srv/app").await.unwrap();
    assert_eq!((st.down, st.horizon.as_deref()), (false, Some("running")));

    // Migrations: table vs database/migrations.
    let cfg = ConnectionConfig {
        id: String::new(),
        server_id: String::new(),
        server_name: String::new(),
        name: "t".into(),
        kind: DbKind::Mysql,
        group: String::new(),
        color: None,
        production: false,
        tags: vec![],
        host: "mysql".into(),
        port: 0,
        username: "sinlog".into(),
        database: Some("sinlog".into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(ssh()),
        notes: String::new(),
        app_path: Some("/srv/app".into()),
        start_path: None,
        s3: None,
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    };
    let conn = drivers::open(pool.clone(), cfg, ResolvedSecrets { db_password: Some("sinlogpw".into()), ssh_secret: None }).await.unwrap();
    conn.fetch("CREATE TABLE IF NOT EXISTS migrations (id INT AUTO_INCREMENT PRIMARY KEY, migration VARCHAR(255) NOT NULL, batch INT NOT NULL)".into(), 1).await.unwrap();
    conn.fetch("DELETE FROM migrations".into(), 1).await.unwrap();
    conn.fetch("INSERT INTO migrations (migration, batch) VALUES ('2024_01_01_000000_create_jobs_table', 1)".into(), 1).await.unwrap();
    let m = laravel::migrations(&pool, &conn, Some("sinlog")).await.unwrap();
    assert_eq!(m.ran, vec![("2024_01_01_000000_create_jobs_table".to_string(), 1)]);
    assert_eq!(m.pending, Some(vec!["2026_11_01_000000_add_linea_to_ordini".to_string()]));
    conn.fetch("DROP TABLE migrations".into(), 1).await.unwrap();
    conn.close().await;
}
