//! SQL Server through tiberius (TDS). One `Client` = one server session.
//!
//! Cancelling: the fork's `Client::cancel_query` (TDS attention) leaves the protocol out of sync,
//! so a cancelled or truncated session is simply dropped: closing the socket makes the server
//! abort the request (and roll back an open transaction) within a fraction of a second.
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures::TryStreamExt;
use tiberius::{AuthMethod, ColumnData, ColumnType, Config, EncryptionLevel, FromSql, QueryItem, ToSql};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Semaphore};
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use tokio_util::sync::CancellationToken;

use super::split::mssql_batches;
use crate::drivers::sql::{Cell, Collected, ColumnMeta, ResultSet};
use crate::drivers::stream::{ReadMsg, Val};

pub type Client = tiberius::Client<Compat<TcpStream>>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const POOL_SIZE: usize = 4;

pub struct MssqlHandle {
    cfg: Config,
    idle: StdMutex<Vec<Client>>,
    permits: Semaphore,
    /// Database the connection works on (the configured one, or the login's default).
    pub database: String,
}

pub async fn connect(cfg: &Config) -> Result<Client> {
    let fut = async {
        let tcp = TcpStream::connect(cfg.get_addr()).await.context("connessione TCP")?;
        tcp.set_nodelay(true)?;
        Client::connect(cfg.clone(), tcp.compat_write()).await.map_err(|e| anyhow!("{e}"))
    };
    tokio::time::timeout(CONNECT_TIMEOUT, fut).await.map_err(|_| anyhow!("timeout di connessione a SQL Server"))?
}

impl MssqlHandle {
    /// Returns the handle and the server version line.
    pub async fn open(host: &str, port: u16, user: &str, password: &str, database: Option<&str>) -> Result<(Self, String)> {
        let mut cfg = Config::new();
        cfg.host(host);
        cfg.port(port);
        cfg.authentication(AuthMethod::sql_server(user, password));
        // Through a tunnel the transport is already encrypted and the certificate is usually
        // self-signed: encrypt, but do not verify (as MySqlSslMode::Preferred).
        cfg.encryption(EncryptionLevel::On);
        cfg.trust_cert();
        cfg.application_name("Skipper");
        if let Some(db) = database.filter(|d| !d.is_empty()) {
            cfg.database(db);
        }
        let mut c = connect(&cfg).await?;
        let row = c
            .simple_query("SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(128)), CAST(SERVERPROPERTY('Edition') AS nvarchar(128)), DB_NAME()")
            .await?
            .into_row()
            .await?
            .context("versione del server non disponibile")?;
        let text = |i: usize| row.get::<&str, _>(i).unwrap_or_default().to_string();
        let (version, edition, db) = (text(0), text(1), text(2));
        // Later connections land on the same database even if the login default changes.
        cfg.database(&db);
        let h = MssqlHandle { cfg, idle: StdMutex::new(vec![c]), permits: Semaphore::new(POOL_SIZE), database: db };
        Ok((h, format!("SQL Server {version} ({edition})")))
    }

    pub async fn new_client(&self) -> Result<Client> {
        connect(&self.cfg).await
    }

    /// Runs SQL on a pooled connection. Connections are reused only after a clean, complete run;
    /// an idle one found dead (server restart, laptop asleep, tunnel reopened) is replaced once.
    pub(crate) async fn fetch(&self, sql: &str, limit: usize) -> Collected {
        let _permit = self.permits.acquire().await;
        let pooled = self.idle.lock().unwrap().pop();
        let from_idle = pooled.is_some();
        let mut c = match pooled {
            Some(c) => c,
            None => match self.new_client().await {
                Ok(c) => c,
                Err(e) => return failed(format!("{e:#}")),
            },
        };
        let mut out = run_script(&mut c, sql, limit).await;
        if out.broken && from_idle {
            c = match self.new_client().await {
                Ok(c) => c,
                Err(e) => return failed(format!("{e:#}")),
            };
            out = run_script(&mut c, sql, limit).await;
        }
        // A SQL error leaves the session usable; a truncated stream does not.
        if !out.broken && !out.truncated {
            self.idle.lock().unwrap().push(c);
        }
        out
    }

