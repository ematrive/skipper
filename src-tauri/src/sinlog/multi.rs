//! Cross-customer tools: the same read-only query on many connections, replica status,
//! dashboard health checks.
use std::sync::Arc;
use std::time::Instant;

use anyhow::{bail, Result};
use serde::Serialize;

use crate::drivers::sql::{ColumnMeta, ResultSet};
use crate::drivers::{DbHandle, OpenConnection};
use crate::model::DbKind;
use crate::ssh::SshPool;

/// Statements that can start a read-only query.
pub fn is_read_only(sql: &str) -> bool {
    let s = sql.trim().trim_end_matches(';').trim();
    if s.contains(';') {
        return false;
    }
    let first = s.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
    matches!(first.as_str(), "SELECT" | "SHOW" | "EXPLAIN" | "WITH" | "DESCRIBE" | "DESC" | "VALUES" | "TABLE")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerConnection {
    pub id: String,
    pub name: String,
    pub rows: usize,
    pub elapsed_ms: u128,
    pub error: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiResult {
    /// First column is "cliente".
    pub result: ResultSet,
    pub per_connection: Vec<PerConnection>,
}

/// Runs `sql` in a READ ONLY transaction on a throwaway session (writes are refused by
/// the server, not just by our keyword check).
pub async fn read_only_query(open: &OpenConnection, sql: &str, limit: usize) -> Result<ResultSet> {
    if !is_read_only(sql) {
        bail!("sono ammesse solo singole query di lettura (SELECT, SHOW, EXPLAIN, WITH)");
    }
    let sid = format!("multi-{}", uuid::Uuid::new_v4());
    let (begin, end) = match open.config.kind {
        DbKind::Mysql => ("START TRANSACTION READ ONLY", "ROLLBACK"),
        DbKind::Postgres => ("BEGIN READ ONLY", "ROLLBACK"),
        DbKind::Sqlite => ("PRAGMA query_only = ON", "PRAGMA query_only = OFF"),
        DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed | DbKind::Mssql | DbKind::Oracle => bail!("query su più clienti non disponibile per questo tipo di DB"),
    };
    let run = async {
        let b = open.run_query(&sid, None, begin.into(), 1, &sid).await?;
        if let Some(e) = b.error {
            bail!(e);
        }
        let out = open.run_query(&sid, None, sql.to_string(), limit, &sid).await?;
        let _ = open.run_query(&sid, None, end.into(), 1, &sid).await;
        if let Some(e) = out.error {
            bail!(e);
        }
        Ok(out.results.into_iter().rev().find(|r| !r.columns.is_empty()).unwrap_or_default())
    };
    let r = run.await;
    open.close_session(&sid).await;
    r
}

/// Merges per-connection results by column name, prefixing a "cliente" column.
pub fn merge(parts: Vec<(String, ResultSet)>) -> ResultSet {
    let mut cols: Vec<ColumnMeta> = vec![ColumnMeta { name: "cliente".into(), type_name: "TEXT".into() }];
    for (_, rs) in &parts {
        for c in &rs.columns {
            if !cols.iter().any(|x| x.name == c.name) {
                cols.push(c.clone());
            }
        }
    }
    let mut out = ResultSet { columns: cols, ..Default::default() };
    for (name, rs) in parts {
        let idx: Vec<Option<usize>> = out.columns[1..].iter().map(|c| rs.columns.iter().position(|x| x.name == c.name)).collect();
        out.truncated |= rs.truncated;
        for row in rs.rows {
            let mut r = vec![Some(name.clone())];
            r.extend(idx.iter().map(|i| i.and_then(|i| row.get(i).cloned().flatten())));
            out.rows.push(r);
        }
    }
    out
}

pub async fn multi_query(conns: Vec<Arc<OpenConnection>>, sql: &str, limit: usize) -> MultiResult {
    use futures::StreamExt;
    let results: Vec<(Arc<OpenConnection>, u128, Result<ResultSet>)> = futures::stream::iter(conns)
        .map(|c| async move {
            let t = Instant::now();
            let r = read_only_query(&c, sql, limit).await;
            (c, t.elapsed().as_millis(), r)
        })
        .buffered(4)
        .collect()
        .await;
    let mut per = vec![];
    let mut parts = vec![];
    for (c, ms, r) in results {
        let name = c.config.label();
        match r {
            Ok(rs) => {
                per.push(PerConnection { id: c.config.id.clone(), name: name.clone(), rows: rs.rows.len(), elapsed_ms: ms, error: None, truncated: rs.truncated });
                parts.push((name, rs));
            }
            Err(e) => per.push(PerConnection { id: c.config.id.clone(), name, rows: 0, elapsed_ms: ms, error: Some(format!("{e:#}")), truncated: false }),
        }
    }
    MultiResult { result: merge(parts), per_connection: per }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaChannel {
    pub channel: String,
    pub source: String,
    pub io_running: String,
    pub sql_running: String,
    pub seconds_behind: Option<i64>,
    pub last_error: String,
}

pub fn parse_replica(rs: &ResultSet) -> Vec<ReplicaChannel> {
    rs.maps()
        .into_iter()
        .map(|m| {
            let g = |keys: &[&str]| keys.iter().find_map(|k| m.get(*k).cloned().flatten()).unwrap_or_default();
            let errors: Vec<String> = [g(&["last_io_error"]), g(&["last_sql_error"])].into_iter().filter(|e| !e.is_empty()).collect();
            ReplicaChannel {
                channel: g(&["channel_name"]),
                source: format!("{}:{}", g(&["source_host", "master_host"]), g(&["source_port", "master_port"])),
                io_running: g(&["replica_io_running", "slave_io_running"]),
                sql_running: g(&["replica_sql_running", "slave_sql_running"]),
                seconds_behind: g(&["seconds_behind_source", "seconds_behind_master"]).parse().ok(),
                last_error: errors.join(" | "),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaStatus {
    pub channels: Vec<ReplicaChannel>,
    pub raw: ResultSet,
}

pub async fn replica_status(open: &OpenConnection) -> Result<ReplicaStatus> {
    if open.config.kind != DbKind::Mysql {
        bail!("stato replica disponibile solo per MySQL");
    }
    let raw = match open.fetch("SHOW REPLICA STATUS".into(), 100).await {
        Ok(r) => r,
        // MySQL < 8.0.22 only knows the old syntax; any other error is the real one.
        Err(e) if format!("{e}").contains("1064") => open.fetch("SHOW SLAVE STATUS".into(), 100).await?,
        Err(e) if format!("{e}").contains("1227") => {
            bail!("l'utente non ha il privilegio REPLICATION CLIENT (o REPLICATION SLAVE ADMIN) per leggere lo stato della replica")
        }
        Err(e) => return Err(e),
    };
    Ok(ReplicaStatus { channels: parse_replica(&raw), raw })
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HostHealth {
    pub disk_max_percent: u32,
    pub load_per_cpu: f64,
    pub mem_available_percent: u32,
    pub failed_units: Vec<String>,
    /// HTTPS certificate expiring first.
    pub cert: Option<super::host::Cert>,
    /// Containers by state and their problems, when Docker is installed.
    pub docker: Option<super::docker::DockerSummary>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DashboardCheck {
    pub ok: bool,
    pub latency_ms: u128,
    pub version: String,
    pub error: Option<String>,
    pub jobs_pending: Option<i64>,
    pub failed_total: Option<i64>,
    pub failed_24h: Option<i64>,
    pub host: Option<HostHealth>,
    pub host_error: Option<String>,
    pub replica: Option<Vec<ReplicaChannel>>,
    pub redis: Option<RedisHealth>,
    /// Filled by `health::finish`.
    pub level: super::health::Level,
    pub notes: Vec<String>,
    pub error_kind: Option<super::health::ErrorKind>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RedisHealth {
    pub used_memory: u64,
    pub maxmemory: u64,
    pub evicted_keys: u64,
    pub connected_clients: u64,
    pub rejected_connections: u64,
    /// Pending Laravel jobs (LLEN of every queue), when found.
    pub queue_pending: Option<i64>,
}

async fn redis_health(r: &crate::drivers::kv::RedisHandle) -> anyhow::Result<RedisHealth> {
    let info = r.info().await?;
    let get = |k: &str| {
        info.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}:")))
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    let queues = tokio::time::timeout(std::time::Duration::from_secs(5), crate::drivers::kv_tools::laravel_queues(r, r.default_db)).await;
    Ok(RedisHealth {
        used_memory: get("used_memory"),
        maxmemory: get("maxmemory"),
        evicted_keys: get("evicted_keys"),
        connected_clients: get("connected_clients"),
        rejected_connections: get("rejected_connections"),
        queue_pending: match queues {
            Ok(Ok(q)) if !q.is_empty() => Some(q.iter().map(|q| q.pending).sum()),
            _ => None,
        },
    })
}

/// Health of one connection (the caller opens it and measures the latency), with level and notes.
/// `with_host` adds the SSH host (disk, load, services): the monitor checks hosts once per server instead.
pub async fn dashboard_check(pool: &SshPool, open: &OpenConnection, latency_ms: u128, with_host: bool) -> DashboardCheck {
    super::health::finish(check_inner(pool, open, latency_ms, with_host).await)
}

/// Disk, load, memory, failed units and the first expiring certificate of a host overview.
pub fn host_health(o: &super::host::ServerOverview) -> HostHealth {
    HostHealth {
        disk_max_percent: o.max_disk_percent(),
        load_per_cpu: o.load[0] / o.cpus.max(1) as f64,
        mem_available_percent: (o.mem_available * 100).checked_div(o.mem_total).map_or(100, |v| v as u32),
        failed_units: o.failed_units(),
        cert: o.certs.first().cloned(),
        docker: o.docker.clone(),
    }
}

/// Health of an SSH host alone (one per server in the monitor): reachable over SSH, then the host metrics.
pub async fn host_check(pool: &SshPool, target: &crate::ssh::SshTarget) -> DashboardCheck {
    let t = Instant::now();
    let d = match super::host::overview(pool, target).await {
        Ok(o) => DashboardCheck { ok: true, latency_ms: t.elapsed().as_millis(), version: o.os.clone(), host: Some(host_health(&o)), ..Default::default() },
        Err(e) => DashboardCheck { ok: false, latency_ms: t.elapsed().as_millis(), error: Some(format!("{e:#}")), ..Default::default() },
    };
    super::health::finish(d)
}

async fn check_inner(pool: &SshPool, open: &OpenConnection, latency_ms: u128, with_host: bool) -> DashboardCheck {
    let mut d = DashboardCheck { ok: true, latency_ms, version: open.server_version.clone(), ..Default::default() };
    let kind = open.config.kind;
    if let DbHandle::Redis(r) = &open.handle {
        if let Err(e) = r.query::<String>(r.default_db, &redis::cmd("PING")).await {
            d.ok = false;
            d.error = Some(format!("{e:#}"));
            return d;
        }
        match redis_health(r).await {
            Ok(h) => d.redis = Some(h),
            Err(e) => d.host_error = Some(format!("redis: {e:#}")),
        }
    } else if let DbHandle::NodeRed(h) = &open.handle {
        // Node-RED answers its Admin API (with the token, if it asks for the login).
        let t = Instant::now();
        if let Err(e) = h.ping().await {
            d.ok = false;
            d.error = Some(format!("{e:#}"));
            return d;
        }
        d.latency_ms = d.latency_ms.max(t.elapsed().as_millis());
    } else {
        let t = Instant::now();
        let ping = if kind == DbKind::Oracle { "SELECT 1 FROM dual" } else { "SELECT 1" };
        if let Err(e) = open.fetch(ping.into(), 1).await {
            d.ok = false;
            d.error = Some(format!("{e:#}"));
            return d;
        }
        d.latency_ms = d.latency_ms.max(t.elapsed().as_millis());
    }
    if matches!(kind, DbKind::Mysql | DbKind::Postgres) {
        // SinLog v6 on PostgreSQL keeps its tables in `public` (the database is not a schema there).
        let schema = if kind == DbKind::Postgres { "public".to_string() } else { open.config.database.clone().unwrap_or_default() };
        if !schema.is_empty()
            && let Ok(s) = open.queue_summary(&schema).await
        {
            d.failed_total = Some(s.failed_total);
            d.failed_24h = Some(s.failed_24h);
            let pending: i64 = s.queues.rows.iter().filter_map(|r| r.get(1).cloned().flatten()?.parse::<i64>().ok()).sum();
            d.jobs_pending = Some(pending);
        }
        if open.config.tags.iter().any(|t| t.eq_ignore_ascii_case("replica"))
            && kind == DbKind::Mysql
        {
            match replica_status(open).await {
                Ok(r) => d.replica = Some(r.channels),
                Err(e) => d.host_error = Some(format!("replica: {e:#}")),
            }
        }
    }
    if let Some(t) = open.ssh.as_ref().filter(|_| with_host) {
        match super::host::overview(pool, t).await {
            Ok(o) => d.host = Some(host_health(&o)),
            Err(e) => d.host_error = Some(format!("{e:#}")),
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_check() {
        assert!(is_read_only("select * from jobs;"));
        assert!(is_read_only("  WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!is_read_only("DELETE FROM jobs"));
        assert!(!is_read_only("SELECT 1; DROP TABLE jobs"));
    }

    #[test]
    fn merge_by_name() {
        let rs = |cols: &[&str], rows: Vec<Vec<&str>>| ResultSet {
            columns: cols.iter().map(|c| ColumnMeta { name: c.to_string(), type_name: "TEXT".into() }).collect(),
            rows: rows.into_iter().map(|r| r.into_iter().map(|v| Some(v.to_string())).collect()).collect(),
            ..Default::default()
        };
        let m = merge(vec![("a".into(), rs(&["x", "y"], vec![vec!["1", "2"]])), ("b".into(), rs(&["y", "z"], vec![vec!["3", "4"]]))]);
        let names: Vec<_> = m.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["cliente", "x", "y", "z"]);
        assert_eq!(m.rows[1], vec![Some("b".into()), None, Some("3".into()), Some("4".into())]);
    }

    #[test]
    fn replica_parsing() {
        let rs = ResultSet {
            columns: ["Channel_Name", "Source_Host", "Source_Port", "Replica_IO_Running", "Replica_SQL_Running", "Seconds_Behind_Source", "Last_IO_Error", "Last_SQL_Error"]
                .iter()
                .map(|c| ColumnMeta { name: c.to_string(), type_name: "TEXT".into() })
                .collect(),
            rows: vec![vec![Some("".into()), Some("10.0.0.5".into()), Some("3306".into()), Some("Yes".into()), Some("No".into()), None, Some("".into()), Some("Duplicate entry".into())]],
            ..Default::default()
        };
        let r = parse_replica(&rs);
        assert_eq!(r[0].source, "10.0.0.5:3306");
        assert_eq!((r[0].io_running.as_str(), r[0].sql_running.as_str()), ("Yes", "No"));
        assert_eq!(r[0].seconds_behind, None);
        assert_eq!(r[0].last_error, "Duplicate entry");
    }
}
