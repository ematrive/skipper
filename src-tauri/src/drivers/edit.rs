//! Row edits from the data grid: INSERT / UPDATE / DELETE by primary key, in one transaction.
use std::collections::BTreeMap;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::AssertSqlSafe;

use super::meta::ColumnInfo;
use super::sql::{quote_ident as qi, quote_lit as ql, Cell};
use super::{DbHandle, OpenConnection};
use crate::model::DbKind;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum RowEdit {
    Insert { values: BTreeMap<String, Cell> },
    Update { key: BTreeMap<String, Cell>, values: BTreeMap<String, Cell> },
    Delete { key: BTreeMap<String, Cell> },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    pub applied: usize,
    pub rows_affected: Vec<u64>,
}

type PushFn<'a> = dyn FnMut(&ColumnInfo, &Cell, &mut Vec<Cell>) -> (String, String) + 'a;

/// A statement with placeholders, its parameters and a human-readable rendering.
struct Stmt {
    sql: String,
    params: Vec<Cell>,
    preview: String,
    /// UPDATE/DELETE must not touch more than one row.
    single_row: bool,
}

fn placeholder(kind: DbKind, n: usize, col: &ColumnInfo) -> String {
    match kind {
        // Explicit cast: parameters are text, Postgres does not coerce them implicitly.
        DbKind::Postgres => format!("CAST(${n} AS {})", col.data_type),
        DbKind::Mssql => {
            let t = col.data_type.to_lowercase();
            if t.contains("binary") || t == "image" || t == "timestamp" || t == "rowversion" {
                // The grid shows 0x… : style 1 converts that text back (no implicit nvarchar→binary).
                format!("CONVERT(varbinary(max), @P{n}, 1)")
            } else if t == "datetime" || t == "smalldatetime" {
                // Style 121 (yyyy-mm-dd hh:mi:ss.mmm) does not depend on the login's DATEFORMAT.
                format!("CONVERT({t}, @P{n}, 121)")
            } else {
                format!("@P{n}")
            }
        }
        DbKind::Oracle => {
            let t = col.data_type.to_uppercase();
            if t.starts_with("RAW") || t.contains("BLOB") {
                // The grid shows 0x…: Oracle reads hex without the prefix.
                format!("HEXTORAW(REGEXP_REPLACE(:{n}, '^0[xX]', ''))")
            } else if t.contains("LOCAL TIME ZONE") {
                // Shown in UTC with its offset: read it back as such, whatever the session zone.
                format!("TO_TIMESTAMP_TZ(:{n})")
            } else {
                // Dates, timestamps, intervals: implicit conversion with the session NLS formats.
                format!(":{n}")
            }
        }
        DbKind::Mysql | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => "?".to_string(),
    }
}

fn render(kind: DbKind, v: &Cell) -> String {
    match v {
        None => "NULL".into(),
        Some(s) => ql(kind, s),
    }
}

