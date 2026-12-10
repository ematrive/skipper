//! Redis tools: bulk operations on a pattern, memory analysis, portable export/import/
//! copy (JSON Lines), Laravel queues, Pub/Sub. Everything SCAN-based, in small batches
//! with short pauses, and cancellable: safe to run against production.
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use redis::{Cmd, Value};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncBufReadExt;
use tokio_util::sync::CancellationToken;

use super::kv::{RBytes, RedisHandle};
use crate::jobs::Progress;

const BATCH: usize = 500;
const PAUSE: Duration = Duration::from_millis(2);

fn cancelled(cancel: &CancellationToken, done: u64) -> Result<()> {
    if cancel.is_cancelled() {
        bail!("operazione annullata dopo {done} chiavi");
    }
    Ok(())
}

/// One SCAN step (COUNT is a hint; batches may be empty).
async fn scan_step(h: &RedisHandle, db: i64, cursor: u64, pattern: &str, kind: Option<&str>) -> Result<(u64, Vec<Vec<u8>>)> {
    let mut cmd = redis::cmd("SCAN");
    cmd.arg(cursor).arg("MATCH").arg(if pattern.is_empty() { "*" } else { pattern }).arg("COUNT").arg(BATCH);
    if let Some(k) = kind.filter(|k| !k.is_empty()) {
        cmd.arg("TYPE").arg(k);
    }
    h.query(db, &cmd).await
}

/// "*" (or empty) touches the whole DB: require an explicit flag.
pub fn check_pattern(pattern: &str, all_keys: bool) -> Result<()> {
    let p = pattern.trim();
    if (p.is_empty() || p.chars().all(|c| c == '*')) && !all_keys {
        bail!("il pattern seleziona tutte le chiavi del DB: conferma esplicitamente «tutte le chiavi»");
    }
    Ok(())
}

