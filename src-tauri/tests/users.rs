//! Account management against the dev MySQL 8.4 and Postgres 16. CONNECTOR_IT=1.
//! Uses throw-away users/roles (it_usr_*, it_role_*) and a dedicated database/schema.
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

use futures::FutureExt;

use connector_lib::drivers::users::{Flavor, RoleAttrs, Scope, UserOp};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(kind: DbKind, host: &str, user: &str, db: &str) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("{kind:?}-{user}"),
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

fn pool() -> std::sync::Arc<SshPool> {
    let kh = std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()));
    SshPool::new(Some(kh), HostKeyPolicy::AcceptNew)
}

async fn sql(c: &OpenConnection, q: &str) {
    let out = c.run_query("t", None, q.into(), 100, "q").await.unwrap();
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

fn tag() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..6].to_string()
}

#[tokio::test]
async fn mysql_user_lifecycle() {
    if !enabled() {
        return;
    }
    let pool = pool();
    let root = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "root", "sinlog"), pw("rootpw")).await.unwrap();
    let caps = root.user_caps().await.unwrap();
    assert_eq!(caps.flavor, Flavor::Mysql);
    assert_eq!(caps.current_user, "root");
    assert!(caps.can_manage && caps.can_grant, "{caps:?}");
    assert!(caps.plugins.iter().any(|p| p == "caching_sha2_password"), "{:?}", caps.plugins);

    let name = format!("it_usr_{}", tag());
    let renamed = format!("{name}_r");
    let password = "Pw'1!àx\\z";
    sql(&root, "CREATE DATABASE IF NOT EXISTS usr_it").await;
    sql(&root, "CREATE TABLE IF NOT EXISTS usr_it.t1 (id INT PRIMARY KEY)").await;
    // Host '%': through the tunnel the client comes from the sshd container, not localhost.
    let h = "%".to_string();
    let run = async {
        let preview = root
            .preview_user_ops(&[UserOp::Create { user: name.clone(), host: h.clone(), password: Some(password.into()), plugin: None, attrs: RoleAttrs::default() }])
            .await
            .unwrap();
        assert!(!preview[0].display.contains("Pw'"), "{}", preview[0].display);
        root.apply_user_ops(&[UserOp::Create { user: name.clone(), host: h.clone(), password: Some(password.into()), plugin: None, attrs: RoleAttrs::default() }])
            .await
            .unwrap();

        // The new password works; an unprivileged account is reported as such.
        let me = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", &name, "information_schema"), pw(password)).await.unwrap();
        let c = me.user_caps().await.unwrap();
        assert!(!c.can_manage && !c.can_grant, "{c:?}");
        me.close().await;

        let db = Scope::Database { db: "usr_it".into() };
        root.apply_user_ops(&[UserOp::Grant {
            user: name.clone(),
            host: h.clone(),
            privs: vec!["SELECT".into(), "INSERT".into()],
            scope: db.clone(),
            grant_option: false,
            default_privileges: false,
        }])
        .await
        .unwrap();
        let p = root.user_privileges(&name, &h).await.unwrap();
        let e = p.entries.iter().find(|e| e.scope == db).expect("database entry");
        assert_eq!(e.privs, ["SELECT", "INSERT"]);
        assert!(p.grants.iter().any(|g| g.contains("GRANT SELECT, INSERT ON `usr_it`.*")), "{:?}", p.grants);
        assert!(p.entries.iter().all(|e| e.scope != Scope::Global), "USAGE must be hidden: {:?}", p.entries);

        root.apply_user_ops(&[UserOp::Revoke { user: name.clone(), host: h.clone(), privs: vec!["INSERT".into()], scope: db.clone(), default_privileges: false }])
            .await
            .unwrap();
        root.apply_user_ops(&[UserOp::Grant {
            user: name.clone(),
            host: h.clone(),
            privs: vec!["UPDATE".into()],
            scope: Scope::Table { schema: "usr_it".into(), table: "t1".into() },
            grant_option: true,
            default_privileges: false,
        }])
        .await
        .unwrap();
        let p = root.user_privileges(&name, &h).await.unwrap();
        assert_eq!(p.entries.iter().find(|e| e.scope == db).unwrap().privs, ["SELECT"]);
        let t = p.entries.iter().find(|e| matches!(&e.scope, Scope::Table { table, .. } if table == "t1")).expect("table entry");
        assert_eq!(t.privs, ["UPDATE"]);
        assert_eq!(t.grantable, ["UPDATE"]);

        // Locked accounts cannot log in; unlocking restores access.
        root.apply_user_ops(&[UserOp::Lock { user: name.clone(), host: h.clone() }]).await.unwrap();
        assert!(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", &name, "usr_it"), pw(password)).await.is_err());
        root.apply_user_ops(&[UserOp::Unlock { user: name.clone(), host: h.clone() }]).await.unwrap();
        let me = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", &name, "usr_it"), pw(password)).await.unwrap();
        me.close().await;

        root.apply_user_ops(&[UserOp::SetPassword { user: name.clone(), host: h.clone(), password: "nuova-pw".into(), plugin: None }]).await.unwrap();
        assert!(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", &name, "usr_it"), pw(password)).await.is_err());

        root.apply_user_ops(&[UserOp::Rename { user: name.clone(), host: h.clone(), new_user: renamed.clone(), new_host: h.clone() }]).await.unwrap();
        let users = root.list_users().await.unwrap();
        assert!(users.rows.iter().any(|r| r[0].as_deref() == Some(renamed.as_str())));

        // Never the account in use; errors don't leak passwords.
        let e = root.apply_user_ops(&[UserOp::Drop { user: "root".into(), host: "%".into(), reassign_to: None }]).await.unwrap_err().to_string();
        assert!(e.contains("connesso"), "{e}");
        let e = root
            .apply_user_ops(&[UserOp::Create { user: renamed.clone(), host: h.clone(), password: Some("segreta-123".into()), plugin: None, attrs: RoleAttrs::default() }])
            .await
            .unwrap_err()
            .to_string();
        assert!(!e.contains("segreta-123") && e.contains("••••"), "{e}");

        root.apply_user_ops(&[UserOp::Drop { user: renamed.clone(), host: h.clone(), reassign_to: None }]).await.unwrap();
        let users = root.list_users().await.unwrap();
        assert!(!users.rows.iter().any(|r| r[0].as_deref().is_some_and(|u| u.starts_with(&name))));
    };
    let res = AssertUnwindSafe(run).catch_unwind().await;
    sql(&root, &format!("DROP USER IF EXISTS '{name}'@'%', '{renamed}'@'%'")).await;
    sql(&root, "DROP DATABASE IF EXISTS usr_it").await;
    root.close().await;
    if let Err(p) = res {
        std::panic::resume_unwind(p);
    }
}

#[tokio::test]
async fn postgres_role_lifecycle() {
    if !enabled() {
        return;
    }
    let pool = pool();
    let admin = drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", "sinlog", "sinlog"), pw("sinlogpw")).await.unwrap();
    let caps = admin.user_caps().await.unwrap();
    assert_eq!(caps.flavor, Flavor::Postgres);
    assert!(caps.can_manage, "{caps:?}");
    assert!(caps.databases.iter().any(|d| d == "sinlog"));

    let t = tag();
    let role = format!("it_role_{t}");
    let group = format!("it_grp_{t}");
    let schema = format!("usr_it_{t}");
    let password = "Pàss'w0rd";
    sql(&admin, &format!("CREATE SCHEMA {schema}")).await;
    sql(&admin, &format!("CREATE TABLE {schema}.t1 (id int)")).await;
    sql(&admin, &format!("CREATE ROLE {group}")).await;

    let run = async {
        let attrs = RoleAttrs { login: Some(true), conn_limit: Some(5), ..Default::default() };
        let pv = admin.preview_user_ops(&[UserOp::Create { user: role.clone(), host: String::new(), password: Some(password.into()), plugin: None, attrs: attrs.clone() }]).await.unwrap();
        assert!(pv[0].display.ends_with("PASSWORD '••••'"), "{}", pv[0].display);
        admin
            .apply_user_ops(&[UserOp::Create { user: role.clone(), host: String::new(), password: Some(password.into()), plugin: None, attrs }])
            .await
            .unwrap();
        // Logged in with the SCRAM verifier we computed; stored as SCRAM, never as text.
        let r = admin.fetch(format!("SELECT (rolpassword LIKE 'SCRAM-SHA-256$4096:%')::text FROM pg_authid WHERE rolname = '{role}'"), 1).await.unwrap();
        assert_eq!(r.rows[0][0].as_deref(), Some("true"));
        let me = drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", &role, "sinlog"), pw(password)).await.unwrap();
        let c = me.user_caps().await.unwrap();
        assert!(!c.can_manage, "{c:?}");
        assert!(me.fetch(format!("SELECT * FROM {schema}.t1"), 1).await.is_err());

        admin
            .apply_user_ops(&[
                UserOp::Grant { user: role.clone(), host: String::new(), privs: vec!["USAGE".into(), "CREATE".into()], scope: Scope::Schema { schema: schema.clone() }, grant_option: false, default_privileges: false },
                UserOp::Grant {
                    user: role.clone(),
                    host: String::new(),
                    privs: vec!["SELECT".into()],
                    scope: Scope::AllTables { schema: schema.clone() },
                    grant_option: false,
                    default_privileges: true,
                },
                UserOp::GrantRole { user: role.clone(), role: group.clone() },
            ])
            .await
            .unwrap();
        me.fetch(format!("SELECT * FROM {schema}.t1"), 1).await.unwrap();
        // Default privileges: a table created later by the admin is readable too.
        sql(&admin, &format!("CREATE TABLE {schema}.t2 (id int)")).await;
        me.fetch(format!("SELECT * FROM {schema}.t2"), 1).await.unwrap();

        let p = admin.user_privileges(&role, "").await.unwrap();
        let s = p.entries.iter().find(|e| e.scope == Scope::Schema { schema: schema.clone() }).expect("schema entry");
        assert_eq!(s.privs, ["USAGE", "CREATE"]);
        let t1 = p.entries.iter().find(|e| e.scope == Scope::Table { schema: schema.clone(), table: "t1".into() }).expect("t1");
        assert_eq!(t1.privs, ["SELECT"]);
        assert_eq!(p.member_of, std::slice::from_ref(&group));

        admin
            .apply_user_ops(&[UserOp::Revoke { user: role.clone(), host: String::new(), privs: vec!["SELECT".into()], scope: Scope::Table { schema: schema.clone(), table: "t1".into() }, default_privileges: false }])
            .await
            .unwrap();
        assert!(me.fetch(format!("SELECT * FROM {schema}.t1"), 1).await.is_err());

        // The role owns a table: a plain DROP explains how to proceed; with reassign it works.
        me.run_query("t", None, format!("CREATE TABLE {schema}.mine (id int)"), 1, "q").await.unwrap();
        me.close().await;
        let e = admin.apply_user_ops(&[UserOp::Drop { user: role.clone(), host: String::new(), reassign_to: None }]).await.unwrap_err().to_string();
        assert!(e.contains("riassegna"), "{e}");
        let e = admin.apply_user_ops(&[UserOp::Lock { user: "sinlog".into(), host: String::new() }]).await.unwrap_err().to_string();
        assert!(e.contains("connesso"), "{e}");
        admin.apply_user_ops(&[UserOp::Drop { user: role.clone(), host: String::new(), reassign_to: Some("sinlog".into()) }]).await.unwrap();
        let r = admin.fetch(format!("SELECT tableowner FROM pg_tables WHERE schemaname = '{schema}' AND tablename = 'mine'"), 1).await.unwrap();
        assert_eq!(r.rows[0][0].as_deref(), Some("sinlog"));
        let r = admin.fetch(format!("SELECT count(*) FROM pg_roles WHERE rolname = '{role}'"), 1).await.unwrap();
        assert_eq!(r.rows[0][0].as_deref(), Some("0"));
    };
    let res = AssertUnwindSafe(run).catch_unwind().await;
    let _ = admin.run_query("t", None, format!("DROP SCHEMA IF EXISTS {schema} CASCADE"), 1, "q").await;
    let _ = admin.run_query("t", None, format!("DROP OWNED BY {role}; DROP ROLE IF EXISTS {role}"), 1, "q").await;
    let _ = admin.run_query("t", None, format!("DROP ROLE IF EXISTS {group}"), 1, "q").await;
    admin.close().await;
    if let Err(p) = res {
        std::panic::resume_unwind(p);
    }
}
