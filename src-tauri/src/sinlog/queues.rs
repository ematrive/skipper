//! Laravel queues stored in the database: `jobs` and `failed_jobs`.
use anyhow::{bail, Result};
use serde::Serialize;
use sqlx::{AssertSqlSafe, Connection};

use crate::drivers::sql::{quote_lit, ResultSet};
use crate::drivers::{DbHandle, OpenConnection};
use crate::model::DbKind;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSummary {
    pub queues: ResultSet,
    pub failed_total: i64,
    pub failed_24h: i64,
    /// failed jobs grouped by job class.
    pub failed_by_class: ResultSet,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedJob {
    pub id: String,
    pub uuid: Option<String>,
    pub connection: String,
    pub queue: String,
    pub job: String,
    pub failed_at: String,
    pub exception_head: String,
    pub exception: String,
    pub payload: String,
    /// Retry by re-inserting into `jobs` is possible (database queue driver only).
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedPage {
    pub total: i64,
    pub jobs: Vec<FailedJob>,
}

/// SQL expression extracting the job class from the JSON payload.
fn class_expr(kind: DbKind) -> &'static str {
    match kind {
        DbKind::Mysql => "JSON_UNQUOTE(JSON_EXTRACT(payload, '$.displayName'))",
        DbKind::Postgres => "(payload::json->>'displayName')",
        _ => "json_extract(payload, '$.displayName')",
    }
}

fn since_24h(kind: DbKind) -> &'static str {
    match kind {
        DbKind::Mysql => "failed_at >= NOW() - INTERVAL 1 DAY",
        DbKind::Postgres => "failed_at >= now() - interval '1 day'",
        _ => "failed_at >= datetime('now', '-1 day')",
    }
}

