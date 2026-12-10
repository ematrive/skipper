//! Database accounts: MySQL/MariaDB users and Postgres roles, as previewable statements.
//!
//! Every change is generated from structured ops (no free SQL): names are quoted, privileges
//! are checked against a whitelist. Passwords never appear in what is shown or returned in
//! errors (`display`), and on Postgres they are sent as a SCRAM-SHA-256 verifier computed
//! here, so the server never sees (or logs) the clear text.
use std::collections::BTreeMap;

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection};

use super::sql::{quote_ident as qi, quote_lit as ql, SessionConn};
use super::OpenConnection;
use crate::model::DbKind;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Flavor {
    Mysql,
    Mariadb,
    Postgres,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Scope {
    Global,
    Database { db: String },
    Schema { schema: String },
    Table { schema: String, table: String },
    /// Postgres: every table in a schema.
    AllTables { schema: String },
}

/// Postgres role attributes; `None` = leave unchanged.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoleAttrs {
    pub login: Option<bool>,
    pub superuser: Option<bool>,
    pub createdb: Option<bool>,
    pub createrole: Option<bool>,
    pub replication: Option<bool>,
    pub conn_limit: Option<i32>,
    /// Timestamp, or "" for no expiry.
    pub valid_until: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum UserOp {
    Create {
        user: String,
        #[serde(default)]
        host: String,
        password: Option<String>,
        /// MySQL authentication plugin.
        plugin: Option<String>,
        #[serde(default)]
        attrs: RoleAttrs,
    },
    SetPassword {
        user: String,
        #[serde(default)]
        host: String,
        password: String,
        plugin: Option<String>,
    },
    Rename {
        user: String,
        #[serde(default)]
        host: String,
        new_user: String,
        #[serde(default)]
        new_host: String,
    },
    Drop {
        user: String,
        #[serde(default)]
        host: String,
        /// Postgres: hand owned objects to this role first.
        reassign_to: Option<String>,
    },
    Lock {
        user: String,
        #[serde(default)]
        host: String,
    },
    Unlock {
        user: String,
        #[serde(default)]
        host: String,
    },
    ExpirePassword {
        user: String,
        #[serde(default)]
        host: String,
    },
    SetAttrs {
        user: String,
        attrs: RoleAttrs,
    },
    Grant {
        user: String,
        #[serde(default)]
        host: String,
        privs: Vec<String>,
        scope: Scope,
        #[serde(default)]
        grant_option: bool,
        /// Postgres + AllTables: also tables created in the future.
        #[serde(default)]
        default_privileges: bool,
    },
    Revoke {
        user: String,
        #[serde(default)]
        host: String,
        privs: Vec<String>,
        scope: Scope,
        #[serde(default)]
        default_privileges: bool,
    },
    GrantRole {
        user: String,
        role: String,
    },
    RevokeRole {
        user: String,
        role: String,
    },
}

impl UserOp {
    fn account(&self) -> (&str, &str) {
        match self {
            UserOp::Create { user, host, .. }
            | UserOp::SetPassword { user, host, .. }
            | UserOp::Rename { user, host, .. }
            | UserOp::Drop { user, host, .. }
            | UserOp::Lock { user, host }
            | UserOp::Unlock { user, host }
            | UserOp::ExpirePassword { user, host }
            | UserOp::Grant { user, host, .. }
            | UserOp::Revoke { user, host, .. } => (user, host),
            UserOp::SetAttrs { user, .. } | UserOp::GrantRole { user, .. } | UserOp::RevokeRole { user, .. } => (user, ""),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Statement {
    #[serde(skip)]
    pub sql: String,
    /// Same statement with passwords masked: the only form ever shown.
    pub display: String,
}

const MASK: &str = "'••••'";

const MYSQL_PRIVS: &[&str] = &[
    "ALL PRIVILEGES",
    "ALTER",
    "ALTER ROUTINE",
    "CREATE",
    "CREATE ROLE",
    "CREATE ROUTINE",
    "CREATE TABLESPACE",
    "CREATE TEMPORARY TABLES",
    "CREATE USER",
    "CREATE VIEW",
    "DELETE",
    "DROP",
    "DROP ROLE",
    "EVENT",
    "EXECUTE",
    "FILE",
    "GRANT OPTION",
    "INDEX",
    "INSERT",
    "LOCK TABLES",
    "PROCESS",
    "REFERENCES",
    "RELOAD",
    "REPLICATION CLIENT",
    "REPLICATION SLAVE",
    "SELECT",
    "SHOW DATABASES",
    "SHOW VIEW",
    "SHUTDOWN",
    "SUPER",
    "TRIGGER",
    "UPDATE",
    "USAGE",
    // MariaDB names
    "BINLOG MONITOR",
    "BINLOG ADMIN",
    "BINLOG REPLAY",
    "CONNECTION ADMIN",
    "DELETE HISTORY",
    "FEDERATED ADMIN",
    "READ_ONLY ADMIN",
    "REPLICA MONITOR",
    "REPLICATION MASTER ADMIN",
    "REPLICATION SLAVE ADMIN",
    "SET USER",
    "SHOW CREATE ROUTINE",
    "SLAVE MONITOR",
];

const PG_DB_PRIVS: &[&str] = &["CONNECT", "CREATE", "TEMPORARY", "TEMP", "ALL PRIVILEGES"];
const PG_SCHEMA_PRIVS: &[&str] = &["USAGE", "CREATE", "ALL PRIVILEGES"];
const PG_TABLE_PRIVS: &[&str] = &["SELECT", "INSERT", "UPDATE", "DELETE", "TRUNCATE", "REFERENCES", "TRIGGER", "MAINTAIN", "ALL PRIVILEGES"];

fn check_privs(flavor: Flavor, scope: &Scope, privs: &[String]) -> Result<String> {
    if privs.is_empty() {
        bail!("nessun privilegio selezionato");
    }
    let allowed: &[&str] = match (flavor, scope) {
        (Flavor::Postgres, Scope::Database { .. }) => PG_DB_PRIVS,
        (Flavor::Postgres, Scope::Schema { .. }) => PG_SCHEMA_PRIVS,
        (Flavor::Postgres, Scope::Table { .. } | Scope::AllTables { .. }) => PG_TABLE_PRIVS,
        (Flavor::Postgres, Scope::Global) => bail!("Postgres non ha privilegi globali: usa gli attributi del ruolo"),
        (_, Scope::Schema { .. } | Scope::AllTables { .. }) => bail!("ambito non valido per MySQL"),
        _ => MYSQL_PRIVS,
    };
    let mut out = Vec::new();
    for p in privs {
        let p = p.trim().to_uppercase();
        // MySQL 8 dynamic privileges are single upper-case words (BINLOG_ADMIN, …).
        let dynamic = flavor == Flavor::Mysql && !p.is_empty() && p.chars().all(|c| c.is_ascii_uppercase() || c == '_');
        if !allowed.contains(&p.as_str()) && !dynamic {
            bail!("privilegio non ammesso: {p}");
        }
        out.push(p);
    }
    Ok(out.join(", "))
}

fn non_empty<'a>(what: &str, s: &'a str) -> Result<&'a str> {
    let t = s.trim();
    if t.is_empty() {
        bail!("{what} mancante");
    }
    if s.contains('\0') {
        bail!("{what} non valido");
    }
    Ok(s)
}

fn mysql_account(user: &str, host: &str) -> Result<String> {
    non_empty("nome utente", user)?;
    let host = if host.trim().is_empty() { "%" } else { host };
    Ok(format!("{}@{}", ql(DbKind::Mysql, user), ql(DbKind::Mysql, host)))
}

fn pg_role(user: &str) -> Result<String> {
    Ok(qi(DbKind::Postgres, non_empty("nome ruolo", user)?))
}

fn mysql_scope(scope: &Scope) -> Result<String> {
    let k = DbKind::Mysql;
    Ok(match scope {
        Scope::Global => "*.*".into(),
        Scope::Database { db } => format!("{}.*", qi(k, non_empty("database", db)?)),
        Scope::Table { schema, table } => format!("{}.{}", qi(k, non_empty("database", schema)?), qi(k, non_empty("tabella", table)?)),
        _ => bail!("ambito non valido per MySQL"),
    })
}

fn pg_scope(scope: &Scope) -> Result<String> {
    let k = DbKind::Postgres;
    Ok(match scope {
        Scope::Database { db } => format!("DATABASE {}", qi(k, non_empty("database", db)?)),
        Scope::Schema { schema } => format!("SCHEMA {}", qi(k, non_empty("schema", schema)?)),
        Scope::Table { schema, table } => format!("TABLE {}.{}", qi(k, non_empty("schema", schema)?), qi(k, non_empty("tabella", table)?)),
        Scope::AllTables { schema } => format!("ALL TABLES IN SCHEMA {}", qi(k, non_empty("schema", schema)?)),
        Scope::Global => bail!("Postgres non ha privilegi globali: usa gli attributi del ruolo"),
    })
}

fn plugin_clause(plugin: &Option<String>) -> Result<String> {
    match plugin.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        None => Ok(String::new()),
        Some(p) if p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => Ok(format!(" WITH {p}")),
        Some(p) => bail!("plugin non valido: {p}"),
    }
}

// ---------- SCRAM-SHA-256 verifier (what psql's \password sends) ----------

pub const SCRAM_ITERATIONS: u32 = 4096;

pub fn scram_verifier(password: &str, salt: &[u8], iterations: u32) -> String {
    // SASLprep like libpq; passwords it rejects are used as-is (also what the server does).
    let pw = stringprep::saslprep(password).map(|c| c.into_owned()).unwrap_or_else(|_| password.to_string());
    let hmac = |key: &[u8], data: &[&[u8]]| {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
        for d in data {
            m.update(d);
        }
        m.finalize().into_bytes()
    };
    // PBKDF2-HMAC-SHA256, a single 32-byte block.
    let mut u = hmac(pw.as_bytes(), &[salt, &1u32.to_be_bytes()]);
    let mut salted = u;
    for _ in 1..iterations {
        u = hmac(pw.as_bytes(), &[&u]);
        for (s, b) in salted.iter_mut().zip(u.iter()) {
            *s ^= b;
        }
    }
    let client_key = hmac(&salted, &[b"Client Key"]);
    let stored_key = Sha256::digest(client_key);
    let server_key = hmac(&salted, &[b"Server Key"]);
    let b64 = base64::engine::general_purpose::STANDARD;
    format!("SCRAM-SHA-256${iterations}:{}${}:{}", b64.encode(salt), b64.encode(stored_key), b64.encode(server_key))
}

fn pg_password(password: &str) -> String {
    let salt = uuid::Uuid::new_v4().into_bytes(); // 16 random bytes
    ql(DbKind::Postgres, &scram_verifier(password, &salt, SCRAM_ITERATIONS))
}

fn pg_attrs(a: &RoleAttrs) -> Vec<String> {
    let flag = |v: Option<bool>, name: &str| v.map(|b| if b { name.to_string() } else { format!("NO{name}") });
    let mut out: Vec<String> = [
        flag(a.login, "LOGIN"),
        flag(a.superuser, "SUPERUSER"),
        flag(a.createdb, "CREATEDB"),
        flag(a.createrole, "CREATEROLE"),
        flag(a.replication, "REPLICATION"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(n) = a.conn_limit {
        out.push(format!("CONNECTION LIMIT {}", n.max(-1)));
    }
    if let Some(v) = &a.valid_until {
        let v = v.trim();
        out.push(format!("VALID UNTIL {}", ql(DbKind::Postgres, if v.is_empty() { "infinity" } else { v })));
    }
    out
}

/// Builds the statements for `ops`. `sql` carries real secrets, `display` masks them.
pub fn users_sql(flavor: Flavor, ops: &[UserOp]) -> Result<Vec<Statement>> {
    let mut out = Vec::new();
    let mut push = |sql: String, display: Option<String>| {
        let display = display.unwrap_or_else(|| sql.clone());
        out.push(Statement { sql, display });
    };
    let pg = flavor == Flavor::Postgres;
    let my = DbKind::Mysql;
    for op in ops {
        match op {
            UserOp::Create { user, host, password, plugin, attrs } => {
                if pg {
                    let mut parts = pg_attrs(attrs);
                    let head = format!("CREATE ROLE {}", pg_role(user)?);
                    match password.as_deref().filter(|p| !p.is_empty()) {
                        Some(p) => {
                            let mut shown = parts.clone();
                            shown.push(format!("PASSWORD {MASK}"));
                            parts.push(format!("PASSWORD {}", pg_password(p)));
                            push(format!("{head} WITH {}", parts.join(" ")), Some(format!("{head} WITH {}", shown.join(" "))));
                        }
                        None if parts.is_empty() => push(head, None),
                        None => push(format!("{head} WITH {}", parts.join(" ")), None),
                    }
                } else {
                    let acc = mysql_account(user, host)?;
                    let with = if flavor == Flavor::Mysql { plugin_clause(plugin)? } else { String::new() };
                    match password.as_deref().filter(|p| !p.is_empty()) {
                        Some(p) => push(
                            format!("CREATE USER {acc} IDENTIFIED{with} BY {}", ql(my, p)),
                            Some(format!("CREATE USER {acc} IDENTIFIED{with} BY {MASK}")),
                        ),
                        None => push(format!("CREATE USER {acc}"), None),
                    }
                }
            }
            UserOp::SetPassword { user, host, password, plugin } => {
                if password.is_empty() {
                    bail!("password vuota");
                }
                if pg {
                    let r = pg_role(user)?;
                    push(format!("ALTER ROLE {r} WITH PASSWORD {}", pg_password(password)), Some(format!("ALTER ROLE {r} WITH PASSWORD {MASK}")));
                } else {
                    let acc = mysql_account(user, host)?;
                    let with = if flavor == Flavor::Mysql { plugin_clause(plugin)? } else { String::new() };
                    push(
                        format!("ALTER USER {acc} IDENTIFIED{with} BY {}", ql(my, password)),
                        Some(format!("ALTER USER {acc} IDENTIFIED{with} BY {MASK}")),
                    );
                }
            }
            UserOp::Rename { user, host, new_user, new_host } => {
                if pg {
                    push(format!("ALTER ROLE {} RENAME TO {}", pg_role(user)?, pg_role(new_user)?), None);
                } else {
                    push(format!("RENAME USER {} TO {}", mysql_account(user, host)?, mysql_account(new_user, new_host)?), None);
                }
            }
            UserOp::Drop { user, host, reassign_to } => {
                if pg {
                    let r = pg_role(user)?;
                    if let Some(to) = reassign_to.as_deref().filter(|t| !t.trim().is_empty()) {
                        push(format!("REASSIGN OWNED BY {r} TO {}", pg_role(to)?), None);
                        push(format!("DROP OWNED BY {r}"), None);
                    }
                    push(format!("DROP ROLE {r}"), None);
                } else {
                    push(format!("DROP USER {}", mysql_account(user, host)?), None);
                }
            }
            UserOp::Lock { user, host } | UserOp::Unlock { user, host } => {
                let lock = matches!(op, UserOp::Lock { .. });
                if pg {
                    push(format!("ALTER ROLE {} WITH {}", pg_role(user)?, if lock { "NOLOGIN" } else { "LOGIN" }), None);
                } else {
                    push(format!("ALTER USER {} ACCOUNT {}", mysql_account(user, host)?, if lock { "LOCK" } else { "UNLOCK" }), None);
                }
            }
            UserOp::ExpirePassword { user, host } => {
                if pg {
                    push(format!("ALTER ROLE {} VALID UNTIL 'now'", pg_role(user)?), None);
                } else {
                    push(format!("ALTER USER {} PASSWORD EXPIRE", mysql_account(user, host)?), None);
                }
            }
            UserOp::SetAttrs { user, attrs } => {
                if !pg {
                    bail!("attributi del ruolo disponibili solo su Postgres");
                }
                let parts = pg_attrs(attrs);
                if !parts.is_empty() {
                    push(format!("ALTER ROLE {} WITH {}", pg_role(user)?, parts.join(" ")), None);
                }
            }
            UserOp::Grant { user, host, privs, scope, grant_option, default_privileges } => {
                let p = check_privs(flavor, scope, privs)?;
                if pg {
                    let r = pg_role(user)?;
                    let wgo = if *grant_option { " WITH GRANT OPTION" } else { "" };
                    push(format!("GRANT {p} ON {} TO {r}{wgo}", pg_scope(scope)?), None);
                    if *default_privileges {
                        let Scope::AllTables { schema } = scope else { bail!("i privilegi predefiniti valgono solo per «tutte le tabelle»") };
                        push(format!("ALTER DEFAULT PRIVILEGES IN SCHEMA {} GRANT {p} ON TABLES TO {r}{wgo}", qi(DbKind::Postgres, schema)), None);
                    }
                } else {
                    let wgo = if *grant_option { " WITH GRANT OPTION" } else { "" };
                    push(format!("GRANT {p} ON {} TO {}{wgo}", mysql_scope(scope)?, mysql_account(user, host)?), None);
                }
            }
            UserOp::Revoke { user, host, privs, scope, default_privileges } => {
                let p = check_privs(flavor, scope, privs)?;
                if pg {
                    let r = pg_role(user)?;
                    push(format!("REVOKE {p} ON {} FROM {r}", pg_scope(scope)?), None);
                    if *default_privileges {
                        let Scope::AllTables { schema } = scope else { bail!("i privilegi predefiniti valgono solo per «tutte le tabelle»") };
                        push(format!("ALTER DEFAULT PRIVILEGES IN SCHEMA {} REVOKE {p} ON TABLES FROM {r}", qi(DbKind::Postgres, schema)), None);
                    }
                } else {
                    push(format!("REVOKE {p} ON {} FROM {}", mysql_scope(scope)?, mysql_account(user, host)?), None);
                }
            }
            UserOp::GrantRole { user, role } | UserOp::RevokeRole { user, role } => {
                if !pg {
                    bail!("appartenenza ai ruoli gestita solo su Postgres");
                }
                if matches!(op, UserOp::GrantRole { .. }) {
                    push(format!("GRANT {} TO {}", pg_role(role)?, pg_role(user)?), None);
                } else {
                    push(format!("REVOKE {} FROM {}", pg_role(role)?, pg_role(user)?), None);
                }
            }
        }
    }
    Ok(out)
}

// ---------- reading state ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserCaps {
    pub flavor: Flavor,
    pub version: String,
    pub current_user: String,
    pub current_host: String,
    /// Best-effort hint from the visible privilege tables: roles can grant more.
    pub can_manage: bool,
    pub can_grant: bool,
    /// MySQL: authentication plugins seen on the server's accounts.
    pub plugins: Vec<String>,
    /// Postgres: all roles (for membership and REASSIGN) and databases (for grants).
    pub roles: Vec<String>,
    pub databases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrivEntry {
    pub scope: Scope,
    pub privs: Vec<String>,
    /// Privileges held WITH GRANT OPTION.
    pub grantable: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPrivileges {
    pub entries: Vec<PrivEntry>,
    /// MySQL: SHOW GRANTS output, shown as-is.
    pub grants: Vec<String>,
    /// Postgres: roles this role is a member of.
    pub member_of: Vec<String>,
}

/// Groups (scope, privilege, grantable) rows into one entry per scope.
pub fn group_privs(rows: impl IntoIterator<Item = (Scope, String, bool)>) -> Vec<PrivEntry> {
    let mut map: BTreeMap<Scope, (Vec<String>, Vec<String>)> = BTreeMap::new();
    for (scope, p, g) in rows {
        let p = p.to_uppercase();
        if p == "USAGE" && !matches!(scope, Scope::Schema { .. }) {
            continue; // MySQL's "no privileges" marker
        }
        let e = map.entry(scope).or_default();
        if g && !e.1.contains(&p) {
            e.1.push(p.clone());
        }
        if !e.0.contains(&p) {
            e.0.push(p);
        }
    }
    map.into_iter().map(|(scope, (privs, grantable))| PrivEntry { scope, privs, grantable }).collect()
}

fn col(rs: &super::sql::ResultSet, row: usize, i: usize) -> String {
    rs.rows.get(row).and_then(|r| r.get(i)).cloned().flatten().unwrap_or_default()
}

impl OpenConnection {
    async fn flavor(&self) -> Result<(Flavor, String)> {
        match self.config.kind {
            DbKind::Postgres => {
                let rs = self.fetch("SHOW server_version".into(), 1).await?;
                Ok((Flavor::Postgres, col(&rs, 0, 0)))
            }
            DbKind::Mysql => {
                let rs = self.fetch("SELECT VERSION()".into(), 1).await?;
                let v = col(&rs, 0, 0);
                Ok((if v.to_lowercase().contains("mariadb") { Flavor::Mariadb } else { Flavor::Mysql }, v))
            }
            _ => bail!("utenti non disponibili per questo tipo di DB"),
        }
    }

    async fn whoami(&self) -> Result<(String, String)> {
        if self.config.kind == DbKind::Postgres {
            let rs = self.fetch("SELECT current_user".into(), 1).await?;
            return Ok((col(&rs, 0, 0), String::new()));
        }
        let rs = self.fetch("SELECT CURRENT_USER()".into(), 1).await?;
        let cu = col(&rs, 0, 0);
        Ok(match cu.rsplit_once('@') {
            Some((u, h)) => (u.to_string(), h.to_string()),
            None => (cu, String::new()),
        })
    }

    pub async fn user_caps(&self) -> Result<UserCaps> {
        let (flavor, version) = self.flavor().await?;
        let (current_user, current_host) = self.whoami().await?;
        let mut caps = UserCaps { flavor, version, current_user, current_host, can_manage: false, can_grant: false, plugins: vec![], roles: vec![], databases: vec![] };
        if flavor == Flavor::Postgres {
            let rs = self.fetch("SELECT rolsuper::text, rolcreaterole::text FROM pg_roles WHERE rolname = current_user".into(), 1).await?;
            let sup = col(&rs, 0, 0) == "true";
            caps.can_manage = sup || col(&rs, 0, 1) == "true";
            caps.can_grant = caps.can_manage;
            caps.roles = self.fetch("SELECT rolname FROM pg_roles WHERE rolname NOT LIKE 'pg\\_%' ORDER BY 1".into(), 10_000).await?.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect();
            caps.databases = self
                .fetch("SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY 1".into(), 10_000)
                .await?
                .rows
                .into_iter()
                .filter_map(|r| r.into_iter().next().flatten())
                .collect();
        } else {
            let grantee = ql(DbKind::Mysql, &format!("'{}'@'{}'", caps.current_user, caps.current_host));
            let rs = self.fetch(format!("SELECT PRIVILEGE_TYPE, IS_GRANTABLE FROM information_schema.USER_PRIVILEGES WHERE GRANTEE = {grantee}"), 1000).await?;
            for r in &rs.rows {
                let p = r.first().cloned().flatten().unwrap_or_default();
                caps.can_manage |= p == "CREATE USER" || p == "SUPER";
                caps.can_grant |= r.get(1).cloned().flatten().as_deref() == Some("YES");
            }
            caps.plugins = self
                .fetch("SELECT DISTINCT plugin FROM mysql.user WHERE plugin <> '' ORDER BY 1".into(), 100)
                .await
                .map(|rs| rs.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect())
                .unwrap_or_default();
        }
        Ok(caps)
    }

    pub async fn user_privileges(&self, user: &str, host: &str) -> Result<UserPrivileges> {
        match self.config.kind {
            DbKind::Mysql => {
                let k = DbKind::Mysql;
                let host = if host.is_empty() { "%" } else { host };
                let grantee = ql(k, &format!("'{user}'@'{host}'"));
                let mut rows = Vec::new();
                let g = self.fetch(format!("SELECT PRIVILEGE_TYPE, IS_GRANTABLE FROM information_schema.USER_PRIVILEGES WHERE GRANTEE = {grantee}"), 10_000).await?;
                for r in g.rows {
                    rows.push((Scope::Global, r[0].clone().unwrap_or_default(), r[1].as_deref() == Some("YES")));
                }
                let s = self.fetch(format!("SELECT TABLE_SCHEMA, PRIVILEGE_TYPE, IS_GRANTABLE FROM information_schema.SCHEMA_PRIVILEGES WHERE GRANTEE = {grantee}"), 10_000).await?;
                for r in s.rows {
                    rows.push((Scope::Database { db: r[0].clone().unwrap_or_default() }, r[1].clone().unwrap_or_default(), r[2].as_deref() == Some("YES")));
                }
                let t = self
                    .fetch(format!("SELECT TABLE_SCHEMA, TABLE_NAME, PRIVILEGE_TYPE, IS_GRANTABLE FROM information_schema.TABLE_PRIVILEGES WHERE GRANTEE = {grantee}"), 10_000)
                    .await?;
                for r in t.rows {
                    rows.push((
                        Scope::Table { schema: r[0].clone().unwrap_or_default(), table: r[1].clone().unwrap_or_default() },
                        r[2].clone().unwrap_or_default(),
                        r[3].as_deref() == Some("YES"),
                    ));
                }
                let grants = self
                    .fetch(format!("SHOW GRANTS FOR {}", mysql_account(user, host)?), 10_000)
                    .await
                    .map(|rs| rs.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect())
                    .unwrap_or_else(|e| vec![format!("-- SHOW GRANTS non disponibile: {e}")]);
                Ok(UserPrivileges { entries: group_privs(rows), grants, member_of: vec![] })
            }
            DbKind::Postgres => {
                let r = ql(DbKind::Postgres, user);
                let oid = format!("(SELECT oid FROM pg_roles WHERE rolname = {r})");
                let mut rows = Vec::new();
                let d = self
                    .fetch(format!("SELECT d.datname, a.privilege_type, a.is_grantable::text FROM pg_database d, aclexplode(d.datacl) a WHERE a.grantee = {oid}"), 10_000)
                    .await?;
                for x in d.rows {
                    rows.push((Scope::Database { db: x[0].clone().unwrap_or_default() }, x[1].clone().unwrap_or_default(), x[2].as_deref() == Some("true")));
                }
                let s = self
                    .fetch(format!("SELECT n.nspname, a.privilege_type, a.is_grantable::text FROM pg_namespace n, aclexplode(n.nspacl) a WHERE a.grantee = {oid}"), 10_000)
                    .await?;
                for x in s.rows {
                    rows.push((Scope::Schema { schema: x[0].clone().unwrap_or_default() }, x[1].clone().unwrap_or_default(), x[2].as_deref() == Some("true")));
                }
                let t = self
                    .fetch(
                        format!(
                            "SELECT n.nspname, c.relname, a.privilege_type, a.is_grantable::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, aclexplode(c.relacl) a \
                             WHERE c.relkind IN ('r','v','m','p','f') AND a.grantee = {oid} AND n.nspname NOT LIKE 'pg\\_%' AND n.nspname <> 'information_schema'"
                        ),
                        100_000,
                    )
                    .await?;
                for x in t.rows {
                    rows.push((
                        Scope::Table { schema: x[0].clone().unwrap_or_default(), table: x[1].clone().unwrap_or_default() },
                        x[2].clone().unwrap_or_default(),
                        x[3].as_deref() == Some("true"),
                    ));
                }
                let m = self
                    .fetch(format!("SELECT r.rolname FROM pg_auth_members m JOIN pg_roles r ON r.oid = m.roleid WHERE m.member = {oid} ORDER BY 1"), 10_000)
                    .await?;
                Ok(UserPrivileges { entries: group_privs(rows), grants: vec![], member_of: m.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect() })
            }
            _ => bail!("utenti non disponibili per questo tipo di DB"),
        }
    }

    pub async fn preview_user_ops(&self, ops: &[UserOp]) -> Result<Vec<Statement>> {
        let (flavor, _) = self.flavor().await?;
        users_sql(flavor, ops)
    }

    /// Runs the ops. Refuses to drop/lock/rename the account this connection uses.
    pub async fn apply_user_ops(&self, ops: &[UserOp]) -> Result<usize> {
        let (flavor, _) = self.flavor().await?;
        let (me, my_host) = self.whoami().await?;
        for op in ops {
            if matches!(op, UserOp::Drop { .. } | UserOp::Lock { .. } | UserOp::Rename { .. }) {
                let (u, h) = op.account();
                let h = if h.is_empty() { "%" } else { h };
                if u == me && (flavor == Flavor::Postgres || h == my_host) {
                    bail!("non puoi eliminare, bloccare o rinominare l'utente con cui sei connesso ({me})");
                }
            }
        }
        let stmts = users_sql(flavor, ops)?;
        let total = stmts.len();
        let (mut conn, _) = self.new_session_conn().await?;
        // Errors carry `display` only: the real SQL may hold a password.
        let fail = |s: &Statement, e: sqlx::Error, done: usize| {
            let mut msg = format!("{e}\n→ {}", s.display);
            if flavor != Flavor::Postgres && done > 0 {
                msg.push_str(&format!("\n(già eseguiti {done} di {total} statement: su MySQL non si annullano)"));
            }
            if msg.contains("depend on it") || msg.contains("dipendono") {
                msg.push_str("\nIl ruolo possiede o ha permessi su oggetti: usa «riassegna a» (vale solo per il database connesso; ripeti negli altri DB).");
            }
            anyhow!(msg)
        };
        match &mut conn {
            SessionConn::Postgres(c) => {
                let mut tx = c.begin().await?;
                for s in &stmts {
                    sqlx::raw_sql(AssertSqlSafe(s.sql.clone())).execute(&mut *tx).await.map_err(|e| fail(s, e, 0))?;
                }
                tx.commit().await?;
            }
            SessionConn::Mysql(c) => {
                for (i, s) in stmts.iter().enumerate() {
                    sqlx::raw_sql(AssertSqlSafe(s.sql.clone())).execute(&mut *c).await.map_err(|e| fail(s, e, i))?;
                }
            }
            SessionConn::Sqlite(_) => bail!("utenti non disponibili per SQLite"),
            SessionConn::Mssql(_) | SessionConn::Oracle(_) => bail!("utenti non disponibili per SQL Server / Oracle"),
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[Statement]) -> Vec<&str> {
        v.iter().map(|x| x.sql.as_str()).collect()
    }
    fn d(v: &[Statement]) -> Vec<&str> {
        v.iter().map(|x| x.display.as_str()).collect()
    }

    #[test]
    fn scram_matches_reference() {
        // Reference computed with Python: hashlib.pbkdf2_hmac + hmac (RFC 5802 / PG format).
        let v = scram_verifier("secret", b"0123456789abcdef", 4096);
        assert_eq!(v, include_str!("../../tests/fixtures/scram_secret.txt").trim());
    }

    #[test]
    fn mysql_create_masks_password() {
        let ops = vec![UserOp::Create { user: "it's".into(), host: "".into(), password: Some("p'w\\x".into()), plugin: Some("caching_sha2_password".into()), attrs: RoleAttrs::default() }];
        let st = users_sql(Flavor::Mysql, &ops).unwrap();
        assert_eq!(s(&st), ["CREATE USER 'it''s'@'%' IDENTIFIED WITH caching_sha2_password BY 'p''w\\\\x'"]);
        assert_eq!(d(&st), ["CREATE USER 'it''s'@'%' IDENTIFIED WITH caching_sha2_password BY '••••'"]);
        // MariaDB ignores the plugin (different syntax).
        let st = users_sql(Flavor::Mariadb, &ops).unwrap();
        assert_eq!(d(&st), ["CREATE USER 'it''s'@'%' IDENTIFIED BY '••••'"]);
        assert!(users_sql(Flavor::Mysql, &[UserOp::Create { user: "a".into(), host: "".into(), password: None, plugin: Some("x; DROP".into()), attrs: RoleAttrs::default() }]).is_err());
        assert!(users_sql(Flavor::Mysql, &[UserOp::SetPassword { user: "a".into(), host: "".into(), password: "x".into(), plugin: Some("x; DROP".into()) }]).is_err());
    }

    #[test]
    fn mysql_account_ops() {
        let st = users_sql(
            Flavor::Mysql,
            &[
                UserOp::Rename { user: "a".into(), host: "%".into(), new_user: "b".into(), new_host: "10.0.%".into() },
                UserOp::Lock { user: "b".into(), host: "10.0.%".into() },
                UserOp::Unlock { user: "b".into(), host: "10.0.%".into() },
                UserOp::ExpirePassword { user: "b".into(), host: "10.0.%".into() },
                UserOp::Drop { user: "b".into(), host: "10.0.%".into(), reassign_to: None },
            ],
        )
        .unwrap();
        assert_eq!(
            s(&st),
            [
                "RENAME USER 'a'@'%' TO 'b'@'10.0.%'",
                "ALTER USER 'b'@'10.0.%' ACCOUNT LOCK",
                "ALTER USER 'b'@'10.0.%' ACCOUNT UNLOCK",
                "ALTER USER 'b'@'10.0.%' PASSWORD EXPIRE",
                "DROP USER 'b'@'10.0.%'"
            ]
        );
    }

    #[test]
    fn mysql_grants_and_whitelist() {
        let st = users_sql(
            Flavor::Mysql,
            &[
                UserOp::Grant { user: "u".into(), host: "%".into(), privs: vec!["select".into(), "SHOW VIEW".into()], scope: Scope::Database { db: "s`db".into() }, grant_option: true, default_privileges: false },
                UserOp::Revoke { user: "u".into(), host: "%".into(), privs: vec!["UPDATE".into()], scope: Scope::Table { schema: "db".into(), table: "t".into() }, default_privileges: false },
                UserOp::Grant { user: "u".into(), host: "%".into(), privs: vec!["BINLOG_ADMIN".into()], scope: Scope::Global, grant_option: false, default_privileges: false },
            ],
        )
        .unwrap();
        assert_eq!(
            s(&st),
            ["GRANT SELECT, SHOW VIEW ON `s``db`.* TO 'u'@'%' WITH GRANT OPTION", "REVOKE UPDATE ON `db`.`t` FROM 'u'@'%'", "GRANT BINLOG_ADMIN ON *.* TO 'u'@'%'"]
        );
        for bad in ["SELECT ON x TO y; --", "SELECT, DROP", "X'"] {
            let op = UserOp::Grant { user: "u".into(), host: "%".into(), privs: vec![bad.into()], scope: Scope::Global, grant_option: false, default_privileges: false };
            assert!(users_sql(Flavor::Mysql, &[op]).is_err(), "{bad}");
        }
        // Dynamic privileges are MySQL-only; schema scope is Postgres-only.
        let op = UserOp::Grant { user: "u".into(), host: "%".into(), privs: vec!["FOO_ADMIN".into()], scope: Scope::Global, grant_option: false, default_privileges: false };
        assert!(users_sql(Flavor::Mariadb, &[op]).is_err());
        let op = UserOp::Grant { user: "u".into(), host: "%".into(), privs: vec!["USAGE".into()], scope: Scope::Schema { schema: "x".into() }, grant_option: false, default_privileges: false };
        assert!(users_sql(Flavor::Mysql, &[op]).is_err());
        assert!(users_sql(Flavor::Mysql, &[UserOp::Drop { user: " ".into(), host: "%".into(), reassign_to: None }]).is_err());
    }

    #[test]
    fn pg_roles() {
        let attrs = RoleAttrs { login: Some(true), superuser: Some(false), createdb: Some(true), conn_limit: Some(5), valid_until: Some("".into()), ..Default::default() };
        let st = users_sql(Flavor::Postgres, &[UserOp::Create { user: "Ro\"le".into(), host: "".into(), password: Some("pw".into()), plugin: None, attrs }]).unwrap();
        assert_eq!(d(&st), ["CREATE ROLE \"Ro\"\"le\" WITH LOGIN NOSUPERUSER CREATEDB CONNECTION LIMIT 5 VALID UNTIL 'infinity' PASSWORD '••••'"]);
        assert!(st[0].sql.contains("PASSWORD 'SCRAM-SHA-256$4096:"), "{}", st[0].sql);
        assert!(!st[0].sql.contains("'pw'"));

        let st = users_sql(
            Flavor::Postgres,
            &[
                UserOp::SetAttrs { user: "r".into(), attrs: RoleAttrs { createrole: Some(true), ..Default::default() } },
                UserOp::Lock { user: "r".into(), host: "".into() },
                UserOp::Rename { user: "r".into(), host: "".into(), new_user: "r2".into(), new_host: "".into() },
                UserOp::GrantRole { user: "r2".into(), role: "readers".into() },
                UserOp::RevokeRole { user: "r2".into(), role: "writers".into() },
                UserOp::Grant { user: "r2".into(), host: "".into(), privs: vec!["CONNECT".into()], scope: Scope::Database { db: "app".into() }, grant_option: false, default_privileges: false },
                UserOp::Grant { user: "r2".into(), host: "".into(), privs: vec!["USAGE".into()], scope: Scope::Schema { schema: "public".into() }, grant_option: false, default_privileges: false },
                UserOp::Grant {
                    user: "r2".into(),
                    host: "".into(),
                    privs: vec!["SELECT".into(), "INSERT".into()],
                    scope: Scope::AllTables { schema: "public".into() },
                    grant_option: false,
                    default_privileges: true,
                },
                UserOp::Revoke { user: "r2".into(), host: "".into(), privs: vec!["DELETE".into()], scope: Scope::Table { schema: "public".into(), table: "t".into() }, default_privileges: false },
                UserOp::Drop { user: "r2".into(), host: "".into(), reassign_to: Some("postgres".into()) },
            ],
        )
        .unwrap();
        assert_eq!(
            s(&st),
            [
                "ALTER ROLE \"r\" WITH CREATEROLE",
                "ALTER ROLE \"r\" WITH NOLOGIN",
                "ALTER ROLE \"r\" RENAME TO \"r2\"",
                "GRANT \"readers\" TO \"r2\"",
                "REVOKE \"writers\" FROM \"r2\"",
                "GRANT CONNECT ON DATABASE \"app\" TO \"r2\"",
                "GRANT USAGE ON SCHEMA \"public\" TO \"r2\"",
                "GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA \"public\" TO \"r2\"",
                "ALTER DEFAULT PRIVILEGES IN SCHEMA \"public\" GRANT SELECT, INSERT ON TABLES TO \"r2\"",
                "REVOKE DELETE ON TABLE \"public\".\"t\" FROM \"r2\"",
                "REASSIGN OWNED BY \"r2\" TO \"postgres\"",
                "DROP OWNED BY \"r2\"",
                "DROP ROLE \"r2\"",
            ]
        );
        let bad = UserOp::Grant { user: "r".into(), host: "".into(), privs: vec!["SELECT".into()], scope: Scope::Global, grant_option: false, default_privileges: false };
        assert!(users_sql(Flavor::Postgres, &[bad]).is_err());
        let bad = UserOp::Grant { user: "r".into(), host: "".into(), privs: vec!["SELECT".into()], scope: Scope::Database { db: "x".into() }, grant_option: false, default_privileges: false };
        assert!(users_sql(Flavor::Postgres, &[bad]).is_err());
    }

    #[test]
    fn groups_privileges_by_scope() {
        let rows = vec![
            (Scope::Global, "USAGE".to_string(), false),
            (Scope::Database { db: "a".into() }, "SELECT".into(), true),
            (Scope::Database { db: "a".into() }, "INSERT".into(), false),
            (Scope::Database { db: "a".into() }, "select".into(), false),
            (Scope::Schema { schema: "public".into() }, "USAGE".into(), false),
        ];
        let g = group_privs(rows);
        assert_eq!(
            g,
            vec![
                PrivEntry { scope: Scope::Database { db: "a".into() }, privs: vec!["SELECT".into(), "INSERT".into()], grantable: vec!["SELECT".into()] },
                PrivEntry { scope: Scope::Schema { schema: "public".into() }, privs: vec!["USAGE".into()], grantable: vec![] },
            ]
        );
    }

    #[test]
    fn ops_deserialize_from_camel_case() {
        let op: UserOp = serde_json::from_str(r#"{"type":"grant","user":"u","privs":["SELECT"],"scope":{"type":"allTables","schema":"public"},"defaultPrivileges":true}"#).unwrap();
        assert!(matches!(op, UserOp::Grant { default_privileges: true, scope: Scope::AllTables { .. }, .. }));
        let op: UserOp = serde_json::from_str(r#"{"type":"setAttrs","user":"u","attrs":{"connLimit":3,"validUntil":""}}"#).unwrap();
        assert!(matches!(op, UserOp::SetAttrs { attrs: RoleAttrs { conn_limit: Some(3), .. }, .. }));
    }
}