    pub fn close(&self) {
        self.idle.lock().unwrap().clear();
    }
}

fn failed(e: String) -> Collected {
    Collected { results: vec![], error: Some(e), truncated: false, broken: true }
}

/// Runs a script (batches split on GO), stopping at the first error.
/// The caller must drop the client when the result is truncated.
pub(crate) async fn run_script(c: &mut Client, sql: &str, limit: usize) -> Collected {
    let mut out = Collected { results: vec![], error: None, truncated: false, broken: false };
    for batch in mssql_batches(sql) {
        if let Err(e) = run_batch(c, &batch, limit, &mut out).await {
            // A server error (syntax, constraint…) leaves the session usable.
            out.broken = !matches!(e, tiberius::error::Error::Server(_));
            out.error = Some(e.to_string());
        }
        if out.error.is_some() || out.truncated {
            break;
        }
    }
    out
}

/// Like `run_script`, but returns as soon as `cancel` fires (the client must then be dropped).
pub(crate) async fn run_script_cancellable(c: &mut Client, sql: &str, limit: usize, cancel: &CancellationToken) -> (Collected, bool) {
    tokio::select! {
        out = run_script(c, sql, limit) => (out, false),
        _ = cancel.cancelled() => (
            Collected {
                results: vec![],
                error: Some("query annullata: la sessione è stata chiusa (le modifiche non confermate sono state annullate)".into()),
                truncated: false,
                broken: true,
            },
            true,
        ),
    }
}

async fn run_batch(c: &mut Client, sql: &str, limit: usize, out: &mut Collected) -> std::result::Result<(), tiberius::error::Error> {
    let mut stream = c.simple_query(sql).await?;
    let mut cur: Option<ResultSet> = None;
    let mut sets = 0;
    let mut res = Ok(());
    loop {
        match stream.try_next().await {
            Ok(None) => break,
            Ok(Some(QueryItem::Metadata(m))) => {
                out.results.extend(cur.take());
                sets += 1;
                cur = Some(ResultSet {
                    columns: m.columns().iter().map(|c| ColumnMeta { name: c.name().to_string(), type_name: type_name(c.column_type()).into() }).collect(),
                    ..Default::default()
                });
            }
            Ok(Some(QueryItem::Row(row))) => {
                let rs = cur.get_or_insert_with(Default::default);
                if rs.rows.len() >= limit {
                    rs.truncated = true;
                    out.truncated = true;
                    break;
                }
                rs.rows.push(row.cells().map(|(_, d)| val_cell(val(d))).collect());
            }
            Err(e) => {
                res = Err(e);
                break;
            }
        }
    }
    drop(stream);
    out.results.extend(cur.take());
    // tiberius drops the DONE counts: for a batch without result sets, ask for the count of
    // its last statement (the editor shows "N righe").
    if res.is_ok() && sets == 0 && !out.truncated {
        let n = async { c.simple_query("SELECT @@ROWCOUNT").await?.into_row().await }.await;
        let rows_affected = n.ok().flatten().and_then(|r| r.get::<i32, _>(0)).unwrap_or(0).max(0) as u64;
        out.results.push(ResultSet { rows_affected, ..Default::default() });
    }
    res
}

/// Statement with `@P1…` parameters (text, or NULL), returning the rows affected.
/// The DONE counts would also include the statements of triggers without SET NOCOUNT ON
/// (an audit trigger turns a one-row UPDATE into [1, 2, 1]): @@ROWCOUNT is the statement's own.
pub async fn exec_params(c: &mut Client, sql: &str, params: &[Cell]) -> Result<u64> {
    let refs: Vec<&dyn ToSql> = params.iter().map(|p| p as &dyn ToSql).collect();
    let sets = c.query(format!("{sql};\nSELECT CAST(@@ROWCOUNT AS bigint)"), &refs).await?.into_results().await?;
    let n = sets.last().and_then(|rows| rows.first()).and_then(|r| r.get::<i64, _>(0)).context("numero di righe modificate non disponibile")?;
    Ok(n.max(0) as u64)
}