fn int(rs: &ResultSet) -> i64 {
    rs.rows.first().and_then(|r| r.first()).cloned().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Job class from a Laravel payload ("displayName", else "job").
pub fn job_class(payload: &str) -> String {
    serde_json::from_str::<serde_json::Value>(payload)
        .ok()
        .and_then(|v| v.get("displayName").or_else(|| v.get("job")).and_then(|d| d.as_str()).map(String::from))
        .unwrap_or_else(|| "?".into())
}

impl OpenConnection {
    fn qtable(&self, schema: &str, t: &str) -> String {
        self.table_ref(schema, t)
    }

    pub async fn queue_summary(&self, schema: &str) -> Result<QueueSummary> {
        let k = self.config.kind;
        let jobs = self.qtable(schema, "jobs");
        let failed = self.qtable(schema, "failed_jobs");
        let queues = self
            .fetch(
                format!(
                    "SELECT queue, COUNT(*) AS totale, SUM(CASE WHEN reserved_at IS NOT NULL THEN 1 ELSE 0 END) AS in_esecuzione, \
                     MIN(created_at) AS piu_vecchio, MAX(attempts) AS tentativi_max FROM {jobs} GROUP BY queue ORDER BY queue"
                ),
                1000,
            )
            .await
            .unwrap_or_default();
        let failed_total = int(&self.fetch(format!("SELECT COUNT(*) FROM {failed}"), 1).await?);
        let failed_24h = int(&self.fetch(format!("SELECT COUNT(*) FROM {failed} WHERE {}", since_24h(k)), 1).await?);
        let failed_by_class = self
            .fetch(
                format!(
                    "SELECT {c} AS job, COUNT(*) AS falliti, MAX(failed_at) AS ultimo FROM {failed} GROUP BY {c} ORDER BY COUNT(*) DESC",
                    c = class_expr(k)
                ),
                500,
            )
            .await?;
        Ok(QueueSummary { queues, failed_total, failed_24h, failed_by_class })
    }

    pub async fn failed_jobs(&self, schema: &str, class: Option<&str>, limit: usize, offset: usize) -> Result<FailedPage> {
        let k = self.config.kind;
        let failed = self.qtable(schema, "failed_jobs");
        let filter = match class.filter(|c| !c.is_empty()) {
            Some(c) => format!(" WHERE {} = {}", class_expr(k), quote_lit(k, c)),
            None => String::new(),
        };
        let total = int(&self.fetch(format!("SELECT COUNT(*) FROM {failed}{filter}"), 1).await?);
        let rs = self
            .fetch(format!("SELECT * FROM {failed}{filter} ORDER BY id DESC LIMIT {} OFFSET {}", limit.clamp(1, 1000), offset), 1000)
            .await?;
        let jobs = rs
            .maps()
            .into_iter()
            .map(|m| {
                let g = |k: &str| m.get(k).cloned().flatten().unwrap_or_default();
                let exception = g("exception");
                let payload = g("payload");
                let connection = g("connection");
                FailedJob {
                    id: g("id"),
                    uuid: m.get("uuid").cloned().flatten(),
                    retryable: connection == "database",
                    connection,
                    queue: g("queue"),
                    job: job_class(&payload),
                    failed_at: g("failed_at"),
                    exception_head: exception.lines().next().unwrap_or_default().chars().take(300).collect(),
                    exception,
                    payload,
                }
            })
            .collect();
        Ok(FailedPage { total, jobs })
    }

    /// Like `php artisan queue:retry` for the database driver: moves the payload back to
    /// `jobs` (attempts reset) and deletes the failed row, in one transaction.
    pub async fn retry_failed(&self, schema: &str, ids: &[i64]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let k = self.config.kind;
        let failed = self.qtable(schema, "failed_jobs");
        let jobs = self.qtable(schema, "jobs");
        let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let rs = self.fetch(format!("SELECT id, connection, queue, payload FROM {failed} WHERE id IN ({list})"), ids.len()).await?;
        let rows = rs.maps();
        if let Some(r) = rows.iter().find(|r| r.get("connection").cloned().flatten().as_deref() != Some("database")) {
            bail!(
                "il job {} usa la coda «{}»: si può riprovare solo con php artisan queue:retry",
                r.get("id").cloned().flatten().unwrap_or_default(),
                r.get("connection").cloned().flatten().unwrap_or_default()
            );
        }
        let now = chrono::Utc::now().timestamp();
        let mut stmts: Vec<(String, Vec<String>)> = vec![];
        for r in &rows {
            let g = |x: &str| r.get(x).cloned().flatten().unwrap_or_default();
            let mut payload: serde_json::Value = serde_json::from_str(&g("payload")).unwrap_or(serde_json::Value::Null);
            let payload = match payload.as_object_mut() {
                Some(o) => {
                    if o.contains_key("attempts") {
                        o.insert("attempts".into(), 0.into());
                    }
                    serde_json::to_string(&payload)?
                }
                None => g("payload"),
            };
            let (p1, p2) = if k == DbKind::Postgres { ("$1", "$2") } else { ("?", "?") };
            stmts.push((
                format!("INSERT INTO {jobs} (queue, payload, attempts, reserved_at, available_at, created_at) VALUES ({p1}, {p2}, 0, NULL, {now}, {now})"),
                vec![g("queue"), payload],
            ));
            stmts.push((format!("DELETE FROM {failed} WHERE id = {}", g("id").parse::<i64>()?), vec![]));
        }
        macro_rules! run {
            ($pool:expr) => {{
                let mut c = $pool.acquire().await?;
                let mut tx = c.begin().await?;
                for (sql, params) in &stmts {
                    let mut q = sqlx::query(AssertSqlSafe(sql.clone()));
                    for p in params {
                        q = q.bind(p.clone());
                    }
                    q.execute(&mut *tx).await?;
                }
                tx.commit().await?;
            }};
        }
        match &self.handle {
            DbHandle::Mysql(p) => run!(p),
            DbHandle::Postgres(p) => run!(p),
            DbHandle::Sqlite(p) => run!(p),
            DbHandle::Redis(_) | DbHandle::Mssql(_) | DbHandle::Oracle(_) | DbHandle::Mqtt(_) | DbHandle::Influx(_) | DbHandle::Desktop(_) | DbHandle::NodeRed(_) => bail!("code Laravel non disponibili per questo tipo di DB"),
        }
        Ok(rows.len())
    }

    pub async fn forget_failed(&self, schema: &str, ids: &[i64]) -> Result<u64> {
        if ids.is_empty() {
            return Ok(0);
        }
        let failed = self.qtable(schema, "failed_jobs");
        let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        Ok(self.fetch(format!("DELETE FROM {failed} WHERE id IN ({list})"), 1).await?.rows_affected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_from_payload() {
        assert_eq!(job_class(r#"{"displayName":"App\\Jobs\\Sync","job":"x"}"#), "App\\Jobs\\Sync");
        assert_eq!(job_class(r#"{"job":"Illuminate\\Queue\\CallQueuedHandler@call"}"#), "Illuminate\\Queue\\CallQueuedHandler@call");
        assert_eq!(job_class("nope"), "?");
    }
}
