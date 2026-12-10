//! Opens DB/Redis handles for a connection (optionally through an SSH tunnel).
pub mod copy;
pub mod datadiff;
pub mod tableinfo;
pub mod ddl;
pub mod desktop;
pub mod dump;
pub mod edit;
pub mod export;
pub mod import;
pub mod influx;
pub mod nodered;
pub mod nodered_live;
pub mod search;
pub mod snapshot;
pub mod stream;
pub mod kv;
pub mod kv_tools;
pub mod meta;
pub mod mqtt;
pub mod native;
pub mod sql;
pub mod users;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlSslMode};
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgSslMode};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::Row;

use crate::model::{ConnectionConfig, DbKind, ResolvedSecrets};
use crate::ssh::{SshPool, SshTarget, Tunnel};

pub enum DbHandle {
    Mysql(MySqlPool),
    Postgres(PgPool),
    Sqlite(SqlitePool),
    Redis(Box<kv::RedisHandle>),
    Mssql(Box<native::mssql::MssqlHandle>),
    Oracle(Box<native::oracle::OracleHandle>),
    Mqtt(Box<mqtt::MqttHandle>),
    Influx(Box<influx::InfluxHandle>),
    Desktop(Box<desktop::DesktopHandle>),
    NodeRed(Box<nodered::NodeRedHandle>),
}

/// A connection opened by the user. Holds the tunnel alive as long as the pool lives.
pub struct OpenConnection {
    pub config: ConnectionConfig,
    pub handle: DbHandle,
    pub server_version: String,
    pub ssh: Option<SshTarget>,
    pub(crate) sessions: sql::SessionRegistry,
    // Declared last: dropped after the pool.
    _tunnel: Option<Tunnel>,
}

impl OpenConnection {
    pub fn redis(&self) -> Result<&kv::RedisHandle> {
        match &self.handle {
            DbHandle::Redis(r) => Ok(r),
            _ => bail!("non è una connessione Redis"),
        }
    }

    pub fn mqtt(&self) -> Result<&mqtt::MqttHandle> {
        match &self.handle {
            DbHandle::Mqtt(m) => Ok(m),
            _ => bail!("non è una connessione MQTT"),
        }
    }

    pub fn influx(&self) -> Result<&influx::InfluxHandle> {
        match &self.handle {
            DbHandle::Influx(h) => Ok(h),
            _ => bail!("non è una connessione InfluxDB"),
        }
    }

    pub fn desktop(&self) -> Result<&desktop::DesktopHandle> {
        match &self.handle {
            DbHandle::Desktop(h) => Ok(h),
            _ => bail!("non è un desktop remoto"),
        }
    }

    pub fn nodered(&self) -> Result<&nodered::NodeRedHandle> {
        match &self.handle {
            DbHandle::NodeRed(h) => Ok(h),
            _ => bail!("non è Node-RED"),
        }
    }

    pub async fn close(&self) {
        match &self.handle {
            DbHandle::Mysql(p) => p.close().await,
            DbHandle::Postgres(p) => p.close().await,
            DbHandle::Sqlite(p) => p.close().await,
            DbHandle::Redis(r) => r.close(),
            DbHandle::Mssql(h) => h.close(),
            DbHandle::Oracle(h) => h.close(),
            DbHandle::Mqtt(h) => h.close(),
            DbHandle::Influx(h) => h.close(),
            DbHandle::Desktop(h) => h.close(),
            DbHandle::NodeRed(h) => h.close(),
        }
    }
}

const POOL_SIZE: u32 = 4;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

const TLS_HINT: &str = "con un certificato autofirmato o senza TLS spunta «Non verificare il certificato TLS del database» nella connessione";

/// MySQL / Postgres: the server's certificate is checked only without a tunnel (SSH already
/// protects that stretch), towards a host that is not this computer, and unless the connection
/// says not to (`tls_insecure`; None, saved before 1.47: not checked, as then).
pub fn tls_checked(config: &ConnectionConfig, tunneled: bool) -> bool {
    let local = matches!(config.host.trim().to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]" | "") || config.host.trim().parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    !tunneled && !local && matches!(config.kind, DbKind::Mysql | DbKind::Postgres) && config.tls_insecure == Some(false)
}

