//! Finds a value in every table of a schema, one table at a time on a dedicated
//! connection, reporting matches as they come.
use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::sql::{collect, mysql_cell, pg_cell, quote_ident as qi, quote_lit as ql, sqlite_cell, ResultSet, SessionConn};
use super::stream::{apply_schema, is_numeric_type, is_plain_number};
use super::OpenConnection;
use crate::model::DbKind;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub schema: String,
    pub term: String,
    /// `=` (uses indexes) instead of "contains" (full scan).
    #[serde(default)]
    pub exact: bool,
    pub limit_per_table: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum SearchEvent {
    #[serde(rename_all = "camelCase")]
    Progress { done: usize, total: usize, table: String },
    #[serde(rename_all = "camelCase")]
    Match { table: String, columns: Vec<String>, result: ResultSet },
    #[serde(rename_all = "camelCase")]
    TableError { table: String, message: String },
    #[serde(rename_all = "camelCase")]
    Done { tables: usize, matches: usize, elapsed_ms: u128, cancelled: bool },
}

fn is_text_type(t: &str) -> bool {
    let t = t.to_lowercase();
    ["char", "text", "enum", "set", "json", "uuid", "clob", "string"].iter().any(|k| t.contains(k))
}

/// table -> searchable (column, type), base tables only.
async fn searchable(open: &OpenConnection, schema: &str) -> Result<BTreeMap<String, Vec<(String, String)>>> {
    let k = open.config.kind;
    let lit = ql(k, schema);
    let sql = match k {
        DbKind::Mysql => format!(
            "SELECT c.TABLE_NAME, c.COLUMN_NAME, c.DATA_TYPE FROM information_schema.COLUMNS c JOIN information_schema.TABLES t \
             ON t.TABLE_SCHEMA = c.TABLE_SCHEMA AND t.TABLE_NAME = c.TABLE_NAME AND t.TABLE_TYPE = 'BASE TABLE' \
             WHERE c.TABLE_SCHEMA = {lit} ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION"
        ),
        DbKind::Postgres => format!(
            "SELECT c.table_name, c.column_name, c.data_type FROM information_schema.columns c JOIN information_schema.tables t \
             ON t.table_schema = c.table_schema AND t.table_name = c.table_name AND t.table_type = 'BASE TABLE' \
             WHERE c.table_schema = {lit} ORDER BY c.table_name, c.ordinal_position"
        ),
        DbKind::Sqlite => "SELECT m.name, p.name, p.type FROM sqlite_master m JOIN pragma_table_info(m.name) p \
             WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' ORDER BY m.name, p.cid"
            .into(),
        DbKind::Mssql => format!(
            "SELECT o.name, c.name, ty.name FROM sys.columns c JOIN sys.objects o ON o.object_id = c.object_id AND o.type = 'U' \
             JOIN sys.schemas s ON s.schema_id = o.schema_id JOIN sys.types ty ON ty.user_type_id = c.user_type_id \
             WHERE s.name = {lit} ORDER BY o.name, c.column_id"
        ),
        DbKind::Oracle => format!(
            "SELECT c.table_name, c.column_name, c.data_type FROM all_tab_columns c JOIN all_tables t ON t.owner = c.owner AND t.table_name = c.table_name \
             WHERE c.owner = {lit} AND t.nested = 'NO' AND t.secondary = 'N' ORDER BY c.table_name, c.column_id"
        ),
        DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
    };
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for r in open.fetch(sql, 500_000).await?.rows {
        let g = |i: usize| r.get(i).cloned().flatten().unwrap_or_default();
        out.entry(g(0)).or_default().push((g(1), g(2)));
    }
    Ok(out)
}

