//! InfluxDB 2.x over its HTTP API, read only: buckets, schema (measurements, fields, tags)
//! and Flux queries returned as a table plus one series per Flux table (for charts).
//!
//! Read only on two levels: the manual asks for a read-only token, and before sending a
//! query `check_read_only` rejects imports outside a short allowlist (every output package:
//! http, sql, mqtt, kafka, slack, experimental…) and the built-in `to()`.
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::sql::{Cell, ColumnMeta};
use crate::model::InfluxOptions;

pub struct InfluxHandle {
    http: reqwest::Client,
    base: url::Url,
    token: String,
    /// Organization name used for every request.
    pub org: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfluxBucket {
    pub name: String,
    /// `_monitoring`, `_tasks`.
    pub system: bool,
    /// 0 = forever.
    pub retention_secs: u64,
}

/// A Flux table of the result: rows `start..end`, grouped by `key` (tags, field, measurement).
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InfluxSeries {
    pub key: Vec<(String, String)>,
    pub start: usize,
    pub end: usize,
    /// Index of `_value` in the columns (None after a pivot or a custom projection).
    pub value_col: Option<usize>,
    /// `_value` is double / long / unsignedLong.
    pub numeric: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InfluxResult {
    /// Union of the columns of every table, `typeName` = Flux datatype (`double`, `dateTime:RFC3339`…).
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Cell>>,
    pub series: Vec<InfluxSeries>,
    pub truncated: bool,
    pub elapsed_ms: u128,
}

/// What `schema` lists.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRequest {
    /// `measurements`, `fields`, `tags`, `tagValues`.
    pub what: String,
    pub bucket: String,
    #[serde(default)]
    pub measurement: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    /// Flux duration, e.g. `-30d`.
    #[serde(default)]
    pub start: Option<String>,
    /// Tag filters already chosen (tag, accepted values): narrows the values of the other tags.
    #[serde(default)]
    pub filters: Vec<(String, Vec<String>)>,
}

impl InfluxHandle {
    /// `host:port` is what to dial (the local end of the SSH tunnel when `tunneled`),
    /// `real_host` the Influx host as seen from the server (for TLS).
    pub async fn connect(host: &str, port: u16, real_host: &str, tunneled: bool, token: &str, o: &InfluxOptions) -> Result<(Self, String)> {
        if token.trim().is_empty() {
            bail!("manca il token API (InfluxDB 2.x lo richiede per leggere i dati)");
        }
        let mut builder = reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(300));
        let base = if !o.https {
            format!("http://{}:{port}/", url_host(host))
        } else if tunneled && real_host.parse::<IpAddr>().is_err() {
            // The real name resolves to the tunnel, so TLS checks (and SNI sends) the real name.
            // reqwest prefers a port written in the URL over the overridden address: none here.
            builder = builder.resolve(real_host, std::net::SocketAddr::from(([127, 0, 0, 1], port)));
            format!("https://{real_host}/")
        } else {
            if tunneled && real_host != host {
                // An IP address of the server: the certificate cannot match 127.0.0.1, and
                // rustls with the system roots cannot skip only the name check (reqwest
                // refuses to build the client). Not verified here; the SSH channel is.
                builder = builder.tls_danger_accept_invalid_certs(true);
            }
            format!("https://{}:{port}/", url_host(host))
        };
        if o.tls_insecure {
            builder = builder.tls_danger_accept_invalid_certs(true);
        }
        let mut h = InfluxHandle { http: builder.build()?, base: url::Url::parse(&base).with_context(|| format!("indirizzo non valido: {base}"))?, token: token.trim().to_string(), org: o.org.trim().to_string() };