// ---------------------------------------------------------------- bulk

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum BulkAction {
    Delete,
    Expire { seconds: i64 },
    Persist,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkPreview {
    pub count: u64,
    pub sample: Vec<RBytes>,
    /// false when the count stopped at the limit.
    pub complete: bool,
}

const PREVIEW_LIMIT: u64 = 1_000_000;

pub async fn bulk_preview(h: &RedisHandle, db: i64, pattern: &str, kind: Option<&str>, all_keys: bool, cancel: &CancellationToken) -> Result<BulkPreview> {
    check_pattern(pattern, all_keys)?;
    let (mut cursor, mut count, mut sample) = (0u64, 0u64, vec![]);
    loop {
        cancelled(cancel, count)?;
        let (next, keys) = scan_step(h, db, cursor, pattern, kind).await?;
        count += keys.len() as u64;
        for k in keys {
            if sample.len() < 50 {
                sample.push(RBytes::from_bytes(k));
            }
        }
        cursor = next;
        if cursor == 0 || count >= PREVIEW_LIMIT {
            break;
        }
        tokio::time::sleep(PAUSE).await;
    }
    Ok(BulkPreview { count, sample, complete: cursor == 0 })
}

#[allow(clippy::too_many_arguments)]
pub async fn bulk_apply(
    h: &RedisHandle,
    db: i64,
    pattern: &str,
    kind: Option<&str>,
    all_keys: bool,
    action: &BulkAction,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<u64> {
    check_pattern(pattern, all_keys)?;
    if let BulkAction::Expire { seconds } = action
        && *seconds <= 0
    {
        bail!("TTL non valido");
    }
    let mut cursor = 0u64;
    let mut affected = 0u64;
    loop {
        cancelled(&cancel, p.rows)?;
        // Keys deleted during the iteration do not disturb SCAN's guarantees.
        let (next, keys) = scan_step(h, db, cursor, pattern, kind).await?;
        if !keys.is_empty() {
            let n: i64 = match action {
                BulkAction::Delete => {
                    let mut cmd = redis::cmd("UNLINK");
                    for k in &keys {
                        cmd.arg(k);
                    }
                    h.query(db, &cmd).await?
                }
                _ => {
                    let mut pipe = redis::pipe();
                    for k in &keys {
                        match action {
                            BulkAction::Expire { seconds } => pipe.cmd("EXPIRE").arg(k).arg(*seconds),
                            _ => pipe.cmd("PERSIST").arg(k),
                        };
                    }
                    let mut c = h.conn(db).await?;
                    let r: Vec<i64> = pipe.query_async(&mut c).await?;
                    r.iter().sum()
                }
            };
            affected += n.max(0) as u64;
            p.rows += keys.len() as u64;
            p.tick();
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
        tokio::time::sleep(PAUSE).await;
    }
    Ok(affected)
}

// ---------------------------------------------------------------- memory analysis

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PrefixStat {
    pub prefix: String,
    pub keys: u64,
    pub bytes: u64,
    pub no_ttl: u64,
    pub types: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BigKey {
    pub key: RBytes,
    pub kind: String,
    pub bytes: u64,
    pub ttl_ms: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryReport {
    pub scanned: u64,
    /// DBSIZE at the start (the scan may be limited).
    pub total_keys: u64,
    pub bytes: u64,
    pub no_ttl: u64,
    pub prefixes: Vec<PrefixStat>,
    pub biggest: Vec<BigKey>,
    pub sampled: bool,
    /// MEMORY USAGE allowed (otherwise sizes are 0).
    pub memory_usage: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum AnalysisEvent {
    #[serde(rename_all = "camelCase")]
    Progress { scanned: u64, total: u64 },
    #[serde(rename_all = "camelCase")]
    Done { report: MemoryReport },
    #[serde(rename_all = "camelCase")]
    Failed { message: String },
}

fn variable_segment(s: &str) -> bool {
    let hex = |c: char| c.is_ascii_hexdigit();
    (!s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        || (s.len() == 36 && s.chars().filter(|&c| c == '-').count() == 4 && s.chars().all(|c| hex(c) || c == '-'))
        || (s.len() >= 16 && s.chars().all(hex))
        || (s.len() >= 24 && s.chars().all(|c| c.is_ascii_alphanumeric()) && s.chars().any(|c| c.is_ascii_digit()) && s.chars().any(|c| c.is_ascii_uppercase()))
}

/// Groups keys like `laravel_cache:user:123` → `laravel_cache:user:*`.
pub fn key_prefix(key: &str, depth: usize) -> String {
    let segs: Vec<&str> = key.split(':').collect();
    let mut out: Vec<&str> = segs.iter().take(depth).map(|s| if variable_segment(s) { "*" } else { s }).collect();
    if segs.len() > depth {
        out.push("…");
    }
    out.join(":")
}

pub async fn analyze<F>(h: &RedisHandle, db: i64, pattern: &str, max_keys: u64, cancel: CancellationToken, emit: F) -> Result<MemoryReport>
where
    F: Fn(AnalysisEvent),
{
    let total: u64 = h.query(db, &redis::cmd("DBSIZE")).await.unwrap_or(0);
    let max_keys = max_keys.clamp(1, 5_000_000);
    let mut report = MemoryReport { total_keys: total, memory_usage: true, ..Default::default() };
    let mut prefixes: HashMap<String, PrefixStat> = HashMap::new();
    let mut biggest: Vec<BigKey> = vec![];
    let mut cursor = 0u64;
    loop {
        if cancel.is_cancelled() {
            break;
        }
        let (next, keys) = scan_step(h, db, cursor, pattern, None).await?;
        if !keys.is_empty() {
            let mut pipe = redis::pipe();
            pipe.ignore_errors();
            for k in &keys {
                pipe.cmd("TYPE").arg(k).cmd("MEMORY").arg("USAGE").arg(k).arg("SAMPLES").arg(0).cmd("PTTL").arg(k);
            }
            let mut c = h.conn(db).await?;
            let vals: Vec<Value> = pipe.query_async(&mut c).await?;
            for (i, k) in keys.into_iter().enumerate() {
                let kind = match vals.get(i * 3) {
                    Some(Value::SimpleString(s)) => s.clone(),
                    Some(Value::Okay) => "ok".into(),
                    _ => "?".into(),
                };
                let bytes = match vals.get(i * 3 + 1) {
                    Some(Value::Int(n)) => *n as u64,
                    Some(Value::ServerError(_)) => {
                        report.memory_usage = false;
                        0
                    }
                    _ => 0,
                };
                let ttl = match vals.get(i * 3 + 2) {
                    Some(Value::Int(n)) => *n,
                    _ => -2,
                };
                let key = RBytes::from_bytes(k);
                let st = prefixes.entry(key_prefix(&key.text, 3)).or_default();
                st.keys += 1;
                st.bytes += bytes;
                *st.types.entry(kind.clone()).or_default() += 1;
                if ttl == -1 {
                    st.no_ttl += 1;
                    report.no_ttl += 1;
                }
                report.scanned += 1;
                report.bytes += bytes;
                if biggest.len() < 50 || bytes > biggest.last().map_or(0, |b| b.bytes) {
                    biggest.push(BigKey { key, kind, bytes, ttl_ms: ttl });
                    biggest.sort_by_key(|b| std::cmp::Reverse(b.bytes));
                    biggest.truncate(50);
                }
            }
            emit(AnalysisEvent::Progress { scanned: report.scanned, total });
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
        if report.scanned >= max_keys {
            report.sampled = true;
            break;
        }
        tokio::time::sleep(PAUSE).await;
    }
    if cancel.is_cancelled() {
        report.sampled = true;
    }
    let mut list: Vec<PrefixStat> = prefixes
        .into_iter()
        .map(|(prefix, mut s)| {
            s.prefix = prefix;
            s
        })
        .collect();
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(b.keys.cmp(&a.keys)));
    list.truncate(500);
    report.prefixes = list;
    report.biggest = biggest;
    Ok(report)
}

// ---------------------------------------------------------------- export / import / copy

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum KValue {
    String(RBytes),
    Hash(Vec<(RBytes, RBytes)>),
    List(Vec<RBytes>),
    Set(Vec<RBytes>),
    Zset(Vec<(RBytes, f64)>),
    /// (id, fields)
    Stream(Vec<(String, Vec<(RBytes, RBytes)>)>),
}

/// One key in the portable JSON Lines format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KRecord {
    pub key: RBytes,
    /// -1 = no expiry.
    pub ttl_ms: i64,
    pub data: KValue,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    /// Keep existing keys.
    Skip,
    /// Replace existing keys.
    Overwrite,
}

fn b(v: Vec<u8>) -> RBytes {
    RBytes::from_bytes(v)
}

async fn scan_coll(h: &RedisHandle, db: i64, cmd: &str, key: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut cur = 0u64;
    let mut out = vec![];
    loop {
        let (next, items): (u64, Vec<Vec<u8>>) = h.query(db, redis::cmd(cmd).arg(key).arg(cur).arg("COUNT").arg(1000)).await?;
        out.extend(items);
        cur = next;
        if cur == 0 {
            return Ok(out);
        }
    }
}

/// Reads a whole key (in chunks); None if it vanished meanwhile.
pub async fn read_key(h: &RedisHandle, db: i64, key: &[u8]) -> Result<Option<KRecord>> {
    let kind: String = h.query(db, redis::cmd("TYPE").arg(key)).await?;
    let data = match kind.as_str() {
        "none" => return Ok(None),
        "string" => {
            let v: Option<Vec<u8>> = h.query(db, redis::cmd("GET").arg(key)).await?;
            match v {
                Some(v) => KValue::String(b(v)),
                None => return Ok(None),
            }
        }
        "hash" => {
            let items = scan_coll(h, db, "HSCAN", key).await?;
            let mut it = items.into_iter();
            let mut pairs = vec![];
            while let (Some(f), Some(v)) = (it.next(), it.next()) {
                pairs.push((b(f), b(v)));
            }
            KValue::Hash(pairs)
        }
        "set" => KValue::Set(scan_coll(h, db, "SSCAN", key).await?.into_iter().map(b).collect()),
        "list" => {
            let mut items = vec![];
            let mut off = 0i64;
            loop {
                let part: Vec<Vec<u8>> = h.query(db, redis::cmd("LRANGE").arg(key).arg(off).arg(off + 999)).await?;
                let n = part.len();
                items.extend(part.into_iter().map(b));
                if n < 1000 {
                    break;
                }
                off += 1000;
            }
            KValue::List(items)
        }
        "zset" => {
            let mut items = vec![];
            let mut off = 0i64;
            loop {
                let part: Vec<(Vec<u8>, f64)> = h.query(db, redis::cmd("ZRANGE").arg(key).arg(off).arg(off + 999).arg("WITHSCORES")).await?;
                let n = part.len();
                items.extend(part.into_iter().map(|(m, s)| (b(m), s)));
                if n < 1000 {
                    break;
                }
                off += 1000;
            }
            KValue::Zset(items)
        }
        "stream" => {
            let mut entries = vec![];
            let mut start = "-".to_string();
            loop {
                let part: Vec<(String, Vec<Vec<u8>>)> = h.query(db, redis::cmd("XRANGE").arg(key).arg(&start).arg("+").arg("COUNT").arg(1000)).await?;
                let n = part.len();
                if let Some((last, _)) = part.last() {
                    start = format!("({last}");
                }
                for (id, f) in part {
                    let mut it = f.into_iter();
                    let mut fields = vec![];
                    while let (Some(a), Some(v)) = (it.next(), it.next()) {
                        fields.push((b(a), b(v)));
                    }
                    entries.push((id, fields));
                }
                if n < 1000 {
                    break;
                }
            }
            KValue::Stream(entries)
        }
        other => bail!("tipo {other} non esportabile"),
    };
    let ttl_ms: i64 = h.query(db, redis::cmd("PTTL").arg(key)).await?;
    Ok(Some(KRecord { key: RBytes::from_bytes(key.to_vec()), ttl_ms, data }))
}

async fn run(h: &RedisHandle, db: i64, cmd: &Cmd) -> Result<()> {
    let _: Value = h.query(db, cmd).await?;
    Ok(())
}

/// Writes a key; returns false when skipped (already present, mode Skip).
pub async fn write_key(h: &RedisHandle, db: i64, rec: &KRecord, mode: WriteMode) -> Result<bool> {
    let key = rec.key.bytes()?;
    let exists: i64 = h.query(db, redis::cmd("EXISTS").arg(&key)).await?;
    if exists > 0 {
        if mode == WriteMode::Skip {
            return Ok(false);
        }
        run(h, db, redis::cmd("UNLINK").arg(&key)).await?;
    }
    if rec.ttl_ms == -2 {
        return Ok(false);
    }
    const CHUNK: usize = 500;
    match &rec.data {
        KValue::String(v) => run(h, db, redis::cmd("SET").arg(&key).arg(v.bytes()?)).await?,
        KValue::Hash(pairs) => {
            for c in pairs.chunks(CHUNK) {
                let mut cmd = redis::cmd("HSET");
                cmd.arg(&key);
                for (f, v) in c {
                    cmd.arg(f.bytes()?).arg(v.bytes()?);
                }
                run(h, db, &cmd).await?;
            }
        }
        KValue::List(items) => {
            for c in items.chunks(CHUNK) {
                let mut cmd = redis::cmd("RPUSH");
                cmd.arg(&key);
                for v in c {
                    cmd.arg(v.bytes()?);
                }
                run(h, db, &cmd).await?;
            }
        }
        KValue::Set(items) => {
            for c in items.chunks(CHUNK) {
                let mut cmd = redis::cmd("SADD");
                cmd.arg(&key);
                for v in c {
                    cmd.arg(v.bytes()?);
                }
                run(h, db, &cmd).await?;
            }
        }
        KValue::Zset(items) => {
            for c in items.chunks(CHUNK) {
                let mut cmd = redis::cmd("ZADD");
                cmd.arg(&key);
                for (m, s) in c {
                    cmd.arg(*s).arg(m.bytes()?);
                }
                run(h, db, &cmd).await?;
            }
        }
        KValue::Stream(entries) => {
            for (id, fields) in entries {
                let mut cmd = redis::cmd("XADD");
                cmd.arg(&key).arg(id);
                for (f, v) in fields {
                    cmd.arg(f.bytes()?).arg(v.bytes()?);
                }
                run(h, db, &cmd).await?;
            }
        }
    }
    if rec.ttl_ms > 0 {
        run(h, db, redis::cmd("PEXPIRE").arg(&key).arg(rec.ttl_ms)).await?;
    }
    Ok(true)
}

/// Streams the keys of `pattern` to a `.jsonl` file (via `.part`).
pub async fn export(h: &RedisHandle, db: i64, pattern: &str, kind: Option<&str>, path: &str, cancel: CancellationToken, p: &mut Progress) -> Result<()> {
    let path = PathBuf::from(path);
    let mut part = path.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part).with_context(|| format!("creazione {}", part.display()))?);
    let r: Result<()> = async {
        let mut cursor = 0u64;
        loop {
            cancelled(&cancel, p.rows)?;
            let (next, keys) = scan_step(h, db, cursor, pattern, kind).await?;
            for k in keys {
                if let Some(rec) = read_key(h, db, &k).await? {
                    let line = serde_json::to_string(&rec)?;
                    out.write_all(line.as_bytes())?;
                    out.write_all(b"\n")?;
                    p.bytes += line.len() as u64 + 1;
                    p.rows += 1;
                    p.tick();
                }
            }
            cursor = next;
            if cursor == 0 {
                break;
            }
            tokio::time::sleep(PAUSE).await;
        }
        out.flush()?;
        Ok(())
    }
    .await;
    drop(out);
    match r {
        Ok(()) => Ok(std::fs::rename(&part, &path)?),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Reads a `.jsonl` export into `db`; returns (written, skipped).
pub async fn import(h: &RedisHandle, db: i64, path: &str, mode: WriteMode, cancel: CancellationToken, p: &mut Progress) -> Result<(u64, u64)> {
    let f = tokio::fs::File::open(path).await.with_context(|| format!("apertura {path}"))?;
    p.total = Some(f.metadata().await?.len());
    let mut lines = tokio::io::BufReader::new(f).lines();
    let (mut written, mut skipped, mut n) = (0u64, 0u64, 0u64);
    while let Some(line) = lines.next_line().await? {
        n += 1;
        p.bytes += line.len() as u64 + 1;
        if line.trim().is_empty() {
            continue;
        }
        cancelled(&cancel, written)?;
        let rec: KRecord = serde_json::from_str(&line).with_context(|| format!("riga {n} non valida"))?;
        if write_key(h, db, &rec, mode).await.with_context(|| format!("chiave {} (riga {n})", rec.key.text))? {
            written += 1;
        } else {
            skipped += 1;
        }
        p.rows = written;
        p.tick();
    }
    Ok((written, skipped))
}

/// Copies the keys of `pattern` from one instance/DB to another; returns (written, skipped).
#[allow(clippy::too_many_arguments)]
pub async fn copy(
    src: &RedisHandle,
    src_db: i64,
    pattern: &str,
    kind: Option<&str>,
    dst: &RedisHandle,
    dst_db: i64,
    mode: WriteMode,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<(u64, u64)> {
    let (mut written, mut skipped, mut cursor) = (0u64, 0u64, 0u64);
    loop {
        cancelled(&cancel, written)?;
        let (next, keys) = scan_step(src, src_db, cursor, pattern, kind).await?;
        for k in keys {
            if let Some(rec) = read_key(src, src_db, &k).await?
                && write_key(dst, dst_db, &rec, mode).await?
            {
                written += 1;
            } else {
                skipped += 1;
            }
            p.rows = written + skipped;
            p.tick();
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
        tokio::time::sleep(PAUSE).await;
    }
    Ok((written, skipped))
}

// ---------------------------------------------------------------- Laravel queues

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaravelQueue {
    pub prefix: String,
    pub name: String,
    pub pending: i64,
    pub reserved: i64,
    pub delayed: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QueuePart {
    Pending,
    Reserved,
    Delayed,
    Notify,
}

/// `{prefix}queues:{name}[:reserved|:delayed|:notify]`
pub fn parse_queue_key(key: &str) -> Option<(String, String, QueuePart)> {
    let i = key.find("queues:")?;
    let prefix = &key[..i];
    let rest = &key[i + "queues:".len()..];
    let (name, part) = if let Some(n) = rest.strip_suffix(":reserved") {
        (n, QueuePart::Reserved)
    } else if let Some(n) = rest.strip_suffix(":delayed") {
        (n, QueuePart::Delayed)
    } else if let Some(n) = rest.strip_suffix(":notify") {
        (n, QueuePart::Notify)
    } else {
        (rest, QueuePart::Pending)
    };
    (!name.is_empty() && !name.contains(':')).then(|| (prefix.to_string(), name.to_string(), part))
}

pub fn queue_key(prefix: &str, name: &str, part: QueuePart) -> String {
    match part {
        QueuePart::Pending => format!("{prefix}queues:{name}"),
        QueuePart::Reserved => format!("{prefix}queues:{name}:reserved"),
        QueuePart::Delayed => format!("{prefix}queues:{name}:delayed"),
        QueuePart::Notify => format!("{prefix}queues:{name}:notify"),
    }
}

pub async fn laravel_queues(h: &RedisHandle, db: i64) -> Result<Vec<LaravelQueue>> {
    let mut found: BTreeMap<(String, String), ()> = BTreeMap::new();
    let mut cursor = 0u64;
    loop {
        let (next, keys) = scan_step(h, db, cursor, "*queues:*", None).await?;
        for k in keys {
            if let Some((prefix, name, _)) = parse_queue_key(&String::from_utf8_lossy(&k)) {
                found.insert((prefix, name), ());
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    let mut out = vec![];
    for ((prefix, name), _) in found {
        let mut pipe = redis::pipe();
        pipe.ignore_errors();
        pipe.cmd("LLEN").arg(queue_key(&prefix, &name, QueuePart::Pending));
        pipe.cmd("ZCARD").arg(queue_key(&prefix, &name, QueuePart::Reserved));
        pipe.cmd("ZCARD").arg(queue_key(&prefix, &name, QueuePart::Delayed));
        let mut c = h.conn(db).await?;
        let v: Vec<Value> = pipe.query_async(&mut c).await?;
        let n = |i: usize| if let Some(Value::Int(n)) = v.get(i) { *n } else { 0 };
        out.push(LaravelQueue { prefix, name, pending: n(0), reserved: n(1), delayed: n(2) });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueJob {
    pub payload: RBytes,
    pub job: String,
    pub uuid: Option<String>,
    pub attempts: Option<i64>,
    pub pushed_at: Option<f64>,
    /// Reserved: expiry; delayed: available at (unix seconds).
    pub score: Option<f64>,
    /// `data.command`: the serialized PHP job.
    pub command: Option<String>,
}

fn job_info(payload: Vec<u8>, score: Option<f64>) -> QueueJob {
    let v: serde_json::Value = serde_json::from_slice(&payload).unwrap_or(serde_json::Value::Null);
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    QueueJob {
        job: s("displayName").or_else(|| s("job")).unwrap_or_else(|| "?".into()),
        uuid: s("uuid").or_else(|| s("id")),
        attempts: v.get("attempts").and_then(|x| x.as_i64()),
        pushed_at: v.get("pushedAt").and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or(x.as_f64())),
        command: v.pointer("/data/command").and_then(|x| x.as_str()).map(String::from),
        payload: RBytes::from_bytes(payload),
        score,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuePage {
    pub total: i64,
    pub jobs: Vec<QueueJob>,
}

pub async fn queue_jobs(h: &RedisHandle, db: i64, prefix: &str, name: &str, part: QueuePart, offset: i64, count: i64) -> Result<QueuePage> {
    let key = queue_key(prefix, name, part);
    let count = count.clamp(1, 1000);
    Ok(match part {
        QueuePart::Pending | QueuePart::Notify => {
            let total: i64 = h.query(db, redis::cmd("LLEN").arg(&key)).await?;
            let items: Vec<Vec<u8>> = h.query(db, redis::cmd("LRANGE").arg(&key).arg(offset).arg(offset + count - 1)).await?;
            QueuePage { total, jobs: items.into_iter().map(|p| job_info(p, None)).collect() }
        }
        _ => {
            let total: i64 = h.query(db, redis::cmd("ZCARD").arg(&key)).await?;
            let items: Vec<(Vec<u8>, f64)> = h.query(db, redis::cmd("ZRANGE").arg(&key).arg(offset).arg(offset + count - 1).arg("WITHSCORES")).await?;
            QueuePage { total, jobs: items.into_iter().map(|(p, s)| job_info(p, Some(s))).collect() }
        }
    })
}

/// Removes one job (exact payload) from a queue part.
pub async fn queue_job_delete(h: &RedisHandle, db: i64, prefix: &str, name: &str, part: QueuePart, payload: &RBytes) -> Result<i64> {
    let key = queue_key(prefix, name, part);
    let p = payload.bytes()?;
    match part {
        QueuePart::Pending | QueuePart::Notify => h.query(db, redis::cmd("LREM").arg(&key).arg(1).arg(p)).await,
        _ => h.query(db, redis::cmd("ZREM").arg(&key).arg(p)).await,
    }
}

// ---------------------------------------------------------------- Pub/Sub

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PubMsg {
    pub channel: String,
    pub pattern: Option<String>,
    pub payload: RBytes,
    pub at_ms: i64,
}

const PUBSUB_MAX: Duration = Duration::from_secs(60 * 60);

/// Subscribes on a dedicated connection; batches messages (~150 ms, max 500 per batch).
pub async fn pubsub<F>(h: &RedisHandle, channels: &[String], patterns: &[String], cancel: CancellationToken, sink: F) -> Result<()>
where
    F: Fn(Vec<PubMsg>) -> bool,
{
    if channels.is_empty() && patterns.is_empty() {
        bail!("indica almeno un canale o un pattern");
    }
    let mut ps = tokio::time::timeout(Duration::from_secs(15), h.client().get_async_pubsub())
        .await
        .map_err(|_| anyhow!("timeout connessione pub/sub"))??;
    for c in channels {
        ps.subscribe(c).await?;
    }
    for p in patterns {
        ps.psubscribe(p).await?;
    }
    let mut stream = ps.into_on_message();
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    let deadline = tokio::time::sleep(PUBSUB_MAX);
    tokio::pin!(deadline);
    let mut buf: Vec<PubMsg> = vec![];
    loop {
        tokio::select! {
            m = stream.next() => match m {
                Some(m) => {
                    if buf.len() < 500 {
                        buf.push(PubMsg {
                            channel: m.get_channel_name().to_string(),
                            pattern: if m.from_pattern() { m.get_pattern::<String>().ok() } else { None },
                            payload: RBytes::from_bytes(m.get_payload_bytes().to_vec()),
                            at_ms: chrono::Utc::now().timestamp_millis(),
                        });
                    }
                }
                None => break,
            },
            _ = tick.tick() => {
                if !buf.is_empty() && !sink(std::mem::take(&mut buf)) {
                    break;
                }
            }
            _ = cancel.cancelled() => break,
            _ = &mut deadline => break,
        }
    }
    if !buf.is_empty() {
        sink(buf);
    }
    Ok(())
}

/// Active channels matching `pattern` with their subscriber count.
pub async fn pubsub_channels(h: &RedisHandle, pattern: &str) -> Result<Vec<(String, i64)>> {
    let db = h.default_db;
    let names: Vec<String> = h.query(db, redis::cmd("PUBSUB").arg("CHANNELS").arg(if pattern.is_empty() { "*" } else { pattern })).await?;
    if names.is_empty() {
        return Ok(vec![]);
    }
    let mut cmd = redis::cmd("PUBSUB");
    cmd.arg("NUMSUB");
    for n in names.iter().take(500) {
        cmd.arg(n);
    }
    let flat: Vec<Value> = h.query(db, &cmd).await?;
    let mut out = vec![];
    let mut it = flat.into_iter();
    while let (Some(n), Some(c)) = (it.next(), it.next()) {
        let name = match n {
            Value::BulkString(b) => String::from_utf8_lossy(&b).into_owned(),
            Value::SimpleString(s) => s,
            _ => continue,
        };
        let count = if let Value::Int(c) = c { c } else { 0 };
        out.push((name, count));
    }
    out.sort();
    Ok(out)
}

// ---------------------------------------------------------------- search inside a key

const SEARCH_CHUNK: i64 = 1000;
const SEARCH_MAX_BYTES: usize = 8 * 1024 * 1024;
const SEARCH_BUDGET: Duration = Duration::from_secs(20);

/// One element of a collection whose field or value contains the searched text.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyMatch {
    /// What edit/delete address: hash field, set/zset member, list element, stream id.
    pub el: RBytes,
    /// The value shown and searched (hash value; for streams the fields as JSON).
    pub value: RBytes,
    /// List index, zset score or stream id.
    pub extra: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeySearch {
    pub kind: String,
    pub matches: Vec<KeyMatch>,
    /// Elements examined.
    pub scanned: u64,
    /// false when the match limit, the size cap or the time budget stopped the scan.
    pub complete: bool,
}

/// Lowercases ASCII only: JSON keys and most values match case-insensitively, other
/// bytes (UTF-8 multi-byte, binary) must match exactly.
fn fold(b: &[u8], ci: bool) -> std::borrow::Cow<'_, [u8]> {
    if ci && b.iter().any(u8::is_ascii_uppercase) {
        std::borrow::Cow::Owned(b.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(b)
    }
}

fn contains(hay: &[u8], needle: &[u8], ci: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    let hay = fold(hay, ci);
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Scans a whole hash/set/zset/list/stream (in chunks, read-only) for elements whose
/// field/member/value contains `needle`. Strings are searched in the UI.
pub async fn search_in_key(h: &RedisHandle, db: i64, key: &RBytes, needle: &str, case_sensitive: bool, limit: usize) -> Result<KeySearch> {
    if needle.is_empty() {
        bail!("testo da cercare vuoto");
    }
    let k = key.bytes()?;
    let kind: String = h.query(db, redis::cmd("TYPE").arg(&k)).await?;
    let ci = !case_sensitive;
    let nd: Vec<u8> = if ci { needle.as_bytes().to_ascii_lowercase() } else { needle.as_bytes().to_vec() };
    let limit = limit.clamp(1, 5000);
    let started = std::time::Instant::now();
    let mut out = KeySearch { kind: kind.clone(), matches: Vec::new(), scanned: 0, complete: true };
    let mut bytes = 0usize;
    // Returns false when the search must stop.
    let mut push = |out: &mut KeySearch, el: Vec<u8>, value: Vec<u8>, extra: Option<String>| -> bool {
        bytes += el.len() + value.len();
        out.matches.push(KeyMatch { el: RBytes::from_bytes(el), value: RBytes::from_bytes(value), extra });
        out.matches.len() < limit && bytes < SEARCH_MAX_BYTES
    };
    let over_budget = || started.elapsed() > SEARCH_BUDGET;

    match kind.as_str() {
        "hash" | "set" => {
            let (cmd, step) = if kind == "hash" { ("HSCAN", 2) } else { ("SSCAN", 1) };
            let mut cur: u64 = 0;
            'scan: loop {
                let (next, items): (u64, Vec<Vec<u8>>) = h.query(db, redis::cmd(cmd).arg(&k).arg(cur).arg("COUNT").arg(SEARCH_CHUNK)).await?;
                let mut it = items.into_iter();
                while let Some(a) = it.next() {
                    let b = if step == 2 { it.next().unwrap_or_default() } else { Vec::new() };
                    out.scanned += 1;
                    if contains(&a, &nd, ci) || (step == 2 && contains(&b, &nd, ci)) {
                        let value = if step == 2 { b } else { a.clone() };
                        if !push(&mut out, a, value, None) {
                            out.complete = false;
                            break 'scan;
                        }
                    }
                }
                cur = next;
                if cur == 0 {
                    break;
                }
                if over_budget() {
                    out.complete = false;
                    break;
                }
            }
        }
        "list" | "zset" => {
            let mut start: i64 = 0;
            'range: loop {
                let stop = start + SEARCH_CHUNK - 1;
                let page: Vec<(Vec<u8>, Option<String>)> = if kind == "list" {
                    let v: Vec<Vec<u8>> = h.query(db, redis::cmd("LRANGE").arg(&k).arg(start).arg(stop)).await?;
                    v.into_iter().enumerate().map(|(i, x)| (x, Some((start + i as i64).to_string()))).collect()
                } else {
                    let v: Vec<(Vec<u8>, f64)> = h.query(db, redis::cmd("ZRANGE").arg(&k).arg(start).arg(stop).arg("WITHSCORES")).await?;
                    v.into_iter().map(|(m, s)| (m, Some(s.to_string()))).collect()
                };
                let n = page.len() as i64;
                for (x, extra) in page {
                    out.scanned += 1;
                    if contains(&x, &nd, ci) && !push(&mut out, x.clone(), x, extra) {
                        out.complete = false;
                        break 'range;
                    }
                }
                if n < SEARCH_CHUNK {
                    break;
                }
                start += SEARCH_CHUNK;
                if over_budget() {
                    out.complete = false;
                    break;
                }
            }
        }
        "stream" => {
            let mut from = "-".to_string();
            'stream: loop {
                let raw: Vec<(String, Vec<Vec<u8>>)> =
                    h.query(db, redis::cmd("XRANGE").arg(&k).arg(&from).arg("+").arg("COUNT").arg(SEARCH_CHUNK)).await?;
                let n = raw.len() as i64;
                let last = raw.last().map(|(id, _)| id.clone());
                for (id, fields) in raw {
                    out.scanned += 1;
                    if fields.iter().any(|f| contains(f, &nd, ci)) || contains(id.as_bytes(), &nd, ci) {
                        let mut obj = serde_json::Map::new();
                        let mut it = fields.into_iter();
                        while let (Some(f), Some(v)) = (it.next(), it.next()) {
                            obj.insert(RBytes::from_bytes(f).text, serde_json::Value::String(RBytes::from_bytes(v).text));
                        }
                        let value = serde_json::to_vec(&obj)?;
                        if !push(&mut out, id.clone().into_bytes(), value, Some(id)) {
                            out.complete = false;
                            break 'stream;
                        }
                    }
                }
                match last {
                    Some(id) if n == SEARCH_CHUNK => from = format!("({id}"),
                    _ => break,
                }
                if over_budget() {
                    out.complete = false;
                    break;
                }
            }
        }
        "none" => bail!("la chiave non esiste più"),
        other => bail!("ricerca non disponibile per il tipo «{other}»"),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes() {
        assert_eq!(key_prefix("laravel_cache:user:123", 3), "laravel_cache:user:*");
        assert_eq!(key_prefix("laravel_cache:user:123:profile", 3), "laravel_cache:user:*:…");
        assert_eq!(key_prefix("sess:3f2b9c1e-1111-2222-3333-444455556666", 3), "sess:*");
        assert_eq!(key_prefix("cache:9f86d081884c7d659a2feaa0c55ad015", 3), "cache:*");
        assert_eq!(key_prefix("sessions", 3), "sessions");
        assert_eq!(key_prefix("x:abc", 3), "x:abc");
    }

    #[test]
    fn queue_keys() {
        assert_eq!(parse_queue_key("laravel_database_queues:default"), Some(("laravel_database_".into(), "default".into(), QueuePart::Pending)));
        assert_eq!(parse_queue_key("queues:mqtt:reserved"), Some((String::new(), "mqtt".into(), QueuePart::Reserved)));
        assert_eq!(parse_queue_key("p_queues:x:delayed"), Some(("p_".into(), "x".into(), QueuePart::Delayed)));
        assert_eq!(parse_queue_key("queues:"), None);
        assert_eq!(parse_queue_key("queues:a:b:c"), None);
        assert_eq!(queue_key("p_", "x", QueuePart::Delayed), "p_queues:x:delayed");
    }

    #[test]
    fn search_match() {
        assert!(contains(b"{\"Name\":\"Mario\"}", b"mario", true));
        assert!(!contains(b"{\"Name\":\"Mario\"}", b"mario", false));
        assert!(contains(b"abc", b"", true));
        assert!(!contains(b"ab", b"abc", true));
        assert!(contains("città".as_bytes(), "città".as_bytes(), true));
    }

    #[test]
    fn pattern_guard() {
        assert!(check_pattern("*", false).is_err());
        assert!(check_pattern("", false).is_err());
        assert!(check_pattern("**", false).is_err());
        assert!(check_pattern("*", true).is_ok());
        assert!(check_pattern("laravel_cache:*", false).is_ok());
    }

    #[test]
    fn jsonl_roundtrip() {
        let rec = KRecord {
            key: RBytes::from_bytes(vec![b'k', 0xff]),
            ttl_ms: 5000,
            data: KValue::Zset(vec![(RBytes::text("m"), 1.5)]),
        };
        let line = serde_json::to_string(&rec).unwrap();
        assert!(line.contains(r#""data":{"type":"zset","value":[[{"text":"m"},1.5]]}"#), "{line}");
        assert_eq!(serde_json::from_str::<KRecord>(&line).unwrap(), rec);
        let s = KRecord { key: RBytes::text("s"), ttl_ms: -1, data: KValue::Stream(vec![("1-0".into(), vec![(RBytes::text("a"), RBytes::text("b"))])]) };
        assert_eq!(serde_json::from_str::<KRecord>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn laravel_payload() {
        let j = job_info(br#"{"uuid":"u1","displayName":"App\\Jobs\\Sync","attempts":2,"pushedAt":"1730838000.12","data":{"command":"O:4:\"Sync\":0:{}"}}"#.to_vec(), Some(5.0));
        assert_eq!((j.job.as_str(), j.attempts, j.uuid.as_deref()), ("App\\Jobs\\Sync", Some(2), Some("u1")));
        assert_eq!(j.pushed_at, Some(1730838000.12));
        assert_eq!(j.command.as_deref(), Some("O:4:\"Sync\":0:{}"));
    }
}