/// WHERE for one table, or None when no column can match the term.
pub fn table_where(k: DbKind, cols: &[(String, String)], term: &str, exact: bool) -> Option<(String, Vec<String>)> {
    let numeric = is_plain_number(term);
    let mut parts = vec![];
    let mut names = vec![];
    for (c, t) in cols {
        let col = qi(k, c);
        if is_text_type(t) || (k == DbKind::Sqlite && t.is_empty()) {
            let target = if k == DbKind::Postgres && !t.to_lowercase().contains("char") && !t.to_lowercase().contains("text") {
                format!("CAST({col} AS TEXT)")
            } else if k == DbKind::Mssql && t.to_lowercase().ends_with("text") {
                // text/ntext do not support = (LIKE works, but one form for both).
                format!("CAST({col} AS nvarchar(max))")
            } else {
                col
            };
            let clob = k == DbKind::Oracle && t.to_uppercase().contains("CLOB");
            parts.push(if exact && clob {
                // CLOBs do not support =.
                format!("DBMS_LOB.COMPARE({target}, TO_CLOB({})) = 0", ql(k, term))
            } else if exact {
                format!("{target} = {}", ql(k, term))
            } else {
                let pat = format!("%{}%", term.replace('!', "!!").replace('%', "!%").replace('_', "!_"));
                match k {
                    DbKind::Postgres => format!("{target} ILIKE {} ESCAPE '!'", ql(k, &pat)),
                    // Oracle compares case-sensitively.
                    DbKind::Oracle => format!("UPPER({target}) LIKE UPPER({}) ESCAPE '!'", ql(k, &pat)),
                    DbKind::Mysql | DbKind::Sqlite | DbKind::Mssql | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => format!("{target} LIKE {} ESCAPE '!'", ql(k, &pat)),
                }
            });
            names.push(c.clone());
        } else if numeric && is_numeric_type(t) {
            parts.push(format!("{col} = {}", term.trim()));
            names.push(c.clone());
        }
    }
    (!parts.is_empty()).then(|| (parts.join(" OR "), names))
}

pub async fn search<F>(open: &OpenConnection, req: &SearchRequest, cancel: CancellationToken, emit: F) -> Result<()>
where
    F: Fn(SearchEvent),
{
    if req.term.is_empty() {
        bail!("valore da cercare vuoto");
    }
    let start = Instant::now();
    let k = open.config.kind;
    let tables = searchable(open, &req.schema).await?;
    let total = tables.len();
    let limit = req.limit_per_table.unwrap_or(20).clamp(1, 1000);
    let (mut conn, _) = open.new_session_conn().await?;
    apply_schema(&mut conn, Some(&req.schema)).await?;
    let mut matches = 0;
    let mut done = 0;
    for (table, cols) in &tables {
        if cancel.is_cancelled() {
            break;
        }
        emit(SearchEvent::Progress { done, total, table: table.clone() });
        done += 1;
        let Some((cond, names)) = table_where(k, cols, &req.term, req.exact) else { continue };
        let table_ref = open.table_ref(&req.schema, table);
        let sql = match k {
            DbKind::Mssql => format!("SELECT TOP ({limit}) * FROM {table_ref} WHERE {cond}"),
            DbKind::Oracle => {
                let info: Vec<super::meta::ColumnInfo> = cols
                    .iter()
                    .map(|(n, t)| super::meta::ColumnInfo { name: n.clone(), data_type: t.clone(), nullable: true, default: None, primary_key: false, auto_increment: false, generated: false, comment: None })
                    .collect();
                format!("SELECT {} FROM {table_ref} WHERE {cond} FETCH FIRST {limit} ROWS ONLY", super::meta::select_list(k, &info))
            }
            DbKind::Mysql | DbKind::Postgres | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => format!("SELECT * FROM {table_ref} WHERE {cond} LIMIT {limit}"),
        };
        let fut = async {
            match &mut conn {
                SessionConn::Mysql(c) => collect(&mut *c, sql, limit, mysql_cell, |r| r.rows_affected()).await,
                SessionConn::Postgres(c) => collect(&mut *c, sql, limit, pg_cell, |r| r.rows_affected()).await,
                SessionConn::Sqlite(c) => collect(&mut *c, sql, limit, sqlite_cell, |r| r.rows_affected()).await,
                SessionConn::Mssql(c) => super::native::mssql::run_script(c, &sql, limit).await,
                SessionConn::Oracle(c) => c.run_script(&sql, limit, &cancel).await.0,
            }
        };
        // A cancelled scan drops the dedicated connection (and its query) with it.
        let out = tokio::select! {
            o = fut => o,
            _ = cancel.cancelled() => break,
        };
        if let Some(e) = out.error {
            emit(SearchEvent::TableError { table: table.clone(), message: e });
            continue;
        }
        if let Some(rs) = out.results.into_iter().find(|r| !r.rows.is_empty()) {
            matches += rs.rows.len();
            emit(SearchEvent::Match { table: table.clone(), columns: names, result: rs });
        }
    }
    emit(SearchEvent::Done { tables: done, matches, elapsed_ms: start.elapsed().as_millis(), cancelled: cancel.is_cancelled() });
    Ok(())
}