        // /ping needs no token: tells whether something answers, and which version.
        let resp = h.send(h.http.get(h.url("ping")?), "ping").await?;
        let version = resp.headers().get("x-influxdb-version").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches('v').to_string();
        if version.starts_with("1.") {
            bail!("InfluxDB {version}: è supportata solo la versione 2.x (API v2, token e Flux)");
        }
        if h.org.is_empty() {
            h.org = h.only_org().await?;
        }
        // Checks token and organization.
        h.send(h.authed(Method::GET, "api/v2/buckets", &[("org", &h.org), ("limit", "1")])?, "verifica del token").await?;
        Ok((h, format!("InfluxDB {}", if version.is_empty() { "2.x".into() } else { version })))
    }

    pub fn close(&self) {}

    fn url(&self, path: &str) -> Result<url::Url> {
        Ok(self.base.join(path)?)
    }

    fn authed(&self, method: Method, path: &str, query: &[(&str, &str)]) -> Result<reqwest::RequestBuilder> {
        let mut u = self.url(path)?;
        if !query.is_empty() {
            u.query_pairs_mut().extend_pairs(query);
        }
        Ok(self.http.request(method, u).header("authorization", format!("Token {}", self.token)))
    }

    /// Sends and turns Influx errors (`{"code","message"}`) into readable messages.
    async fn send(&self, rb: reqwest::RequestBuilder, what: &str) -> Result<reqwest::Response> {
        let resp = rb.send().await.map_err(|e| {
            let msg = format!("{e:#}");
            if e.is_connect() || e.is_timeout() {
                anyhow!("{what}: InfluxDB non raggiungibile ({msg})")
            } else {
                anyhow!("{what}: {msg}")
            }
        })?;
        if resp.status().is_success() {
            return Ok(resp);
        }
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let message = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string)).unwrap_or_else(|| body.trim().chars().take(300).collect());
        Err(match status {
            StatusCode::UNAUTHORIZED => anyhow!("token non valido o scaduto ({message})"),
            StatusCode::FORBIDDEN => anyhow!("permesso negato: il token non può leggere ({message})"),
            StatusCode::NOT_FOUND if message.contains("organization") => anyhow!("organizzazione «{}» inesistente o non visibile con questo token", self.org),
            _ => anyhow!("{what}: {status} {message}"),
        })
    }

    async fn json(&self, rb: reqwest::RequestBuilder, what: &str) -> Result<serde_json::Value> {
        let bytes = self.send(rb, what).await?.bytes().await.with_context(|| format!("{what}: lettura della risposta"))?;
        serde_json::from_slice(&bytes).with_context(|| format!("{what}: risposta non valida"))
    }

    /// Organization of a token that sees exactly one.
    async fn only_org(&self) -> Result<String> {
        let v = self.json(self.authed(Method::GET, "api/v2/orgs", &[("limit", "100")])?, "elenco delle organizzazioni").await?;
        let names: Vec<String> = v["orgs"].as_array().into_iter().flatten().filter_map(|o| o["name"].as_str().map(str::to_string)).collect();
        match names.as_slice() {
            [one] => Ok(one.clone()),
            [] => bail!("il token non vede nessuna organizzazione: indicala nel campo «Organizzazione»"),
            many => bail!("il token vede più organizzazioni ({}): indica quale nel campo «Organizzazione»", many.join(", ")),
        }
    }

    pub async fn buckets(&self) -> Result<Vec<InfluxBucket>> {
        let mut out = vec![];
        let mut offset = 0usize;
        loop {
            let off = offset.to_string();
            let v = self.json(self.authed(Method::GET, "api/v2/buckets", &[("org", &self.org), ("limit", "100"), ("offset", &off)])?, "elenco dei bucket").await?;
            let page = v["buckets"].as_array().cloned().unwrap_or_default();
            for b in &page {
                let Some(name) = b["name"].as_str() else { continue };
                out.push(InfluxBucket {
                    name: name.to_string(),
                    system: b["type"].as_str() == Some("system") || name.starts_with('_'),
                    retention_secs: b["retentionRules"].as_array().and_then(|r| r.first()).and_then(|r| r["everySeconds"].as_u64()).unwrap_or(0),
                });
            }
            if page.len() < 100 || offset > 10_000 {
                break;
            }
            offset += page.len();
        }
        out.sort_by(|a, b| a.system.cmp(&b.system).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    }

    /// Measurements, field keys, tag keys or tag values (the `_value` column of a schema query).
    pub async fn schema(&self, r: &SchemaRequest, cancel: &CancellationToken) -> Result<Vec<String>> {
        let flux = schema_flux(r)?;
        let res = self.query(&flux, 100_000, cancel).await?;
        let Some(i) = res.columns.iter().position(|c| c.name == "_value") else { return Ok(vec![]) };
        let mut out: Vec<String> = res.rows.into_iter().filter_map(|mut row| row.get_mut(i).and_then(Option::take)).collect();
        if r.what == "tags" {
            out.retain(|t| !t.starts_with('_'));
        }
        out.sort_by_key(|a| a.to_lowercase());
        out.dedup();
        Ok(out)
    }

    /// Runs a Flux query (after the read-only check), reading at most `max_rows` rows: past
    /// the limit the response is dropped, which also stops the query on the server.
    pub async fn query(&self, flux: &str, max_rows: usize, cancel: &CancellationToken) -> Result<InfluxResult> {
        check_read_only(flux)?;
        let t = Instant::now();
        let body = serde_json::json!({
            "query": flux,
            "type": "flux",
            "dialect": { "annotations": ["datatype", "group", "default"], "header": true, "delimiter": "," }
        });
        let rb = self.authed(Method::POST, "api/v2/query", &[("org", &self.org)])?.header("accept", "application/csv").header("content-type", "application/json").body(serde_json::to_vec(&body)?);
        let run = async {
            let resp = self.send(rb, "query").await?;
            let mut stream = resp.bytes_stream();
            let mut parser = Annotated::new(max_rows);
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.context("lettura del risultato")?;
                if parser.feed(&chunk)? {
                    break;
                }
            }
            parser.finish()
        };
        let mut res = tokio::select! {
            r = run => r?,
            _ = cancel.cancelled() => bail!("query annullata"),
        };
        res.elapsed_ms = t.elapsed().as_millis();
        Ok(res)
    }

    pub async fn ping(&self) -> Result<()> {
        self.send(self.http.get(self.url("ping")?), "ping").await.map(|_| ())
    }
}

