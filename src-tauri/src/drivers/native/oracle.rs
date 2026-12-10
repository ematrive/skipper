//! Oracle through the official thin driver (`oracledb`, pure Rust, blocking API).
//!
//! Every connection goes through an in-process TCP relay: the driver offers no way to interrupt
//! a call (and `ALTER SYSTEM CANCEL SQL` leaves it hanging forever), but closing the relay makes
//! the blocked call return at once with an error; the server ends the session when it notices.
//! Sessions use ISO NLS formats so that what the grid shows can be written back; the session
//! time zone is left alone (CURRENT_TIMESTAMP defaults keep the user's zone).
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use oracledb::{Connection, ErrorKind, Row};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

use super::split::oracle_statements;
use crate::drivers::sql::{Cell, Collected, ColumnMeta, ResultSet};
use crate::drivers::stream::{ReadMsg, Val};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Pool connections only run catalog queries: never wait forever on a dead tunnel.
const META_TIMEOUT: Duration = Duration::from_secs(120);
const POOL_SIZE: usize = 4;

const SESSION_SETUP: [&str; 4] = [
    "ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD HH24:MI:SS'",
    "ALTER SESSION SET NLS_TIMESTAMP_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF'",
    "ALTER SESSION SET NLS_TIMESTAMP_TZ_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM'",
    "ALTER SESSION SET NLS_NUMERIC_CHARACTERS = '.,'",
];

/// `oracledb::Error` does not implement std::error::Error.
pub(crate) trait Ora<T> {
    fn ora(self) -> Result<T>;
}

impl<T> Ora<T> for std::result::Result<T, oracledb::Error> {
    fn ora(self) -> Result<T> {
        self.map_err(|e| anyhow!("{e}"))
    }
}

/// A SQL error leaves the session usable; anything else (network, protocol) does not.
fn is_broken(e: &oracledb::Error) -> bool {
    !matches!(
        e.kind(),
        ErrorKind::DbError(_)
            | ErrorKind::UnsupportedDbType(_)
            | ErrorKind::UnsupportedConversion(..)
            | ErrorKind::InvalidBindName(_)
            | ErrorKind::MissingBindValue(_)
            | ErrorKind::NoDataFound
            | ErrorKind::ColumnTruncated(..)
            | ErrorKind::IntegerTooLarge(..)
            | ErrorKind::OutOfRange(_)
            | ErrorKind::InvalidOracleNumber(_)
    )
}

fn message(e: &oracledb::Error) -> String {
    let m = e.to_string();
    if matches!(e.kind(), ErrorKind::UnsupportedDbType(_)) && m.contains("XMLTYPE") {
        return format!("{m}: usa XMLSERIALIZE(CONTENT colonna AS CLOB) o colonna.getClobVal()");
    }
    m
}

// ---------------------------------------------------------------- relay

/// Local port forwarding to the database (or to the SSH tunnel's local port).
struct Relay {
    port: u16,
    stop: CancellationToken,
}

impl Relay {
    async fn start(host: String, port: u16) -> Result<Relay> {
        let l = TcpListener::bind("127.0.0.1:0").await?;
        let local = l.local_addr()?.port();
        let stop = CancellationToken::new();
        let s = stop.clone();
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    a = l.accept() => a,
                    _ = s.cancelled() => return,
                };
                let Ok((mut a, _)) = accepted else { return };
                let (host, s) = (host.clone(), s.clone());
                tokio::spawn(async move {
                    let Ok(mut b) = TcpStream::connect((host.as_str(), port)).await else { return };
                    let _ = (a.set_nodelay(true), b.set_nodelay(true));
                    // Returning drops both sockets: the blocked driver call fails immediately.
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut a, &mut b) => {}
                        _ = s.cancelled() => {}
                    }
                });
            }
        });
        Ok(Relay { port: local, stop })
    }
}


// ---------------------------------------------------------------- connections

#[derive(Clone)]
struct Target {
    host: String,
    port: u16,
    service: String,
    user: String,
    password: String,
}

