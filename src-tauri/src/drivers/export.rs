//! Streams a query result to a CSV / JSON / SQL INSERT file.
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use super::sql::{quote_ident, quote_lit, ColumnMeta};
use super::stream::{is_numeric_type, is_plain_number, spawn_reader, to_hex, ReadMsg, Val};
use super::OpenConnection;
use crate::jobs::Progress;
use crate::model::DbKind;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
    Sql,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub schema: Option<String>,
    pub sql: String,
    pub format: ExportFormat,
    pub path: String,
    /// Table name used in INSERT statements.
    pub table_name: Option<String>,
    /// CSV field separator (default ",").
    pub separator: Option<String>,
}

const INSERT_BATCH: usize = 100;

pub struct Writer<W: Write> {
    out: W,
    format: ExportFormat,
    kind: DbKind,
    cols: Vec<ColumnMeta>,
    numeric: Vec<bool>,
    table: String,
    sep: String,
    rows: u64,
    in_insert: usize,
}

fn csv_field(v: &Val, sep: &str) -> String {
    let s = match v {
        Val::Null => return String::new(),
        Val::Text(s) => s.clone(),
        Val::Bytes(b) => format!("0x{}", to_hex(b)),
    };
    if s.contains(sep) || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

impl<W: Write> Writer<W> {
    pub fn new(out: W, format: ExportFormat, kind: DbKind, table: &str, sep: &str) -> Self {
        Self {
            out,
            format,
            kind,
            cols: vec![],
            numeric: vec![],
            table: table.to_string(),
            sep: sep.to_string(),
            rows: 0,
            in_insert: 0,
        }
    }

    pub fn columns(&mut self, cols: Vec<ColumnMeta>) -> Result<()> {
        self.numeric = cols.iter().map(|c| is_numeric_type(&c.type_name)).collect();
        self.cols = cols;
        match self.format {
            // BOM: Excel on macOS otherwise reads UTF-8 as Mac Roman.
            ExportFormat::Csv => {
                let header: Vec<_> = self.cols.iter().map(|c| csv_field(&Val::Text(c.name.clone()), &self.sep)).collect();
                write!(self.out, "\u{feff}{}\r\n", header.join(&self.sep))?;
            }
            ExportFormat::Json => write!(self.out, "[")?,
            ExportFormat::Sql => {}
        }
        Ok(())
    }

    fn sql_value(&self, i: usize, v: &Val) -> String {
        match v {
            Val::Null => "NULL".into(),
            Val::Text(s) if self.numeric[i] && is_plain_number(s) => s.clone(),
            Val::Text(s) => quote_lit(self.kind, s),
            Val::Bytes(b) => match self.kind {
                DbKind::Postgres => format!("'\\x{}'::bytea", to_hex(b)),
                DbKind::Mssql => format!("0x{}", to_hex(b)),
                DbKind::Oracle => format!("HEXTORAW('{}')", to_hex(b)),
                DbKind::Mysql | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => format!("X'{}'", to_hex(b)),
            },
        }
    }

    fn json_value(&self, i: usize, v: &Val) -> String {
        match v {
            Val::Null => "null".into(),
            Val::Text(s) if self.numeric[i] && is_plain_number(s) => s.clone(),
            Val::Text(s) if self.cols[i].type_name.eq_ignore_ascii_case("BOOL") && (s == "t" || s == "f" || s == "true" || s == "false") => {
                (s.starts_with('t')).to_string()
            }
            Val::Text(s) => serde_json::to_string(s).unwrap_or_default(),
            Val::Bytes(b) => format!("\"0x{}\"", to_hex(b)),
        }
    }

    pub fn row(&mut self, row: &[Val]) -> Result<()> {
        match self.format {
            ExportFormat::Csv => {
                let f: Vec<_> = row.iter().map(|v| csv_field(v, &self.sep)).collect();
                write!(self.out, "{}\r\n", f.join(&self.sep))?;
            }
            ExportFormat::Json => {
                let fields: Vec<_> = row
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("{}:{}", serde_json::to_string(&self.cols[i].name).unwrap_or_default(), self.json_value(i, v)))
                    .collect();
                write!(self.out, "{}\n  {{{}}}", if self.rows == 0 { "" } else { "," }, fields.join(","))?;
            }
            ExportFormat::Sql => {
                if self.in_insert == 0 {
                    let cols: Vec<_> = self.cols.iter().map(|c| quote_ident(self.kind, &c.name)).collect();
                    writeln!(self.out, "INSERT INTO {} ({}) VALUES", quote_ident(self.kind, &self.table), cols.join(", "))?;
                } else {
                    writeln!(self.out, ",")?;
                }
                let vals: Vec<_> = row.iter().enumerate().map(|(i, v)| self.sql_value(i, v)).collect();
                write!(self.out, "({})", vals.join(", "))?;
                self.in_insert += 1;
                // Oracle before 23ai has no multi-row VALUES: one INSERT per row.
                if self.in_insert >= INSERT_BATCH || self.kind == DbKind::Oracle {
                    writeln!(self.out, ";")?;
                    self.in_insert = 0;
                }
            }
        }
        self.rows += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<W> {
        match self.format {
            ExportFormat::Json => writeln!(self.out, "{}]", if self.rows > 0 { "\n" } else { "" })?,
            ExportFormat::Sql if self.in_insert > 0 => writeln!(self.out, ";")?,
            _ => {}
        }
        self.out.flush()?;
        Ok(self.out)
    }
}

/// Counts bytes written, for progress.
struct Counting<W: Write> {
    inner: W,
    n: Arc<std::sync::atomic::AtomicU64>,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.n.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Streams the rows of `sql` into `w`, updating rows/bytes progress.
async fn copy_rows<W: Write>(
    open: &Arc<OpenConnection>,
    schema: Option<String>,
    sql: String,
    w: &mut Writer<W>,
    cancel: &CancellationToken,
    p: &mut Progress,
    written: &std::sync::atomic::AtomicU64,
) -> Result<()> {
    let mut rx = spawn_reader(open.clone(), schema, sql, 1000, cancel.clone());
    let mut got_cols = false;
    while let Some(msg) = rx.recv().await {
        match msg? {
            ReadMsg::Columns(c) => {
                w.columns(c)?;
                got_cols = true;
            }
            ReadMsg::Rows(rows) => {
                for r in &rows {
                    w.row(r)?;
                }
                p.rows += rows.len() as u64;
                p.bytes = written.load(std::sync::atomic::Ordering::Relaxed);
                p.tick();
            }
        }
    }
    if cancel.is_cancelled() {
        bail!("operazione annullata");
    }
    if !got_cols {
        w.columns(vec![])?;
    }
    Ok(())
}

/// File name of a table inside the archive: no path separators or control characters.
fn entry_name(table: &str, ext: &str) -> String {
    let clean: String = table.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect();
    format!("{clean}.{ext}")
}

/// Exports whole tables to a .zip with one CSV/JSON file per table (written as
/// `<path>.part`, renamed at the end). Table data only: no structure.
#[allow(clippy::too_many_arguments)]
pub async fn export_tables_zip(
    open: Arc<OpenConnection>,
    schema: &str,
    tables: &[String],
    format: ExportFormat,
    sep: &str,
    path: &str,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<()> {
    let kind = open.config.kind;
    if kind == DbKind::Redis {
        bail!("export non disponibile per Redis");
    }
    if tables.is_empty() {
        bail!("nessuna tabella da esportare");
    }
    let (ext, format) = match format {
        ExportFormat::Csv => ("csv", ExportFormat::Csv),
        ExportFormat::Json => ("json", ExportFormat::Json),
        ExportFormat::Sql => bail!("formato non supportato nell'archivio"),
    };
    let sep = if sep.is_empty() { "," } else { sep };
    let path = PathBuf::from(path);
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let file = std::fs::File::create(&part).with_context(|| format!("creazione {}", part.display()))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::with_capacity(1 << 20, file));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    let written = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let sqlite = kind == DbKind::Sqlite;

    let result: Result<()> = async {
        let mut names = std::collections::HashSet::new();
        for t in tables {
            let mut name = entry_name(t, ext);
            let mut n = 2;
            while !names.insert(name.clone()) {
                name = entry_name(&format!("{t}_{n}"), ext);
                n += 1;
            }
            zip.start_file(name, opts)?;
            let qualified = if sqlite { quote_ident(kind, t) } else { format!("{}.{}", quote_ident(kind, schema), quote_ident(kind, t)) };
            let out = Counting { inner: &mut zip, n: written.clone() };
            let mut w = Writer::new(out, format, kind, t, sep);
            let schema_opt = if sqlite { None } else { Some(schema.to_string()) };
            // Progress shows uncompressed bytes across all tables.
            let r = copy_rows(&open, schema_opt, format!("SELECT * FROM {qualified}"), &mut w, &cancel, p, &written).await;
            let f = w.finish();
            r.with_context(|| format!("tabella {t}"))?;
            f?;
            p.bytes = written.load(std::sync::atomic::Ordering::Relaxed);
        }
        zip.finish()?.flush()?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            std::fs::rename(&part, &path)?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Runs the export; the file is written as `<path>.part` and renamed at the end.
pub async fn export(open: Arc<OpenConnection>, req: ExportRequest, cancel: CancellationToken, p: &mut Progress) -> Result<()> {
    if open.config.kind == DbKind::Redis {
        bail!("export non disponibile per Redis");
    }
    let path = PathBuf::from(&req.path);
    let part = path.with_extension(format!("{}.part", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let file = std::fs::File::create(&part).with_context(|| format!("creazione {}", part.display()))?;
    let written = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let out = Counting { inner: std::io::BufWriter::with_capacity(256 * 1024, file), n: written.clone() };
    let table = req.table_name.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| "export".into());
    let sep = req.separator.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| ",".into());
    let mut w = Writer::new(out, req.format, open.config.kind, &table, &sep);

    let result = copy_rows(&open, req.schema.clone(), req.sql.clone(), &mut w, &cancel, p, &written).await;
    match result.and_then(|_| w.finish().map(|_| ())) {
        Ok(()) => {
            std::fs::rename(&part, &path)?;
            p.bytes = written.load(std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<ColumnMeta> {
        vec![
            ColumnMeta { name: "id".into(), type_name: "BIGINT".into() },
            ColumnMeta { name: "name".into(), type_name: "VARCHAR".into() },
            ColumnMeta { name: "data".into(), type_name: "BLOB".into() },
        ]
    }

    fn rows() -> Vec<Vec<Val>> {
        vec![
            vec![Val::Text("1".into()), Val::Text("a, \"b\"\nc".into()), Val::Bytes(vec![0xff, 0])],
            vec![Val::Text("2".into()), Val::Null, Val::Text("x'y\\".into())],
        ]
    }

    fn run(format: ExportFormat, kind: DbKind) -> String {
        let mut w = Writer::new(Vec::new(), format, kind, "t", ",");
        w.columns(cols()).unwrap();
        for r in rows() {
            w.row(&r).unwrap();
        }
        String::from_utf8(w.finish().unwrap()).unwrap()
    }

    #[test]
    fn csv() {
        assert_eq!(run(ExportFormat::Csv, DbKind::Mysql), "\u{feff}id,name,data\r\n1,\"a, \"\"b\"\"\nc\",0xff00\r\n2,,x'y\\\r\n");
    }

    #[test]
    fn json() {
        let s = run(ExportFormat::Json, DbKind::Mysql);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v[0]["id"], 1);
        assert_eq!(v[0]["name"], "a, \"b\"\nc");
        assert_eq!(v[0]["data"], "0xff00");
        assert!(v[1]["name"].is_null());
    }

    #[test]
    fn sql() {
        assert_eq!(
            run(ExportFormat::Sql, DbKind::Mysql),
            "INSERT INTO `t` (`id`, `name`, `data`) VALUES\n(1, 'a, \"b\"\nc', X'ff00'),\n(2, NULL, 'x''y\\\\');\n"
        );
        assert!(run(ExportFormat::Sql, DbKind::Postgres).contains("'\\xff00'::bytea"));
        let ora = run(ExportFormat::Sql, DbKind::Oracle);
        assert_eq!(ora.matches("INSERT INTO \"t\"").count(), 2, "{ora}");
        assert!(ora.contains("HEXTORAW('ff00'));"), "{ora}");
        let ms = run(ExportFormat::Sql, DbKind::Mssql);
        assert!(ms.contains("INSERT INTO [t] ([id], [name], [data])") && ms.contains("0xff00") && ms.contains("N'x''y\\'"), "{ms}");
    }
}
