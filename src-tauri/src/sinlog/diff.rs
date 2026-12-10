//! Schema comparison between two connections: A is the reference, the suggested
//! script makes B look like A (text only, never executed).
use std::collections::BTreeMap;

use anyhow::{bail, Result};
use serde::Serialize;

use crate::drivers::sql::{quote_ident, quote_lit};
use crate::drivers::OpenConnection;
use crate::model::DbKind;

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Col {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Schema {
    /// table -> columns in order
    pub tables: BTreeMap<String, Vec<Col>>,
    /// table -> index name -> definition (unique flag + columns)
    pub indexes: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColDiff {
    pub column: String,
    /// "missing" (only in A), "extra" (only in B), "changed"
    pub change: String,
    pub a: Option<Col>,
    pub b: Option<Col>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexDiff {
    pub index: String,
    pub change: String,
    pub a: Option<String>,
    pub b: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDiff {
    pub table: String,
    pub columns: Vec<ColDiff>,
    pub indexes: Vec<IndexDiff>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiff {
    pub only_in_a: Vec<String>,
    pub only_in_b: Vec<String>,
    pub changed: Vec<TableDiff>,
    pub identical: usize,
    pub script: String,
}

fn norm_type(t: &str) -> String {
    // MySQL 8 drops display widths (int(11) == int).
    let t = t.trim().to_lowercase();
    for p in ["tinyint(", "smallint(", "mediumint(", "int(", "bigint("] {
        if t.starts_with(p)
            && !t.starts_with("tinyint(1)")
            && let Some(end) = t.find(')')
        {
            return format!("{}{}", &t[..p.len() - 1], &t[end + 1..]);
        }
    }
    t
}

fn same(a: &Col, b: &Col) -> bool {
    norm_type(&a.data_type) == norm_type(&b.data_type) && a.nullable == b.nullable && a.default == b.default
}

async fn load(open: &OpenConnection, schema: &str) -> Result<Schema> {
    let k = open.config.kind;
    let lit = quote_lit(k, schema);
    let (cols_sql, idx_sql) = match k {
        DbKind::Mysql => (
            format!(
                "SELECT c.TABLE_NAME, c.COLUMN_NAME, c.COLUMN_TYPE, c.IS_NULLABLE, c.COLUMN_DEFAULT FROM information_schema.COLUMNS c \
                 JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = c.TABLE_SCHEMA AND t.TABLE_NAME = c.TABLE_NAME AND t.TABLE_TYPE = 'BASE TABLE' \
                 WHERE c.TABLE_SCHEMA = {lit} ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION"
            ),
            format!(
                "SELECT TABLE_NAME, INDEX_NAME, CONCAT(IF(NON_UNIQUE = 0, 'UNIQUE ', ''), '(', GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX SEPARATOR ', '), ')') \
                 FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = {lit} GROUP BY TABLE_NAME, INDEX_NAME, NON_UNIQUE"
            ),
        ),
        DbKind::Postgres => (
            format!(
                "SELECT c.relname, a.attname, format_type(a.atttypid, a.atttypmod), CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END, \
                 pg_get_expr(d.adbin, d.adrelid) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid \
                 JOIN pg_namespace n ON n.oid = c.relnamespace LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                 WHERE n.nspname = {lit} AND c.relkind IN ('r', 'p') AND a.attnum > 0 AND NOT a.attisdropped ORDER BY c.relname, a.attnum"
            ),
            format!(
                "SELECT tablename, indexname, regexp_replace(indexdef, '^.* USING ', '') FROM pg_indexes WHERE schemaname = {lit}"
            ),
        ),
        _ => bail!("confronto schemi disponibile per MySQL e Postgres"),
    };
    let mut s = Schema::default();
    for r in open.fetch(cols_sql, 100_000).await?.rows {
        let g = |i: usize| r.get(i).cloned().flatten();
        s.tables.entry(g(0).unwrap_or_default()).or_default().push(Col {
            name: g(1).unwrap_or_default(),
            data_type: g(2).unwrap_or_default(),
            nullable: g(3).as_deref() == Some("YES"),
            default: g(4),
        });
    }
    for r in open.fetch(idx_sql, 100_000).await?.rows {
        let g = |i: usize| r.get(i).cloned().flatten().unwrap_or_default();
        s.indexes.entry(g(0)).or_default().insert(g(1), g(2));
    }
    Ok(s)
}

fn col_def(k: DbKind, c: &Col) -> String {
    let mut s = format!("{} {}", quote_ident(k, &c.name), c.data_type);
    s.push_str(if c.nullable { " NULL" } else { " NOT NULL" });
    if let Some(d) = &c.default {
        let numeric = d.parse::<f64>().is_ok() || d.eq_ignore_ascii_case("CURRENT_TIMESTAMP") || d.ends_with(')');
        s.push_str(&format!(" DEFAULT {}", if numeric || k == DbKind::Postgres { d.clone() } else { quote_lit(k, d) }));
    }
    s
}

pub fn compare(k: DbKind, a: &Schema, b: &Schema) -> SchemaDiff {
    let only_in_a: Vec<String> = a.tables.keys().filter(|t| !b.tables.contains_key(*t)).cloned().collect();
    let only_in_b: Vec<String> = b.tables.keys().filter(|t| !a.tables.contains_key(*t)).cloned().collect();
    let mut changed = vec![];
    let mut identical = 0;
    let mut script = String::new();
    for t in only_in_a.iter() {
        script.push_str(&format!("-- tabella {t} mancante in B: copia la DDL dalla scheda DDL di A\n"));
    }
    for (t, acols) in &a.tables {
        let Some(bcols) = b.tables.get(t) else { continue };
        let mut cols = vec![];
        for c in acols {
            match bcols.iter().find(|x| x.name == c.name) {
                None => cols.push(ColDiff { column: c.name.clone(), change: "missing".into(), a: Some(c.clone()), b: None }),
                Some(x) if !same(c, x) => cols.push(ColDiff { column: c.name.clone(), change: "changed".into(), a: Some(c.clone()), b: Some(x.clone()) }),
                _ => {}
            }
        }
        for x in bcols {
            if !acols.iter().any(|c| c.name == x.name) {
                cols.push(ColDiff { column: x.name.clone(), change: "extra".into(), a: None, b: Some(x.clone()) });
            }
        }
        let empty = BTreeMap::new();
        let (ai, bi) = (a.indexes.get(t).unwrap_or(&empty), b.indexes.get(t).unwrap_or(&empty));
        let mut idx = vec![];
        for (n, d) in ai {
            match bi.get(n) {
                None => idx.push(IndexDiff { index: n.clone(), change: "missing".into(), a: Some(d.clone()), b: None }),
                Some(x) if x != d => idx.push(IndexDiff { index: n.clone(), change: "changed".into(), a: Some(d.clone()), b: Some(x.clone()) }),
                _ => {}
            }
        }
        for (n, d) in bi {
            if !ai.contains_key(n) {
                idx.push(IndexDiff { index: n.clone(), change: "extra".into(), a: None, b: Some(d.clone()) });
            }
        }
        if cols.is_empty() && idx.is_empty() {
            identical += 1;
            continue;
        }
        let tq = quote_ident(k, t);
        for c in &cols {
            match (c.change.as_str(), k) {
                ("missing", _) => script.push_str(&format!("ALTER TABLE {tq} ADD COLUMN {};\n", col_def(k, c.a.as_ref().unwrap()))),
                ("changed", DbKind::Mysql) => script.push_str(&format!("ALTER TABLE {tq} MODIFY COLUMN {};\n", col_def(k, c.a.as_ref().unwrap()))),
                ("changed", _) => script.push_str(&format!(
                    "-- {t}.{}: tipo/nullabilità/default diversi ({} → {})\n",
                    c.column,
                    c.b.as_ref().map(|x| x.data_type.as_str()).unwrap_or(""),
                    c.a.as_ref().map(|x| x.data_type.as_str()).unwrap_or("")
                )),
                _ => script.push_str(&format!("-- ALTER TABLE {tq} DROP COLUMN {}; -- presente solo in B\n", quote_ident(k, &c.column))),
            }
        }
        for i in &idx {
            script.push_str(&format!("-- indice {t}.{}: {} (A: {}, B: {})\n", i.index, i.change, i.a.as_deref().unwrap_or("—"), i.b.as_deref().unwrap_or("—")));
        }
        changed.push(TableDiff { table: t.clone(), columns: cols, indexes: idx });
    }
    for t in &only_in_b {
        script.push_str(&format!("-- tabella {t} presente solo in B\n"));
    }
    SchemaDiff { only_in_a, only_in_b, changed, identical, script }
}

pub async fn schema_diff(a: &OpenConnection, a_schema: &str, b: &OpenConnection, b_schema: &str) -> Result<SchemaDiff> {
    let (sa, sb) = tokio::try_join!(load(a, a_schema), load(b, b_schema))?;
    let k = if a.config.kind == b.config.kind { a.config.kind } else { DbKind::Postgres };
    Ok(compare(k, &sa, &sb))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(n: &str, t: &str, null: bool) -> Col {
        Col { name: n.into(), data_type: t.into(), nullable: null, default: None }
    }

    #[test]
    fn compare_schemas() {
        let mut a = Schema::default();
        let mut b = Schema::default();
        a.tables.insert("jobs".into(), vec![col("id", "bigint unsigned", false), col("queue", "varchar(255)", false), col("note", "text", true)]);
        b.tables.insert("jobs".into(), vec![col("id", "bigint(20) unsigned", false), col("queue", "varchar(100)", false), col("old", "int", true)]);
        a.tables.insert("users".into(), vec![col("id", "int", false)]);
        b.tables.insert("users".into(), vec![col("id", "int(11)", false)]);
        a.tables.insert("only_a".into(), vec![]);
        a.indexes.entry("jobs".into()).or_default().insert("jobs_queue_index".into(), "(queue)".into());
        let d = compare(DbKind::Mysql, &a, &b);
        assert_eq!(d.only_in_a, ["only_a"]);
        assert_eq!(d.identical, 1, "int(11) == int");
        let j = &d.changed[0];
        let ch: Vec<_> = j.columns.iter().map(|c| (c.column.as_str(), c.change.as_str())).collect();
        assert_eq!(ch, [("queue", "changed"), ("note", "missing"), ("old", "extra")]);
        assert_eq!(j.indexes[0].change, "missing");
        assert!(d.script.contains("ALTER TABLE `jobs` MODIFY COLUMN `queue` varchar(255) NOT NULL;"), "{}", d.script);
        assert!(d.script.contains("ALTER TABLE `jobs` ADD COLUMN `note` text NULL;"));
        assert!(d.script.contains("-- ALTER TABLE `jobs` DROP COLUMN `old`;"));
    }
}