/// One Oracle session with its own relay.
pub struct OraConn {
    conn: Option<Connection>,
    relay: Relay,
    /// SID and SERIAL# of the server session (to end it after a cancel, when allowed).
    pub sid_serial: (usize, usize),
    /// Commit after every successful DML / PL/SQL statement (the editor's default).
    pub autocommit: bool,
    /// Changes not yet committed (autocommit off).
    pub pending: bool,
}

impl OraConn {
    async fn open(t: &Target, timeout: Option<Duration>) -> Result<OraConn> {
        let relay = Relay::start(t.host.clone(), t.port).await?;
        let (t, port) = (t.clone(), relay.port);
        let (conn, sid_serial) = tokio::task::spawn_blocking(move || -> Result<(Connection, (usize, usize))> {
            let cfg = oracledb::Config::default()
                .set_credentials(&t.user, &t.password)
                .set_connect_string(&format!("127.0.0.1:{port}/{}", t.service))
                .ora()?
                .set_transport_connect_timeout(Some(CONNECT_TIMEOUT));
            let c = oracledb::connect(cfg).ora()?;
            for s in SESSION_SETUP {
                c.execute(s, &[]).ora()?;
            }
            c.set_call_timeout(timeout).ora()?;
            let ids = (c.session_id().ora()?, c.serial_num().ora()?);
            Ok((c, ids))
        })
        .await??;
        Ok(OraConn { conn: Some(conn), relay, sid_serial, autocommit: true, pending: false })
    }

    /// Runs `f` on a blocking thread. When `cancel` fires the relay is closed, so the call
    /// returns with an error and the connection must be dropped.
    async fn with<T, F>(&mut self, cancel: Option<&CancellationToken>, f: F) -> Result<(T, bool)>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> T + Send + 'static,
    {
        let mut conn = self.conn.take().context("connessione Oracle chiusa")?;
        let h = tokio::task::spawn_blocking(move || {
            let r = f(&mut conn);
            (conn, r)
        });
        tokio::pin!(h);
        let never = CancellationToken::new();
        let token = cancel.unwrap_or(&never);
        let mut cancelled = false;
        let (conn, r) = tokio::select! {
            r = &mut h => r?,
            _ = token.cancelled() => {
                cancelled = true;
                self.relay.stop.cancel();
                h.await?
            }
        };
        self.conn = Some(conn);
        Ok((r, cancelled))
    }

    /// Editor run: statements split on ';' and '/' (PL/SQL).
    pub(crate) async fn run_script(&mut self, sql: &str, limit: usize, cancel: &CancellationToken) -> (Collected, bool) {
        let (sql, autocommit, pending) = (sql.to_string(), self.autocommit, self.pending);
        match self.with(Some(cancel), move |c| run_script(c, &sql, limit, autocommit, pending)).await {
            Ok(((out, pending), cancelled)) => {
                self.pending = pending;
                if cancelled {
                    let out = Collected {
                        results: out.results,
                        error: Some("query annullata: la sessione è stata chiusa (le modifiche non confermate sono state annullate)".into()),
                        truncated: false,
                        broken: true,
                    };
                    return (out, true);
                }
                (out, false)
            }
            Err(e) => (Collected { results: vec![], error: Some(format!("{e:#}")), truncated: false, broken: true }, false),
        }
    }

    pub async fn commit(&mut self, commit: bool) -> Result<()> {
        let (r, _) = self.with(None, move |c| if commit { c.commit() } else { c.rollback() }).await?;
        r.ora()?;
        self.pending = false;
        Ok(())
    }

    pub async fn set_schema(&mut self, schema: &str) -> Result<()> {
        let sql = format!("ALTER SESSION SET CURRENT_SCHEMA = {}", crate::drivers::sql::quote_ident(crate::model::DbKind::Oracle, schema));
        let (r, _) = self.with(None, move |c| c.execute(&sql, &[]).map(|_| ())).await?;
        r.ora()
    }

