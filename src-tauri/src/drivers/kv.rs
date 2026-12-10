//! Redis browser: one multiplexed connection per logical DB (never SELECT on a shared
//! pipe), bounded SCAN / value reads, a console with a blocklist, and MONITOR streaming.
use std::collections::HashMap;
use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use redis::aio::MultiplexedConnection;
use redis::{AsyncConnectionConfig, Client, Cmd, FromRedisValue, Value};
use serde::{Deserialize, Serialize};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// Max bytes read from a string value.
const MAX_STRING: i64 = 1024 * 1024;
const SCAN_COUNT_HINT: usize = 1000;
const SCAN_MAX_ITER: usize = 50;
const MONITOR_MAX: Duration = Duration::from_secs(10 * 60);

fn conn_config() -> AsyncConnectionConfig {
    AsyncConnectionConfig::new()
        .set_connection_timeout(Some(CONNECT_TIMEOUT))
        .set_response_timeout(Some(RESPONSE_TIMEOUT))
}

// ---------------------------------------------------------------- bytes <-> JSON

/// Binary-safe string for the UI: `text` is for display; `hex` is set only when the
/// bytes are not valid UTF-8, and is what must be sent back to address them exactly.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RBytes {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
}

impl RBytes {
    pub fn from_bytes(b: Vec<u8>) -> Self {
        match String::from_utf8(b) {
            Ok(text) => Self { text, hex: None },
            Err(e) => {
                let b = e.into_bytes();
                Self { text: escape(&b), hex: Some(to_hex(&b)) }
            }
        }
    }
    pub fn text(s: impl Into<String>) -> Self {
        Self { text: s.into(), hex: None }
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        match &self.hex {
            Some(h) => from_hex(h),
            None => Ok(self.text.as_bytes().to_vec()),
        }
    }
}

fn escape(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len());
    for &c in b {
        match c {
            b'\\' => s.push_str("\\\\"),
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push_str("\\t"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn from_hex(h: &str) -> Result<Vec<u8>> {
    if !h.len().is_multiple_of(2) {
        bail!("hex non valido");
    }
    (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| anyhow!("hex non valido")))
        .collect()
}

// ---------------------------------------------------------------- replies

/// A RESP reply rendered for the console / generic commands.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "t", content = "v", rename_all = "camelCase")]
pub enum Reply {
    Nil,
    Int(i64),
    Str(RBytes),
    Status(String),
    Err(String),
    Arr(Vec<Reply>),
    Map(Vec<(Reply, Reply)>),
    Double(f64),
    Bool(bool),
}

impl From<Value> for Reply {
    fn from(v: Value) -> Self {
        match v {
            Value::Nil => Reply::Nil,
            Value::Int(i) => Reply::Int(i),
            Value::BulkString(b) => Reply::Str(RBytes::from_bytes(b)),
            Value::Array(a) | Value::Set(a) => Reply::Arr(a.into_iter().map(Into::into).collect()),
            Value::SimpleString(s) => Reply::Status(s),
            Value::Okay => Reply::Status("OK".into()),
            Value::Map(m) => Reply::Map(m.into_iter().map(|(k, v)| (k.into(), v.into())).collect()),
            Value::Attribute { data, .. } => (*data).into(),
            Value::Double(d) => Reply::Double(d),
            Value::Boolean(b) => Reply::Bool(b),
            Value::VerbatimString { text, .. } => Reply::Str(RBytes::text(text)),
            Value::Push { data, .. } => Reply::Arr(data.into_iter().map(Into::into).collect()),
            Value::ServerError(e) => Reply::Err(format!("{e:?}")),
            other => Reply::Status(format!("{other:?}")),
        }
    }
}

// ---------------------------------------------------------------- console parsing

/// Splits a command line like redis-cli: whitespace-separated, "double quotes" with
/// \n \r \t \" \\ \xHH escapes, 'single quotes' with only \' escaped.
pub fn split_command(line: &str) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&first) = chars.peek() else { break };
        let mut cur: Vec<u8> = Vec::new();
        let push = |cur: &mut Vec<u8>, c: char| {
            let mut buf = [0u8; 4];
            cur.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        };
        if first == '"' || first == '\'' {
            chars.next();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == first {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    let Some(e) = chars.next() else { break };
                    if first == '\'' {
                        if e != '\'' {
                            push(&mut cur, '\\');
                        }
                        push(&mut cur, e);
                        continue;
                    }
                    match e {
                        'n' => cur.push(b'\n'),
                        'r' => cur.push(b'\r'),
                        't' => cur.push(b'\t'),
                        'x' => {
                            let h: String = chars.by_ref().take(2).collect();
                            cur.push(u8::from_str_radix(&h, 16).map_err(|_| anyhow!("escape \\x non valido"))?);
                        }
                        other => push(&mut cur, other),
                    }
                } else {
                    push(&mut cur, c);
                }
            }
            if !closed {
                bail!("virgolette non chiuse");
            }
            if chars.peek().is_some_and(|c| !c.is_whitespace()) {
                bail!("serve uno spazio dopo le virgolette");
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                push(&mut cur, c);
                chars.next();
            }
        }
        out.push(cur);
    }
    Ok(out)
}

