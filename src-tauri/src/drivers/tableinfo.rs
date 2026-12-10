//! «Info» tab of a table: size, dates, auto-increment headroom, indexes and their use,
//! activity since the server started, most recent rows. Every section is best effort:
//! a missing privilege (performance_schema, mysql.*) becomes a note, never an error.
use std::collections::HashMap;

use anyhow::{bail, Result};
use serde::Serialize;

use super::sql::{quote_ident as qi, quote_lit as ql, Cell};
use super::OpenConnection;
use crate::model::DbKind;

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct General {
    pub engine: Option<String>,
    pub collation: Option<String>,
    pub row_format: Option<String>,
    pub comment: Option<String>,
    pub partitioned: bool,
    pub created: Option<String>,
    pub updated: Option<String>,
    pub analyzed: Option<String>,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Size {
    pub rows_estimate: Option<u64>,
    pub data: Option<u64>,
    pub index: Option<u64>,
    /// Postgres: TOAST (large values stored apart).
    pub toast: Option<u64>,
    /// MySQL: allocated but unused (DATA_FREE).
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub avg_row: Option<u64>,
}

/// Values as text: an unsigned BIGINT does not fit a JavaScript number.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoIncrement {
    pub column: String,
    pub data_type: String,
    /// Next value (MySQL) / last value used (Postgres).
    pub current: String,
    pub max: String,
    pub pct: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStat {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
    pub size: Option<u64>,
    pub cardinality: Option<u64>,
    /// Uses since the server started (None: statistics not available).
    pub uses: Option<u64>,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub reads: Option<u64>,
    pub inserts: Option<u64>,
    pub updates: Option<u64>,
    pub deletes: Option<u64>,
    /// MySQL: rows read without an index (full scans).
    pub full_scan_reads: Option<u64>,
    pub seq_scans: Option<u64>,
    pub idx_scans: Option<u64>,
    pub live_rows: Option<u64>,
    pub dead_rows: Option<u64>,
    pub last_vacuum: Option<String>,
    pub last_autovacuum: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentValue {
    pub column: String,
    /// MAX(column), as a date for epoch integers.
    pub value: Option<String>,
    /// Integer column holding a Unix timestamp.
    pub epoch: bool,
    pub indexed: bool,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub max_key: Option<RecentValue>,
    pub dates: Vec<RecentValue>,
    /// Date columns not read because the table is big and they are not indexed.
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableStats {
    pub general: Option<General>,
    pub size: Option<Size>,
    pub auto_increment: Option<AutoIncrement>,
    pub indexes: Option<Vec<IndexStat>>,
    pub activity: Option<Activity>,
    pub recent: Option<Recent>,
    pub uptime_secs: Option<u64>,
    pub notes: Vec<String>,
}

/// Largest value of an integer column type ("int unsigned", "bigint(20)", "integer"…).
pub fn int_type_max(t: &str) -> Option<u128> {
    let t = t.to_lowercase();
    let unsigned = t.contains("unsigned");
    let base = t.split(['(', ' ']).next().unwrap_or("");
    let bits = match base {
        "tinyint" => 8,
        "smallint" | "int2" | "smallserial" => 16,
        "mediumint" => 24,
        "int" | "integer" | "int4" | "serial" => 32,
        "bigint" | "int8" | "bigserial" => 64,
        _ => return None,
    };
    Some(if unsigned { (1u128 << bits) - 1 } else { (1u128 << (bits - 1)) - 1 })
}

pub fn pct(current: u128, max: u128) -> f64 {
    if max == 0 {
        return 0.0;
    }
    (current as f64 / max as f64 * 10000.0).round() / 100.0
}

const DATE_COLUMNS: [&str; 6] = ["created_at", "updated_at", "data_creazione", "data_modifica", "createdat", "updatedat"];

type Row = HashMap<String, Cell>;

fn g(m: &Row, k: &str) -> Option<String> {
    m.get(k).cloned().flatten()
}
fn n(m: &Row, k: &str) -> Option<u64> {
    g(m, k).and_then(|v| v.split('.').next().and_then(|x| x.parse().ok()))
}

impl OpenConnection {
    async fn rows(&self, sql: String) -> Result<Vec<Row>> {
        Ok(self.fetch(sql, 10_000).await?.maps())
    }

    /// MySQL 8 caches information_schema.TABLES statistics for up to 24 hours: read them fresh
    /// where the server allows it (MariaDB / 5.7 do not know the variable).
    async fn fresh(&self, sql: String) -> Result<Vec<Row>> {
        if self.config.kind == DbKind::Mysql
            && let Ok(r) = self.rows(format!("SET SESSION information_schema_stats_expiry = 0; {sql}")).await
        {
            return Ok(r);
        }
        self.rows(sql).await
    }

    /// `small_bytes`: below this size slow statistics (MAX on unindexed columns) are computed
    /// anyway; `force` computes them in any case.
    pub async fn table_stats(&self, schema: &str, table: &str, small_bytes: u64, force: bool) -> Result<TableStats> {
        let mut out = TableStats::default();
        let cols = self.columns(schema, table).await?;
        match self.config.kind {
            DbKind::Mysql => self.mysql_stats(schema, table, &mut out).await,
            DbKind::Postgres => self.pg_stats(schema, table, &mut out).await,
            DbKind::Sqlite => self.sqlite_stats(table, &mut out).await,
            DbKind::Mssql => self.mssql_stats(schema, table, &mut out).await,
            DbKind::Oracle => self.oracle_stats(schema, table, &mut out).await,
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        }
        // SQLite: an INTEGER PRIMARY KEY is the rowid, not listed among the indexes.
        if let Some(ix) = out.indexes.as_mut()
            && !ix.iter().any(|i| i.primary)
        {
            let pk: Vec<String> = cols.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
            if !pk.is_empty() {
                ix.insert(0, IndexStat { name: "PRIMARY KEY (rowid)".into(), columns: pk, unique: true, primary: true, size: None, cardinality: None, uses: None });
            }
        }
        // Auto-increment headroom.
        if let Err(e) = self.auto_increment(schema, table, &cols, &mut out).await {
            out.notes.push(format!("auto-increment non disponibile: {e:#}"));
        }
        // Most recent rows.
        let small = out.size.as_ref().and_then(|s| s.total).is_some_and(|t| t <= small_bytes) || self.config.kind == DbKind::Sqlite;
        match self.recent(schema, table, &cols, &out, small || force).await {
            Ok(r) => out.recent = Some(r),
            Err(e) => out.notes.push(format!("dati recenti non disponibili: {e:#}")),
        }
        Ok(out)
    }

    async fn mysql_stats(&self, schema: &str, table: &str, out: &mut TableStats) {
        let (s, t) = (ql(DbKind::Mysql, schema), ql(DbKind::Mysql, table));
        match self
            .fresh(format!(
                "SELECT ENGINE AS engine, TABLE_COLLATION AS coll, ROW_FORMAT AS rf, TABLE_COMMENT AS cmt, CREATE_OPTIONS AS opts, \
                 CREATE_TIME AS created, UPDATE_TIME AS updated, TABLE_ROWS AS rows_, DATA_LENGTH AS data, INDEX_LENGTH AS idx, \
                 DATA_FREE AS free, AVG_ROW_LENGTH AS avg FROM information_schema.TABLES WHERE TABLE_SCHEMA = {s} AND TABLE_NAME = {t}"
            ))
            .await
        {
            Ok(r) if !r.is_empty() => {
                let m = &r[0];
                out.general = Some(General {
                    engine: g(m, "engine"),
                    collation: g(m, "coll"),
                    row_format: g(m, "rf"),
                    comment: g(m, "cmt").filter(|c| !c.is_empty()),
                    partitioned: g(m, "opts").is_some_and(|o| o.contains("partitioned")),
                    created: g(m, "created"),
                    updated: g(m, "updated"),
                    analyzed: None,
                });
                let (data, idx) = (n(m, "data"), n(m, "idx"));
                out.size = Some(Size {
                    rows_estimate: n(m, "rows_"),
                    data,
                    index: idx,
                    toast: None,
                    free: n(m, "free"),
                    total: Some(data.unwrap_or(0) + idx.unwrap_or(0)),
                    avg_row: n(m, "avg"),
                });
            }
            Ok(_) => out.notes.push("tabella non trovata in information_schema".into()),
            Err(e) => out.notes.push(format!("dimensioni non disponibili: {e:#}")),
        }
        match self.rows(format!("SELECT last_update AS t FROM mysql.innodb_table_stats WHERE database_name = {s} AND table_name = {t}")).await {
            Ok(r) => {
                if let Some(info) = out.general.as_mut() {
                    info.analyzed = r.first().and_then(|m| g(m, "t"));
                }
            }
            Err(_) => out.notes.push("ultima analisi e dimensione degli indici: servono i permessi di lettura su mysql.innodb_*_stats".into()),
        }
        // Indexes: columns and cardinality, size, uses.
        let mut indexes: Vec<IndexStat> = match self
            .fresh(format!(
                "SELECT INDEX_NAME AS name, MIN(NON_UNIQUE) AS nu, GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX) AS cols, MAX(CARDINALITY) AS card \
                 FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = {s} AND TABLE_NAME = {t} GROUP BY INDEX_NAME ORDER BY INDEX_NAME = 'PRIMARY' DESC, INDEX_NAME"
            ))
            .await
        {
            Ok(r) => r
                .iter()
                .map(|m| {
                    let name = g(m, "name").unwrap_or_default();
                    IndexStat {
                        primary: name == "PRIMARY",
                        unique: g(m, "nu").as_deref() == Some("0"),
                        columns: g(m, "cols").unwrap_or_default().split(',').map(String::from).collect(),
                        cardinality: n(m, "card"),
                        size: None,
                        uses: None,
                        name,
                    }
                })
                .collect(),
            Err(e) => {
                out.notes.push(format!("indici non disponibili: {e:#}"));
                vec![]
            }
        };
        if let Ok(r) = self
            .rows(format!(
                "SELECT index_name AS name, stat_value * @@innodb_page_size AS size FROM mysql.innodb_index_stats \
                 WHERE database_name = {s} AND table_name = {t} AND stat_name = 'size'"
            ))
            .await
        {
            for m in r {
                if let Some(i) = indexes.iter_mut().find(|i| Some(&i.name) == g(&m, "name").as_ref()) {
                    i.size = n(&m, "size");
                }
            }
        }
        // performance_schema: uses per index (NULL index = full scans) and I/O per table.
        match self
            .rows(format!(
                "SELECT INDEX_NAME AS name, COUNT_STAR AS uses, COUNT_FETCH AS fetches FROM performance_schema.table_io_waits_summary_by_index_usage \
                 WHERE OBJECT_SCHEMA = {s} AND OBJECT_NAME = {t}"
            ))
            .await
        {
            Ok(r) if !r.is_empty() => {
                let mut act = Activity::default();
                for m in &r {
                    match g(m, "name") {
                        Some(name) => {
                            if let Some(i) = indexes.iter_mut().find(|i| i.name == name) {
                                i.uses = n(m, "uses");
                            }
                        }
                        None => act.full_scan_reads = n(m, "fetches"),
                    }
                }
                if let Ok(t2) = self
                    .rows(format!(
                        "SELECT COUNT_FETCH AS r, COUNT_INSERT AS i, COUNT_UPDATE AS u, COUNT_DELETE AS d FROM performance_schema.table_io_waits_summary_by_table \
                         WHERE OBJECT_SCHEMA = {s} AND OBJECT_NAME = {t}"
                    ))
                    .await
                    && let Some(m) = t2.first()
                {
                    act.reads = n(m, "r");
                    act.inserts = n(m, "i");
                    act.updates = n(m, "u");
                    act.deletes = n(m, "d");
                }
                out.activity = Some(act);
            }
            Ok(_) => out.notes.push("attività: nessun dato in performance_schema per questa tabella (non ancora usata dal riavvio, o strumentazione spenta)".into()),
            Err(_) => out.notes.push("attività e uso degli indici: performance_schema non è attivo o mancano i permessi di lettura".into()),
        }
        out.indexes = Some(indexes);
        if let Ok(r) = self.rows("SHOW GLOBAL STATUS LIKE 'Uptime'".into()).await {
            out.uptime_secs = r.first().and_then(|m| n(m, "value"));
        }
    }

    async fn pg_stats(&self, schema: &str, table: &str, out: &mut TableStats) {
        let k = DbKind::Postgres;
        let r = ql(k, &self.table_ref(schema, table));
        match self
            .rows(format!(
                "SELECT c.relkind AS kind, obj_description(c.oid, 'pg_class') AS cmt, c.reltuples::bigint AS rows_, pg_relation_size(c.oid) AS data, \
                 pg_indexes_size(c.oid) AS idx, pg_total_relation_size(c.oid) AS total, \
                 s.seq_scan, s.idx_scan, s.n_tup_ins, s.n_tup_upd, s.n_tup_del, s.n_live_tup, s.n_dead_tup, \
                 s.last_vacuum, s.last_autovacuum, GREATEST(s.last_analyze, s.last_autoanalyze) AS analyzed \
                 FROM pg_class c LEFT JOIN pg_stat_user_tables s ON s.relid = c.oid WHERE c.oid = {r}::regclass"
            ))
            .await
        {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                out.general = Some(General {
                    comment: g(m, "cmt"),
                    partitioned: g(m, "kind").as_deref() == Some("p"),
                    analyzed: g(m, "analyzed"),
                    ..Default::default()
                });
                let (data, idx, total) = (n(m, "data"), n(m, "idx"), n(m, "total"));
                let est = n(m, "rows_");
                out.size = Some(Size {
                    rows_estimate: est,
                    data,
                    index: idx,
                    toast: total.map(|t| t.saturating_sub(data.unwrap_or(0) + idx.unwrap_or(0))),
                    free: None,
                    total,
                    avg_row: match (data, est) {
                        (Some(d), Some(e)) if e > 0 => Some(d / e),
                        _ => None,
                    },
                });
                out.activity = Some(Activity {
                    inserts: n(m, "n_tup_ins"),
                    updates: n(m, "n_tup_upd"),
                    deletes: n(m, "n_tup_del"),
                    seq_scans: n(m, "seq_scan"),
                    idx_scans: n(m, "idx_scan"),
                    live_rows: n(m, "n_live_tup"),
                    dead_rows: n(m, "n_dead_tup"),
                    last_vacuum: g(m, "last_vacuum"),
                    last_autovacuum: g(m, "last_autovacuum"),
                    ..Default::default()
                });
            }
            Ok(_) => out.notes.push("tabella non trovata".into()),
            Err(e) => out.notes.push(format!("dimensioni non disponibili: {e:#}")),
        }
        match self
            .rows(format!(
                "SELECT i.relname AS name, ix.indisunique AS uniq, ix.indisprimary AS prim, pg_relation_size(i.oid) AS size, s.idx_scan AS uses, \
                 (SELECT string_agg(pg_get_indexdef(ix.indexrelid, k + 1, true), ',' ORDER BY k) FROM generate_subscripts(ix.indkey, 1) AS k) AS cols \
                 FROM pg_index ix JOIN pg_class i ON i.oid = ix.indexrelid LEFT JOIN pg_stat_user_indexes s ON s.indexrelid = ix.indexrelid \
                 WHERE ix.indrelid = {r}::regclass ORDER BY ix.indisprimary DESC, i.relname"
            ))
            .await
        {
            Ok(rows) => {
                out.indexes = Some(
                    rows.iter()
                        .map(|m| IndexStat {
                            name: g(m, "name").unwrap_or_default(),
                            columns: g(m, "cols").unwrap_or_default().split(',').map(String::from).collect(),
                            unique: g(m, "uniq").as_deref() == Some("true"),
                            primary: g(m, "prim").as_deref() == Some("true"),
                            size: n(m, "size"),
                            cardinality: None,
                            uses: n(m, "uses"),
                        })
                        .collect(),
                )
            }
            Err(e) => out.notes.push(format!("indici non disponibili: {e:#}")),
        }
        if let Ok(rows) = self.rows("SELECT EXTRACT(EPOCH FROM now() - pg_postmaster_start_time())::bigint AS up".into()).await {
            out.uptime_secs = rows.first().and_then(|m| n(m, "up"));
        }
    }

    /// Sizes and usage need VIEW DATABASE STATE (uptime VIEW SERVER STATE): without them the
    /// sections become notes.
    async fn mssql_stats(&self, schema: &str, table: &str, out: &mut TableStats) {
        let k = DbKind::Mssql;
        let r = ql(k, &self.table_ref(schema, table));
        let id = format!("OBJECT_ID({r})");
        match self
            .rows(format!(
                "SELECT o.create_date AS created, o.modify_date AS updated, \
                 (SELECT CAST(ep.value AS nvarchar(4000)) FROM sys.extended_properties ep WHERE ep.class = 1 AND ep.major_id = o.object_id AND ep.minor_id = 0 AND ep.name = 'MS_Description') AS cmt, \
                 (SELECT COUNT(*) FROM sys.partitions p WHERE p.object_id = o.object_id AND p.index_id IN (0, 1)) AS parts, \
                 (SELECT MAX(STATS_DATE(st.object_id, st.stats_id)) FROM sys.stats st WHERE st.object_id = o.object_id) AS analyzed, \
                 (SELECT TOP 1 i.type_desc FROM sys.indexes i WHERE i.object_id = o.object_id AND i.index_id IN (0, 1)) AS storage \
                 FROM sys.objects o WHERE o.object_id = {id}"
            ))
            .await
        {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                out.general = Some(General {
                    engine: g(m, "storage"),
                    comment: g(m, "cmt"),
                    partitioned: n(m, "parts").unwrap_or(0) > 1,
                    created: g(m, "created"),
                    updated: g(m, "updated"),
                    analyzed: g(m, "analyzed"),
                    ..Default::default()
                });
            }
            Ok(_) => out.notes.push("tabella non trovata".into()),
            Err(e) => out.notes.push(format!("informazioni generali non disponibili: {e:#}")),
        }
        let page = "* CAST(8192 AS bigint)";
        match self
            .rows(format!(
                "SELECT SUM(CASE WHEN ps.index_id IN (0, 1) THEN ps.row_count END) AS rows_, \
                 SUM(CASE WHEN ps.index_id IN (0, 1) THEN ps.used_page_count END) {page} AS data, \
                 SUM(CASE WHEN ps.index_id > 1 THEN ps.used_page_count END) {page} AS idx, \
                 SUM(ps.reserved_page_count - ps.used_page_count) {page} AS free, SUM(ps.reserved_page_count) {page} AS total \
                 FROM sys.dm_db_partition_stats ps WHERE ps.object_id = {id}"
            ))
            .await
        {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                let (data, est) = (n(m, "data"), n(m, "rows_"));
                out.size = Some(Size {
                    rows_estimate: est,
                    data,
                    index: n(m, "idx"),
                    toast: None,
                    free: n(m, "free"),
                    total: n(m, "total"),
                    avg_row: match (data, est) {
                        (Some(d), Some(e)) if e > 0 => Some(d / e),
                        _ => None,
                    },
                });
            }
            Ok(_) => {}
            Err(e) => out.notes.push(format!("dimensioni non disponibili (serve VIEW DATABASE STATE): {e:#}")),
        }
        let cols = "STUFF((SELECT ',' + c.name FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id \
             WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 0 ORDER BY ic.key_ordinal \
             FOR XML PATH(''), TYPE).value('.', 'nvarchar(max)'), 1, 1, '') AS cols";
        let full = format!(
            "SELECT i.name AS name, i.is_unique AS uniq, i.is_primary_key AS prim, {cols}, \
             (SELECT SUM(ps.used_page_count) {page} FROM sys.dm_db_partition_stats ps WHERE ps.object_id = i.object_id AND ps.index_id = i.index_id) AS size, \
             (SELECT us.user_seeks + us.user_scans + us.user_lookups FROM sys.dm_db_index_usage_stats us WHERE us.database_id = DB_ID() AND us.object_id = i.object_id AND us.index_id = i.index_id) AS uses \
             FROM sys.indexes i WHERE i.object_id = {id} AND i.type > 0 ORDER BY i.is_primary_key DESC, i.name"
        );
        let basic = format!(
            "SELECT i.name AS name, i.is_unique AS uniq, i.is_primary_key AS prim, {cols}, NULL AS size, NULL AS uses \
             FROM sys.indexes i WHERE i.object_id = {id} AND i.type > 0 ORDER BY i.is_primary_key DESC, i.name"
        );
        let ix = match self.rows(full).await {
            Ok(r) => Ok(r),
            Err(_) => {
                out.notes.push("dimensioni e uso degli indici non disponibili (serve VIEW DATABASE STATE)".into());
                self.rows(basic).await
            }
        };
        match ix {
            Ok(rows) => {
                out.indexes = Some(
                    rows.iter()
                        .map(|m| IndexStat {
                            name: g(m, "name").unwrap_or_default(),
                            columns: g(m, "cols").unwrap_or_default().split(',').map(String::from).collect(),
                            unique: g(m, "uniq").as_deref() == Some("1"),
                            primary: g(m, "prim").as_deref() == Some("1"),
                            size: n(m, "size"),
                            cardinality: None,
                            uses: n(m, "uses"),
                        })
                        .collect(),
                )
            }
            Err(e) => out.notes.push(format!("indici non disponibili: {e:#}")),
        }
        // Usage since the last restart (heap / clustered index only).
        match self
            .rows(format!(
                "SELECT SUM(us.user_scans) AS scans, SUM(us.user_seeks + us.user_lookups) AS seeks, \
                 (SELECT SUM(os.leaf_insert_count) FROM sys.dm_db_index_operational_stats(DB_ID(), {id}, NULL, NULL) os WHERE os.index_id IN (0, 1)) AS ins, \
                 (SELECT SUM(os.leaf_update_count) FROM sys.dm_db_index_operational_stats(DB_ID(), {id}, NULL, NULL) os WHERE os.index_id IN (0, 1)) AS upd, \
                 (SELECT SUM(os.leaf_delete_count) FROM sys.dm_db_index_operational_stats(DB_ID(), {id}, NULL, NULL) os WHERE os.index_id IN (0, 1)) AS del \
                 FROM sys.dm_db_index_usage_stats us WHERE us.database_id = DB_ID() AND us.object_id = {id}"
            ))
            .await
        {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                out.activity = Some(Activity {
                    inserts: n(m, "ins"),
                    updates: n(m, "upd"),
                    deletes: n(m, "del"),
                    seq_scans: n(m, "scans"),
                    idx_scans: n(m, "seeks"),
                    ..Default::default()
                });
            }
            Ok(_) => {}
            Err(e) => out.notes.push(format!("attività non disponibile: {e:#}")),
        }
        if let Ok(rows) = self.rows("SELECT DATEDIFF(SECOND, sqlserver_start_time, SYSDATETIME()) AS up FROM sys.dm_os_sys_info".into()).await {
            out.uptime_secs = rows.first().and_then(|m| n(m, "up"));
        }
    }

    /// Statistics are those of the last DBMS_STATS run; segment sizes are readable for the own
    /// schema (USER_SEGMENTS) or with DBA_SEGMENTS.
    async fn oracle_stats(&self, schema: &str, table: &str, out: &mut TableStats) {
        let k = DbKind::Oracle;
        let (s, t) = (ql(k, schema), ql(k, table));
        match self
            .rows(format!(
                "SELECT o.created, o.last_ddl_time, t.last_analyzed AS analyzed, t.partitioned, t.tablespace_name AS ts, t.num_rows AS rows_, t.avg_row_len AS avg_row, c.comments AS cmt \
                 FROM all_objects o JOIN all_tables t ON t.owner = o.owner AND t.table_name = o.object_name \
                 LEFT JOIN all_tab_comments c ON c.owner = t.owner AND c.table_name = t.table_name \
                 WHERE o.owner = {s} AND o.object_name = {t} AND o.object_type = 'TABLE'"
            ))
            .await
        {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                out.general = Some(General {
                    engine: g(m, "ts").map(|x| format!("tablespace {x}")),
                    comment: g(m, "cmt"),
                    partitioned: g(m, "partitioned").as_deref() == Some("YES"),
                    created: g(m, "created"),
                    updated: g(m, "last_ddl_time"),
                    analyzed: g(m, "analyzed"),
                    ..Default::default()
                });
                out.size = Some(Size { rows_estimate: n(m, "rows_"), avg_row: n(m, "avg_row"), ..Default::default() });
            }
            Ok(_) => out.notes.push("tabella non trovata".into()),
            Err(e) => out.notes.push(format!("informazioni generali non disponibili: {e:#}")),
        }
        // Table, index and LOB segments.
        let segs = |view: &str, owner: &str| {
            format!(
                "SELECT SUM(CASE WHEN x.kind = 'T' THEN s.bytes END) AS data, SUM(CASE WHEN x.kind = 'I' THEN s.bytes END) AS idx, \
                 SUM(CASE WHEN x.kind = 'L' THEN s.bytes END) AS lob, SUM(s.bytes) AS total FROM {view} s JOIN ( \
                   SELECT {t} AS name, 'T' AS kind FROM dual \
                   UNION ALL SELECT index_name, 'I' FROM all_indexes WHERE table_owner = {s} AND table_name = {t} \
                   UNION ALL SELECT segment_name, 'L' FROM all_lobs WHERE owner = {s} AND table_name = {t} \
                   UNION ALL SELECT index_name, 'L' FROM all_lobs WHERE owner = {s} AND table_name = {t}) x ON x.name = s.segment_name{owner}"
            )
        };
        let own = self.rows("SELECT USER AS u FROM dual".into()).await.ok().and_then(|r| r.first().and_then(|m| g(m, "u"))).is_some_and(|u| u == schema);
        let sql = if own { segs("user_segments", "") } else { segs("dba_segments", &format!(" AND s.owner = {s}")) };
        match self.rows(sql).await {
            Ok(rows) if !rows.is_empty() => {
                let m = &rows[0];
                let size = out.size.get_or_insert_with(Default::default);
                size.data = n(m, "data");
                size.index = n(m, "idx");
                size.toast = n(m, "lob");
                size.total = n(m, "total");
            }
            Ok(_) => {}
            Err(_) => out.notes.push("dimensioni non disponibili: per le tabelle di altri schemi serve accesso a DBA_SEGMENTS".into()),
        }
        match self
            .rows(format!(
                "SELECT i.index_name AS name, i.uniqueness AS uniq, i.distinct_keys AS card, \
                 CASE WHEN EXISTS (SELECT 1 FROM all_constraints k WHERE k.owner = i.table_owner AND k.table_name = i.table_name AND k.constraint_type = 'P' AND k.index_name = i.index_name) THEN 1 ELSE 0 END AS prim, \
                 (SELECT LISTAGG(ic.column_name, ',') WITHIN GROUP (ORDER BY ic.column_position) FROM all_ind_columns ic WHERE ic.index_owner = i.owner AND ic.index_name = i.index_name) AS cols \
                 FROM all_indexes i WHERE i.table_owner = {s} AND i.table_name = {t} ORDER BY prim DESC, i.index_name"
            ))
            .await
        {
            Ok(rows) => {
                out.indexes = Some(
                    rows.iter()
                        .map(|m| IndexStat {
                            name: g(m, "name").unwrap_or_default(),
                            columns: g(m, "cols").unwrap_or_default().split(',').map(String::from).collect(),
                            unique: g(m, "uniq").as_deref() == Some("UNIQUE"),
                            primary: g(m, "prim").as_deref() == Some("1"),
                            size: None,
                            cardinality: n(m, "card"),
                            uses: None,
                        })
                        .collect(),
                )
            }
            Err(e) => out.notes.push(format!("indici non disponibili: {e:#}")),
        }
        // Changes since the last statistics gathering.
        if let Ok(rows) = self
            .rows(format!("SELECT inserts, updates, deletes FROM all_tab_modifications WHERE table_owner = {s} AND table_name = {t} AND partition_name IS NULL"))
            .await
            && let Some(m) = rows.first()
        {
            out.activity = Some(Activity { inserts: n(m, "inserts"), updates: n(m, "updates"), deletes: n(m, "deletes"), ..Default::default() });
        }
        if let Ok(rows) = self.rows("SELECT ROUND((SYSDATE - startup_time) * 86400) AS up FROM v$instance".into()).await {
            out.uptime_secs = rows.first().and_then(|m| n(m, "up"));
        }
    }

    async fn sqlite_stats(&self, table: &str, out: &mut TableStats) {
        let k = DbKind::Sqlite;
        let t = ql(k, table);
        let data = match self.rows(format!("SELECT SUM(pgsize) AS s FROM dbstat WHERE name = {t}")).await {
            Ok(r) => r.first().and_then(|m| n(m, "s")),
            Err(_) => None,
        };
        let idx = match self.rows(format!("SELECT SUM(d.pgsize) AS s FROM dbstat d JOIN pragma_index_list({t}) i ON d.name = i.name")).await {
            Ok(r) => r.first().and_then(|m| n(m, "s")),
            Err(_) => None,
        };
        if data.is_none() {
            out.notes.push("dimensione della singola tabella non disponibile (SQLite senza dbstat): vedi la dimensione del file".into());
        }
        let rows = self.count_rows("main", table, None).await.ok().and_then(|v| v.parse().ok());
        out.size = Some(Size {
            rows_estimate: rows,
            data,
            index: idx,
            total: data.map(|d| d + idx.unwrap_or(0)),
            ..Default::default()
        });
        out.general = Some(General::default());
        match self
            .rows(format!(
                "SELECT i.name AS name, i.\"unique\" AS uniq, i.origin AS origin, (SELECT group_concat(name, ',') FROM pragma_index_info(i.name)) AS cols FROM pragma_index_list({t}) i"
            ))
            .await
        {
            Ok(r) => {
                out.indexes = Some(
                    r.iter()
                        .map(|m| IndexStat {
                            name: g(m, "name").unwrap_or_default(),
                            columns: g(m, "cols").unwrap_or_default().split(',').map(String::from).collect(),
                            unique: g(m, "uniq").as_deref() == Some("1"),
                            primary: g(m, "origin").as_deref() == Some("pk"),
                            size: None,
                            cardinality: None,
                            uses: None,
                        })
                        .collect(),
                )
            }
            Err(e) => out.notes.push(format!("indici non disponibili: {e:#}")),
        }
    }

    async fn auto_increment(&self, schema: &str, table: &str, cols: &[super::meta::ColumnInfo], out: &mut TableStats) -> Result<()> {
        let k = self.config.kind;
        let Some(col) = cols.iter().find(|c| c.auto_increment) else { return Ok(()) };
        let Some(max) = int_type_max(&col.data_type) else { return Ok(()) };
        let current: Option<u128> = match k {
            DbKind::Mysql => {
                let r = self
                    .fresh(format!(
                        "SELECT AUTO_INCREMENT AS v FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {}",
                        ql(k, schema),
                        ql(k, table)
                    ))
                    .await?;
                r.first().and_then(|m| g(m, "v")).and_then(|v| v.parse().ok())
            }
            DbKind::Postgres => {
                let seq = self
                    .rows(format!("SELECT pg_get_serial_sequence({}, {}) AS s", ql(k, &self.table_ref(schema, table)), ql(k, &col.name)))
                    .await?
                    .first()
                    .and_then(|m| g(m, "s"));
                match seq {
                    Some(s) => self.rows(format!("SELECT last_value AS v, is_called AS c FROM {s}")).await?.first().and_then(|m| {
                        let v: u128 = g(m, "v")?.parse().ok()?;
                        // Never used: the next value is the start.
                        Some(if matches!(g(m, "c").as_deref(), Some("true" | "t" | "1")) { v } else { v.saturating_sub(1) })
                    }),
                    None => None,
                }
            }
            DbKind::Sqlite => {
                let r = self.rows(format!("SELECT MAX({}) AS v FROM {}", qi(k, &col.name), qi(k, table))).await?;
                r.first().and_then(|m| g(m, "v")).and_then(|v| v.parse().ok())
            }
            DbKind::Mssql => {
                let r = self.rows(format!("SELECT CAST(IDENT_CURRENT({}) AS decimal(38, 0)) AS v", ql(k, &self.table_ref(schema, table)))).await?;
                r.first().and_then(|m| g(m, "v")).and_then(|v| v.parse().ok())
            }
            // Identity columns are NUMBER: no integer maximum to compare with.
            DbKind::Oracle => None,
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => None,
        };
        if let Some(c) = current {
            out.auto_increment = Some(AutoIncrement { column: col.name.clone(), data_type: col.data_type.clone(), current: c.to_string(), max: max.to_string(), pct: pct(c, max) });
        }
        Ok(())
    }

    /// Columns that are the first column of some index.
    fn leading_index_columns(out: &TableStats) -> Vec<String> {
        out.indexes.as_ref().map(|ix| ix.iter().filter_map(|i| i.columns.first().cloned()).collect()).unwrap_or_default()
    }

    async fn recent(&self, schema: &str, table: &str, cols: &[super::meta::ColumnInfo], out: &TableStats, cheap_ok: bool) -> Result<Recent> {
        let k = self.config.kind;
        let tref = self.table_ref(schema, table);
        let lead = Self::leading_index_columns(out);
        let mut rec = Recent::default();
        let pk: Vec<_> = cols.iter().filter(|c| c.primary_key).collect();
        if let [p] = pk[..] {
            let r = self.rows(format!("SELECT MAX({}) AS v FROM {tref}", qi(k, &p.name))).await?;
            rec.max_key = Some(RecentValue { column: p.name.clone(), value: r.first().and_then(|m| g(m, "v")), epoch: false, indexed: true });
        }
        for c in cols.iter().filter(|c| DATE_COLUMNS.contains(&c.name.to_lowercase().as_str())) {
            let indexed = lead.iter().any(|l| l.eq_ignore_ascii_case(&c.name));
            if !indexed && !cheap_ok {
                rec.skipped.push(c.name.clone());
                continue;
            }
            let epoch = int_type_max(&c.data_type).is_some();
            let q = qi(k, &c.name);
            let expr = match (epoch, k) {
                (true, DbKind::Mysql) => format!("FROM_UNIXTIME(MAX({q}))"),
                (true, DbKind::Postgres) => format!("to_timestamp(MAX({q}))"),
                (true, DbKind::Mssql) => format!("DATEADD(SECOND, MAX({q}), '1970-01-01')"),
                (true, DbKind::Oracle) => format!("DATE '1970-01-01' + MAX({q}) / 86400"),
                (true, DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed) => format!("datetime(MAX({q}), 'unixepoch')"),
                (false, _) => format!("MAX({q})"),
            };
            let r = self.rows(format!("SELECT {expr} AS v FROM {tref}")).await?;
            rec.dates.push(RecentValue { column: c.name.clone(), value: r.first().and_then(|m| g(m, "v")), epoch, indexed });
        }
        Ok(rec)
    }

    /// Rows per day over the last `days` days, on a date column (or a Unix timestamp integer).
    pub async fn daily_counts(&self, schema: &str, table: &str, column: &str, days: u32) -> Result<Vec<(String, u64)>> {
        let k = self.config.kind;
        let cols = self.columns(schema, table).await?;
        let Some(c) = cols.iter().find(|c| c.name == column) else { bail!("colonna {column} inesistente") };
        let epoch = int_type_max(&c.data_type).is_some();
        let q = qi(k, column);
        let (day, since) = match (k, epoch) {
            (DbKind::Mysql, false) => (format!("DATE({q})"), format!("{q} >= CURDATE() - INTERVAL {days} DAY")),
            (DbKind::Mysql, true) => (format!("DATE(FROM_UNIXTIME({q}))"), format!("{q} >= UNIX_TIMESTAMP(CURDATE() - INTERVAL {days} DAY)")),
            (DbKind::Postgres, false) => (format!("({q})::date"), format!("{q} >= CURRENT_DATE - {days}")),
            (DbKind::Postgres, true) => (format!("to_timestamp({q})::date"), format!("{q} >= EXTRACT(EPOCH FROM CURRENT_DATE - {days})")),
            (DbKind::Sqlite, false) => (format!("date({q})"), format!("{q} >= date('now', '-{days} day')")),
            (DbKind::Sqlite, true) => (format!("date({q}, 'unixepoch')"), format!("{q} >= strftime('%s', 'now', '-{days} day')")),
            (DbKind::Mssql, false) => (format!("CAST({q} AS date)"), format!("{q} >= DATEADD(DAY, -{days}, CAST(GETDATE() AS date))")),
            (DbKind::Mssql, true) => (
                format!("CAST(DATEADD(SECOND, {q}, '1970-01-01') AS date)"),
                format!("{q} >= DATEDIFF(SECOND, '1970-01-01', DATEADD(DAY, -{days}, CAST(GETDATE() AS date)))"),
            ),
            (DbKind::Oracle, false) => (format!("TO_CHAR(TRUNC({q}), 'YYYY-MM-DD')"), format!("{q} >= TRUNC(SYSDATE) - {days}")),
            (DbKind::Oracle, true) => (
                format!("TO_CHAR(DATE '1970-01-01' + TRUNC({q} / 86400), 'YYYY-MM-DD')"),
                format!("{q} >= (TRUNC(SYSDATE) - {days} - DATE '1970-01-01') * 86400"),
            ),
            (DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed, _) => bail!("non è una connessione SQL"),
        };
        // GROUP BY the expression (SQL Server does not accept GROUP BY 1).
        let sql = format!("SELECT {day} AS d, COUNT(*) AS n FROM {} WHERE {since} GROUP BY {day} ORDER BY 1", self.table_ref(schema, table));
        Ok(self.rows(sql).await?.iter().filter_map(|m| Some((g(m, "d")?, n(m, "n")?))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_maxima() {
        assert_eq!(int_type_max("int unsigned"), Some(4_294_967_295));
        assert_eq!(int_type_max("int(11)"), Some(2_147_483_647));
        assert_eq!(int_type_max("bigint(20) unsigned"), Some(18_446_744_073_709_551_615));
        assert_eq!(int_type_max("bigint"), Some(9_223_372_036_854_775_807));
        assert_eq!(int_type_max("smallint"), Some(32_767));
        assert_eq!(int_type_max("tinyint unsigned"), Some(255));
        assert_eq!(int_type_max("mediumint"), Some(8_388_607));
        assert_eq!(int_type_max("integer"), Some(2_147_483_647));
        assert_eq!(int_type_max("INTEGER"), Some(2_147_483_647));
        assert_eq!(int_type_max("varchar(10)"), None);
        assert_eq!(int_type_max("timestamp"), None);
    }

    #[test]
    fn percentages() {
        assert_eq!(pct(2_147_483_647 / 2, 2_147_483_647), 50.0);
        assert_eq!(pct(1, 4_294_967_295), 0.0);
        assert_eq!(pct(0, 0), 0.0);
        assert_eq!(pct(3, 4), 75.0);
    }
}