    /// Statements with `:1…` parameters (text or NULL) in one transaction; rows affected each.
    pub async fn exec_tx(&mut self, stmts: Vec<(String, Vec<Cell>)>) -> Result<std::result::Result<Vec<u64>, (usize, String)>> {
        let (r, _) = self
            .with(None, move |c| {
                let mut out = vec![];
                for (i, (sql, params)) in stmts.iter().enumerate() {
                    let refs: Vec<&dyn oracledb::ToDbValue> = params.iter().map(|p| p as &dyn oracledb::ToDbValue).collect();
                    match c.execute(sql, &refs) {
                        Ok(r) => out.push(r.rows_affected()),
                        Err(e) => {
                            let _ = c.rollback();
                            return Err((i, message(&e)));
                        }
                    }
                }
                Ok(out)
            })
            .await?;
        Ok(r)
    }

    pub async fn finish_tx(&mut self, commit: bool) -> Result<()> {
        self.commit(commit).await
    }

    /// Streams the rows of a query in batches (export).
    pub async fn pump(&mut self, sql: &str, batch: usize, tx: &mpsc::Sender<Result<ReadMsg>>, cancel: &CancellationToken) -> Result<()> {
        let (sql, tx2) = (sql.trim().trim_end_matches(';').to_string(), tx.clone());
        let (r, cancelled) = self
            .with(Some(cancel), move |c| -> Result<()> {
                let closed = || anyhow!("lettura interrotta");
                let cur = c.query(&sql, &[]).map_err(|e| anyhow!(message(&e)))?;
                let cols = cur.columns().iter().map(|m| ColumnMeta { name: m.name().to_string(), type_name: m.data_type() }).collect();
                tx2.blocking_send(Ok(ReadMsg::Columns(cols))).map_err(|_| closed())?;
                let mut buf: Vec<Vec<Val>> = Vec::with_capacity(batch);
                for row in cur {
                    let row = row.ora()?;
                    buf.push((0..row.columns().len()).map(|i| val(&row, i)).collect());
                    if buf.len() >= batch {
                        tx2.blocking_send(Ok(ReadMsg::Rows(std::mem::take(&mut buf)))).map_err(|_| closed())?;
                    }
                }
                if !buf.is_empty() {
                    tx2.blocking_send(Ok(ReadMsg::Rows(buf))).map_err(|_| closed())?;
                }
                Ok(())
            })
            .await?;
        if cancelled {
            bail!("operazione annullata");
        }
        r
    }

    pub async fn ping(&mut self) -> bool {
        matches!(self.with(None, |c| c.ping().is_ok()).await, Ok((true, _)))
    }

    pub async fn close(mut self) {
        if let Some(mut c) = self.conn.take() {
            let _ = tokio::task::spawn_blocking(move || c.close()).await;
        }
    }
}

/// Dropping a driver connection logs off (network I/O): never on an async worker thread.
/// The relay stays up until the logoff is done.
impl Drop for OraConn {
    fn drop(&mut self) {
        let stop = self.relay.stop.clone();
        match (self.conn.take(), tokio::runtime::Handle::try_current()) {
            (Some(c), Ok(rt)) => {
                rt.spawn_blocking(move || {
                    drop(c);
                    stop.cancel();
                });
            }
            (c, _) => {
                drop(c);
                stop.cancel();
            }
        }
    }
}

pub struct OracleHandle {
    target: Target,
    idle: StdMutex<Vec<OraConn>>,
    permits: Semaphore,
}

impl OracleHandle {
    /// `host`/`port`: the database, or the local end of the SSH tunnel.
    pub async fn open(host: &str, port: u16, user: &str, password: &str, service: Option<&str>) -> Result<(Self, String)> {
        let Some(service) = service.map(str::trim).filter(|s| !s.is_empty()) else {
            bail!("indica il service name del database Oracle (campo Database), es. ORCLPDB1");
        };
        let target = Target { host: host.into(), port, service: service.into(), user: user.into(), password: password.into() };
        let mut c = OraConn::open(&target, Some(META_TIMEOUT)).await?;
        let (v, _) = c.with(None, |c| c.version().map(|v| v.to_string())).await?;
        let h = OracleHandle { target, idle: StdMutex::new(vec![c]), permits: Semaphore::new(POOL_SIZE) };
        Ok((h, format!("Oracle {}", v.ora()?)))
    }

