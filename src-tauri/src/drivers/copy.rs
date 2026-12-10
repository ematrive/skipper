//! Copies rows from a table to a table of (possibly) another connection: column
//! mapping, deterministic anonymisation, batched multi-row INSERTs in transactions.
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection};
use tokio_util::sync::CancellationToken;

use super::meta::ColumnInfo;
use super::sql::{quote_ident, quote_lit, Cell, SessionConn};
use super::stream::{apply_schema, spawn_reader, ReadMsg, Val};
use super::OpenConnection;
use crate::jobs::Progress;
use crate::model::DbKind;

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Anon {
    #[default]
    None,
    Email,
    Name,
    Phone,
    Null,
    Hash,
    Fixed {
        value: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMap {
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub rule: Anon,
}

/// What to do when a row already exists in the target (same primary / unique key).
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum OnConflict {
    #[default]
    Error,
    Skip,
    Update,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CopyRequest {
    pub source_schema: String,
    pub source_table: String,
    pub filter: Option<String>,
    pub target_schema: String,
    pub target_table: String,
    pub columns: Vec<ColumnMap>,
    /// Empty the target table first (same transaction as the first batch).
    #[serde(default)]
    pub truncate: bool,
    /// MySQL / SQLite: disable foreign key checks on the target session.
    #[serde(default)]
    pub disable_fk: bool,
    pub batch: Option<usize>,
    /// Only these rows (primary key values of the source), ANDed with `filter`.
    #[serde(default)]
    pub keys: Option<Vec<BTreeMap<String, Cell>>>,
    #[serde(default)]
    pub on_conflict: OnConflict,
    /// Create the target table from the source structure when missing (same DB kind only).
    #[serde(default)]
    pub create_if_missing: bool,
}

fn h(s: &str) -> u64 {
    let mut x = DefaultHasher::new();
    s.hash(&mut x);
    x.finish()
}

const FIRST: [&str; 12] = ["Mario", "Luca", "Giulia", "Anna", "Marco", "Sara", "Paolo", "Elena", "Andrea", "Chiara", "Franco", "Laura"];
const LAST: [&str; 12] = ["Rossi", "Bianchi", "Verdi", "Russo", "Ferrari", "Esposito", "Romano", "Colombo", "Ricci", "Marino", "Greco", "Conti"];

/// Same input → same output, so joins on anonymised columns still match.
pub fn anonymize(rule: &Anon, v: Val) -> Val {
    let text = match &v {
        Val::Null => return if let Anon::Fixed { value } = rule { Val::Text(value.clone()) } else { Val::Null },
        Val::Text(s) => s.clone(),
        Val::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
    };
    let x = h(&text);
    match rule {
        Anon::None => v,
        Anon::Null => Val::Null,
        Anon::Fixed { value } => Val::Text(value.clone()),
        Anon::Email => Val::Text(format!("user{:08x}@example.invalid", x as u32)),
        Anon::Name => Val::Text(format!("{} {}", FIRST[(x % 12) as usize], LAST[((x >> 8) % 12) as usize])),
        Anon::Phone => Val::Text(format!("+39 3{:09}", x % 1_000_000_000)),
        Anon::Hash => Val::Text(format!("{x:016x}")),
    }
}

/// Max bind parameters per statement (SQLite's default limit is 32766).
const MAX_PARAMS: usize = 30_000;

pub(crate) fn insert_sql(kind: DbKind, table_ref: &str, cols: &[&ColumnInfo], rows: usize) -> String {
    insert_sql_on(kind, table_ref, cols, rows, OnConflict::Error, &[])
}

/// Multi-row INSERT with the conflict clause of the dialect; `pk` = target key columns
/// (needed by Postgres / SQLite to update).
pub(crate) fn insert_sql_on(kind: DbKind, table_ref: &str, cols: &[&ColumnInfo], rows: usize, on: OnConflict, pk: &[String]) -> String {
    let names: Vec<_> = cols.iter().map(|c| quote_ident(kind, &c.name)).collect();
    let mut n = 0;
    let tuples: Vec<String> = (0..rows)
        .map(|_| {
            let ph: Vec<String> = cols
                .iter()
                .map(|c| {
                    n += 1;
                    match kind {
                        DbKind::Postgres => format!("CAST(${n} AS {})", c.data_type),
                        _ => "?".into(),
                    }
                })
                .collect();
            format!("({})", ph.join(", "))
        })
        .collect();
    let mut sql = format!("INSERT INTO {table_ref} ({}) VALUES {}", names.join(", "), tuples.join(", "));
    let q = |n: &str| quote_ident(kind, n);
    let rest: Vec<&String> = cols.iter().map(|c| &c.name).filter(|n| !pk.contains(n)).collect();
    match (on, kind) {
        (OnConflict::Error, _) => {}
        // A no-op update instead of INSERT IGNORE, which would also swallow other errors.
        (OnConflict::Skip, DbKind::Mysql) => sql.push_str(&format!(" ON DUPLICATE KEY UPDATE {0} = {0}", names[0])),
        (OnConflict::Update, DbKind::Mysql) => {
            let set: Vec<String> = cols.iter().map(|c| format!("{0} = VALUES({0})", q(&c.name))).collect();
            sql.push_str(&format!(" ON DUPLICATE KEY UPDATE {}", set.join(", ")));
        }
        (OnConflict::Skip, _) => sql.push_str(" ON CONFLICT DO NOTHING"),
        (OnConflict::Update, _) if rest.is_empty() => sql.push_str(" ON CONFLICT DO NOTHING"),
        (OnConflict::Update, _) => {
            let target: Vec<String> = pk.iter().map(|n| q(n)).collect();
            let set: Vec<String> = rest.iter().map(|n| format!("{0} = excluded.{0}", q(n))).collect();
            sql.push_str(&format!(" ON CONFLICT ({}) DO UPDATE SET {}", target.join(", "), set.join(", ")));
        }
    }
    sql
}

/// WHERE clause selecting the given key values (literals, quoted for the source dialect).
pub(crate) fn keys_where(kind: DbKind, keys: &[BTreeMap<String, Cell>]) -> Result<String> {
    if keys.is_empty() {
        bail!("nessuna riga selezionata");
    }
    let lit = |c: &str, v: &Cell| match v {
        None => format!("{} IS NULL", quote_ident(kind, c)),
        Some(v) => format!("{} = {}", quote_ident(kind, c), quote_lit(kind, v)),
    };
    let cols: Vec<&String> = keys[0].keys().collect();
    if cols.is_empty() {
        bail!("righe senza chiave primaria: impossibile identificarle");
    }
    if cols.len() == 1 && keys.iter().all(|k| k.len() == 1 && k.values().all(Option::is_some)) {
        let vals: Vec<String> = keys.iter().filter_map(|k| k.get(cols[0]).cloned().flatten()).map(|v| quote_lit(kind, &v)).collect();
        return Ok(format!("{} IN ({})", quote_ident(kind, cols[0]), vals.join(", ")));
    }
    Ok(keys
        .iter()
        .map(|k| format!("({})", k.iter().map(|(c, v)| lit(c, v)).collect::<Vec<_>>().join(" AND ")))
        .collect::<Vec<_>>()
        .join(" OR "))
}

/// CREATE TABLE for the target, from the source structure (same DB kind).
pub(crate) async fn create_table_sql(source: &OpenConnection, schema: &str, table: &str, target_kind: DbKind, target_table: &str) -> Result<String> {
    let k = source.config.kind;
    if k != target_kind {
        bail!("la tabella {target_table} non esiste nella destinazione: con tipi di database diversi va creata prima");
    }
    if k == DbKind::Mysql {
        let ddl = source.object_ddl(schema, table, "table").await?;
        let head = format!("CREATE TABLE {}", quote_ident(k, table));
        let body = ddl.strip_prefix(&head).with_context(|| format!("DDL inattesa per {table}"))?;
        return Ok(format!("CREATE TABLE {}{body}", quote_ident(k, target_table)));
    }
    // Postgres / SQLite: columns, NOT NULL, defaults and primary key (no FKs, no indexes).
    let cols = source.columns(schema, table).await?;
    let mut lines = vec![];
    for c in &cols {
        let mut l = format!("  {} {}", quote_ident(k, &c.name), c.data_type);
        let serial = c.default.as_deref().is_some_and(|d| d.starts_with("nextval("));
        if c.generated {
            match (&c.default, k) {
                (Some(d), DbKind::Postgres) => l.push_str(&format!(" GENERATED ALWAYS AS ({d}) STORED")),
                _ => continue,
            }
        } else if serial || (k == DbKind::Postgres && c.auto_increment) {
            l.push_str(" GENERATED BY DEFAULT AS IDENTITY");
        } else if let Some(d) = &c.default {
            l.push_str(&format!(" DEFAULT {d}"));
        }
        if !c.nullable {
            l.push_str(" NOT NULL");
        }
        lines.push(l);
    }
    let pk: Vec<String> = cols.iter().filter(|c| c.primary_key).map(|c| quote_ident(k, &c.name)).collect();
    if !pk.is_empty() {
        lines.push(format!("  PRIMARY KEY ({})", pk.join(", ")));
    }
    Ok(format!("CREATE TABLE {} (\n{}\n)", quote_ident(k, target_table), lines.join(",\n")))
}

macro_rules! insert_batch {
    ($conn:expr, $kind:expr, $sql:expr, $rows:expr, $cols:expr, $pre:expr) => {{
        let mut tx = $conn.begin().await?;
        for stmt in $pre {
            sqlx::raw_sql(AssertSqlSafe(stmt)).execute(&mut *tx).await.context("svuotamento destinazione")?;
        }
        let mut q = sqlx::query(AssertSqlSafe($sql));
        for row in $rows {
            for (i, v) in row.into_iter().enumerate() {
                q = match v {
                    Val::Null => q.bind(None::<String>),
                    Val::Text(s) => q.bind(s),
                    // Postgres: bytes only into bytea, otherwise the (lossy) text form.
                    Val::Bytes(b) if $kind == DbKind::Postgres && !$cols[i].data_type.eq_ignore_ascii_case("bytea") => {
                        q.bind(String::from_utf8_lossy(&b).into_owned())
                    }
                    Val::Bytes(b) => q.bind(b),
                };
            }
        }
        q.execute(&mut *tx).await.context("inserimento")?;
        tx.commit().await?;
    }};
}

/// One multi-row INSERT (plus optional statements before it) in a transaction.
pub(crate) async fn insert_rows(
    conn: &mut SessionConn,
    kind: DbKind,
    sql: String,
    rows: Vec<Vec<Val>>,
    cols: &[&ColumnInfo],
    pre: Vec<String>,
) -> Result<()> {
    match conn {
        SessionConn::Mysql(c) => insert_batch!(c, kind, sql, rows, cols, pre),
        SessionConn::Postgres(c) => insert_batch!(c, kind, sql, rows, cols, pre),
        SessionConn::Sqlite(c) => insert_batch!(c, kind, sql, rows, cols, pre),
        SessionConn::Mssql(_) | SessionConn::Oracle(_) => bail!("copia non disponibile per SQL Server / Oracle"),
    }
    Ok(())
}

async fn exec_raw(conn: &mut SessionConn, stmt: &str) -> Result<()> {
    let stmt = AssertSqlSafe(stmt.to_string());
    match conn {
        SessionConn::Mysql(c) => sqlx::raw_sql(stmt).execute(&mut *c).await.map(|_| ())?,
        SessionConn::Postgres(c) => sqlx::raw_sql(stmt).execute(&mut *c).await.map(|_| ())?,
        SessionConn::Sqlite(c) => sqlx::raw_sql(stmt).execute(&mut *c).await.map(|_| ())?,
        SessionConn::Mssql(_) | SessionConn::Oracle(_) => bail!("copia non disponibile per SQL Server / Oracle"),
    }
    Ok(())
}

/// Write session on the target: schema applied, foreign key checks optionally off.
async fn target_session(target: &OpenConnection, schema: &str, disable_fk: bool) -> Result<SessionConn> {
    let (mut conn, _) = target.new_session_conn().await.context("connessione di scrittura")?;
    apply_schema(&mut conn, Some(schema)).await?;
    if disable_fk {
        match target.config.kind {
            DbKind::Mysql => exec_raw(&mut conn, "SET FOREIGN_KEY_CHECKS=0").await?,
            DbKind::Sqlite => exec_raw(&mut conn, "PRAGMA foreign_keys=OFF").await?,
            _ => {}
        }
    }
    Ok(conn)
}

async fn table_exists(conn: &OpenConnection, schema: &str, table: &str) -> Result<bool> {
    Ok(conn.list_objects(schema).await?.iter().any(|o| (o.kind == "table" || o.kind == "view") && o.name == table))
}

/// Creates the target table from the source when missing; returns true if created.
async fn ensure_target(source: &OpenConnection, target: &OpenConnection, conn: &mut SessionConn, req: &CopyRequest) -> Result<bool> {
    if !req.create_if_missing || table_exists(target, &req.target_schema, &req.target_table).await? {
        return Ok(false);
    }
    let ddl = create_table_sql(source, &req.source_schema, &req.source_table, target.config.kind, &req.target_table).await?;
    // MySQL: the source DDL keeps its foreign keys, which may point to tables not (yet)
    // in the target; with checks off MySQL accepts them. Restored right after.
    let mysql = target.config.kind == DbKind::Mysql;
    if mysql && !req.disable_fk {
        exec_raw(conn, "SET FOREIGN_KEY_CHECKS=0").await?;
    }
    let created = exec_raw(conn, &ddl).await.with_context(|| format!("creazione di {}", req.target_table));
    if mysql && !req.disable_fk {
        exec_raw(conn, "SET FOREIGN_KEY_CHECKS=1").await?;
    }
    created?;
    Ok(true)
}

/// Runs the copy; returns the number of rows written.
pub async fn copy(
    source: Arc<OpenConnection>,
    target: Arc<OpenConnection>,
    req: CopyRequest,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<u64> {
    let mut conn = target_session(&target, &req.target_schema, req.disable_fk).await?;
    ensure_target(&source, &target, &mut conn, &req).await?;
    Ok(copy_rows(&source, &target, &mut conn, &req, &cancel, p, true).await?.0)
}

/// Source WHERE: free filter AND selected keys.
fn source_where(kind: DbKind, req: &CopyRequest) -> Result<Option<String>> {
    let mut parts = vec![];
    if let Some(f) = req.filter.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        parts.push(format!("({f})"));
    }
    if let Some(keys) = &req.keys {
        parts.push(format!("({})", keys_where(kind, keys)?));
    }
    Ok((!parts.is_empty()).then(|| parts.join(" AND ")))
}

/// Streams the rows; `own_total` = this copy owns the progress total (not part of a batch).
/// Returns the rows written and an optional note for the user.
async fn copy_rows(
    source: &Arc<OpenConnection>,
    target: &OpenConnection,
    conn: &mut SessionConn,
    req: &CopyRequest,
    cancel: &CancellationToken,
    p: &mut Progress,
    own_total: bool,
) -> Result<(u64, Option<String>)> {
    if req.columns.is_empty() {
        bail!("nessuna colonna da copiare");
    }
    let sk = source.config.kind;
    let tk = target.config.kind;
    let tcols_all = target.columns(&req.target_schema, &req.target_table).await.context("colonne della destinazione")?;
    let tcols: Vec<&ColumnInfo> = req
        .columns
        .iter()
        .map(|m| {
            tcols_all
                .iter()
                .find(|c| c.name == m.target)
                .with_context(|| format!("colonna {} inesistente nella destinazione", m.target))
        })
        .collect::<Result<_>>()?;
    let pk: Vec<String> = tcols_all.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
    // Without a primary key existing rows cannot be recognised: Postgres / SQLite need a
    // conflict target to update, so plain INSERT (MySQL and "skip" still honour unique indexes).
    let on_conflict = match req.on_conflict {
        OnConflict::Update if pk.is_empty() && tk != DbKind::Mysql => OnConflict::Error,
        on => on,
    };
    let note = (pk.is_empty() && req.on_conflict != OnConflict::Error)
        .then(|| format!("{}: senza chiave primaria, righe aggiunte (possibili doppioni)", req.target_table));
    let target_ref = target.table_ref(&req.target_schema, &req.target_table);

    let filter = source_where(sk, req)?;
    if own_total {
        p.total = source.count_rows(&req.source_schema, &req.source_table, filter.as_deref()).await.ok().and_then(|n| n.parse().ok());
    }
    p.send(Some(format!("copia di {}", req.source_table)));

    let src_cols: Vec<_> = req.columns.iter().map(|m| quote_ident(sk, &m.source)).collect();
    let mut sql = format!("SELECT {} FROM {}", src_cols.join(", "), source.table_ref(&req.source_schema, &req.source_table));
    if let Some(f) = &filter {
        sql.push_str(&format!(" WHERE {f}"));
    }

    let mut pre: Vec<String> = if req.truncate {
        vec![match tk {
            DbKind::Postgres => format!("TRUNCATE {target_ref}"),
            _ => format!("DELETE FROM {target_ref}"),
        }]
    } else {
        vec![]
    };

    let per_stmt = (MAX_PARAMS / tcols.len()).max(1);
    let batch = req.batch.unwrap_or(500).clamp(1, per_stmt);
    let mut rx = spawn_reader(source.clone(), Some(req.source_schema.clone()), sql, batch, cancel.clone());
    let base = p.rows;
    let mut written = 0u64;
    while let Some(msg) = rx.recv().await {
        let rows = match msg? {
            ReadMsg::Columns(_) => continue,
            ReadMsg::Rows(r) => r,
        };
        if cancel.is_cancelled() {
            bail!("operazione annullata dopo {} righe", base + written);
        }
        let n = rows.len();
        let rows: Vec<Vec<Val>> = rows
            .into_iter()
            .map(|r| r.into_iter().zip(&req.columns).map(|(v, m)| anonymize(&m.rule, v)).collect())
            .collect();
        let sql = insert_sql_on(tk, &target_ref, &tcols, n, on_conflict, &pk);
        let pre_now = std::mem::take(&mut pre);
        insert_rows(conn, tk, sql, rows, &tcols, pre_now)
            .await
            .with_context(|| format!("{}: dopo {written} righe copiate", req.source_table))?;
        written += n as u64;
        p.rows = base + written;
        p.tick();
    }
    if cancel.is_cancelled() {
        bail!("operazione annullata dopo {} righe", base + written);
    }
    // Empty source with truncate: still empty the target.
    for stmt in pre {
        exec_raw(conn, &stmt).await?;
    }
    // Postgres: explicit ids do not advance serial / identity sequences; realign them so
    // the next INSERT does not collide (best effort).
    if tk == DbKind::Postgres && written > 0 {
        for c in tcols.iter().filter(|c| c.auto_increment) {
            let stmt = format!(
                "SELECT setval(s, m) FROM (SELECT pg_get_serial_sequence({}, {}) AS s, (SELECT MAX({}) FROM {target_ref}) AS m) x WHERE s IS NOT NULL AND m IS NOT NULL",
                quote_lit(tk, &target_ref),
                quote_lit(tk, &c.name),
                quote_ident(tk, &c.name)
            );
            let _ = exec_raw(conn, &stmt).await;
        }
    }
    Ok((written, note))
}

/// One table of a quick copy: columns are mapped by name (case-insensitive).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickItem {
    pub source_table: String,
    pub target_table: String,
    #[serde(default)]
    pub keys: Option<Vec<BTreeMap<String, Cell>>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickCopyRequest {
    pub source_schema: String,
    pub target_schema: String,
    pub items: Vec<QuickItem>,
    #[serde(default)]
    pub on_conflict: OnConflict,
    #[serde(default)]
    pub create_if_missing: bool,
    #[serde(default)]
    pub truncate: bool,
    #[serde(default)]
    pub disable_fk: bool,
}

/// Column mapping by name: source columns that exist (and are writable) in the target.
pub fn auto_map(src: &[ColumnInfo], dst: &[ColumnInfo]) -> Vec<ColumnMap> {
    src.iter()
        .filter_map(|s| {
            let t = dst.iter().find(|t| t.name.eq_ignore_ascii_case(&s.name) && !t.generated)?;
            (!s.generated).then(|| ColumnMap { source: s.name.clone(), target: t.name.clone(), rule: Anon::None })
        })
        .collect()
}

/// Copies several tables in sequence on one target session (one job, progress over all rows).
pub async fn quick_copy(
    source: Arc<OpenConnection>,
    target: Arc<OpenConnection>,
    req: QuickCopyRequest,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<String> {
    if req.items.is_empty() {
        bail!("niente da copiare");
    }
    let mut conn = target_session(&target, &req.target_schema, req.disable_fk).await?;
    let reqs: Vec<CopyRequest> = req
        .items
        .iter()
        .map(|it| CopyRequest {
            source_schema: req.source_schema.clone(),
            source_table: it.source_table.clone(),
            filter: None,
            target_schema: req.target_schema.clone(),
            target_table: it.target_table.clone(),
            columns: vec![],
            truncate: req.truncate,
            disable_fk: req.disable_fk,
            batch: None,
            keys: it.keys.clone(),
            on_conflict: req.on_conflict,
            create_if_missing: req.create_if_missing,
        })
        .collect();
    // Total over all tables (best effort).
    let mut total = 0u64;
    for r in &reqs {
        let w = source_where(source.config.kind, r)?;
        total += source.count_rows(&r.source_schema, &r.source_table, w.as_deref()).await.ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    }
    p.total = Some(total);
    let mut notes = vec![];
    for (i, mut r) in reqs.into_iter().enumerate() {
        if cancel.is_cancelled() {
            bail!("operazione annullata dopo {} righe", p.rows);
        }
        p.send(Some(format!("{}/{}: {}", i + 1, req.items.len(), r.source_table)));
        if ensure_target(&source, &target, &mut conn, &r).await? {
            notes.push(format!("creata la tabella {}", r.target_table));
        }
        let src_cols = source.columns(&r.source_schema, &r.source_table).await?;
        let dst_cols = target.columns(&r.target_schema, &r.target_table).await.with_context(|| format!("tabella {} nella destinazione", r.target_table))?;
        r.columns = auto_map(&src_cols, &dst_cols);
        let skipped: Vec<&str> = src_cols.iter().filter(|c| !r.columns.iter().any(|m| m.source == c.name) && !c.generated).map(|c| c.name.as_str()).collect();
        if !skipped.is_empty() {
            notes.push(format!("{}: colonne assenti nella destinazione, ignorate: {}", r.source_table, skipped.join(", ")));
        }
        let (_, note) = copy_rows(&source, &target, &mut conn, &r, &cancel, p, false).await?;
        notes.extend(note);
    }
    Ok(notes.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymize_is_deterministic() {
        let a = anonymize(&Anon::Email, Val::Text("mario@x.it".into()));
        assert_eq!(a, anonymize(&Anon::Email, Val::Text("mario@x.it".into())));
        assert_ne!(a, anonymize(&Anon::Email, Val::Text("luca@x.it".into())));
        let Val::Text(e) = a else { panic!() };
        assert!(e.ends_with("@example.invalid"));
        assert_eq!(anonymize(&Anon::Name, Val::Null), Val::Null);
        assert_eq!(anonymize(&Anon::Fixed { value: "x".into() }, Val::Null), Val::Text("x".into()));
        assert_eq!(anonymize(&Anon::None, Val::Bytes(vec![1])), Val::Bytes(vec![1]));
    }

    #[test]
    fn insert_placeholders() {
        let c = |n: &str, t: &str| ColumnInfo {
            name: n.into(),
            data_type: t.into(),
            nullable: true,
            default: None,
            primary_key: false,
            auto_increment: false,
            generated: false,
            comment: None,
        };
        let (a, b) = (c("id", "integer"), c("v", "text"));
        assert_eq!(insert_sql(DbKind::Mysql, "`t`", &[&a, &b], 2), "INSERT INTO `t` (`id`, `v`) VALUES (?, ?), (?, ?)");
        assert_eq!(
            insert_sql(DbKind::Postgres, "\"t\"", &[&a, &b], 2),
            "INSERT INTO \"t\" (\"id\", \"v\") VALUES (CAST($1 AS integer), CAST($2 AS text)), (CAST($3 AS integer), CAST($4 AS text))"
        );
    }

    #[test]
    fn conflict_clauses() {
        let c = |n: &str, pk: bool| ColumnInfo {
            name: n.into(),
            data_type: "text".into(),
            nullable: true,
            default: None,
            primary_key: pk,
            auto_increment: false,
            generated: false,
            comment: None,
        };
        let (a, b) = (c("id", true), c("v", false));
        let pk = vec!["id".to_string()];
        let m = |on| insert_sql_on(DbKind::Mysql, "`t`", &[&a, &b], 1, on, &pk);
        assert!(m(OnConflict::Skip).ends_with("ON DUPLICATE KEY UPDATE `id` = `id`"));
        assert!(m(OnConflict::Update).ends_with("ON DUPLICATE KEY UPDATE `id` = VALUES(`id`), `v` = VALUES(`v`)"));
        let s = |on| insert_sql_on(DbKind::Sqlite, "\"t\"", &[&a, &b], 1, on, &pk);
        assert!(s(OnConflict::Skip).ends_with("ON CONFLICT DO NOTHING"));
        assert!(s(OnConflict::Update).ends_with("ON CONFLICT (\"id\") DO UPDATE SET \"v\" = excluded.\"v\""));
        assert!(insert_sql_on(DbKind::Postgres, "\"t\"", &[&a], 1, OnConflict::Update, &pk).ends_with("ON CONFLICT DO NOTHING"));
        assert!(!m(OnConflict::Error).contains("DUPLICATE"));
    }

    #[test]
    fn key_filters() {
        let k = |pairs: &[(&str, Option<&str>)]| pairs.iter().map(|(c, v)| (c.to_string(), v.map(String::from))).collect::<BTreeMap<_, _>>();
        assert_eq!(keys_where(DbKind::Mysql, &[k(&[("id", Some("1"))]), k(&[("id", Some("o'k"))])]).unwrap(), "`id` IN ('1', 'o''k')");
        assert_eq!(
            keys_where(DbKind::Postgres, &[k(&[("a", Some("1")), ("b", None)])]).unwrap(),
            "(\"a\" = '1' AND \"b\" IS NULL)"
        );
        assert!(keys_where(DbKind::Mysql, &[]).is_err());
        assert!(keys_where(DbKind::Mysql, &[k(&[])]).is_err());
    }
}
