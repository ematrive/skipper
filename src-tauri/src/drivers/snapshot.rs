//! «Annulla in produzione»: the rows an UPDATE or DELETE is about to touch, read by primary key just
//! before the change and kept for a while, so they can be put back (UPDATE where the row still
//! exists, INSERT where it was deleted) through the grid's own edit path.
use std::collections::BTreeMap;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use super::edit::RowEdit;
use super::meta::ColumnInfo;
use super::sql::{quote_ident as qi, quote_lit as ql, Cell};
use super::OpenConnection;
use crate::model::DbKind;

/// At most this many rows (and bytes of JSON) per snapshot: beyond, the change is not undoable.
pub const MAX_ROWS: usize = 5000;
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Snapshots hold customer data: kept for 30 days (the production log for 180).
pub const KEEP_DAYS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
    /// Primary key columns (a subset of `columns`).
    pub pk: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// Why a change cannot be undone (shown in the production log instead of the button).
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Taken(Snapshot),
    /// Nothing matched: nothing to restore.
    Empty,
    NotUndoable(String),
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '`' || c == '"' || c == '[' || c == ']').to_string()
}

/// `db.table` / `"schema"."table"` / `table` → (schema, table), the tab's schema when not written.
pub fn split_table(written: &str, default_schema: &str) -> (String, String) {
    let parts: Vec<&str> = written.split('.').collect();
    match parts.as_slice() {
        [s, t] => (unquote(s), unquote(t)),
        _ => (default_schema.to_string(), unquote(written)),
    }
}