    /// A dedicated session (editor tab, export: no call timeout, they can be cancelled).
    pub async fn new_conn(&self) -> Result<OraConn> {
        OraConn::open(&self.target, None).await
    }

    /// A dedicated session that cannot hang forever (grid edits have no Interrompi).
    pub async fn new_conn_bounded(&self) -> Result<OraConn> {
        OraConn::open(&self.target, Some(META_TIMEOUT)).await
    }

    /// Best effort after a cancel: the driver is already unblocked by the closed relay, but the
    /// server only notices at its next network write. Needs ALTER SYSTEM (errors are ignored).
    pub async fn kill(&self, sid: usize, serial: usize) {
        let _ = self.fetch(&format!("ALTER SYSTEM KILL SESSION '{sid},{serial}' IMMEDIATE"), 1).await;
    }

    /// Catalog / browse SQL on a pooled session (replaced once if found dead).
    pub(crate) async fn fetch(&self, sql: &str, limit: usize) -> Collected {
        let _permit = self.permits.acquire().await;
        let pooled = self.idle.lock().unwrap().pop();
        let from_idle = pooled.is_some();
        let failed = |e: anyhow::Error| Collected { results: vec![], error: Some(format!("{e:#}")), truncated: false, broken: true };
        let mut c = match pooled {
            Some(c) => c,
            None => match OraConn::open(&self.target, Some(META_TIMEOUT)).await {
                Ok(c) => c,
                Err(e) => return failed(e),
            },
        };
        let never = CancellationToken::new();
        let (mut out, _) = c.run_script(sql, limit, &never).await;
        if out.broken && from_idle {
            c = match OraConn::open(&self.target, Some(META_TIMEOUT)).await {
                Ok(c) => c,
                Err(e) => return failed(e),
            };
            out = c.run_script(sql, limit, &never).await.0;
        }
        // A SQL error (e.g. a missing privilege for the Info tab) leaves the session usable.
        if !out.broken && !out.truncated {
            self.idle.lock().unwrap().push(c);
        }
        out
    }

    pub fn close(&self) {
        self.idle.lock().unwrap().clear();
    }
}

// ---------------------------------------------------------------- blocking side

/// Returns the results and whether uncommitted changes remain.
fn run_script(c: &mut Connection, sql: &str, limit: usize, autocommit: bool, pending: bool) -> (Collected, bool) {
    let mut out = Collected { results: vec![], error: None, truncated: false, broken: false };
    // Plain queries cannot open a transaction (FOR UPDATE can): skip the extra round trip.
    let mut may_lock = pending || !autocommit;
    for stmt in oracle_statements(sql) {
        if let Err(e) = run_one(c, &stmt, limit, autocommit, &mut may_lock, &mut out) {
            out.broken = is_broken(&e);
            out.error = Some(message(&e));
            break;
        }
        if out.truncated {
            break;
        }
    }
    if out.broken || !may_lock {
        let still = pending && !out.broken;
        return (out, still);
    }
    // Ask the server whether a transaction is open instead of guessing from the statements
    // (SELECT … FOR UPDATE, LOCK TABLE, ROLLBACK TO SAVEPOINT, CALL…).
    let open = c.query_row("SELECT DBMS_TRANSACTION.LOCAL_TRANSACTION_ID FROM dual", &[]).and_then(|r| r.get::<Option<String>>(0));
    match open {
        Ok(Some(_)) if autocommit => match c.commit() {
            Ok(()) => (out, false),
            Err(e) => {
                out.error.get_or_insert_with(|| message(&e));
                (out, true)
            }
        },
        Ok(id) => (out, id.is_some()),
        // Unknown: assume the worst when autocommit is off.
        Err(_) => (out, !autocommit || pending),
    }
}