fn url_host(h: &str) -> String {
    if h.contains(':') && !h.starts_with('[') { format!("[{h}]") } else { h.to_string() }
}

// ---------------------------------------------------------------- Flux helpers

/// A Flux string literal.
pub fn flux_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '$' => o.push_str("\\$"), // `${` starts an interpolation
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A relative Flux duration like `-30d` / `-1h30m` (the only form accepted from the UI).
fn duration(s: &str) -> Result<&str> {
    let ok = s.strip_prefix('-').is_some_and(|d| {
        let mut digits = false;
        let mut unit = false;
        for c in d.chars() {
            if c.is_ascii_digit() {
                digits = true;
                unit = false;
            } else if c.is_ascii_lowercase() && digits {
                unit = true;
            } else {
                return false;
            }
        }
        unit
    });
    if ok { Ok(s) } else { bail!("intervallo non valido: «{s}» (es. -30d)") }
}

fn record_field(name: &str) -> String {
    format!("r[{}]", flux_str(name))
}

fn schema_flux(r: &SchemaRequest) -> Result<String> {
    let start = duration(r.start.as_deref().unwrap_or("-30d"))?;
    let b = flux_str(&r.bucket);
    let m = || r.measurement.as_deref().filter(|m| !m.is_empty()).map(flux_str).ok_or_else(|| anyhow!("manca la measurement"));
    let head = "import \"influxdata/influxdb/schema\"\n";
    Ok(match r.what.as_str() {
        "measurements" => format!("{head}schema.measurements(bucket: {b}, start: {start})"),
        "fields" => format!("{head}schema.measurementFieldKeys(bucket: {b}, measurement: {}, start: {start})", m()?),
        "tags" => format!("{head}schema.measurementTagKeys(bucket: {b}, measurement: {}, start: {start})", m()?),
        "tagValues" => {
            let tag = r.tag.as_deref().filter(|t| !t.is_empty()).ok_or_else(|| anyhow!("manca il tag"))?;
            let mut pred = vec![format!("r._measurement == {}", m()?)];
            for (k, vals) in r.filters.iter().filter(|(k, v)| k != tag && !v.is_empty()) {
                let alts: Vec<String> = vals.iter().map(|v| format!("{} == {}", record_field(k), flux_str(v))).collect();
                pred.push(format!("({})", alts.join(" or ")));
            }
            format!("{head}schema.tagValues(bucket: {b}, tag: {}, predicate: (r) => {}, start: {start})", flux_str(tag), pred.join(" and "))
        }
        w => bail!("richiesta di schema sconosciuta: {w}"),
    })
}