pub async fn exec(c: &mut Client, sql: &str) -> Result<()> {
    c.simple_query(sql).await?.into_results().await?;
    Ok(())
}

/// Streams the rows of the first result set of `sql` in batches.
pub async fn pump(c: &mut Client, sql: &str, batch: usize, tx: &mpsc::Sender<Result<ReadMsg>>, cancel: &CancellationToken) -> Result<()> {
    let closed = || anyhow!("lettura interrotta");
    let fut = async {
        let mut stream = c.simple_query(sql).await?;
        let mut buf: Vec<Vec<Val>> = Vec::with_capacity(batch);
        let mut sets = 0;
        while let Some(item) = stream.try_next().await? {
            match item {
                QueryItem::Metadata(m) => {
                    sets += 1;
                    if sets > 1 {
                        break;
                    }
                    let cols = m.columns().iter().map(|c| ColumnMeta { name: c.name().to_string(), type_name: type_name(c.column_type()).into() }).collect();
                    tx.send(Ok(ReadMsg::Columns(cols))).await.map_err(|_| closed())?;
                }
                QueryItem::Row(row) => {
                    buf.push(row.cells().map(|(_, d)| val(d)).collect());
                    if buf.len() >= batch {
                        tx.send(Ok(ReadMsg::Rows(std::mem::take(&mut buf)))).await.map_err(|_| closed())?;
                    }
                }
            }
        }
        if !buf.is_empty() {
            tx.send(Ok(ReadMsg::Rows(buf))).await.map_err(|_| closed())?;
        }
        Ok(())
    };
    tokio::select! {
        r = fut => r,
        _ = cancel.cancelled() => bail!("operazione annullata"),
    }
}

// ---------- values ----------

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(2 + b.len() * 2);
    s.push_str("0x");
    for x in b {
        s.push_str(&format!("{x:02X}"));
    }
    s
}

pub(crate) fn val_cell(v: Val) -> Cell {
    match v {
        Val::Null => None,
        Val::Text(s) => Some(s),
        Val::Bytes(b) => Some(hex(&b)),
    }
}

