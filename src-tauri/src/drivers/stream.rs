//! Streaming reads on a dedicated connection (export, copy): rows flow through a
//! bounded channel, so memory stays flat whatever the table size.
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use futures::TryStreamExt;
use sqlx::mysql::MySqlRow;
use sqlx::postgres::PgRow;
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, Column, Database, Executor, Row, TypeInfo, ValueRef};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::sql::{quote_ident, ColumnMeta, SessionConn};
use super::OpenConnection;
use crate::model::DbKind;

/// A value as read from the source, binary-safe.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Val {
    Null,
    Text(String),
    Bytes(Vec<u8>),
}

impl Val {
    fn from_bytes(b: Vec<u8>) -> Self {
        match String::from_utf8(b) {
            Ok(s) => Val::Text(s),
            Err(e) => Val::Bytes(e.into_bytes()),
        }
    }
}

pub enum ReadMsg {
    Columns(Vec<ColumnMeta>),
    Rows(Vec<Vec<Val>>),
}

pub type Reader = mpsc::Receiver<Result<ReadMsg>>;

fn mysql_val(row: &MySqlRow, i: usize) -> Result<Val> {
    if row.try_get_raw(i)?.is_null() {
        return Ok(Val::Null);
    }
    // Text protocol: the textual (or raw binary) representation of every value.
    Ok(Val::from_bytes(row.try_get_unchecked::<Vec<u8>, _>(i)?))
}

fn pg_val(row: &PgRow, i: usize) -> Result<Val> {
    let raw = row.try_get_raw(i)?;
    if raw.is_null() {
        return Ok(Val::Null);
    }
    let is_bytea = raw.type_info().name().eq_ignore_ascii_case("BYTEA");
    let text = super::sql::pg_cell(row, i).unwrap_or_default();
    if is_bytea && let Some(h) = text.strip_prefix("\\x") {
        return Ok(Val::Bytes(from_hex(h)?));
    }
    Ok(Val::Text(text))
}

fn sqlite_val(row: &SqliteRow, i: usize) -> Result<Val> {
    let raw = row.try_get_raw(i)?;
    if raw.is_null() {
        return Ok(Val::Null);
    }
    let ty = raw.type_info().name().to_uppercase();
    Ok(match ty.as_str() {
        "INTEGER" => Val::Text(row.try_get_unchecked::<i64, _>(i)?.to_string()),
        "REAL" => Val::Text(row.try_get_unchecked::<f64, _>(i)?.to_string()),
        "BLOB" => Val::from_bytes(row.try_get_unchecked::<Vec<u8>, _>(i)?),
        _ => Val::Text(row.try_get_unchecked::<String, _>(i)?),
    })
}

pub fn from_hex(h: &str) -> Result<Vec<u8>> {
    if !h.len().is_multiple_of(2) {
        bail!("hex non valido");
    }
    (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| anyhow!("hex non valido")))
        .collect()
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

/// Sets the default schema of a dedicated connection.
pub(crate) async fn apply_schema(conn: &mut SessionConn, schema: Option<&str>) -> Result<()> {
    let Some(s) = schema.filter(|s| !s.is_empty()) else { return Ok(()) };
    match conn {
        SessionConn::Mysql(c) => {
            sqlx::raw_sql(AssertSqlSafe(format!("USE {}", quote_ident(DbKind::Mysql, s)))).execute(&mut *c).await?;
        }
        SessionConn::Postgres(c) => {
            let q = format!("SET search_path TO {}, public", quote_ident(DbKind::Postgres, s));
            sqlx::raw_sql(AssertSqlSafe(q)).execute(&mut *c).await?;
        }
        SessionConn::Oracle(c) => c.set_schema(s).await?,
        SessionConn::Sqlite(_) | SessionConn::Mssql(_) => {}
    }
    Ok(())
}

async fn pump<'c, DB, E>(
    exec: E,
    sql: String,
    val: fn(&DB::Row, usize) -> Result<Val>,
    batch: usize,
    tx: &mpsc::Sender<Result<ReadMsg>>,
    cancel: &CancellationToken,
) -> Result<()>
where
    DB: Database,
    E: Executor<'c, Database = DB>,
{
    let mut stream = sqlx::raw_sql(AssertSqlSafe(sql)).fetch(exec);
    let mut buf: Vec<Vec<Val>> = Vec::with_capacity(batch);
    let mut sent_cols = false;
    let closed = || anyhow!("lettura interrotta");
    loop {
        let row = tokio::select! {
            r = stream.try_next() => r?,
            _ = cancel.cancelled() => bail!("operazione annullata"),
        };
        let Some(row) = row else { break };
        if !sent_cols {
            let cols = row
                .columns()
                .iter()
                .map(|c| ColumnMeta { name: c.name().to_string(), type_name: c.type_info().name().to_string() })
                .collect();
            tx.send(Ok(ReadMsg::Columns(cols))).await.map_err(|_| closed())?;
            sent_cols = true;
        }
        let vals = (0..row.columns().len()).map(|i| val(&row, i)).collect::<Result<Vec<_>>>()?;
        buf.push(vals);
        if buf.len() >= batch {
            tx.send(Ok(ReadMsg::Rows(std::mem::take(&mut buf)))).await.map_err(|_| closed())?;
        }
    }
    if !buf.is_empty() {
        tx.send(Ok(ReadMsg::Rows(buf))).await.map_err(|_| closed())?;
    }
    Ok(())
}

/// Runs `sql` on a new dedicated connection and streams the rows in batches.
pub fn spawn_reader(open: Arc<OpenConnection>, schema: Option<String>, sql: String, batch: usize, cancel: CancellationToken) -> Reader {
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(async move {
        let r: Result<()> = async {
            let (mut conn, _) = open.new_session_conn().await.context("connessione di lettura")?;
            apply_schema(&mut conn, schema.as_deref()).await?;
            match &mut conn {
                SessionConn::Mysql(c) => pump(&mut *c, sql, mysql_val, batch, &tx, &cancel).await,
                SessionConn::Postgres(c) => pump(&mut *c, sql, pg_val, batch, &tx, &cancel).await,
                SessionConn::Sqlite(c) => pump(&mut *c, sql, sqlite_val, batch, &tx, &cancel).await,
                SessionConn::Mssql(c) => super::native::mssql::pump(c, &sql, batch, &tx, &cancel).await,
                SessionConn::Oracle(c) => c.pump(&sql, batch, &tx, &cancel).await,
            }
        }
        .await;
        if let Err(e) = r {
            let _ = tx.send(Err(e)).await;
        }
    });
    rx
}

/// True for column types whose text form can be written unquoted.
pub fn is_numeric_type(type_name: &str) -> bool {
    let t = type_name.to_uppercase();
    ["INT", "DECIMAL", "NUMERIC", "FLOAT", "DOUBLE", "REAL", "SERIAL", "NUMBER"].iter().any(|k| t.contains(k)) && !t.contains("INTERVAL")
}

/// A plain decimal/scientific number (no NaN/Infinity), safe to emit unquoted.
pub fn is_plain_number(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) && s.parse::<f64>().is_ok()
}