// ---------------------------------------------------------------- read-only check

/// Packages that only read or compute. Every output package (`http`, `sql`, `mqtt`, `kafka`,
/// `slack`, `influxdata/influxdb` with `wideTo`, `experimental` with `to`…) is outside.
const IMPORTS_ALLOWED: &[&str] = &[
    "influxdata/influxdb/schema",
    "influxdata/influxdb/v1",
    "strings",
    "math",
    "date",
    "timezone",
    "regexp",
    "array",
    "join",
    "types",
    "interpolate",
    "experimental/aggregate",
];

/// The query without comments, and with every string literal emptied (`""`).
fn strip_comments_and_strings(flux: &str) -> String {
    let mut out = String::with_capacity(flux.len());
    let mut chars = flux.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '"' => {
                out.push_str("\"\"");
                let mut esc = false;
                for c in chars.by_ref() {
                    if esc {
                        esc = false;
                    } else if c == '\\' {
                        esc = true;
                    } else if c == '"' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Rejects queries that could write or call out: imports outside `IMPORTS_ALLOWED` and `to()`.
pub fn check_read_only(flux: &str) -> Result<()> {
    // Imports come first in a Flux script: `import "pkg"` or `import alias "pkg"`, one per line.
    let mut imports = 0;
    for line in flux.lines().map(|l| strip_line_comment(l).trim()) {
        if line.is_empty() || line.starts_with("package ") {
            continue;
        }
        let Some(after) = line.strip_prefix("import").filter(|a| a.starts_with(char::is_whitespace) || a.starts_with('"')) else { break };
        let after = after.trim_start();
        let after = if after.starts_with('"') { after } else { after.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_').trim_start() };
        match after.strip_prefix('"').and_then(|a| a.split_once('"')).map(|(p, _)| p) {
            Some(p) if IMPORTS_ALLOWED.contains(&p) => imports += 1,
            Some(p) => bail!("sola lettura: il pacchetto «{p}» non è ammesso (può scrivere o chiamare servizi esterni)"),
            None => bail!("sola lettura: import non riconosciuto: {line}"),
        }
    }
    let code = strip_comments_and_strings(flux);
    // No import hidden further down (Flux would reject it anyway, but don't rely on that).
    let mut rest = code.as_str();
    let mut seen = 0;
    while let Some(i) = find_word(rest, "import") {
        seen += 1;
        rest = &rest[i + 6..];
    }
    if seen != imports {
        bail!("sola lettura: gli import vanno all'inizio della query, uno per riga");
    }
    // The built-in output function `to`, called or aliased (`w = to`). Allowed: `r.to` (a
    // column) and `to:` (a parameter, e.g. `date.add(d: 1h, to: now())`).
    let mut rest = code.as_str();
    while let Some(i) = find_word(rest, "to") {
        let before = rest[..i].trim_end().chars().last();
        let after = rest[i + 2..].trim_start();
        if before != Some('.') && !after.starts_with(':') {
            bail!("sola lettura: la funzione to() scrive dati e non è ammessa");
        }
        rest = &rest[i + 2..];
    }
    Ok(())
}

/// The line without a `//` comment (outside strings).
fn strip_line_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut esc = false;
    let b = line.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
    }
    line
}

/// Byte offset of `word` as a whole identifier.
fn find_word(s: &str, word: &str) -> Option<usize> {
    let ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut from = 0;
    while let Some(j) = s[from..].find(word) {
        let i = from + j;
        if !ident(s[..i].chars().last()) && !ident(s[i + word.len()..].chars().next()) {
            return Some(i);
        }
        from = i + word.len();
    }
    None
}

// ---------------------------------------------------------------- annotated CSV

/// Streaming CSV record splitter (RFC 4180: quotes, `""`, newlines inside quotes, CRLF).
#[derive(Default)]
struct CsvSplitter {
    field: Vec<u8>,
    record: Vec<String>,
    in_quotes: bool,
    /// A `"` was just read inside quotes: either `""` or the closing quote.
    quote: bool,
    /// Something was read on the current line.
    started: bool,
}

impl CsvSplitter {
    fn push_field(&mut self) {
        self.record.push(String::from_utf8_lossy(&self.field).into_owned());
        self.field.clear();
    }

    /// Feeds bytes; calls `f` for every complete record (an empty line gives `[]`).
    fn feed(&mut self, bytes: &[u8], f: &mut dyn FnMut(Vec<String>) -> Result<bool>) -> Result<bool> {
        for &b in bytes {
            if self.in_quotes {
                if self.quote {
                    self.quote = false;
                    if b == b'"' {
                        self.field.push(b'"');
                        continue;
                    }
                    self.in_quotes = false;
                    // fall through: `b` is after the closing quote
                } else if b == b'"' {
                    self.quote = true;
                    continue;
                } else {
                    self.field.push(b);
                    continue;
                }
            }
            match b {
                b'"' if self.field.is_empty() => {
                    self.in_quotes = true;
                    self.started = true;
                }
                b',' => {
                    self.push_field();
                    self.started = true;
                }
                b'\r' => {}
                b'\n' => {
                    let rec = if self.started || !self.field.is_empty() {
                        self.push_field();
                        std::mem::take(&mut self.record)
                    } else {
                        vec![]
                    };
                    self.started = false;
                    if f(rec)? {
                        return Ok(true);
                    }
                }
                b => {
                    self.field.push(b);
                    self.started = true;
                }
            }
        }
        Ok(false)
    }

    fn finish(&mut self, f: &mut dyn FnMut(Vec<String>) -> Result<bool>) -> Result<()> {
        if self.quote {
            self.quote = false;
            self.in_quotes = false;
        }
        if self.started || !self.field.is_empty() {
            self.push_field();
            self.started = false;
            f(std::mem::take(&mut self.record))?;
        }
        Ok(())
    }
}

/// Annotated CSV (`#datatype`, `#group`, `#default`, header, rows; a blank line before every
/// block with different columns) → union of columns, rows, one series per table.
struct Annotated {
    csv: CsvSplitter,
    max_rows: usize,
    res: InfluxResult,
    col_index: HashMap<String, usize>,
    datatype: Vec<String>,
    group: Vec<bool>,
    default: Vec<String>,
    /// Header of the current block (column 0 = annotation column) and its union indexes.
    header: Option<Vec<String>>,
    map: Vec<usize>,
    table_col: Option<usize>,
    error_block: bool,
    current_table: Option<String>,
}

const HIDDEN_KEY: &[&str] = &["result", "table", "_start", "_stop"];

impl Annotated {
    fn new(max_rows: usize) -> Self {
        Annotated { csv: CsvSplitter::default(), max_rows, res: InfluxResult::default(), col_index: HashMap::new(), datatype: vec![], group: vec![], default: vec![], header: None, map: vec![], table_col: None, error_block: false, current_table: None }
    }

    /// True when the row limit is reached (stop reading).
    fn feed(&mut self, bytes: &[u8]) -> Result<bool> {
        let mut csv = std::mem::take(&mut self.csv);
        let r = csv.feed(bytes, &mut |rec| self.record(rec));
        self.csv = csv;
        r
    }

    fn finish(mut self) -> Result<InfluxResult> {
        let mut csv = std::mem::take(&mut self.csv);
        if !self.res.truncated {
            csv.finish(&mut |rec| self.record(rec))?;
        }
        self.close_series();
        let n = self.res.columns.len();
        for row in &mut self.res.rows {
            row.resize(n, None);
        }
        Ok(self.res)
    }

    fn close_series(&mut self) {
        if let Some(s) = self.res.series.last_mut()
            && s.end == usize::MAX
        {
            s.end = self.res.rows.len();
        }
        self.current_table = None;
    }

    fn record(&mut self, rec: Vec<String>) -> Result<bool> {
        if rec.is_empty() || rec.iter().all(|f| f.is_empty()) {
            // Blank line: a new block (annotations + header) follows.
            self.close_series();
            self.header = None;
            self.datatype.clear();
            self.group.clear();
            self.default.clear();
            self.error_block = false;
            return Ok(false);
        }
        match rec[0].as_str() {
            "#datatype" => {
                self.close_series();
                self.header = None;
                self.datatype = rec;
                return Ok(false);
            }
            "#group" => {
                self.group = rec.iter().map(|g| g == "true").collect();
                return Ok(false);
            }
            "#default" => {
                self.default = rec;
                return Ok(false);
            }
            a if a.starts_with('#') => return Ok(false),
            _ => {}
        }
        if self.header.is_none() {
            // Header of the block.
            self.error_block = rec.len() >= 2 && rec[1] == "error";
            self.map = rec
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    if i == 0 {
                        return usize::MAX;
                    }
                    *self.col_index.entry(name.clone()).or_insert_with(|| {
                        self.res.columns.push(ColumnMeta { name: name.clone(), type_name: self.datatype.get(i).cloned().unwrap_or_default() });
                        self.res.columns.len() - 1
                    })
                })
                .collect();
            self.table_col = rec.iter().position(|n| n == "table");
            self.header = Some(rec);
            return Ok(false);
        }
        if self.error_block {
            // `,error,reference` table: the query failed after the response started.
            let msg = rec.get(1).cloned().unwrap_or_default();
            let reference = rec.get(2).filter(|r| !r.is_empty()).map(|r| format!(" (riferimento {r})")).unwrap_or_default();
            bail!("errore di InfluxDB: {msg}{reference}");
        }
        // A data row; a new table starts a new series.
        let table = self.table_col.and_then(|i| rec.get(i)).cloned();
        if self.current_table.is_none() || self.current_table != table {
            self.close_series();
            let header = self.header.clone().unwrap_or_default();
            let mut key = vec![];
            for (i, name) in header.iter().enumerate().skip(1) {
                if self.group.get(i) == Some(&true) && !HIDDEN_KEY.contains(&name.as_str()) {
                    key.push((name.clone(), self.cell(&rec, i).unwrap_or_default()));
                }
            }
            let vi = header.iter().position(|n| n == "_value");
            let numeric = vi.and_then(|i| self.datatype.get(i)).is_some_and(|t| matches!(t.as_str(), "double" | "long" | "unsignedLong"));
            self.res.series.push(InfluxSeries { key, start: self.res.rows.len(), end: usize::MAX, value_col: vi.map(|i| self.map[i]), numeric });
            self.current_table = table.or(Some(String::new()));
        }
        if self.res.rows.len() >= self.max_rows {
            self.res.truncated = true;
            return Ok(true);
        }
        let mut row: Vec<Cell> = vec![None; self.res.columns.len()];
        for i in 1..self.map.len() {
            row[self.map[i]] = self.cell(&rec, i);
        }
        self.res.rows.push(row);
        Ok(false)
    }

    /// Cell value, empty cells filled from `#default`; still empty = NULL.
    fn cell(&self, rec: &[String], i: usize) -> Cell {
        let v = rec.get(i).map(String::as_str).unwrap_or("");
        let v = if v.is_empty() { self.default.get(i).map(String::as_str).unwrap_or("") } else { v };
        (!v.is_empty()).then(|| v.to_string())
    }
}