fn run_one(c: &mut Connection, sql: &str, limit: usize, autocommit: bool, may_lock: &mut bool, out: &mut Collected) -> std::result::Result<(), oracledb::Error> {
    let mut st = c.statement(sql)?.build()?;
    if !st.is_query() || sql.to_uppercase().contains("FOR UPDATE") {
        *may_lock = true;
    }
    if st.is_query() {
        let cur = st.query(&[])?;
        let mut rs = ResultSet {
            columns: cur.columns().iter().map(|m| ColumnMeta { name: m.name().to_string(), type_name: m.data_type() }).collect(),
            ..Default::default()
        };
        for row in cur {
            let row = row?;
            if rs.rows.len() >= limit {
                rs.truncated = true;
                out.truncated = true;
                break;
            }
            rs.rows.push((0..row.columns().len()).map(|i| super::mssql::val_cell(val(&row, i))).collect());
        }
        out.results.push(rs);
        return Ok(());
    }
    let r = st.execute(&[])?;
    let rows_affected = if st.is_dml() { r.rows_affected() } else { 0 };
    // Statement by statement, so that a later error does not undo the earlier ones.
    if autocommit && (st.is_dml() || st.is_plsql()) {
        c.commit()?;
    }
    out.results.push(ResultSet { rows_affected, ..Default::default() });
    Ok(())
}

fn trim_frac(s: String) -> String {
    match s.split_once('.') {
        Some((a, f)) if f.trim_end_matches('0').is_empty() => a.to_string(),
        Some((a, f)) => format!("{a}.{}", f.trim_end_matches('0')),
        None => s,
    }
}

/// Every value as text (binary as bytes), in the formats set by SESSION_SETUP.
pub(crate) fn val(r: &Row, i: usize) -> Val {
    use oracledb::{OracleIntervalDS, OracleIntervalYM, OracleTimestamp};
    macro_rules! try_as {
        ($t:ty, $f:expr) => {
            match r.get::<Option<$t>>(i) {
                Ok(None) => return Val::Null,
                Ok(Some(v)) => return $f(v),
                Err(_) => {}
            }
        };
    }
    // NUMBER, VARCHAR2, CHAR, CLOB, ROWID…
    try_as!(String, Val::Text);
    try_as!(Vec<u8>, Val::Bytes);
    try_as!(OracleTimestamp, |t: OracleTimestamp| {
        let mut s = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second());
        if t.nanoseconds() > 0 {
            s = trim_frac(format!("{s}.{:09}", t.nanoseconds()));
        }
        // WITH TIME ZONE arrives in UTC; WITH LOCAL TIME ZONE too, without saying so.
        if t.is_utc() || r.columns()[i].data_type().contains("LOCAL TIME ZONE") {
            s.push_str(" +00:00");
        }
        Val::Text(s)
    });
    try_as!(f64, |v: f64| Val::Text(float(v)));
    try_as!(f32, |v: f32| Val::Text(float(f64::from(v))));
    try_as!(bool, |v: bool| Val::Text((if v { "1" } else { "0" }).into()));
    try_as!(OracleIntervalDS, |v: OracleIntervalDS| {
        Val::Text(trim_frac(format!("{} {:02}:{:02}:{:02}.{:09}", v.days(), v.hours(), v.minutes(), v.seconds(), v.nanoseconds())))
    });
    try_as!(OracleIntervalYM, |v: OracleIntervalYM| Val::Text(format!("{}-{}", v.years(), v.months())));
    Val::Text(format!("<{}>", r.columns()[i].data_type()))
}

fn float(v: f64) -> String {
    let s = format!("{v:?}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(trim_frac("3 04:05:06.500000000".into()), "3 04:05:06.5");
        assert_eq!(float(1.5e300), "1.5e300");
    }
}