fn float(v: f64) -> String {
    // Debug switches to exponent notation for very large/small values (Display does not).
    let s = format!("{v:?}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// tiberius prints decimal(p,0) as "4.0": format from the raw value instead.
fn numeric(value: i128, scale: u8) -> String {
    if scale == 0 {
        return value.to_string();
    }
    let p = 10i128.pow(u32::from(scale));
    let (int, frac) = (value / p, (value % p).abs());
    let sign = if value < 0 && int == 0 { "-" } else { "" };
    format!("{sign}{int}.{frac:0w$}", w = usize::from(scale))
}

/// Fractional seconds without trailing zeros.
fn trim_frac(s: String) -> String {
    match s.split_once('.') {
        Some((a, f)) if f.trim_end_matches('0').is_empty() => a.to_string(),
        Some((a, f)) => format!("{a}.{}", f.trim_end_matches('0')),
        None => s,
    }
}

pub(crate) fn val(d: &ColumnData<'static>) -> Val {
    use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime};
    let text = |s: String| Val::Text(s);
    let r: Option<Val> = (|| {
        Some(match d {
            ColumnData::U8(v) => text(v.as_ref()?.to_string()),
            ColumnData::I16(v) => text(v.as_ref()?.to_string()),
            ColumnData::I32(v) => text(v.as_ref()?.to_string()),
            ColumnData::I64(v) => text(v.as_ref()?.to_string()),
            ColumnData::F32(v) => text(float(f64::from((*v)?))),
            ColumnData::F64(v) => text(float((*v)?)),
            ColumnData::Bit(v) => text(if (*v)? { "1" } else { "0" }.into()),
            ColumnData::String(v) => text(v.as_ref()?.to_string()),
            ColumnData::Guid(v) => text(v.as_ref()?.to_string().to_uppercase()),
            ColumnData::Binary(v) => Val::Bytes(v.as_ref()?.to_vec()),
            ColumnData::Numeric(v) => text(numeric(v.as_ref()?.value(), v.as_ref()?.scale())),
            ColumnData::Xml(v) => text(v.as_ref()?.to_string()),
            ColumnData::DateTime(None)
            | ColumnData::SmallDateTime(None)
            | ColumnData::DateTime2(None)
            | ColumnData::Time(None)
            | ColumnData::Date(None)
            | ColumnData::DateTimeOffset(None) => return None,
            // datetime is 1/300 s: 3 decimals like SSMS (and CONVERT style 121 reads it back).
            ColumnData::DateTime(_) => text(NaiveDateTime::from_sql(d).ok()??.format("%Y-%m-%d %H:%M:%S%.3f").to_string()),
            ColumnData::SmallDateTime(_) => text(NaiveDateTime::from_sql(d).ok()??.format("%Y-%m-%d %H:%M:%S").to_string()),
            ColumnData::DateTime2(_) => text(trim_frac(NaiveDateTime::from_sql(d).ok()??.format("%Y-%m-%d %H:%M:%S%.f").to_string())),
            ColumnData::Date(_) => text(NaiveDate::from_sql(d).ok()??.to_string()),
            ColumnData::Time(_) => text(trim_frac(NaiveTime::from_sql(d).ok()??.format("%H:%M:%S%.f").to_string())),
            ColumnData::DateTimeOffset(_) => {
                let t = DateTime::<FixedOffset>::from_sql(d).ok()??;
                text(format!("{} {}", trim_frac(t.format("%Y-%m-%d %H:%M:%S%.f").to_string()), t.format("%:z")))
            }
        })
    })();
    r.unwrap_or(Val::Null)
}

/// SQL Server type names (the grid aligns numbers, export decides quoting from these).
pub(crate) fn type_name(t: ColumnType) -> &'static str {
    match t {
        ColumnType::Null => "null",
        ColumnType::Bit | ColumnType::Bitn => "bit",
        ColumnType::Int1 => "tinyint",
        ColumnType::Int2 => "smallint",
        ColumnType::Int4 | ColumnType::Intn => "int",
        ColumnType::Int8 => "bigint",
        ColumnType::Float4 => "real",
        ColumnType::Float8 | ColumnType::Floatn => "float",
        ColumnType::Money | ColumnType::Money4 => "money",
        ColumnType::Decimaln => "decimal",
        ColumnType::Numericn => "numeric",
        ColumnType::Guid => "uniqueidentifier",
        ColumnType::Datetime | ColumnType::Datetimen => "datetime",
        ColumnType::Datetime4 => "smalldatetime",
        ColumnType::Daten => "date",
        ColumnType::Timen => "time",
        ColumnType::Datetime2 => "datetime2",
        ColumnType::DatetimeOffsetn => "datetimeoffset",
        ColumnType::BigVarBin => "varbinary",
        ColumnType::BigBinary => "binary",
        ColumnType::Image => "image",
        ColumnType::BigVarChar => "varchar",
        ColumnType::BigChar => "char",
        ColumnType::NVarchar => "nvarchar",
        ColumnType::NChar => "nchar",
        ColumnType::Text => "text",
        ColumnType::NText => "ntext",
        ColumnType::Xml => "xml",
        ColumnType::Udt => "udt",
        ColumnType::SSVariant => "sql_variant",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_formatting() {
        assert_eq!(float(1.5e300), "1.5e300");
        assert_eq!(float(2.0), "2");
        assert_eq!(float(0.1), "0.1");
        assert_eq!(trim_frac("2024-01-02 03:04:05.500000000".into()), "2024-01-02 03:04:05.5");
        assert_eq!(trim_frac("2024-01-02 03:04:05.000".into()), "2024-01-02 03:04:05");
        assert_eq!(val_cell(Val::Bytes(vec![0xDE, 0xAD])), Some("0xDEAD".into()));
        assert_eq!(numeric(4, 0), "4");
        assert_eq!(numeric(15000, 4), "1.5000");
        assert_eq!(numeric(-5, 1), "-0.5");
        assert_eq!(numeric(-1205, 2), "-12.05");
        assert_eq!(numeric(i128::from(i64::MAX), 0), "9223372036854775807");
    }
}