#[cfg(test)]
mod tests {

    /// HTTPS to an IP address through the tunnel: the client builds (it used to fail with
    /// «hostname verification only allowed with tls_certs_only») and the error is the network.
    #[tokio::test]
    async fn https_to_an_ip_through_the_tunnel_builds() {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let o = crate::model::InfluxOptions { https: true, ..Default::default() };
        let err = match InfluxHandle::connect("127.0.0.1", free, "10.0.0.5", true, "tok", &o).await {
            Ok(_) => panic!("nothing listens there"),
            Err(e) => format!("{e:#}"),
        };
        assert!(!err.contains("tls_certs_only") && !err.contains("builder"), "{err}");
        assert!(err.contains("non raggiungibile"), "{err}");
    }
    use super::*;

    fn parse(csv: &str, max: usize) -> Result<InfluxResult> {
        let mut p = Annotated::new(max);
        // Feed in small chunks to exercise the streaming splitter.
        for chunk in csv.as_bytes().chunks(7) {
            if p.feed(chunk)? {
                break;
            }
        }
        p.finish()
    }

    const TWO_BLOCKS: &str = "#datatype,string,long,dateTime:RFC3339,double,string,string,string\r\n\
#group,false,false,false,false,true,true,true\r\n\
#default,_result,,,,,,\r\n\
,result,table,_time,_value,_field,_measurement,macchina\r\n\
,,0,2024-01-01T00:00:00Z,1.5,pezzi,oee,M1\r\n\
,,0,2024-01-01T00:01:00Z,2,pezzi,oee,M1\r\n\
,,1,2024-01-01T00:00:00Z,3,pezzi,oee,\"M,2\"\r\n\
\r\n\
#datatype,string,long,dateTime:RFC3339,string,string,string,string\r\n\
#group,false,false,false,false,true,true,true\r\n\
#default,_result,,,,,,\r\n\
,result,table,_time,_value,_field,_measurement,lotto\r\n\
,,2,2024-01-01T00:00:00Z,\"testo \"\"citato\"\"\nsu due righe\",nota,oee,L1\r\n\
\r\n";