/// Commands that would block or hijack a shared multiplexed connection.
pub fn blocked_reason(args: &[Vec<u8>]) -> Option<&'static str> {
    let name = String::from_utf8_lossy(args.first()?).to_ascii_uppercase();
    let has_block = args.iter().any(|a| a.eq_ignore_ascii_case(b"BLOCK"));
    match name.as_str() {
        "SUBSCRIBE" | "PSUBSCRIBE" | "SSUBSCRIBE" | "UNSUBSCRIBE" | "PUNSUBSCRIBE" | "SUNSUBSCRIBE" => {
            Some("le sottoscrizioni pub/sub non sono supportate nella console")
        }
        "MONITOR" => Some("usa la scheda Monitor"),
        "BLPOP" | "BRPOP" | "BLMOVE" | "BRPOPLPUSH" | "BLMPOP" | "BZPOPMIN" | "BZPOPMAX" | "BZMPOP" | "WAIT"
        | "WAITAOF" => Some("i comandi bloccanti non sono supportati"),
        "XREAD" | "XREADGROUP" if has_block => Some("XREAD con BLOCK non è supportato"),
        "CLIENT"
            if args
                .get(1)
                .is_some_and(|a| a.eq_ignore_ascii_case(b"PAUSE") || a.eq_ignore_ascii_case(b"REPLY")) =>
        {
            Some("CLIENT PAUSE/REPLY non sono supportati")
        }
        "QUIT" | "RESET" | "HELLO" | "AUTH" => Some("comando di gestione della connessione non supportato"),
        _ => None,
    }
}