pub async fn open(
    ssh_pool: Arc<SshPool>,
    config: ConnectionConfig,
    secrets: ResolvedSecrets,
) -> Result<OpenConnection> {
    if config.kind.is_files() {
        anyhow::bail!("«{}» è una connessione {}: non è un database", config.name, config.kind.label());
    }
    let port = if config.port == 0 { config.kind.default_port() } else { config.port };
    let host = if config.host.is_empty() { "127.0.0.1".to_string() } else { config.host.clone() };
    let real_host = host.clone();

    let ssh_target = config.ssh.clone().map(|c| SshTarget {
        config: c,
        secret: secrets.ssh_secret.clone(),
        forward_agent: false,
    });

    let (tunnel, host, port) = match (&ssh_target, config.kind) {
        (Some(t), kind) if kind != DbKind::Sqlite => {
            // Node-RED: on its fixed port, the origin of the editor's page (see NodeRedOptions).
            let fixed = if kind == DbKind::NodeRed { config.nodered.as_ref().map_or(0, |o| o.local_port) } else { 0 };
            let tunnel = if fixed == 0 { Tunnel::open(ssh_pool.clone(), t.clone(), host, port).await? } else { Tunnel::open_on(ssh_pool.clone(), t.clone(), host, port, fixed, None, true).await? };
            let p = tunnel.local_port;
            (Some(tunnel), "127.0.0.1".to_string(), p)
        }
        _ => (None, host, port),
    };
    let password = secrets.db_password.clone().unwrap_or_default();
    let tls_checked = tls_checked(&config, tunnel.is_some());

    let (handle, server_version) = match config.kind {
        DbKind::Mysql => {
            let mut opts = MySqlConnectOptions::new()
                .host(&host)
                .port(port)
                .username(&config.username)
                .password(&password)
                .charset("utf8mb4")
                // Through a tunnel the transport is already encrypted and the server's
                // certificate is usually self-signed: not checked. Directly, it is (tls_checked).
                .ssl_mode(if tls_checked { MySqlSslMode::VerifyIdentity } else { MySqlSslMode::Preferred });
            if let Some(db) = config.database.as_deref().filter(|d| !d.is_empty()) {
                opts = opts.database(db);
            }
            let pool = MySqlPoolOptions::new()
                .max_connections(POOL_SIZE)
                .acquire_timeout(CONNECT_TIMEOUT)
                .connect_with(opts)
                .await
                .with_context(|| if tls_checked { format!("connessione MySQL (certificato verificato: {TLS_HINT})") } else { "connessione MySQL".into() })?;
            let v: String = sqlx::query("SELECT VERSION()").fetch_one(&pool).await?.try_get(0)?;
            (DbHandle::Mysql(pool), format!("MySQL {v}"))
        }
        DbKind::Postgres => {
            let mut opts = PgConnectOptions::new()
                .host(&host)
                .port(port)
                .username(&config.username)
                .password(&password)
                .ssl_mode(if tls_checked { PgSslMode::VerifyFull } else { PgSslMode::Prefer });
            if let Some(db) = config.database.as_deref().filter(|d| !d.is_empty()) {
                opts = opts.database(db);
            }
            let pool = PgPoolOptions::new()
                .max_connections(POOL_SIZE)
                .acquire_timeout(CONNECT_TIMEOUT)
                .connect_with(opts)
                .await
                .with_context(|| if tls_checked { format!("connessione Postgres (certificato verificato: {TLS_HINT})") } else { "connessione Postgres".into() })?;
            let v: String = sqlx::query("SHOW server_version").fetch_one(&pool).await?.try_get(0)?;
            (DbHandle::Postgres(pool), format!("PostgreSQL {v}"))
        }
        DbKind::Sqlite => {
            let Some(path) = config.sqlite_path.as_deref().filter(|p| !p.is_empty()) else {
                bail!("percorso del file SQLite mancante");
            };
            let opts = SqliteConnectOptions::new()
                .filename(crate::ssh::expand_tilde(path))
                .create_if_missing(false);
            let pool = SqlitePoolOptions::new()
                .max_connections(POOL_SIZE)
                .connect_with(opts)
                .await
                .with_context(|| format!("apertura {path}"))?;
            let v: String = sqlx::query("SELECT sqlite_version()").fetch_one(&pool).await?.try_get(0)?;
            (DbHandle::Sqlite(pool), format!("SQLite {v}"))
        }
        DbKind::Redis => {
            use redis::{ConnectionAddr, IntoConnectionInfo, RedisConnectionInfo};
            let mut rinfo = RedisConnectionInfo::default().set_db(config.redis_db.unwrap_or(0));
            if !config.username.is_empty() {
                rinfo = rinfo.set_username(&config.username);
            }
            if !password.is_empty() {
                rinfo = rinfo.set_password(&password);
            }
            let info = ConnectionAddr::Tcp(host.clone(), port)
                .into_connection_info()?
                .set_redis_settings(rinfo);
            let client = redis::Client::open(info)?;
            let (h, v) = kv::RedisHandle::connect(client, config.redis_db.unwrap_or(0))
                .await
                .context("connessione Redis")?;
            (DbHandle::Redis(Box::new(h)), format!("Redis {v}"))
        }
        DbKind::Mssql => {
            let (h, v) = native::mssql::MssqlHandle::open(&host, port, &config.username, &password, config.database.as_deref())
                .await
                .context("connessione SQL Server")?;
            (DbHandle::Mssql(Box::new(h)), v)
        }
        DbKind::Mqtt => {
            let o = config.mqtt.clone().unwrap_or_default();
            let (h, v) = mqtt::MqttHandle::connect(&host, port, &real_host, &config.username, &password, &o)
                .await
                .context("connessione MQTT")?;
            (DbHandle::Mqtt(Box::new(h)), v)
        }
        DbKind::Influx => {
            let o = config.influx.clone().unwrap_or_default();
            let (h, v) = influx::InfluxHandle::connect(&host, port, &real_host, tunnel.is_some(), &password, &o)
                .await
                .context("connessione InfluxDB")?;
            (DbHandle::Influx(Box::new(h)), v)
        }
        DbKind::Rdp | DbKind::Vnc => {
            let (h, v) = desktop::DesktopHandle::connect(config.kind, &host, port, &real_host, if config.port == 0 { config.kind.default_port() } else { config.port }).await?;
            (DbHandle::Desktop(Box::new(h)), v)
        }
        DbKind::NodeRed => {
            let o = config.nodered.clone().unwrap_or_default();
            let (h, v) = nodered::NodeRedHandle::connect(&host, port, tunnel.is_some(), &config.username, &password, &o).await.context("connessione a Node-RED")?;
            (DbHandle::NodeRed(Box::new(h)), v)
        }
        DbKind::Sftp | DbKind::S3 => unreachable!("rejected above"),
        DbKind::Oracle => {
            let (h, v) = native::oracle::OracleHandle::open(&host, port, &config.username, &password, config.database.as_deref())
                .await
                .context("connessione Oracle")?;
            (DbHandle::Oracle(Box::new(h)), v)
        }
    };

    Ok(OpenConnection {
        config,
        handle,
        server_version,
        ssh: ssh_target,
        sessions: Default::default(),
        _tunnel: tunnel,
    })
}