    #[test]
    fn annotated_csv_blocks() {
        let r = parse(TWO_BLOCKS, 1000).unwrap();
        let names: Vec<&str> = r.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["result", "table", "_time", "_value", "_field", "_measurement", "macchina", "lotto"]);
        assert_eq!(r.rows.len(), 4);
        assert_eq!(r.rows[0][0].as_deref(), Some("_result"), "default filled");
        assert_eq!(r.rows[2][6].as_deref(), Some("M,2"));
        assert_eq!(r.rows[3][3].as_deref(), Some("testo \"citato\"\nsu due righe"));
        assert_eq!(r.rows[3][6], None);
        assert_eq!(r.rows[3][7].as_deref(), Some("L1"));
        assert_eq!(r.series.len(), 3);
        assert_eq!((r.series[0].start, r.series[0].end, r.series[0].numeric), (0, 2, true));
        assert_eq!(r.series[0].key, vec![("_field".into(), "pezzi".into()), ("_measurement".into(), "oee".into()), ("macchina".into(), "M1".into())]);
        assert_eq!((r.series[1].start, r.series[1].end), (2, 3));
        assert_eq!((r.series[2].start, r.series[2].end, r.series[2].numeric), (3, 4, false));
        assert_eq!(r.series[2].value_col, Some(3));
        assert!(!r.truncated);
    }

    #[test]
    fn annotated_csv_truncates() {
        let r = parse(TWO_BLOCKS, 2).unwrap();
        assert_eq!(r.rows.len(), 2);
        assert!(r.truncated);
        assert_eq!(r.series.len(), 2);
        assert_eq!((r.series[1].start, r.series[1].end), (2, 2));
    }

    #[test]
    fn annotated_csv_error_after_start() {
        let csv = "#datatype,string,long\n#group,true,true\n#default,,\n,error,reference\n,\"runtime error: boom\",897\n";
        let e = parse(csv, 10).unwrap_err().to_string();
        assert!(e.contains("runtime error: boom") && e.contains("897"), "{e}");
    }

    #[test]
    fn annotated_csv_empty() {
        let r = parse("\r\n", 10).unwrap();
        assert!(r.rows.is_empty() && r.columns.is_empty());
    }

    #[test]
    fn read_only() {
        assert!(check_read_only("from(bucket: \"b\") |> range(start: -1h)").is_ok());
        assert!(check_read_only("import \"influxdata/influxdb/schema\"\nschema.measurements(bucket: \"b\")").is_ok());
        assert!(check_read_only("from(bucket: \"to(\") |> range(start: -1h) // |> to(bucket: \"x\")").is_ok());
        assert!(check_read_only("data |> filter(fn: (r) => r.to == \"x\")").is_ok());
        assert!(check_read_only("from(bucket: \"b\") |> range(start: -1h) |> to(bucket: \"x\")").is_err());
        assert!(check_read_only("x |> to (bucket: \"x\")").is_err());
        assert!(check_read_only("w = to\nfrom(bucket: \"b\") |> range(start: -1h) |> w(bucket: \"x\")").is_err());
        assert!(check_read_only("import \"date\"\nx = date.add(d: 1h, to: now())").is_ok());
        assert!(check_read_only("data |> map(fn: (r) => ({r with to: 1}))").is_ok());
        assert!(check_read_only("import \"http\"\nhttp.post(url: \"http://x\")").is_err());
        assert!(check_read_only("import h \"http\"").is_err());
        assert!(check_read_only("import \"sql\"").is_err());
        assert!(check_read_only("import \"experimental\"\nexperimental.to(bucket: \"x\")").is_err());
        assert!(check_read_only("import \"influxdata/influxdb\"").is_err());
        assert!(check_read_only("import s \"strings\"\n// import \"http\"").is_ok());
        assert!(check_read_only("from(bucket: \"import\") |> range(start: -1h)").is_ok());
        assert!(check_read_only("x = 1\nimport \"http\"").is_err());
    }

    #[test]
    fn schema_queries() {
        let r = SchemaRequest { what: "tagValues".into(), bucket: "sin\"log".into(), measurement: Some("oee".into()), tag: Some("macchina".into()), start: Some("-7d".into()), filters: vec![("sezione".into(), vec!["presse".into(), "x${y}".into()]), ("macchina".into(), vec!["M1".into()])] };
        let f = schema_flux(&r).unwrap();
        assert!(f.contains("bucket: \"sin\\\"log\""), "{f}");
        assert!(f.contains("(r[\"sezione\"] == \"presse\" or r[\"sezione\"] == \"x\\${y}\")"), "{f}");
        assert!(!f.contains("M1"), "own filter ignored: {f}");
        assert!(check_read_only(&f).is_ok());
        assert!(schema_flux(&SchemaRequest { start: Some("now()".into()), ..r.clone() }).is_err());
        assert!(duration("-1h30m").is_ok() && duration("-30d").is_ok() && duration("30d").is_err() && duration("-d").is_err());
    }
}