// ---------------------------------------------------------------- structure

const STRUCT_MAX: usize = 2000;

/// An object of the schema whose name, type, comment or definition contains the term.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StructMatch {
    /// table | view | column | index | foreignKey | procedure | function | trigger
    pub kind: String,
    /// Table/view/routine/trigger the match belongs to.
    pub object: String,
    /// What `object` is (table | view | procedure | function | trigger), to open it.
    pub object_kind: String,
    /// Column / index / constraint name.
    pub name: Option<String>,
    /// Column type, index columns, FK target, trigger event, routine arguments.
    pub detail: Option<String>,
    /// nome | dettaglio | commento | definizione
    pub field: String,
    /// Single-line excerpt of the comment/definition around the match.
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructSearch {
    pub matches: Vec<StructMatch>,
    pub truncated: bool,
    /// Catalog queries that failed (e.g. missing privileges): the rest is still searched.
    pub warnings: Vec<String>,
}

/// Catalog queries, each returning: kind, object, object_kind, name, detail, comment, definition.
fn structure_queries(k: DbKind, schema: &str) -> Vec<String> {
    let s = ql(k, schema);
    match k {
        DbKind::Mysql => vec![
            format!(
                "SELECT IF(t.TABLE_TYPE = 'VIEW', 'view', 'table'), t.TABLE_NAME, IF(t.TABLE_TYPE = 'VIEW', 'view', 'table'), NULL, NULL, t.TABLE_COMMENT, v.VIEW_DEFINITION \
                 FROM information_schema.TABLES t LEFT JOIN information_schema.VIEWS v ON v.TABLE_SCHEMA = t.TABLE_SCHEMA AND v.TABLE_NAME = t.TABLE_NAME \
                 WHERE t.TABLE_SCHEMA = {s}"
            ),
            format!(
                "SELECT 'column', c.TABLE_NAME, IF(t.TABLE_TYPE = 'VIEW', 'view', 'table'), c.COLUMN_NAME, c.COLUMN_TYPE, c.COLUMN_COMMENT, \
                 COALESCE(NULLIF(c.GENERATION_EXPRESSION, ''), c.COLUMN_DEFAULT) \
                 FROM information_schema.COLUMNS c JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = c.TABLE_SCHEMA AND t.TABLE_NAME = c.TABLE_NAME \
                 WHERE c.TABLE_SCHEMA = {s} ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION"
            ),
            format!(
                "SELECT 'index', TABLE_NAME, 'table', INDEX_NAME, GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX SEPARATOR ', '), NULL, NULL \
                 FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = {s} GROUP BY TABLE_NAME, INDEX_NAME"
            ),
            format!(
                "SELECT 'foreignKey', TABLE_NAME, 'table', CONSTRAINT_NAME, \
                 CONCAT(GROUP_CONCAT(COLUMN_NAME ORDER BY ORDINAL_POSITION SEPARATOR ', '), ' → ', REFERENCED_TABLE_NAME, '(', GROUP_CONCAT(REFERENCED_COLUMN_NAME ORDER BY ORDINAL_POSITION SEPARATOR ', '), ')'), NULL, NULL \
                 FROM information_schema.KEY_COLUMN_USAGE WHERE TABLE_SCHEMA = {s} AND REFERENCED_TABLE_NAME IS NOT NULL \
                 GROUP BY TABLE_NAME, CONSTRAINT_NAME, REFERENCED_TABLE_NAME"
            ),
            format!(
                "SELECT LOWER(ROUTINE_TYPE), ROUTINE_NAME, LOWER(ROUTINE_TYPE), NULL, NULL, ROUTINE_COMMENT, ROUTINE_DEFINITION \
                 FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = {s}"
            ),
            format!(
                "SELECT 'trigger', TRIGGER_NAME, 'trigger', NULL, CONCAT(ACTION_TIMING, ' ', EVENT_MANIPULATION, ' ON ', EVENT_OBJECT_TABLE), NULL, ACTION_STATEMENT \
                 FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA = {s}"
            ),
        ],
        DbKind::Postgres => {
            let rel = "CASE WHEN c.relkind IN ('v', 'm') THEN 'view' ELSE 'table' END";
            vec![
                format!(
                    "SELECT {rel}, c.relname::text, {rel}, NULL::text, NULL::text, obj_description(c.oid, 'pg_class')::text, \
                     CASE WHEN c.relkind IN ('v', 'm') THEN pg_get_viewdef(c.oid)::text END \
                     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND c.relkind IN ('r', 'p', 'v', 'm', 'f')"
                ),
                format!(
                    "SELECT 'column', c.relname::text, {rel}, a.attname::text, format_type(a.atttypid, a.atttypmod)::text, col_description(c.oid, a.attnum)::text, \
                     pg_get_expr(d.adbin, d.adrelid)::text \
                     FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                     LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                     WHERE n.nspname = {s} AND c.relkind IN ('r', 'p', 'v', 'm', 'f') AND a.attnum > 0 AND NOT a.attisdropped \
                     ORDER BY c.relname, a.attnum"
                ),
                format!("SELECT 'index', tablename::text, 'table', indexname::text, NULL::text, NULL::text, indexdef::text FROM pg_indexes WHERE schemaname = {s}"),
                format!(
                    "SELECT 'foreignKey', c.relname::text, 'table', con.conname::text, pg_get_constraintdef(con.oid)::text, NULL::text, NULL::text \
                     FROM pg_constraint con JOIN pg_class c ON c.oid = con.conrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {s} AND con.contype = 'f'"
                ),
                format!(
                    "SELECT CASE p.prokind WHEN 'p' THEN 'procedure' ELSE 'function' END, p.proname::text, CASE p.prokind WHEN 'p' THEN 'procedure' ELSE 'function' END, \
                     NULL::text, pg_get_function_identity_arguments(p.oid)::text, obj_description(p.oid, 'pg_proc')::text, pg_get_functiondef(p.oid)::text \
                     FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s} AND p.prokind IN ('f', 'p')"
                ),
                format!(
                    "SELECT 'trigger', t.tgname::text, 'trigger', NULL::text, c.relname::text, NULL::text, pg_get_triggerdef(t.oid, true)::text \
                     FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {s} AND NOT t.tgisinternal"
                ),
            ]
        }
        DbKind::Sqlite => vec![
            "SELECT type, name, type, NULL, NULL, NULL, CASE type WHEN 'view' THEN sql END FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%'"
                .into(),
            "SELECT 'column', m.name, m.type, p.name, p.type, NULL, p.dflt_value FROM sqlite_master m JOIN pragma_table_info(m.name) p \
             WHERE m.type IN ('table', 'view') AND m.name NOT LIKE 'sqlite_%' ORDER BY m.name, p.cid"
                .into(),
            "SELECT 'index', tbl_name, 'table', name, NULL, NULL, sql FROM sqlite_master WHERE type = 'index'".into(),
            "SELECT 'foreignKey', m.name, 'table', 'fk ' || f.id, f.\"from\" || ' → ' || f.\"table\" || '(' || f.\"to\" || ')', NULL, NULL \
             FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f WHERE m.type = 'table'"
                .into(),
            "SELECT 'trigger', name, 'trigger', NULL, tbl_name, NULL, sql FROM sqlite_master WHERE type = 'trigger'".into(),
        ],
        DbKind::Mssql => {
            let objs = format!("FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name = {s} AND o.is_ms_shipped = 0");
            let rel = "CASE WHEN o.type = 'V' THEN 'view' ELSE 'table' END";
            let routine = "CASE WHEN o.type = 'P' THEN 'procedure' ELSE 'function' END";
            let comment = |minor: &str| {
                format!("(SELECT CAST(ep.value AS nvarchar(4000)) FROM sys.extended_properties ep WHERE ep.class = 1 AND ep.major_id = o.object_id AND ep.minor_id = {minor} AND ep.name = 'MS_Description')")
            };
            vec![
                format!(
                    "SELECT {rel}, o.name, {rel}, NULL, NULL, {}, CASE WHEN o.type = 'V' THEN OBJECT_DEFINITION(o.object_id) END {objs} AND o.type IN ('U', 'V')",
                    comment("0")
                ),
                format!(
                    "SELECT 'column', o.name, {rel}, c.name, ty.name, {}, OBJECT_DEFINITION(c.default_object_id) \
                     FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id JOIN sys.objects o ON o.object_id = c.object_id \
                     JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name = {s} AND o.is_ms_shipped = 0 AND o.type IN ('U', 'V') ORDER BY o.name, c.column_id",
                    comment("c.column_id")
                ),
                format!("SELECT 'index', o.name, 'table', i.name, i.type_desc, NULL, NULL FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name = {s} AND o.type = 'U' AND i.type > 0"),
                format!(
                    "SELECT 'foreignKey', OBJECT_NAME(fk.parent_object_id), 'table', fk.name, '→ ' + OBJECT_SCHEMA_NAME(fk.referenced_object_id) + '.' + OBJECT_NAME(fk.referenced_object_id), NULL, NULL \
                     FROM sys.foreign_keys fk JOIN sys.schemas s ON s.schema_id = fk.schema_id WHERE s.name = {s}"
                ),
                format!("SELECT {routine}, o.name, {routine}, NULL, NULL, NULL, OBJECT_DEFINITION(o.object_id) {objs} AND o.type IN ('P', 'FN', 'IF', 'TF')"),
                format!("SELECT 'trigger', o.name, 'trigger', NULL, OBJECT_NAME(o.parent_object_id), NULL, OBJECT_DEFINITION(o.object_id) {objs} AND o.type = 'TR'"),
            ]
        }
        DbKind::Oracle => vec![
            format!(
                "SELECT LOWER(c.table_type), c.table_name, LOWER(c.table_type), NULL, NULL, c.comments, NULL FROM all_tab_comments c \
                 WHERE c.owner = {s} AND c.table_type IN ('TABLE', 'VIEW') AND c.table_name NOT LIKE 'BIN$%'"
            ),
            format!(
                "SELECT 'column', c.table_name, CASE WHEN v.view_name IS NULL THEN 'table' ELSE 'view' END, c.column_name, c.data_type, cc.comments, NULL \
                 FROM all_tab_columns c LEFT JOIN all_col_comments cc ON cc.owner = c.owner AND cc.table_name = c.table_name AND cc.column_name = c.column_name \
                 LEFT JOIN all_views v ON v.owner = c.owner AND v.view_name = c.table_name WHERE c.owner = {s} AND c.table_name NOT LIKE 'BIN$%' ORDER BY c.table_name, c.column_id"
            ),
            format!(
                "SELECT 'index', i.table_name, 'table', i.index_name, LISTAGG(ic.column_name, ', ') WITHIN GROUP (ORDER BY ic.column_position), NULL, NULL \
                 FROM all_indexes i JOIN all_ind_columns ic ON ic.index_owner = i.owner AND ic.index_name = i.index_name \
                 WHERE i.owner = {s} GROUP BY i.table_name, i.index_name"
            ),
            format!(
                "SELECT 'foreignKey', c.table_name, 'table', c.constraint_name, '→ ' || r.owner || '.' || r.table_name, NULL, NULL FROM all_constraints c \
                 JOIN all_constraints r ON r.owner = c.r_owner AND r.constraint_name = c.r_constraint_name WHERE c.owner = {s} AND c.constraint_type = 'R'"
            ),
            format!(
                "SELECT CASE object_type WHEN 'FUNCTION' THEN 'function' ELSE 'procedure' END, object_name, CASE object_type WHEN 'FUNCTION' THEN 'function' ELSE 'procedure' END, \
                 NULL, LOWER(object_type), NULL, NULL FROM all_objects WHERE owner = {s} AND object_type IN ('PROCEDURE', 'FUNCTION', 'PACKAGE')"
            ),
            format!("SELECT 'trigger', trigger_name, 'trigger', NULL, triggering_event || ' ON ' || table_name, description, NULL FROM all_triggers WHERE owner = {s}"),
        ],
        DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => vec![],
    }
}

