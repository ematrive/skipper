//! CSV/TSV import into an existing table: auto-detected delimiter, column mapping,
//! batched multi-row INSERTs (same path as the cross-connection copy).
use std::io::Read;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::copy::{insert_rows, insert_sql};
use super::meta::ColumnInfo;
use super::stream::{apply_schema, Val};
use super::OpenConnection;
use crate::jobs::Progress;
use crate::model::DbKind;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOptions {
    pub path: String,
    /// None = auto-detect among `,` `;` tab `|`.
    pub delimiter: Option<String>,
    #[serde(default = "yes")]
    pub header: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvPreview {
    pub delimiter: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMap {
    /// CSV column index.
    pub index: usize,
    pub target: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub schema: String,
    pub table: String,
    pub csv: CsvOptions,
    pub columns: Vec<ImportMap>,
    #[serde(default)]
    pub empty_as_null: bool,
    #[serde(default)]
    pub truncate: bool,
    pub batch: Option<usize>,
}

/// Picks the delimiter that splits the first line into the most fields.
pub fn detect_delimiter(sample: &str) -> u8 {
    let line = sample.lines().next().unwrap_or("");
    let mut best = (b',', 0usize);
    for &d in b",;\t|" {
        let n = line.matches(d as char).count();
        if n > best.1 {
            best = (d, n);
        }
    }
    best.0
}

fn delimiter(opts: &CsvOptions, sample: &str) -> Result<u8> {
    match opts.delimiter.as_deref() {
        None | Some("") | Some("auto") => Ok(detect_delimiter(sample)),
        Some("\\t") | Some("\t") => Ok(b'\t'),
        Some(d) if d.len() == 1 => Ok(d.as_bytes()[0]),
        Some(d) => bail!("separatore non valido: {d}"),
    }
}

fn reader(opts: &CsvOptions) -> Result<(csv::Reader<std::io::BufReader<std::fs::File>>, u8, u64)> {
    let mut f = std::fs::File::open(&opts.path).with_context(|| format!("apertura {}", opts.path))?;
    let size = f.metadata()?.len();
    let mut head = vec![0u8; 64 * 1024];
    let n = f.read(&mut head)?;
    let sample = String::from_utf8_lossy(&head[..n]).trim_start_matches('\u{feff}').to_string();
    let d = delimiter(opts, &sample)?;
    let f = std::fs::File::open(&opts.path)?;
    let mut buf = std::io::BufReader::new(f);
    // Skip a UTF-8 BOM (Excel).
    {
        use std::io::BufRead;
        let b = buf.fill_buf()?;
        if b.starts_with(&[0xef, 0xbb, 0xbf]) {
            buf.consume(3);
        }
    }
    let r = csv::ReaderBuilder::new().delimiter(d).has_headers(opts.header).flexible(true).from_reader(buf);
    Ok((r, d, size))
}

pub fn preview(opts: &CsvOptions) -> Result<CsvPreview> {
    let (mut r, d, size) = reader(opts)?;
    let mut rows = vec![];
    for rec in r.records().take(20) {
        let rec = rec.context("CSV non valido")?;
        rows.push(rec.iter().map(String::from).collect::<Vec<_>>());
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let headers = if opts.header {
        r.headers()?.iter().map(String::from).collect()
    } else {
        (1..=width).map(|i| format!("colonna {i}")).collect()
    };
    Ok(CsvPreview { delimiter: if d == b'\t' { "\\t".into() } else { (d as char).to_string() }, headers, rows, size })
}

/// Imports the file; returns the number of rows written.
pub async fn import(open: Arc<OpenConnection>, req: ImportRequest, cancel: CancellationToken, p: &mut Progress) -> Result<u64> {
    if req.columns.is_empty() {
        bail!("nessuna colonna da importare");
    }
    let k = open.config.kind;
    let all = open.columns(&req.schema, &req.table).await?;
    let cols: Vec<&ColumnInfo> = req
        .columns
        .iter()
        .map(|m| all.iter().find(|c| c.name == m.target).with_context(|| format!("colonna {} inesistente", m.target)))
        .collect::<Result<_>>()?;
    let table_ref = open.table_ref(&req.schema, &req.table);
    let batch = req.batch.unwrap_or(500).clamp(1, (30_000 / cols.len()).max(1));

    // Blocking CSV reader → bounded channel of batches.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<(Vec<Vec<Val>>, u64, u64)>>(4);
    let opts = req.csv.clone();
    let map: Vec<usize> = req.columns.iter().map(|m| m.index).collect();
    let empty_null = req.empty_as_null;
    let rc = cancel.clone();
    let reader_task = tokio::task::spawn_blocking(move || {
        let run = || -> Result<()> {
            let (mut r, _, size) = reader(&opts)?;
            let mut rows = Vec::with_capacity(batch);
            for (i, rec) in r.records().enumerate() {
                if rc.is_cancelled() {
                    return Ok(());
                }
                let line = i as u64 + 1;
                let rec = rec.with_context(|| format!("CSV non valido alla riga {}", line + opts.header as u64))?;
                rows.push(
                    map.iter()
                        .map(|&i| match rec.get(i) {
                            None => Val::Null,
                            Some("") if empty_null => Val::Null,
                            Some(v) => Val::Text(v.to_string()),
                        })
                        .collect(),
                );
                if rows.len() >= batch {
                    let pos = rec.position().map(|p| p.byte()).unwrap_or(0);
                    if tx.blocking_send(Ok((std::mem::take(&mut rows), pos, size))).is_err() {
                        return Ok(());
                    }
                }
            }
            if !rows.is_empty() {
                let _ = tx.blocking_send(Ok((rows, size, size)));
            }
            Ok(())
        };
        if let Err(e) = run() {
            let _ = tx.blocking_send(Err(e));
        }
    });

    let (mut conn, _) = open.new_session_conn().await.context("connessione di scrittura")?;
    apply_schema(&mut conn, Some(&req.schema)).await?;
    let mut pre: Vec<String> = if req.truncate {
        vec![if k == DbKind::Postgres { format!("TRUNCATE {table_ref}") } else { format!("DELETE FROM {table_ref}") }]
    } else {
        vec![]
    };
    let mut written = 0u64;
    let result: Result<()> = async {
        while let Some(msg) = rx.recv().await {
            if cancel.is_cancelled() {
                bail!("operazione annullata dopo {written} righe");
            }
            let (rows, pos, size) = msg?;
            let n = rows.len() as u64;
            let sql = insert_sql(k, &table_ref, &cols, rows.len());
            insert_rows(&mut conn, k, sql, rows, &cols, std::mem::take(&mut pre))
                .await
                .with_context(|| format!("righe {}–{} del CSV", written + 1, written + n))?;
            written += n;
            p.rows = written;
            p.bytes = pos;
            p.total = Some(size);
            p.tick();
        }
        if cancel.is_cancelled() {
            bail!("operazione annullata dopo {written} righe");
        }
        Ok(())
    }
    .await;
    reader_task.abort();
    result?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiter_detection() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3"), b';');
        assert_eq!(detect_delimiter("a\tb\n"), b'\t');
        assert_eq!(detect_delimiter("a,b,\"c;d\""), b',');
        assert_eq!(detect_delimiter("solo"), b',');
    }

    #[test]
    fn preview_with_bom_and_quotes() {
        let p = std::env::temp_dir().join(format!("connector-csv-{}.csv", uuid::Uuid::new_v4()));
        std::fs::write(&p, "\u{feff}id;nome;nota\r\n1;Àlfa;\"riga\nnuova; con ;\"\r\n2;Beta\r\n").unwrap();
        let pr = preview(&CsvOptions { path: p.to_string_lossy().into(), delimiter: None, header: true }).unwrap();
        assert_eq!(pr.delimiter, ";");
        assert_eq!(pr.headers, ["id", "nome", "nota"]);
        assert_eq!(pr.rows[0], ["1", "Àlfa", "riga\nnuova; con ;"]);
        assert_eq!(pr.rows[1], ["2", "Beta"]);
        let _ = std::fs::remove_file(p);
    }
}