/// `pk1 = 'v' AND pk2 = 'w'` for one key, with literals of the dialect.
pub fn key_where(kind: DbKind, key: &BTreeMap<String, Cell>) -> String {
    key.iter()
        .map(|(k, v)| match v {
            Some(v) => format!("{} = {}", qi(kind, k), ql(kind, v)),
            None => format!("{} IS NULL", qi(kind, k)),
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// The rows of `schema.table` matching `filter` (an SQL condition), with the table's primary key.
pub async fn take(open: &OpenConnection, schema: &str, table: &str, filter: &str) -> Result<Outcome> {
    let cols = open.columns(schema, table).await?;
    let pk: Vec<String> = cols.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
    if pk.is_empty() {
        return Ok(Outcome::NotUndoable(format!("{table} non ha una chiave primaria")));
    }
    let sql = format!("SELECT * FROM {} WHERE {filter}", open.table_ref(schema, table));
    let rs = open.fetch(sql, MAX_ROWS + 1).await?;
    if rs.rows.len() > MAX_ROWS {
        return Ok(Outcome::NotUndoable(format!("tocca più di {MAX_ROWS} righe")));
    }
    if rs.rows.is_empty() {
        return Ok(Outcome::Empty);
    }
    let s = Snapshot { schema: schema.into(), table: table.into(), columns: rs.columns.iter().map(|c| c.name.clone()).collect(), pk, rows: rs.rows };
    if serde_json::to_string(&s)?.len() > MAX_BYTES {
        return Ok(Outcome::NotUndoable(format!("le righe toccate superano {} MB", MAX_BYTES / 1024 / 1024)));
    }
    if !s.pk.iter().all(|p| s.columns.contains(p)) {
        return Ok(Outcome::NotUndoable("chiave primaria non letta".into()));
    }
    Ok(Outcome::Taken(s))
}

fn row_map(s: &Snapshot, row: &[Cell], keep: impl Fn(&str) -> bool) -> BTreeMap<String, Cell> {
    s.columns.iter().zip(row).filter(|(c, _)| keep(c)).map(|(c, v)| (c.clone(), v.clone())).collect()
}

/// The edits that put the snapshot back: UPDATE for rows that still exist (`exists` by primary key),
/// INSERT for the deleted ones. Generated columns are left alone.
pub fn restore_edits(s: &Snapshot, cols: &[ColumnInfo], exists: impl Fn(&BTreeMap<String, Cell>) -> bool) -> Result<Vec<RowEdit>> {
    let generated: Vec<&str> = cols.iter().filter(|c| c.generated).map(|c| c.name.as_str()).collect();
    let known: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
    if let Some(missing) = s.columns.iter().find(|c| !known.contains(&c.as_str())) {
        bail!("la colonna {missing} non esiste più nella tabella: ripristino non possibile");
    }
    let mut out = vec![];
    for row in &s.rows {
        let key = row_map(s, row, |c| s.pk.iter().any(|p| p == c));
        if exists(&key) {
            let values = row_map(s, row, |c| !s.pk.iter().any(|p| p == c) && !generated.contains(&c));
            if !values.is_empty() {
                out.push(RowEdit::Update { key, values });
            }
        } else {
            out.push(RowEdit::Insert { values: row_map(s, row, |c| !generated.contains(&c)) });
        }
    }
    Ok(out)
}

/// Which keys of the snapshot are in the table now.
pub async fn existing_keys(open: &OpenConnection, s: &Snapshot) -> Result<Vec<BTreeMap<String, Cell>>> {
    let kind = open.config.kind;
    let mut out = vec![];
    for chunk in s.rows.chunks(200) {
        let filter = chunk.iter().map(|r| format!("({})", key_where(kind, &row_map(s, r, |c| s.pk.iter().any(|p| p == c))))).collect::<Vec<_>>().join(" OR ");
        let cols = s.pk.iter().map(|p| qi(kind, p)).collect::<Vec<_>>().join(", ");
        let rs = open.fetch(format!("SELECT {cols} FROM {} WHERE {filter}", open.table_ref(&s.schema, &s.table)), chunk.len() + 1).await?;
        for r in rs.rows {
            out.push(s.pk.iter().cloned().zip(r).collect());
        }
    }
    Ok(out)
}

/// UPDATE / DELETE statements of an SQL text that can be snapshotted: (schema, table, condition).
/// Others (INSERT, joins, subqueries, no WHERE) are reported as not undoable.
pub fn targets(sql: &str, default_schema: &str) -> (Vec<(String, String, String)>, Vec<String>) {
    let mut ok = vec![];
    let mut not = vec![];
    for stmt in crate::mcp::readonly::split(sql) {
        let code = crate::mcp::readonly::code_only(&stmt);
        let first = code.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        if !matches!(first.as_str(), "UPDATE" | "DELETE") {
            continue;
        }
        match crate::mcp::readonly::target(&stmt) {
            Some((table, filter)) => {
                let (schema, table) = split_table(&table, default_schema);
                ok.push((schema, table, filter));
            }
            None => not.push(stmt.chars().take(80).collect()),
        }
    }
    (ok, not)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, pk: bool, generated: bool) -> ColumnInfo {
        ColumnInfo { name: name.into(), data_type: "int".into(), nullable: true, default: None, primary_key: pk, auto_increment: false, generated, comment: None }
    }

    #[test]
    fn restore_updates_existing_and_inserts_deleted() {
        let s = Snapshot {
            schema: "app".into(),
            table: "orders".into(),
            columns: vec!["id".into(), "status".into(), "total_gen".into()],
            pk: vec!["id".into()],
            rows: vec![vec![Some("1".into()), Some("new".into()), Some("9".into())], vec![Some("2".into()), None, Some("9".into())]],
        };
        let cols = [col("id", true, false), col("status", false, false), col("total_gen", false, true)];
        let edits = restore_edits(&s, &cols, |k| k.get("id") == Some(&Some("1".into()))).unwrap();
        assert_eq!(edits.len(), 2);
        match &edits[0] {
            RowEdit::Update { key, values } => {
                assert_eq!(key.get("id"), Some(&Some("1".into())));
                assert_eq!(values.len(), 1, "generated columns left alone");
                assert_eq!(values.get("status"), Some(&Some("new".into())));
            }
            e => panic!("{e:?}"),
        }
        match &edits[1] {
            RowEdit::Insert { values } => assert_eq!(values.get("status"), Some(&None)),
            e => panic!("{e:?}"),
        }
        let dropped = [col("id", true, false)];
        assert!(restore_edits(&s, &dropped, |_| true).is_err());
    }

    #[test]
    fn statements_and_keys() {
        let (ok, not) = targets("UPDATE `app`.`orders` SET status = 'x' WHERE id = 3; DELETE FROM t WHERE a > 1; INSERT INTO t VALUES (1); DELETE FROM a JOIN b ON 1 WHERE x = 1", "def");
        assert_eq!(ok, vec![("app".into(), "orders".into(), "id = 3".into()), ("def".into(), "t".into(), "a > 1".into())]);
        assert_eq!(not.len(), 1);
        let mut k = BTreeMap::new();
        k.insert("id".to_string(), Some("4".to_string()));
        k.insert("n".to_string(), None);
        assert_eq!(key_where(DbKind::Mysql, &k), "`id` = '4' AND `n` IS NULL");
    }
}