/// One-line excerpt (≤ ~140 chars) of `text` around the first occurrence of `needle_lc`.
fn excerpt(text: &str, needle_lc: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    let nl: Vec<char> = needle_lc.chars().collect();
    // Lowercasing can change length for a few scripts: fall back to the start then.
    let at = if lower.len() == chars.len() { lower.windows(nl.len().max(1)).position(|w| w == nl.as_slice()).unwrap_or(0) } else { 0 };
    let start = at.saturating_sub(50);
    let end = (at + nl.len() + 90).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

/// Classifies a catalog row: which field contains `needle_lc` (name first).
fn match_row(row: &[Option<String>], needle_lc: &str) -> Option<StructMatch> {
    let get = |i: usize| row.get(i).cloned().flatten();
    let has = |v: &Option<String>| v.as_deref().is_some_and(|t| t.to_lowercase().contains(needle_lc));
    let (kind, object, object_kind) = (get(0)?, get(1)?, get(2).unwrap_or_default());
    let (name, detail, comment, def) = (get(3), get(4), get(5).filter(|c| !c.is_empty()), get(6));
    // Columns/indexes match on their own name, not on the table's.
    let own = if name.is_some() { name.clone() } else { Some(object.clone()) };
    let (field, snippet) = if has(&own) {
        ("nome", None)
    } else if has(&detail) {
        ("dettaglio", None)
    } else if has(&comment) {
        ("commento", comment.as_deref().map(|c| excerpt(c, needle_lc)))
    } else if has(&def) {
        ("definizione", def.as_deref().map(|d| excerpt(d, needle_lc)))
    } else {
        return None;
    };
    Some(StructMatch { kind, object, object_kind, name, detail, field: field.into(), snippet })
}

/// Searches the schema catalog (names, types, comments, defaults, view/routine/trigger
/// definitions). Read-only metadata queries: cheap even in production.
pub async fn search_structure(open: &OpenConnection, schema: &str, term: &str) -> Result<StructSearch> {
    let needle = term.trim().to_lowercase();
    if needle.is_empty() {
        bail!("testo da cercare vuoto");
    }
    let mut out = StructSearch { matches: Vec::new(), truncated: false, warnings: Vec::new() };
    for sql in structure_queries(open.config.kind, schema) {
        // A catalog we cannot read (privileges, old versions) must not hide the others.
        let rs = match open.fetch(sql, 200_000).await {
            Ok(rs) => rs,
            Err(e) => {
                out.warnings.push(format!("{e:#}"));
                continue;
            }
        };
        for row in &rs.rows {
            if let Some(m) = match_row(row, &needle) {
                if out.matches.len() >= STRUCT_MAX {
                    out.truncated = true;
                    return Ok(out);
                }
                out.matches.push(m);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(v: &[Option<&str>]) -> Vec<Option<String>> {
        v.iter().map(|x| x.map(String::from)).collect()
    }

    #[test]
    fn structure_rows() {
        let col = row(&[Some("column"), Some("orders"), Some("table"), Some("customer_id"), Some("bigint"), Some(""), None]);
        assert_eq!(match_row(&col, "customer").unwrap().field, "nome");
        assert!(match_row(&col, "orders").is_none(), "a column must not match on its table's name");
        assert_eq!(match_row(&col, "bigint").unwrap().field, "dettaglio");
        let proc = row(&[Some("procedure"), Some("close_day"), Some("procedure"), None, None, None, Some("BEGIN\n  UPDATE   orders SET closed = 1;\nEND")]);
        let m = match_row(&proc, "orders").unwrap();
        assert_eq!((m.field.as_str(), m.snippet.as_deref()), ("definizione", Some("BEGIN UPDATE orders SET closed = 1; END")));
        let t = row(&[Some("table"), Some("Orders"), Some("table"), None, None, Some("Ordini dei clienti"), None]);
        assert_eq!(match_row(&t, "orders").unwrap().field, "nome");
        assert_eq!(match_row(&t, "clienti").unwrap().snippet.as_deref(), Some("Ordini dei clienti"));
        let long = format!("{} needle {}", "a".repeat(200), "b".repeat(200));
        let e = excerpt(&long, "needle");
        assert!(e.starts_with('…') && e.ends_with('…') && e.contains("needle") && e.chars().count() < 160, "{e}");
    }

    #[test]
    fn where_per_dialect() {
        let cols = vec![("id".to_string(), "bigint".to_string()), ("email".to_string(), "varchar".to_string()), ("data".to_string(), "json".to_string())];
        let (w, n) = table_where(DbKind::Mysql, &cols, "a_b", false).unwrap();
        assert_eq!(w, "`email` LIKE '%a!_b%' ESCAPE '!' OR `data` LIKE '%a!_b%' ESCAPE '!'");
        assert_eq!(n, ["email", "data"]);
        let (w, n) = table_where(DbKind::Postgres, &cols, "42", true).unwrap();
        assert_eq!(w, "\"id\" = 42 OR \"email\" = '42' OR CAST(\"data\" AS TEXT) = '42'");
        assert_eq!(n.len(), 3);
        assert!(table_where(DbKind::Mysql, &[("id".into(), "int".into())], "abc", false).is_none());
    }
}