#[cfg(test)]
mod tls_tests {
    use super::*;

    #[test]
    fn certificate_checked_only_directly() {
        let mut c: ConnectionConfig = serde_json::from_value(serde_json::json!({ "name": "db", "kind": "mysql", "host": "db.example.com", "port": 3306 })).unwrap();
        assert_eq!(c.tls_insecure, None);
        assert!(!tls_checked(&c, false), "saved before 1.47: as then");
        c.tls_insecure = Some(false);
        assert!(tls_checked(&c, false));
        assert!(!tls_checked(&c, true), "through SSH");
        c.kind = DbKind::Postgres;
        assert!(tls_checked(&c, false));
        c.kind = DbKind::Redis;
        assert!(!tls_checked(&c, false));
        c.kind = DbKind::Mysql;
        for h in ["127.0.0.1", "localhost", "::1", "127.0.0.2", ""] {
            c.host = h.into();
            assert!(!tls_checked(&c, false), "{h}");
        }
        c.host = "10.0.0.5".into();
        c.tls_insecure = Some(true);
        assert!(!tls_checked(&c, false));
        // Saved as it was: an old connection stays without the field.
        c.tls_insecure = None;
        assert!(!serde_json::to_string(&c).unwrap().contains("tlsInsecure"));
    }
}