// ---------------------------------------------------------------- browser types

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEntry {
    pub key: RBytes,
    pub kind: String,
    /// -1 = no expiry, -2 = gone.
    pub ttl_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanPage {
    /// "0" when the iteration is complete.
    pub cursor: String,
    pub keys: Vec<KeyEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEntry {
    pub id: String,
    pub fields: Vec<(RBytes, RBytes)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RValue {
    None,
    String { value: RBytes },
    Hash { entries: Vec<(RBytes, RBytes)>, cursor: String },
    List { items: Vec<RBytes>, offset: i64 },
    Set { members: Vec<RBytes>, cursor: String },
    Zset { members: Vec<(RBytes, f64)>, offset: i64 },
    Stream { entries: Vec<StreamEntry> },
    Other { kind: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyDetail {
    pub key: RBytes,
    pub kind: String,
    pub ttl_ms: i64,
    /// Number of elements (or bytes for strings).
    pub length: i64,
    pub memory: Option<i64>,
    pub encoding: Option<String>,
    pub value: RValue,
    /// Fewer elements/bytes than `length` were loaded.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbList {
    pub count: i64,
    /// (db, keys) for the non-empty databases.
    pub keyspace: Vec<(i64, i64)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleOutput {
    pub reply: Reply,
    pub elapsed_ms: u128,
    /// Set when the line was `SELECT n`: the UI switches DB instead of the server.
    pub select: Option<i64>,
}

// ---------------------------------------------------------------- handle

pub struct RedisHandle {
    client: Client,
    pub default_db: i64,
    conns: tokio::sync::Mutex<HashMap<i64, MultiplexedConnection>>,
    monitors: StdMutex<HashMap<String, tokio::task::AbortHandle>>,
}

fn is_conn_error(e: &redis::RedisError) -> bool {
    e.is_io_error() || e.is_connection_dropped() || e.is_unrecoverable_error() || e.is_timeout()
}

fn val<T: FromRedisValue>(v: Value) -> Result<T> {
    Ok(T::from_redis_value(v)?)
}

impl RedisHandle {
    /// Connects to the default DB and returns the server version.
    pub async fn connect(client: Client, default_db: i64) -> Result<(Self, String)> {
        let h = Self {
            client,
            default_db,
            conns: Default::default(),
            monitors: Default::default(),
        };
        let info: String = h.query(default_db, redis::cmd("INFO").arg("server")).await?;
        let v = info
            .lines()
            .find_map(|l| l.strip_prefix("redis_version:"))
            .unwrap_or("?")
            .trim()
            .to_string();
        Ok((h, v))
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Connection bound to `db`, created lazily.
    pub async fn conn(&self, db: i64) -> Result<MultiplexedConnection> {
        if !(0..=1_000_000).contains(&db) {
            bail!("DB non valido: {db}");
        }
        let mut map = self.conns.lock().await;
        if let Some(c) = map.get(&db) {
            return Ok(c.clone());
        }
        let info = self.client.get_connection_info().clone();
        let settings = info.redis_settings().clone().set_db(db);
        let client = Client::open(info.set_redis_settings(settings))?;
        let c = client
            .get_multiplexed_async_connection_with_config(&conn_config())
            .await
            .context("connessione Redis")?;
        map.insert(db, c.clone());
        Ok(c)
    }

    async fn forget(&self, db: i64) {
        self.conns.lock().await.remove(&db);
    }

    /// Runs a command; a broken connection is dropped so the next call reconnects.
    pub async fn query<T: FromRedisValue>(&self, db: i64, cmd: &Cmd) -> Result<T> {
        let mut c = self.conn(db).await?;
        match cmd.query_async::<T>(&mut c).await {
            Ok(v) => Ok(v),
            Err(e) => {
                if is_conn_error(&e) {
                    self.forget(db).await;
                }
                Err(e.into())
            }
        }
    }

    /// Like `query` but server errors become `Reply::Err` instead of failing.
    async fn reply(&self, db: i64, cmd: &Cmd) -> Result<Reply> {
        let mut c = self.conn(db).await?;
        match cmd.query_async::<Value>(&mut c).await {
            Ok(v) => Ok(v.into()),
            Err(e) if is_conn_error(&e) => {
                self.forget(db).await;
                Err(e.into())
            }
            Err(e) => Ok(Reply::Err(e.to_string())),
        }
    }

    pub async fn databases(&self) -> Result<DbList> {
        let count = match self.query::<Vec<String>>(self.default_db, redis::cmd("CONFIG").arg("GET").arg("databases")).await {
            Ok(v) => v.get(1).and_then(|n| n.parse().ok()).unwrap_or(16),
            Err(_) => 16,
        };
        let info: String = self.query(self.default_db, redis::cmd("INFO").arg("keyspace")).await?;
        let keyspace = parse_keyspace(&info);
        Ok(DbList { count, keyspace })
    }

    pub async fn info(&self) -> Result<String> {
        self.query(self.default_db, &redis::cmd("INFO")).await
    }

    /// SCAN until `count` keys are found or the iteration ends (COUNT is only a hint,
    /// sparse MATCHes return empty pages), then TYPE + PTTL in one pipeline.
    pub async fn scan(&self, db: i64, cursor: &str, pattern: &str, kind: Option<&str>, count: usize) -> Result<ScanPage> {
        let mut cur: u64 = cursor.parse().context("cursore non valido")?;
        let mut keys: Vec<Vec<u8>> = Vec::new();
        for _ in 0..SCAN_MAX_ITER {
            let mut cmd = redis::cmd("SCAN");
            cmd.arg(cur).arg("MATCH").arg(if pattern.is_empty() { "*" } else { pattern });
            cmd.arg("COUNT").arg(SCAN_COUNT_HINT);
            if let Some(k) = kind.filter(|k| !k.is_empty()) {
                cmd.arg("TYPE").arg(k);
            }
            let (next, batch): (u64, Vec<Vec<u8>>) = self.query(db, &cmd).await?;
            keys.extend(batch);
            cur = next;
            if cur == 0 || keys.len() >= count {
                break;
            }
        }
        let mut entries = Vec::with_capacity(keys.len());
        if !keys.is_empty() {
            let mut pipe = redis::pipe();
            for k in &keys {
                pipe.cmd("TYPE").arg(k).cmd("PTTL").arg(k);
            }
            let mut c = self.conn(db).await?;
            let vals: Vec<Value> = match pipe.query_async(&mut c).await {
                Ok(v) => v,
                Err(e) => {
                    if is_conn_error(&e) {
                        self.forget(db).await;
                    }
                    return Err(e.into());
                }
            };
            let mut it = vals.into_iter();
            for k in keys {
                let kind: String = it.next().map(val).transpose()?.unwrap_or_default();
                let ttl_ms: i64 = it.next().map(val).transpose()?.unwrap_or(-2);
                entries.push(KeyEntry { key: RBytes::from_bytes(k), kind, ttl_ms });
            }
        }
        entries.sort_by(|a, b| a.key.text.cmp(&b.key.text));
        Ok(ScanPage { cursor: cur.to_string(), keys: entries })
    }

    /// Loads a key with bounded reads. `cursor`/`offset` page through collections.
    pub async fn get(&self, db: i64, key: &RBytes, cursor: &str, count: usize) -> Result<KeyDetail> {
        let k = key.bytes()?;
        let kind: String = self.query(db, redis::cmd("TYPE").arg(&k)).await?;
        let ttl_ms: i64 = self.query(db, redis::cmd("PTTL").arg(&k)).await?;
        let memory: Option<i64> = self.query(db, redis::cmd("MEMORY").arg("USAGE").arg(&k)).await.ok();
        let encoding: Option<String> = self.query(db, redis::cmd("OBJECT").arg("ENCODING").arg(&k)).await.ok();
        let count = count.clamp(1, 10_000);
        let offset: i64 = cursor.parse().unwrap_or(0);

        let (length, value, loaded): (i64, RValue, i64) = match kind.as_str() {
            "none" => (0, RValue::None, 0),
            "string" => {
                let len: i64 = self.query(db, redis::cmd("STRLEN").arg(&k)).await?;
                let b: Vec<u8> = self.query(db, redis::cmd("GETRANGE").arg(&k).arg(0).arg(MAX_STRING - 1)).await?;
                let n = b.len() as i64;
                (len, RValue::String { value: RBytes::from_bytes(b) }, n)
            }
            "hash" => {
                let len: i64 = self.query(db, redis::cmd("HLEN").arg(&k)).await?;
                let (next, items) = self.scan_coll(db, "HSCAN", &k, cursor, count).await?;
                let entries: Vec<_> = pairs(items).into_iter().map(|(a, b)| (RBytes::from_bytes(a), RBytes::from_bytes(b))).collect();
                let n = entries.len() as i64;
                (len, RValue::Hash { entries, cursor: next }, n)
            }
            "set" => {
                let len: i64 = self.query(db, redis::cmd("SCARD").arg(&k)).await?;
                let (next, items) = self.scan_coll(db, "SSCAN", &k, cursor, count).await?;
                let mut members: Vec<_> = items.into_iter().map(RBytes::from_bytes).collect();
                members.sort_by(|a, b| a.text.cmp(&b.text));
                let n = members.len() as i64;
                (len, RValue::Set { members, cursor: next }, n)
            }
            "list" => {
                let len: i64 = self.query(db, redis::cmd("LLEN").arg(&k)).await?;
                let items: Vec<Vec<u8>> =
                    self.query(db, redis::cmd("LRANGE").arg(&k).arg(offset).arg(offset + count as i64 - 1)).await?;
                let n = items.len() as i64;
                (len, RValue::List { items: items.into_iter().map(RBytes::from_bytes).collect(), offset }, n)
            }
            "zset" => {
                let len: i64 = self.query(db, redis::cmd("ZCARD").arg(&k)).await?;
                let items: Vec<(Vec<u8>, f64)> = self
                    .query(db, redis::cmd("ZRANGE").arg(&k).arg(offset).arg(offset + count as i64 - 1).arg("WITHSCORES"))
                    .await?;
                let n = items.len() as i64;
                (len, RValue::Zset { members: items.into_iter().map(|(m, s)| (RBytes::from_bytes(m), s)).collect(), offset }, n)
            }
            "stream" => {
                let len: i64 = self.query(db, redis::cmd("XLEN").arg(&k)).await?;
                // Newest first.
                let end = if cursor.is_empty() || cursor == "0" { "+" } else { cursor };
                let raw: Vec<(String, Vec<Vec<u8>>)> =
                    self.query(db, redis::cmd("XREVRANGE").arg(&k).arg(end).arg("-").arg("COUNT").arg(count)).await?;
                let entries: Vec<_> = raw
                    .into_iter()
                    .map(|(id, f)| StreamEntry {
                        id,
                        fields: pairs(f).into_iter().map(|(a, b)| (RBytes::from_bytes(a), RBytes::from_bytes(b))).collect(),
                    })
                    .collect();
                let n = entries.len() as i64;
                (len, RValue::Stream { entries }, n)
            }
            other => (0, RValue::Other { kind: other.to_string() }, 0),
        };
        let truncated = match &value {
            RValue::Hash { cursor, .. } | RValue::Set { cursor, .. } => cursor != "0",
            RValue::List { offset, .. } | RValue::Zset { offset, .. } => offset + loaded < length || *offset > 0,
            _ => loaded < length,
        };
        Ok(KeyDetail { key: key.clone(), kind, ttl_ms, length, memory, encoding, value, truncated })
    }

    /// HSCAN/SSCAN loop: collects at least `count` items (or until the end).
    async fn scan_coll(&self, db: i64, cmd: &str, key: &[u8], cursor: &str, count: usize) -> Result<(String, Vec<Vec<u8>>)> {
        let mut cur: u64 = if cursor.is_empty() { 0 } else { cursor.parse().context("cursore non valido")? };
        let per_item = if cmd == "HSCAN" { 2 } else { 1 };
        let mut items = Vec::new();
        for _ in 0..SCAN_MAX_ITER {
            let (next, batch): (u64, Vec<Vec<u8>>) =
                self.query(db, redis::cmd(cmd).arg(key).arg(cur).arg("COUNT").arg(SCAN_COUNT_HINT.min(count))).await?;
            items.extend(batch);
            cur = next;
            if cur == 0 || items.len() >= count * per_item {
                break;
            }
        }
        Ok((cur.to_string(), items))
    }

    /// Executes a command given as exact byte arguments (used by the UI editors).
    pub async fn exec(&self, db: i64, args: &[Vec<u8>]) -> Result<Reply> {
        if args.is_empty() {
            bail!("comando vuoto");
        }
        if let Some(why) = blocked_reason(args) {
            bail!("{why}");
        }
        if args[0].eq_ignore_ascii_case(b"SELECT") {
            bail!("usa il selettore del DB invece di SELECT");
        }
        let mut cmd = redis::cmd(std::str::from_utf8(&args[0]).context("nome comando non valido")?);
        for a in &args[1..] {
            cmd.arg(a);
        }
        self.reply(db, &cmd).await
    }

    /// Console line: parsed like redis-cli; `SELECT n` switches the UI's DB.
    pub async fn console(&self, db: i64, line: &str) -> Result<ConsoleOutput> {
        let args = split_command(line)?;
        let start = Instant::now();
        if args.first().is_some_and(|a| a.eq_ignore_ascii_case(b"SELECT")) {
            let n: i64 = args
                .get(1)
                .and_then(|a| std::str::from_utf8(a).ok())
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| anyhow!("uso: SELECT <db>"))?;
            self.conn(n).await?;
            return Ok(ConsoleOutput { reply: Reply::Status("OK".into()), elapsed_ms: 0, select: Some(n) });
        }
        let reply = self.exec(db, &args).await?;
        Ok(ConsoleOutput { reply, elapsed_ms: start.elapsed().as_millis(), select: None })
    }

    /// Starts MONITOR on a dedicated connection. Lines are batched (~150 ms, max 500
    /// per batch, excess dropped and counted) and passed to `sink`; it returns false
    /// when the receiver is gone. Stops by itself after 10 minutes.
    pub async fn start_monitor<F>(&self, monitor_id: String, sink: F) -> Result<()>
    where
        F: Fn(Vec<String>) -> bool + Send + 'static,
    {
        let monitor = tokio::time::timeout(CONNECT_TIMEOUT, self.client.get_async_monitor())
            .await
            .context("timeout connessione monitor")?
            .context("connessione monitor")?;
        let task = tokio::spawn(async move {
            let mut stream = monitor.into_on_message::<String>();
            let mut tick = tokio::time::interval(Duration::from_millis(150));
            let deadline = tokio::time::sleep(MONITOR_MAX);
            tokio::pin!(deadline);
            let mut buf: Vec<String> = Vec::new();
            let mut dropped = 0usize;
            loop {
                tokio::select! {
                    msg = stream.next() => match msg {
                        Some(line) => {
                            if buf.len() < 500 { buf.push(line) } else { dropped += 1 }
                        }
                        None => {
                            buf.push("[monitor] connessione chiusa".into());
                            sink(std::mem::take(&mut buf));
                            break;
                        }
                    },
                    _ = tick.tick() => {
                        if dropped > 0 {
                            buf.push(format!("[monitor] {dropped} righe scartate (troppo traffico)"));
                            dropped = 0;
                        }
                        if !buf.is_empty() && !sink(std::mem::take(&mut buf)) {
                            break;
                        }
                    }
                    _ = &mut deadline => {
                        buf.push("[monitor] fermato automaticamente dopo 10 minuti".into());
                        sink(std::mem::take(&mut buf));
                        break;
                    }
                }
            }
        });
        let old = self.monitors.lock().unwrap().insert(monitor_id, task.abort_handle());
        if let Some(old) = old {
            old.abort();
        }
        Ok(())
    }

    pub fn stop_monitor(&self, monitor_id: &str) -> bool {
        match self.monitors.lock().unwrap().remove(monitor_id) {
            Some(h) => {
                h.abort();
                true
            }
            None => false,
        }
    }

    pub fn close(&self) {
        for (_, h) in self.monitors.lock().unwrap().drain() {
            h.abort();
        }
    }
}

impl Drop for RedisHandle {
    fn drop(&mut self) {
        self.close();
    }
}

fn pairs(v: Vec<Vec<u8>>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut it = v.into_iter();
    let mut out = Vec::new();
    while let (Some(a), Some(b)) = (it.next(), it.next()) {
        out.push((a, b));
    }
    out
}

/// `db0:keys=12,expires=0,avg_ttl=0` lines of INFO keyspace.
pub fn parse_keyspace(info: &str) -> Vec<(i64, i64)> {
    info.lines()
        .filter_map(|l| {
            let (db, rest) = l.trim().strip_prefix("db")?.split_once(':')?;
            let keys = rest.split(',').find_map(|kv| kv.strip_prefix("keys="))?;
            Some((db.parse().ok()?, keys.parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        let s = |l: &str| split_command(l).unwrap().into_iter().map(|b| String::from_utf8_lossy(&b).into_owned()).collect::<Vec<_>>();
        assert_eq!(s("  SET  a  b "), ["SET", "a", "b"]);
        assert_eq!(s(r#"SET "a b" 'c d'"#), ["SET", "a b", "c d"]);
        assert_eq!(s(r#"SET k "x\ny\"z""#), ["SET", "k", "x\ny\"z"]);
        assert_eq!(s(r#"SET k 'it\'s'"#), ["SET", "k", "it's"]);
        assert_eq!(split_command(r#"SET k "\xff\x00""#).unwrap()[2], vec![0xff, 0x00]);
        assert_eq!(s("GET città"), ["GET", "città"]);
        assert!(split_command(r#"SET "a"#).is_err());
        assert!(split_command(r#"SET "a"b"#).is_err());
        assert!(split_command("").unwrap().is_empty());
    }

    #[test]
    fn blocklist() {
        let b = |l: &str| blocked_reason(&split_command(l).unwrap()).is_some();
        assert!(b("subscribe ch"));
        assert!(b("BLPOP q 0"));
        assert!(b("xread block 0 streams s $"));
        assert!(!b("xread count 1 streams s 0"));
        assert!(b("client pause 100"));
        assert!(!b("client list"));
        assert!(!b("GET k"));
    }

    #[test]
    fn bytes_roundtrip() {
        let raw = vec![b'a', 0xff, b'\n'];
        let r = RBytes::from_bytes(raw.clone());
        assert_eq!(r.text, "a\\xff\\n");
        assert_eq!(r.bytes().unwrap(), raw);
        assert_eq!(RBytes::from_bytes(b"ok".to_vec()), RBytes::text("ok"));
        assert_eq!(parse_keyspace("# Keyspace\r\ndb0:keys=3,expires=1,avg_ttl=0\r\ndb4:keys=10,expires=0"), [(0, 3), (4, 10)]);
    }

    #[test]
    fn reply_json() {
        let r: Reply = Value::Array(vec![Value::Int(1), Value::Nil, Value::Okay]).into();
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"t":"arr","v":[{"t":"int","v":1},{"t":"nil"},{"t":"status","v":"OK"}]}"#);
    }
}
