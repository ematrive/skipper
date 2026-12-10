//! Generic SQL execution: text protocol, every value returned as string (or NULL),
//! so BIGINT UNSIGNED / DECIMAL never lose precision in JS.
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use futures::TryStreamExt;
use serde::Serialize;
use sqlx::mysql::{MySqlConnection, MySqlRow};
use sqlx::postgres::{PgConnection, PgRow, PgValueFormat};
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::{AssertSqlSafe, Column, ConnectOptions, Connection, Database, Either, Executor, Row, TypeInfo, ValueRef};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::{native, DbHandle, OpenConnection};
use crate::model::DbKind;

pub type Cell = Option<String>;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMeta {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResultSet {
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Cell>>,
    pub rows_affected: u64,
    /// More rows were available than the limit.
    pub truncated: bool,
}

impl ResultSet {
    /// Rows as maps column name -> value (for metadata queries).
    pub fn maps(&self) -> Vec<HashMap<String, Cell>> {
        self.rows
            .iter()
            .map(|r| {
                self.columns
                    .iter()
                    .zip(r)
                    .map(|(c, v)| (c.name.to_lowercase(), v.clone()))
                    .collect()
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryOutput {
    pub results: Vec<ResultSet>,
    /// Error of the statement that failed (previous results are kept).
    pub error: Option<String>,
    pub elapsed_ms: u128,
    /// Oracle: changes waiting for COMMIT in this tab (autocommit off).
    pub pending: Option<bool>,
}

// ---------- value conversion ----------

fn bytes_to_string(b: Vec<u8>) -> String {
    match String::from_utf8(b) {
        Ok(s) => s,
        Err(e) => {
            let b = e.into_bytes();
            let mut s = String::with_capacity(2 + b.len() * 2);
            s.push_str("0x");
            for x in b {
                s.push_str(&format!("{x:02X}"));
            }
            s
        }
    }
}

pub(crate) fn mysql_cell(row: &MySqlRow, i: usize) -> Cell {
    match row.try_get_raw(i) {
        Ok(v) if v.is_null() => return None,
        Err(e) => return Some(format!("<{e}>")),
        _ => {}
    }
    // Text protocol: every value is its textual representation (binary for BLOBs).
    match row.try_get_unchecked::<Vec<u8>, _>(i) {
        Ok(b) => Some(bytes_to_string(b)),
        Err(e) => Some(format!("<{e}>")),
    }
}

pub(crate) fn pg_cell(row: &PgRow, i: usize) -> Cell {
    let v = match row.try_get_raw(i) {
        Ok(v) if v.is_null() => return None,
        Ok(v) => v,
        Err(e) => return Some(format!("<{e}>")),
    };
    match v.format() {
        PgValueFormat::Text => Some(v.as_str().map(str::to_string).unwrap_or_else(|e| format!("<{e}>"))),
        PgValueFormat::Binary => {
            if let Ok(s) = row.try_get::<String, _>(i) {
                Some(s)
            } else if let Ok(n) = row.try_get::<i64, _>(i) {
                Some(n.to_string())
            } else if let Ok(n) = row.try_get::<i32, _>(i) {
                Some(n.to_string())
            } else if let Ok(b) = row.try_get::<bool, _>(i) {
                Some(b.to_string())
            } else {
                Some(format!("<{}>", v.type_info().name()))
            }
        }
    }
}

pub(crate) fn sqlite_cell(row: &SqliteRow, i: usize) -> Cell {
    let v = match row.try_get_raw(i) {
        Ok(v) if v.is_null() => return None,
        Ok(v) => v,
        Err(e) => return Some(format!("<{e}>")),
    };
    let ty = v.type_info().name().to_uppercase();
    let r = match ty.as_str() {
        "INTEGER" => row.try_get_unchecked::<i64, _>(i).map(|n| n.to_string()),
        "REAL" => row.try_get_unchecked::<f64, _>(i).map(|n| n.to_string()),
        "BLOB" => row.try_get_unchecked::<Vec<u8>, _>(i).map(bytes_to_string),
        _ => row.try_get_unchecked::<String, _>(i),
    };
    Some(r.unwrap_or_else(|e| format!("<{e}>")))
}

// ---------- generic collector ----------

pub(crate) struct Collected {
    pub(crate) results: Vec<ResultSet>,
    pub(crate) error: Option<String>,
    pub(crate) truncated: bool,
    /// The connection failed (I/O, protocol), not the SQL: it must be replaced.
    pub(crate) broken: bool,
}

pub(crate) async fn collect<'e, DB, E>(
    exec: E,
    sql: String,
    limit: usize,
    cell: fn(&DB::Row, usize) -> Cell,
    affected: fn(&DB::QueryResult) -> u64,
) -> Collected
where
    DB: Database,
    E: Executor<'e, Database = DB>,
{
    let mut stream = sqlx::raw_sql(AssertSqlSafe(sql)).fetch_many(exec);
    let mut out = Collected { results: vec![], error: None, truncated: false, broken: false };
    let mut cur: Option<ResultSet> = None;
    loop {
        match stream.try_next().await {
            Ok(None) => break,
            Ok(Some(Either::Right(row))) => {
                let rs = cur.get_or_insert_with(|| ResultSet {
                    columns: row
                        .columns()
                        .iter()
                        .map(|c| ColumnMeta {
                            name: c.name().to_string(),
                            type_name: c.type_info().name().to_string(),
                        })
                        .collect(),
                    ..Default::default()
                });
                if rs.rows.len() >= limit {
                    rs.truncated = true;
                    out.truncated = true;
                    break;
                }
                rs.rows.push((0..row.columns().len()).map(|i| cell(&row, i)).collect());
            }
            Ok(Some(Either::Left(qr))) => {
                let mut rs = cur.take().unwrap_or_default();
                rs.rows_affected = affected(&qr);
                out.results.push(rs);
            }
            Err(e) => {
                out.error = Some(e.to_string());
                break;
            }
        }
    }
    if let Some(rs) = cur.take() {
        out.results.push(rs);
    }
    out
}

pub fn quote_ident(kind: DbKind, s: &str) -> String {
    match kind {
        DbKind::Mysql => format!("`{}`", s.replace('`', "``")),
        DbKind::Mssql => format!("[{}]", s.replace(']', "]]")),
        DbKind::Postgres | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed | DbKind::Oracle => format!("\"{}\"", s.replace('"', "\"\"")),
    }
}

pub fn quote_lit(kind: DbKind, s: &str) -> String {
    match kind {
        DbKind::Mysql => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
        // N'' keeps characters outside the column/database code page.
        DbKind::Mssql => format!("N'{}'", s.replace('\'', "''")),
        DbKind::Postgres | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed | DbKind::Oracle => format!("'{}'", s.replace('\'', "''")),
    }
}

// ---------- editor sessions ----------

pub enum SessionConn {
    Mysql(MySqlConnection),
    Postgres(PgConnection),
    Sqlite(SqliteConnection),
    Mssql(Box<native::mssql::Client>),
    Oracle(Box<native::oracle::OraConn>),
}

/// A dedicated connection per editor tab: SET / USE / transactions persist between runs.
#[derive(Default)]
pub struct Session {
    conn: Option<SessionConn>,
    backend_id: Option<i64>,
    applied_schema: Option<String>,
    /// Oracle: per-tab autocommit (None = default, on).
    autocommit: Option<bool>,
}

#[derive(Default)]
pub struct SessionRegistry {
    sessions: StdMutex<HashMap<String, Arc<Mutex<Session>>>>,
    /// query id -> how to stop it.
    running: StdMutex<HashMap<String, Running>>,
}

#[derive(Clone)]
struct Running {
    /// Server-side connection id (MySQL / Postgres: KILL QUERY / pg_cancel_backend).
    backend_id: Option<i64>,
    /// Native drivers: the run drops its session when this fires.
    token: CancellationToken,
}

impl OpenConnection {
    fn kind(&self) -> DbKind {
        self.config.kind
    }

    /// Runs metadata/browse SQL on the shared pool.
    pub async fn fetch(&self, sql: String, limit: usize) -> Result<ResultSet> {
        let c = match &self.handle {
            DbHandle::Mysql(p) => collect(p, sql, limit, mysql_cell, |r| r.rows_affected()).await,
            DbHandle::Postgres(p) => collect(p, sql, limit, pg_cell, |r| r.rows_affected()).await,
            DbHandle::Sqlite(p) => collect(p, sql, limit, sqlite_cell, |r| r.rows_affected()).await,
            DbHandle::Mssql(h) => h.fetch(&sql, limit).await,
            DbHandle::Oracle(h) => h.fetch(&sql, limit).await,
            DbHandle::Redis(_) | DbHandle::Mqtt(_) | DbHandle::Influx(_) | DbHandle::Desktop(_) | DbHandle::NodeRed(_) => bail!("non è una connessione SQL"),
        };
        if let Some(e) = c.error {
            bail!(e);
        }
        Ok(c.results.into_iter().next_back().unwrap_or_default())
    }

    pub(crate) async fn new_session_conn(&self) -> Result<(SessionConn, Option<i64>)> {
        Ok(match &self.handle {
            DbHandle::Mysql(p) => {
                let mut c = p.connect_options().connect().await.context("nuova sessione MySQL")?;
                let id: u64 = sqlx::query_scalar("SELECT CONNECTION_ID()").fetch_one(&mut c).await?;
                (SessionConn::Mysql(c), Some(id as i64))
            }
            DbHandle::Postgres(p) => {
                let mut c = p.connect_options().connect().await.context("nuova sessione Postgres")?;
                let id: i32 = sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut c).await?;
                (SessionConn::Postgres(c), Some(id as i64))
            }
            DbHandle::Sqlite(p) => (SessionConn::Sqlite(p.connect_options().connect().await?), None),
            DbHandle::Mssql(h) => (SessionConn::Mssql(Box::new(h.new_client().await.context("nuova sessione SQL Server")?)), None),
            DbHandle::Oracle(h) => {
                let c = h.new_conn().await.context("nuova sessione Oracle")?;
                // SID and SERIAL# packed in one id, for ALTER SYSTEM KILL SESSION after a cancel.
                let id = ((c.sid_serial.0 as i64) << 32) | (c.sid_serial.1 as i64 & 0xFFFF_FFFF);
                (SessionConn::Oracle(Box::new(c)), Some(id))
            }
            DbHandle::Redis(_) | DbHandle::Mqtt(_) | DbHandle::Influx(_) | DbHandle::Desktop(_) | DbHandle::NodeRed(_) => bail!("non è una connessione SQL"),
        })
    }

    pub async fn run_query(
        &self,
        session_id: &str,
        schema: Option<String>,
        sql: String,
        limit: usize,
        query_id: &str,
    ) -> Result<QueryOutput> {
        let slot = self
            .sessions
            .sessions
            .lock()
            .unwrap()
            .entry(session_id.to_string())
            .or_default()
            .clone();
        let mut s = slot.lock().await;
        if s.conn.is_none() {
            let (mut c, id) = self.new_session_conn().await?;
            if let SessionConn::Oracle(o) = &mut c {
                o.autocommit = s.autocommit.unwrap_or(true);
            }
            *s = Session { conn: Some(c), backend_id: id, applied_schema: None, autocommit: s.autocommit };
        }
        let start = Instant::now();

        // Apply the schema chosen in the tab, only when it changed (respects a manual USE).
        let schema = schema.filter(|x| !x.is_empty());
        if schema.is_some() && schema != s.applied_schema {
            let sch = schema.clone().unwrap();
            let stmt = match self.kind() {
                DbKind::Mysql => Some(format!("USE {}", quote_ident(DbKind::Mysql, &sch))),
                DbKind::Postgres => Some(format!("SET search_path TO {}, public", quote_ident(DbKind::Postgres, &sch))),
                // SQL Server has no session default schema (it belongs to the user): the
                // schema only drives autocompletion.
                DbKind::Oracle => Some(format!("ALTER SESSION SET CURRENT_SCHEMA = {}", quote_ident(DbKind::Oracle, &sch))),
                DbKind::Sqlite | DbKind::Mssql | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => None,
            };
            if let Some(stmt) = stmt {
                let r = match s.conn.as_mut().unwrap() {
                    SessionConn::Mysql(c) => sqlx::raw_sql(AssertSqlSafe(stmt)).execute(c).await.map(|_| ()),
                    SessionConn::Postgres(c) => sqlx::raw_sql(AssertSqlSafe(stmt)).execute(c).await.map(|_| ()),
                    SessionConn::Sqlite(_) | SessionConn::Mssql(_) => Ok(()),
                    SessionConn::Oracle(c) => {
                        c.set_schema(&sch).await.context("cambio schema")?;
                        Ok(())
                    }
                };
                r.context("cambio schema")?;
            }
            s.applied_schema = schema;
        }

        let backend_id = s.backend_id;
        let token = CancellationToken::new();
        self.sessions.running.lock().unwrap().insert(query_id.to_string(), Running { backend_id, token: token.clone() });
        let mut dropped = false;
        let c = match s.conn.as_mut().unwrap() {
            SessionConn::Mysql(c) => collect(&mut *c, sql, limit, mysql_cell, |r| r.rows_affected()).await,
            SessionConn::Postgres(c) => collect(&mut *c, sql, limit, pg_cell, |r| r.rows_affected()).await,
            SessionConn::Sqlite(c) => collect(&mut *c, sql, limit, sqlite_cell, |r| r.rows_affected()).await,
            SessionConn::Mssql(c) => {
                let (out, cancelled) = native::mssql::run_script_cancellable(c, &sql, limit, &token).await;
                dropped = cancelled || out.truncated || out.broken;
                out
            }
            SessionConn::Oracle(c) => {
                let (out, cancelled) = c.run_script(&sql, limit, &token).await;
                // A truncated cursor is simply dropped: the session stays usable.
                dropped = cancelled || out.broken;
                out
            }
        };
        let pending = match s.conn.as_ref() {
            Some(SessionConn::Oracle(c)) if !dropped => Some(c.pending),
            Some(SessionConn::Oracle(_)) => Some(false),
            _ => None,
        };
        self.sessions.running.lock().unwrap().remove(query_id);

        if dropped {
            // Closing the socket makes the server stop the request.
            s.conn = None;
        } else if c.truncated && self.kind() != DbKind::Oracle {
            // Stop the server from streaming the rest, then discard the connection
            // (its protocol state is mid-result).
            if let Some(id) = backend_id {
                let _ = self.kill(id).await;
            }
            s.conn = None;
        } else if c.error.is_some() {
            let alive = match s.conn.as_mut().unwrap() {
                SessionConn::Mysql(c) => c.ping().await.is_ok(),
                SessionConn::Postgres(c) => c.ping().await.is_ok(),
                SessionConn::Sqlite(c) => c.ping().await.is_ok(),
                SessionConn::Mssql(c) => native::mssql::exec(c, "SELECT 1").await.is_ok(),
                SessionConn::Oracle(c) => c.ping().await,
            };
            if !alive {
                s.conn = None;
            }
        }
        Ok(QueryOutput { results: c.results, error: c.error, elapsed_ms: start.elapsed().as_millis(), pending })
    }

    async fn kill(&self, backend_id: i64) -> Result<()> {
        match &self.handle {
            DbHandle::Mysql(p) => {
                sqlx::raw_sql(AssertSqlSafe(format!("KILL QUERY {backend_id}"))).execute(p).await?;
            }
            DbHandle::Postgres(p) => {
                sqlx::query("SELECT pg_cancel_backend($1)").bind(backend_id as i32).execute(p).await?;
            }
            DbHandle::Oracle(h) => h.kill((backend_id >> 32) as usize, (backend_id & 0xFFFF_FFFF) as usize).await,
            _ => bail!("annullamento non supportato per questo tipo di DB"),
        }
        Ok(())
    }

    pub async fn cancel_query(&self, query_id: &str) -> Result<bool> {
        let running = self.sessions.running.lock().unwrap().get(query_id).cloned();
        let Some(r) = running else { return Ok(false) };
        r.token.cancel();
        if let Some(id) = r.backend_id {
            self.kill(id).await?;
        }
        Ok(true)
    }

    fn session_slot(&self, session_id: &str) -> Arc<Mutex<Session>> {
        self.sessions.sessions.lock().unwrap().entry(session_id.to_string()).or_default().clone()
    }

    /// Oracle: autocommit of an editor tab. Turning it on needs no pending changes.
    pub async fn set_autocommit(&self, session_id: &str, on: bool) -> Result<()> {
        let slot = self.session_slot(session_id);
        let mut s = slot.lock().await;
        if let Some(SessionConn::Oracle(c)) = s.conn.as_mut() {
            if on && c.pending {
                bail!("ci sono modifiche non confermate: premi Commit o Rollback prima di riattivare l'autocommit");
            }
            c.autocommit = on;
        }
        s.autocommit = Some(on);
        Ok(())
    }

    /// Oracle: COMMIT / ROLLBACK of an editor tab.
    pub async fn end_transaction(&self, session_id: &str, commit: bool) -> Result<()> {
        let slot = self.session_slot(session_id);
        let mut s = slot.lock().await;
        match s.conn.as_mut() {
            Some(SessionConn::Oracle(c)) => c.commit(commit).await,
            Some(_) => bail!("disponibile solo per Oracle"),
            None => Ok(()),
        }
    }

    pub async fn close_session(&self, session_id: &str) {
        let slot = self.sessions.sessions.lock().unwrap().remove(session_id);
        if let Some(slot) = slot
            && let Some(c) = slot.lock().await.conn.take()
        {
            let _ = match c {
                SessionConn::Mysql(c) => c.close().await,
                SessionConn::Postgres(c) => c.close().await,
                SessionConn::Sqlite(c) => c.close().await,
                SessionConn::Mssql(c) => c.close().await.map_err(|e| sqlx::Error::Protocol(e.to_string())),
                SessionConn::Oracle(c) => {
                    c.close().await;
                    Ok(())
                }
            };
        }
    }
}
