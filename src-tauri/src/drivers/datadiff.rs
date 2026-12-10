//! Row-level comparison of a table on two connections, by primary key.
//!
//! Side A is streamed into a map key → hash of the compared columns; side B is streamed
//! against it. No ORDER BY is needed, so different collations / engines do not matter.
//! Memory: one entry per row of A (key values + 8 bytes).
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::copy::keys_where;
use super::meta::ColumnInfo;
use super::sql::{quote_ident, Cell};
use super::stream::{spawn_reader, ReadMsg, Val};
use super::OpenConnection;
use crate::jobs::Progress;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDiffRequest {
    pub a_schema: String,
    pub a_table: String,
    pub b_schema: String,
    pub b_table: String,
    /// Optional WHERE applied to both sides.
    #[serde(default)]
    pub filter: Option<String>,
    /// Max rows listed per category (counts are always exact).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    OnlyA,
    OnlyB,
    Different,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffRow {
    pub kind: DiffKind,
    /// Values of the key columns.
    pub key: Vec<Cell>,
    /// Different rows: the columns that differ, with the value on each side.
    pub changed: Vec<String>,
    pub a: Vec<Cell>,
    pub b: Vec<Cell>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DataDiff {
    pub key_columns: Vec<String>,
    /// Non-key columns present on both sides (the ones compared).
    pub columns: Vec<String>,
    pub only_a_columns: Vec<String>,
    pub only_b_columns: Vec<String>,
    pub rows_a: u64,
    pub rows_b: u64,
    pub identical: u64,
    pub different: u64,
    pub only_a: u64,
    pub only_b: u64,
    pub rows: Vec<DiffRow>,
    /// Some category has more rows than `limit`.
    pub truncated: bool,
}

fn cell(v: &Val) -> Cell {
    match v {
        Val::Null => None,
        Val::Text(s) => Some(s.clone()),
        Val::Bytes(b) => Some(format!("0x{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())),
    }
}

fn row_hash(vals: &[Val]) -> u64 {
    let mut h = DefaultHasher::new();
    vals.hash(&mut h);
    h.finish()
}

/// Columns of B matched to A by name (case-insensitive).
struct Plan {
    key_a: Vec<String>,
    key_b: Vec<String>,
    cmp_a: Vec<String>,
    cmp_b: Vec<String>,
    only_a: Vec<String>,
    only_b: Vec<String>,
}

fn plan(a: &[ColumnInfo], b: &[ColumnInfo]) -> Result<Plan> {
    let find = |name: &str| b.iter().find(|c| c.name.eq_ignore_ascii_case(name));
    let key_a: Vec<String> = a.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
    if key_a.is_empty() {
        bail!("la tabella A non ha una chiave primaria: impossibile abbinare le righe");
    }
    let mut key_b = vec![];
    for k in &key_a {
        match find(k) {
            Some(c) if c.primary_key => key_b.push(c.name.clone()),
            _ => bail!("le chiavi primarie non coincidono: {k} non è chiave anche in B"),
        }
    }
    if b.iter().filter(|c| c.primary_key).count() != key_b.len() {
        bail!("le chiavi primarie non coincidono fra A e B");
    }
    let (mut cmp_a, mut cmp_b, mut only_a) = (vec![], vec![], vec![]);
    for c in a.iter().filter(|c| !c.primary_key) {
        match find(&c.name) {
            Some(x) => {
                cmp_a.push(c.name.clone());
                cmp_b.push(x.name.clone());
            }
            None => only_a.push(c.name.clone()),
        }
    }
    let only_b = b
        .iter()
        .filter(|c| !c.primary_key && !a.iter().any(|x| x.name.eq_ignore_ascii_case(&c.name)))
        .map(|c| c.name.clone())
        .collect();
    Ok(Plan { key_a, key_b, cmp_a, cmp_b, only_a, only_b })
}

fn select(conn: &OpenConnection, schema: &str, table: &str, cols: &[String], filter: Option<&str>) -> String {
    let k = conn.config.kind;
    let list: Vec<String> = cols.iter().map(|c| quote_ident(k, c)).collect();
    let mut sql = format!("SELECT {} FROM {}", list.join(", "), conn.table_ref(schema, table));
    if let Some(f) = filter {
        sql.push_str(&format!(" WHERE {f}"));
    }
    sql
}

/// Rows of A held in memory at most (~0.5–1 GB).
const MAX_ROWS: u64 = 5_000_000;

pub async fn data_diff(a: Arc<OpenConnection>, b: Arc<OpenConnection>, req: DataDiffRequest, cancel: CancellationToken, p: &mut Progress) -> Result<DataDiff> {
    let limit = req.limit.unwrap_or(1000).max(1);
    let cols_a = a.columns(&req.a_schema, &req.a_table).await.context("colonne di A")?;
    let cols_b = b.columns(&req.b_schema, &req.b_table).await.context("colonne di B")?;
    let pl = plan(&cols_a, &cols_b)?;
    let nk = pl.key_a.len();
    let filter = req.filter.as_deref().map(str::trim).filter(|f| !f.is_empty());
    let count = |c: &Arc<OpenConnection>, s: &str, t: &str| {
        let (c, s, t, f) = (c.clone(), s.to_string(), t.to_string(), filter.map(String::from));
        async move { c.count_rows(&s, &t, f.as_deref()).await.ok().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) }
    };
    let rows_a = count(&a, &req.a_schema, &req.a_table).await;
    // Side A is kept in memory (~100 bytes per row): refuse what would weigh gigabytes.
    if rows_a > MAX_ROWS {
        bail!("la tabella A ha {rows_a} righe: oltre {MAX_ROWS} il confronto userebbe troppa memoria, aggiungi un filtro (es. per data o per intervallo di id)");
    }
    p.total = Some(rows_a + count(&b, &req.b_schema, &req.b_table).await);
    let mut out = DataDiff {
        key_columns: pl.key_a.clone(),
        columns: pl.cmp_a.clone(),
        only_a_columns: pl.only_a.clone(),
        only_b_columns: pl.only_b.clone(),
        ..Default::default()
    };

    // A → map.
    p.send(Some(format!("lettura di {} (A)", req.a_table)));
    let cols: Vec<String> = pl.key_a.iter().chain(&pl.cmp_a).cloned().collect();
    let mut rx = spawn_reader(a.clone(), Some(req.a_schema.clone()), select(&a, &req.a_schema, &req.a_table, &cols, filter), 2000, cancel.clone());
    let mut map: HashMap<Vec<Val>, u64> = HashMap::new();
    while let Some(msg) = rx.recv().await {
        let ReadMsg::Rows(rows) = msg? else { continue };
        for mut r in rows {
            let rest = r.split_off(nk);
            map.insert(r, row_hash(&rest));
            out.rows_a += 1;
        }
        p.rows = out.rows_a;
        p.tick();
    }
    if cancel.is_cancelled() {
        bail!("operazione annullata");
    }

    // B against the map.
    p.send(Some(format!("confronto con {} (B)", req.b_table)));
    let cols: Vec<String> = pl.key_b.iter().chain(&pl.cmp_b).cloned().collect();
    let mut rx = spawn_reader(b.clone(), Some(req.b_schema.clone()), select(&b, &req.b_schema, &req.b_table, &cols, filter), 2000, cancel.clone());
    let mut changed: Vec<(Vec<Val>, Vec<Val>)> = vec![];
    while let Some(msg) = rx.recv().await {
        let ReadMsg::Rows(rows) = msg? else { continue };
        for mut r in rows {
            out.rows_b += 1;
            let rest = r.split_off(nk);
            match map.remove(&r) {
                Some(h) if h == row_hash(&rest) => out.identical += 1,
                Some(_) => {
                    out.different += 1;
                    if changed.len() < limit {
                        changed.push((r, rest));
                    }
                }
                None => {
                    out.only_b += 1;
                    if out.only_b as usize <= limit {
                        out.rows.push(DiffRow { kind: DiffKind::OnlyB, key: r.iter().map(cell).collect(), changed: vec![], a: vec![], b: vec![] });
                    }
                }
            }
        }
        p.rows = out.rows_a + out.rows_b;
        p.tick();
    }
    if cancel.is_cancelled() {
        bail!("operazione annullata");
    }
    out.only_a = map.len() as u64;
    let mut only_a: Vec<Vec<Val>> = map.into_keys().take(limit).collect();
    only_a.sort();
    out.rows.extend(only_a.into_iter().map(|k| DiffRow { kind: DiffKind::OnlyA, key: k.iter().map(cell).collect(), changed: vec![], a: vec![], b: vec![] }));

    // Different rows: read A's values back to say which columns differ.
    p.send(Some("dettaglio delle differenze".into()));
    let ka = a.config.kind;
    let cols: Vec<String> = pl.key_a.iter().chain(&pl.cmp_a).cloned().collect();
    for chunk in changed.chunks(300) {
        let keys: Vec<_> = chunk.iter().map(|(k, _)| pl.key_a.iter().cloned().zip(k.iter().map(cell)).collect()).collect();
        let w = keys_where(ka, &keys)?;
        let w = match filter {
            Some(f) => format!("({f}) AND ({w})"),
            None => w,
        };
        let mut rx = spawn_reader(a.clone(), Some(req.a_schema.clone()), select(&a, &req.a_schema, &req.a_table, &cols, Some(&w)), 1000, cancel.clone());
        let mut found: HashMap<Vec<Val>, Vec<Val>> = HashMap::new();
        while let Some(msg) = rx.recv().await {
            let ReadMsg::Rows(rows) = msg? else { continue };
            for mut r in rows {
                let rest = r.split_off(nk);
                found.insert(r, rest);
            }
        }
        for (key, vb) in chunk {
            let Some(va) = found.get(key) else { continue };
            let idx: Vec<usize> = (0..vb.len()).filter(|&i| va.get(i) != vb.get(i)).collect();
            out.rows.push(DiffRow {
                kind: DiffKind::Different,
                key: key.iter().map(cell).collect(),
                changed: idx.iter().map(|&i| pl.cmp_a[i].clone()).collect(),
                a: idx.iter().map(|&i| cell(&va[i])).collect(),
                b: idx.iter().map(|&i| cell(&vb[i])).collect(),
            });
        }
    }
    out.truncated = [out.only_a, out.only_b, out.different].iter().any(|&n| n as usize > limit);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(n: &str, pk: bool) -> ColumnInfo {
        ColumnInfo { name: n.into(), data_type: "text".into(), nullable: true, default: None, primary_key: pk, auto_increment: false, generated: false, comment: None }
    }

    #[test]
    fn plans_columns() {
        let p = plan(&[c("id", true), c("name", false), c("old", false)], &[c("ID", true), c("Name", false), c("new", false)]).unwrap();
        assert_eq!((p.key_a, p.key_b), (vec!["id".to_string()], vec!["ID".to_string()]));
        assert_eq!((p.cmp_a, p.cmp_b), (vec!["name".to_string()], vec!["Name".to_string()]));
        assert_eq!((p.only_a, p.only_b), (vec!["old".to_string()], vec!["new".to_string()]));
        assert!(plan(&[c("id", false)], &[c("id", true)]).is_err());
        assert!(plan(&[c("id", true)], &[c("id", false)]).is_err());
        assert!(plan(&[c("id", true)], &[c("id", true), c("x", true)]).is_err());
    }
}