fn build(kind: DbKind, table_ref: &str, cols: &[ColumnInfo], edit: &RowEdit) -> Result<Stmt> {
    let col = |name: &str| -> Result<&ColumnInfo> {
        cols.iter().find(|c| c.name == name).with_context(|| format!("colonna {name} inesistente"))
    };
    let pk: Vec<&ColumnInfo> = cols.iter().filter(|c| c.primary_key).collect();
    let check_key = |key: &BTreeMap<String, Cell>| -> Result<()> {
        if pk.is_empty() {
            bail!("la tabella non ha una chiave primaria: modifica dalla griglia non possibile, usa l'editor SQL");
        }
        for p in &pk {
            match key.get(&p.name) {
                Some(Some(_)) => {}
                _ => bail!("valore della chiave primaria {} mancante", p.name),
            }
        }
        if key.len() != pk.len() {
            bail!("la chiave deve contenere esattamente le colonne della chiave primaria");
        }
        Ok(())
    };

    let mut params = vec![];
    let mut sql_parts = vec![];
    let mut prev_parts = vec![];
    let mut push = |c: &ColumnInfo, v: &Cell, params: &mut Vec<Cell>| -> (String, String) {
        params.push(v.clone());
        (placeholder(kind, params.len(), c), render(kind, v))
    };
    let where_clause = |key: &BTreeMap<String, Cell>, params: &mut Vec<Cell>, push: &mut PushFn| -> Result<(String, String)> {
        let mut s = vec![];
        let mut p = vec![];
        for (k, v) in key {
            let c = col(k)?;
            let (ph, r) = push(c, v, params);
            s.push(format!("{} = {ph}", qi(kind, k)));
            p.push(format!("{} = {r}", qi(kind, k)));
        }
        Ok((s.join(" AND "), p.join(" AND ")))
    };

    Ok(match edit {
        RowEdit::Insert { values } => {
            let mut names = vec![];
            for (k, v) in values {
                let c = col(k)?;
                if c.generated {
                    continue;
                }
                let (ph, r) = push(c, v, &mut params);
                names.push(qi(kind, k));
                sql_parts.push(ph);
                prev_parts.push(r);
            }
            if names.is_empty() {
                let sql = match kind {
                    DbKind::Mysql => format!("INSERT INTO {table_ref} () VALUES ()"),
                    DbKind::Postgres | DbKind::Sqlite | DbKind::Mssql | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => format!("INSERT INTO {table_ref} DEFAULT VALUES"),
                    // No DEFAULT VALUES in Oracle: one column set to its default is the same.
                    DbKind::Oracle => match cols.iter().find(|c| !c.generated) {
                        Some(c) => format!("INSERT INTO {table_ref} ({}) VALUES (DEFAULT)", qi(kind, &c.name)),
                        None => bail!("nessuna colonna inseribile"),
                    },
                };
                return Ok(Stmt { preview: sql.clone(), sql, params, single_row: true });
            }
            Stmt {
                sql: format!("INSERT INTO {table_ref} ({}) VALUES ({})", names.join(", "), sql_parts.join(", ")),
                preview: format!("INSERT INTO {table_ref} ({}) VALUES ({})", names.join(", "), prev_parts.join(", ")),
                params,
                single_row: true,
            }
        }
        RowEdit::Update { key, values } => {
            check_key(key)?;
            if values.is_empty() {
                bail!("nessuna colonna da aggiornare");
            }
            for (k, v) in values {
                let c = col(k)?;
                if c.generated {
                    bail!("la colonna {k} è generata e non modificabile");
                }
                let (ph, r) = push(c, v, &mut params);
                sql_parts.push(format!("{} = {ph}", qi(kind, k)));
                prev_parts.push(format!("{} = {r}", qi(kind, k)));
            }
            let (ws, wp) = where_clause(key, &mut params, &mut push)?;
            Stmt {
                sql: format!("UPDATE {table_ref} SET {} WHERE {ws}", sql_parts.join(", ")),
                preview: format!("UPDATE {table_ref} SET {} WHERE {wp}", prev_parts.join(", ")),
                params,
                single_row: true,
            }
        }
        RowEdit::Delete { key } => {
            check_key(key)?;
            let (ws, wp) = where_clause(key, &mut params, &mut push)?;
            Stmt {
                sql: format!("DELETE FROM {table_ref} WHERE {ws}"),
                preview: format!("DELETE FROM {table_ref} WHERE {wp}"),
                params,
                single_row: true,
            }
        }
    })
}

macro_rules! run_tx {
    ($pool:expr, $stmts:expr) => {{
        let mut tx = $pool.begin().await?;
        let mut affected = vec![];
        for (i, st) in $stmts.iter().enumerate() {
            let mut q = sqlx::query(AssertSqlSafe(st.sql.clone()));
            for p in &st.params {
                q = q.bind(p.clone());
            }
            let n = q
                .execute(&mut *tx)
                .await
                .with_context(|| format!("modifica {} fallita: {}", i + 1, st.preview))?
                .rows_affected();
            if st.single_row && n > 1 {
                // Dropping tx rolls back.
                bail!("la modifica {} avrebbe toccato {n} righe: annullato tutto ({})", i + 1, st.preview);
            }
            affected.push(n);
        }
        tx.commit().await?;
        affected
    }};
}

const EDIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// SQL Server: same contract as `run_tx!` on a dedicated session (dropped afterwards, so an
/// error mid-way rolls back when the socket closes even if the ROLLBACK cannot be sent).
async fn native_tx(c: &mut super::native::mssql::Client, stmts: &[Stmt]) -> Result<Vec<u64>> {
    use super::native::mssql::{exec, exec_params};
    exec(c, "SET XACT_ABORT ON; BEGIN TRANSACTION").await?;
    let mut affected = vec![];
    for (i, st) in stmts.iter().enumerate() {
        let n = match exec_params(c, &st.sql, &st.params).await {
            Ok(n) => n,
            Err(e) => {
                let _ = exec(c, "IF @@TRANCOUNT > 0 ROLLBACK").await;
                return Err(e).with_context(|| format!("modifica {} fallita: {}", i + 1, st.preview));
            }
        };
        if st.single_row && n > 1 {
            let _ = exec(c, "IF @@TRANCOUNT > 0 ROLLBACK").await;
            bail!("la modifica {} avrebbe toccato {n} righe: annullato tutto ({})", i + 1, st.preview);
        }
        affected.push(n);
    }
    exec(c, "COMMIT").await?;
    Ok(affected)
}

impl OpenConnection {
    async fn build_all(&self, schema: &str, table: &str, edits: &[RowEdit]) -> Result<Vec<Stmt>> {
        let cols = self.columns(schema, table).await?;
        let table_ref = self.table_ref(schema, table);
        edits.iter().map(|e| build(self.config.kind, &table_ref, &cols, e)).collect()
    }

    pub async fn preview_edits(&self, schema: &str, table: &str, edits: &[RowEdit]) -> Result<Vec<String>> {
        Ok(self.build_all(schema, table, edits).await?.into_iter().map(|s| s.preview + ";").collect())
    }

    pub async fn apply_edits(&self, schema: &str, table: &str, edits: &[RowEdit]) -> Result<EditResult> {
        let stmts = self.build_all(schema, table, edits).await?;
        let rows_affected = match &self.handle {
            DbHandle::Mysql(p) => run_tx!(p, stmts),
            DbHandle::Postgres(p) => run_tx!(p, stmts),
            DbHandle::Sqlite(p) => run_tx!(p, stmts),
            DbHandle::Mssql(h) => {
                let mut c = h.new_client().await?;
                // No Interrompi for grid edits: give up (and roll back, the session is dropped) eventually.
                tokio::time::timeout(EDIT_TIMEOUT, native_tx(&mut c, &stmts)).await.map_err(|_| anyhow::anyhow!("modifiche non applicate: il server non ha risposto entro {} s", EDIT_TIMEOUT.as_secs()))??
            }
            DbHandle::Oracle(h) => {
                let mut c = h.new_conn_bounded().await?;
                let r = c.exec_tx(stmts.iter().map(|s| (s.sql.clone(), s.params.clone())).collect()).await?;
                let affected = match r {
                    Ok(a) => a,
                    Err((i, e)) => bail!("modifica {} fallita: {}: {e}", i + 1, stmts[i].preview),
                };
                if let Some((i, n)) = affected.iter().enumerate().find(|(i, n)| stmts[*i].single_row && **n > 1) {
                    c.finish_tx(false).await?;
                    bail!("la modifica {} avrebbe toccato {n} righe: annullato tutto ({})", i + 1, stmts[i].preview);
                }
                c.finish_tx(true).await?;
                c.close().await;
                affected
            }
            DbHandle::Redis(_) | DbHandle::Mqtt(_) | DbHandle::Influx(_) | DbHandle::Desktop(_) | DbHandle::NodeRed(_) => bail!("non è una connessione SQL"),
        };
        Ok(EditResult { applied: stmts.len(), rows_affected })
    }
}
