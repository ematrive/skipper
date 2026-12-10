//! Reading the server's logs without following them: the last lines, a search over the rotated
//! files, Laravel exceptions grouped by kind and the web server's (Caddy, nginx) access statistics. Shared by the log explorer
//! and the agents' tools; everything is read-only over SSH.
use std::collections::HashMap;
use std::sync::LazyLock;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::drivers::dump::sh_quote;
use crate::ssh::SshSession;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LogKind {
    /// `<app>/storage/logs/*.log` (daily files included; another folder under `storage` if that one is empty).
    Laravel,
    /// `/var/log/caddy/*.log*` (one file per site, rotated `name-<time>.log.gz` too); lines shown compact.
    Caddy,
    /// `/var/log/nginx/access.log*`
    NginxAccess,
    /// `/var/log/nginx/error.log*`
    NginxError,
    /// `journalctl -u <unit>`
    Journal { unit: String },
}

impl LogKind {
    pub fn parse(source: &str, unit: Option<&str>) -> Result<LogKind> {
        Ok(match source {
            "laravel" => LogKind::Laravel,
            "caddy" => LogKind::Caddy,
            "nginx_access" | "nginx-access" => LogKind::NginxAccess,
            "nginx_error" | "nginx-error" => LogKind::NginxError,
            "journal" | "unit" => LogKind::Journal { unit: unit.map(str::trim).filter(|u| !u.is_empty()).ok_or_else(|| anyhow::anyhow!("serve il nome del servizio («unit»)"))?.to_string() },
            _ => bail!("sorgente sconosciuta «{source}»: laravel, caddy, nginx_access, nginx_error o journal"),
        })
    }
}

/// Lines read at most from the server for one request (the result is cut again afterwards).
const MAX_LINES: u32 = 20_000;
/// Of each plain file only the last part is read (a single huge laravel.log would take minutes).
const MAX_FILE_BYTES: u64 = 300_000_000;
/// Longest line sent back (context JSON and stack traces can be enormous).
const MAX_LINE_CHARS: u32 = 4000;
/// The server stops the reading after this many seconds; Skipper waits a little longer.
const REMOTE_SECS: u64 = 50;

fn unit_ok(unit: &str) -> Result<()> {
    if unit.is_empty() || !unit.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c)) {
        bail!("nome servizio non valido");
    }
    Ok(())
}

fn app_dir(app: Option<&str>) -> Result<String> {
    let Some(app) = app.map(str::trim).filter(|p| !p.is_empty()) else {
        bail!("il percorso dell'app Laravel non è impostato nel server");
    };
    Ok(app.trim_end_matches('/').to_string())
}

const LOG_NAMES: &str = "\\( -name '*.log' -o -name '*.log.gz' \\)";

/// Shell lines that `cd` into the logs folder and set `$files` to the readable log files changed in
/// the last `days`, newest first. Exit 3: no folder; 4: no files; 5: files not readable.
fn files_of(kind: &LogKind, app: Option<&str>, days: u32) -> Result<String> {
    let days = days.clamp(1, 62);
    let pick = format!(
        "files=$(find . -maxdepth 2 -type f {LOG_NAMES} -mtime -{days} 2>/dev/null | xargs -r ls -t | head -62); \
         [ -n \"$files\" ] || {{ echo \"nessun file di log in $PWD negli ultimi {days} giorni\" >&2; exit 4; }}; \
         r=''; for f in $files; do [ -r \"$f\" ] && r=\"$r $f\"; done; \
         [ -n \"$r\" ] || {{ echo \"i file di log in $PWD non sono leggibili dall'utente $(id -un) (permessi: $(ls -l $files | head -1 | cut -d' ' -f1,3,4))\" >&2; exit 5; }}; \
         files=$(printf '%s\\n' $r)"
    );
    Ok(match kind {
        LogKind::Laravel => {
            let app = app_dir(app)?;
            // storage/logs first; otherwise the folder of the newest laravel*.log under storage.
            format!(
                "cd {} 2>/dev/null || {{ echo 'cartella dell'\\''app non trovata: {}' >&2; exit 3; }}; d=storage/logs; \
                 if [ -z \"$(find storage/logs -maxdepth 1 -type f {LOG_NAMES} 2>/dev/null | head -1)\" ]; then \
                   alt=$(find storage -maxdepth 4 -type f \\( -name 'laravel*.log' -o -name 'laravel*.log.gz' \\) 2>/dev/null | xargs -r ls -t | head -1); [ -n \"$alt\" ] && d=$(dirname \"$alt\"); fi; \
                 cd \"$d\" 2>/dev/null || {{ echo \"cartella dei log non trovata: $PWD/$d\" >&2; exit 3; }}; {pick}",
                sh_quote(&app),
                app.replace('\'', "")
            )
        }
        LogKind::Caddy => format!("cd /var/log/caddy 2>/dev/null || {{ echo 'cartella /var/log/caddy non trovata' >&2; exit 3; }}; {pick}"),
        LogKind::NginxAccess | LogKind::NginxError => {
            let base = if *kind == LogKind::NginxAccess { "access.log" } else { "error.log" };
            format!(
                "cd /var/log/nginx 2>/dev/null || {{ echo 'cartella /var/log/nginx non trovata' >&2; exit 3; }}; files=$(find . -maxdepth 1 -name '{base}*' -mtime -{days} | xargs -r ls -t | head -62); \
                 [ -n \"$files\" ] || {{ echo 'nessun {base} negli ultimi {days} giorni' >&2; exit 4; }}"
            )
        }
        LogKind::Journal { .. } => String::new(),
    })
}

/// Caddy's request and response headers emptied on the server: they make lines huge (so the cut
/// would break the JSON) and carry cookies and tokens.
const CADDY_SLIM: &str = r#" | sed -E 's/"(resp_)?headers": ?\{[^}]*\}/"\1headers":{}/g'"#;

fn slim(kind: &LogKind) -> &'static str {
    if *kind == LogKind::Caddy {
        CADDY_SLIM
    } else {
        ""
    }
}

/// `cat` of one file: decompressed, and only its last MAX_FILE_BYTES.
fn cat_file() -> String {
    format!("case \"$f\" in *.gz) zcat \"$f\";; *) tail -c {MAX_FILE_BYTES} \"$f\";; esac")
}

/// Folder and files read, as `@@DIR`/`@@FILE size name` lines (the explorer shows them).
const LIST_FILES: &str = "echo \"@@DIR $PWD\"; echo \"@@NOW $(date '+%Y-%m-%d %H:%M:%S')\"; for f in $files; do echo \"@@FILE $(stat -c %s \"$f\" 2>/dev/null || echo 0) ${f#./}\"; done";

fn wrap(script: &str) -> String {
    format!("timeout {REMOTE_SECS} sh -c {}", sh_quote(script))
}

/// The last `lines` lines (newest file only for files; the unit's journal otherwise).
pub fn tail_command(kind: &LogKind, app: Option<&str>, lines: u32) -> Result<String> {
    let lines = lines.clamp(1, 2000);
    let script = match kind {
        LogKind::Journal { unit } => {
            unit_ok(unit)?;
            format!("journalctl -u {} -n {lines} -o short-iso --no-pager 2>&1", sh_quote(unit))
        }
        _ => format!(
            "{}; f=$(echo \"$files\" | grep -v '\\.gz$' | head -1); [ -n \"$f\" ] || f=$(echo \"$files\" | head -1); echo \"== $PWD/${{f#./}}\"; case \"$f\" in *.gz) zcat \"$f\" | tail -n {lines};; *) tail -n {lines} \"$f\";; esac{} | cut -c1-{MAX_LINE_CHARS}",
            files_of(kind, app, 62)?,
            slim(kind)
        ),
    };
    Ok(wrap(&script))
}

/// Lines matching `pattern` (case-insensitive; fixed text unless `regex`) in the last `days`, the
/// most recent `limit` (files are read newest first, so older matches are cut first).
pub fn search_command(kind: &LogKind, app: Option<&str>, pattern: &str, regex: bool, days: u32, limit: u32) -> Result<String> {
    if pattern.is_empty() {
        bail!("testo da cercare vuoto");
    }
    let limit = limit.clamp(1, 2000);
    let flag = if regex { "-E" } else { "-F" };
    let script = match kind {
        LogKind::Journal { unit } => {
            unit_ok(unit)?;
            format!("journalctl -u {} --since '-{}h' -o short-iso --no-pager 2>&1 | grep -a -i {flag} -e {} | tail -n {limit}", sh_quote(unit), days.clamp(1, 62) * 24, sh_quote(pattern))
        }
        _ => format!(
            "{}; for f in $files; do case \"$f\" in *.gz) zcat \"$f\" | grep -a -i {flag} -e {p} | tac;; *) tail -c {MAX_FILE_BYTES} \"$f\" | grep -a -i {flag} -e {p} | tac;; esac{} | cut -c1-{MAX_LINE_CHARS} | sed \"s|^|${{f#./}}: |\"; done | head -n {limit}",
            files_of(kind, app, days)?,
            slim(kind),
            p = sh_quote(pattern)
        ),
    };
    Ok(wrap(&script))
}

/// Laravel error and warning lines (header lines only) of the last `days`, at most MAX_LINES,
/// after the `@@` lines naming the folder and the files read.
pub fn laravel_errors_command(app: Option<&str>, days: u32) -> Result<String> {
    // A cheap fixed-string filter first, then the exact header in the C locale (fast on big files).
    let script = format!(
        "{}; {LIST_FILES}; for f in $(echo \"$files\" | tac); do {} | LC_ALL=C grep -a -F -e '.ERROR:' -e '.WARNING:' -e '.CRITICAL:' -e '.ALERT:' -e '.EMERGENCY:' | LC_ALL=C grep -a -h -E '^\\[[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}[ T][0-9:]+[^]]*\\] [A-Za-z0-9_-]+\\.(EMERGENCY|ALERT|CRITICAL|ERROR|WARNING):' | cut -c1-{MAX_LINE_CHARS}; done | tail -n {MAX_LINES}",
        files_of(&LogKind::Laravel, app, days)?,
        cat_file()
    );
    Ok(wrap(&script))
}

/// The newest `lines` requests of the web server: Caddy's files, else Caddy's journal, else nginx.
/// Starts with `@@SRC`, `@@DIR` and `@@FILE` lines.
pub fn web_access_command(lines: u32, days: u32) -> Result<String> {
    let lines = lines.clamp(100, MAX_LINES);
    let days = days.clamp(1, 62);
    let read = |slim: &str| format!("for f in $(echo \"$files\" | tac); do {}; done | tail -n {lines}{slim} | cut -c1-{MAX_LINE_CHARS}", cat_file());
    let script = format!(
        "if [ -n \"$(find /var/log/caddy -maxdepth 2 -type f {LOG_NAMES} 2>/dev/null | head -1)\" ]; then echo '@@SRC caddy'; {caddy}; {LIST_FILES}; {}; \
         elif journalctl -u caddy -n 50 -o cat --no-pager 2>/dev/null | grep -q -F 'http.log.access'; then echo '@@SRC caddy (journal)'; echo '@@DIR journalctl -u caddy'; \
           journalctl -u caddy --since '-{hours}h' -o cat --no-pager 2>/dev/null | grep -a -F 'http.log.access' | tail -n {lines}{CADDY_SLIM} | cut -c1-{MAX_LINE_CHARS}; \
         elif [ -d /var/log/nginx ]; then echo '@@SRC nginx'; {nginx}; {LIST_FILES}; {}; \
         else echo 'né i log di Caddy (/var/log/caddy o journalctl -u caddy) né quelli di nginx (/var/log/nginx) su questo server' >&2; exit 3; fi",
        read(CADDY_SLIM),
        read(""),
        caddy = files_of(&LogKind::Caddy, None, days)?,
        nginx = files_of(&LogKind::NginxAccess, None, days)?,
        hours = days * 24,
    );
    Ok(wrap(&script))
}

/// Runs a log command: stdout, or the error the script printed.
pub async fn run(ssh: &SshSession, cmd: &str) -> Result<String> {
    let out = tokio::time::timeout(std::time::Duration::from_secs(REMOTE_SECS + 10), ssh.exec(cmd))
        .await
        .map_err(|_| anyhow::anyhow!("lettura dei log oltre {} secondi: restringi il periodo", REMOTE_SECS + 10))??;
    match out.exit_code {
        Some(3) | Some(4) | Some(5) => bail!("{}", out.stderr.trim()),
        Some(124) => bail!("lettura dei log oltre {REMOTE_SECS} secondi (file troppo grandi?): restringi il periodo"),
        _ if out.stdout.is_empty() && !out.stderr.trim().is_empty() && !out.stderr.contains("No such file") => bail!("{}", out.stderr.trim().lines().take(3).collect::<Vec<_>>().join(" · ")),
        _ => Ok(out.stdout),
    }
}

/// A log file read, for the explorer.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogFile {
    pub name: String,
    pub size: u64,
}

/// The `@@` lines of a command's output, and the rest.
#[derive(Debug, Default, PartialEq)]
struct Meta {
    src: Option<String>,
    dir: Option<String>,
    now: Option<String>,
    files: Vec<LogFile>,
}

fn split_meta(raw: &str) -> (Meta, String) {
    let mut m = Meta::default();
    let mut body = String::with_capacity(raw.len());
    for l in raw.lines() {
        if let Some(v) = l.strip_prefix("@@SRC ") {
            m.src = Some(v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("@@DIR ") {
            m.dir = Some(v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("@@NOW ") {
            m.now = Some(v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("@@FILE ") {
            let (size, name) = v.split_once(' ').unwrap_or(("0", v));
            m.files.push(LogFile { name: name.to_string(), size: size.parse().unwrap_or(0) });
        } else {
            body.push_str(l);
            body.push('\n');
        }
    }
    (m, body)
}

/// Laravel errors of a period, grouped, with the folder and files read.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaravelErrors {
    pub dir: Option<String>,
    pub files: Vec<LogFile>,
    pub groups: Vec<ErrorGroup>,
    /// Lines cut at MAX_LINES: the oldest errors of the period are missing.
    pub truncated: bool,
}

pub async fn laravel_errors(ssh: &SshSession, app: Option<&str>, days: u32) -> Result<LaravelErrors> {
    let raw = run(ssh, &laravel_errors_command(app, days)?).await?;
    Ok(parse_laravel_errors(&raw, days))
}

fn parse_laravel_errors(raw: &str, days: u32) -> LaravelErrors {
    let (m, body) = split_meta(raw);
    // Files changed in the period may hold older lines: only the last `days` from the server's clock.
    let cutoff = m
        .now
        .as_deref()
        .and_then(|n| chrono::NaiveDateTime::parse_from_str(n, "%Y-%m-%d %H:%M:%S").ok())
        .map(|n| (n - chrono::Duration::days(days.clamp(1, 62) as i64)).format("%Y-%m-%d %H:%M:%S").to_string());
    let lines = body.lines().count() as u32;
    let groups = match cutoff {
        Some(c) => group_errors(&body.lines().filter(|l| l.get(1..20).is_none_or(|ts| ts.replace('T', " ").as_str() >= c.as_str())).collect::<Vec<_>>().join("\n")),
        None => group_errors(&body),
    };
    LaravelErrors { dir: m.dir, files: m.files, groups, truncated: lines >= MAX_LINES }
}

/// Personal data and secrets masked in log text (agents and copies).
pub fn mask(text: &str) -> String {
    crate::mcp::mask::free_text(&crate::mcp::shell::mask(text))
}

// ---------- Laravel exceptions ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorGroup {
    pub level: String,
    /// Exception class, when the line has one.
    pub class: Option<String>,
    /// Message with numbers, ids and quoted values replaced, to group repetitions.
    pub message: String,
    pub count: u32,
    pub first: String,
    pub last: String,
    /// A real line of the group (the most recent), cut.
    pub sample: String,
    /// Where it was thrown (`file:line`), when present.
    pub at: Option<String>,
}

static HEAD: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\[(\d{4}-\d{2}-\d{2}[ T][0-9:]+)[^\]]*\] [A-Za-z0-9_-]+\.([A-Z]+): ?(.*)$").unwrap());
static CLASS: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#""exception":"\[object\] \(([A-Za-z0-9_\\]+)"#).unwrap());
static AT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r" at (/[^ ]+?\.php:\d+)\)").unwrap());
static NUM: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\b\d+(\.\d+)?\b|0x[0-9a-fA-F]+|\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b").unwrap());
static EMAIL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static QUOTED: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"'[^']*'|"[^"]*"|`[^`]*`"#).unwrap());

fn normalize(msg: &str) -> String {
    // The context JSON (exception, trace) is not part of the message.
    let msg = msg.split(" {\"").next().unwrap_or(msg);
    let msg = msg.split(" {\"exception\"").next().unwrap_or(msg);
    let m = EMAIL.replace_all(msg, "<email>");
    let m = QUOTED.replace_all(&m, "'…'");
    let m = NUM.replace_all(&m, "N");
    let m: String = m.split_whitespace().collect::<Vec<_>>().join(" ");
    m.chars().take(240).collect()
}

/// Groups Laravel log header lines by level, exception class and normalized message; most frequent first.
pub fn group_errors(text: &str) -> Vec<ErrorGroup> {
    let mut map: HashMap<(String, Option<String>, String), ErrorGroup> = HashMap::new();
    for line in text.lines() {
        let Some(c) = HEAD.captures(line) else { continue };
        let (ts, level, rest) = (c[1].replace('T', " "), c[2].to_string(), c[3].to_string());
        let class = CLASS.captures(&rest).map(|x| x[1].replace("\\\\", "\\"));
        let at = AT.captures(&rest).map(|x| x[1].to_string());
        let message = normalize(&rest);
        let key = (level.clone(), class.clone(), message.clone());
        let g = map.entry(key).or_insert_with(|| ErrorGroup { level, class, message, count: 0, first: ts.clone(), last: ts.clone(), sample: String::new(), at: None });
        g.count += 1;
        if ts < g.first {
            g.first = ts.clone();
        }
        if ts >= g.last {
            g.last = ts;
            g.sample = rest.split(" {\"").next().unwrap_or(&rest).chars().take(500).collect();
            g.at = at.or(g.at.take());
        }
    }
    let mut v: Vec<ErrorGroup> = map.into_values().collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
    v
}

// ---------- web server access log (Caddy, nginx) ----------

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PathStat {
    pub path: String,
    pub count: u32,
    pub errors: u32,
    /// Average request time in ms, when the log has it (Caddy always; nginx with `$request_time` at the end).
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessStats {
    /// "caddy", "caddy (journal)" or "nginx".
    pub source: Option<String>,
    pub dir: Option<String>,
    pub files: Vec<LogFile>,
    pub lines: u32,
    pub from: Option<String>,
    pub to: Option<String>,
    /// 2xx, 3xx, 4xx, 5xx.
    pub status: [u32; 4],
    /// Sites (Caddy's `host`) with their requests, most first; paths carry the site when there are several.
    pub hosts: Vec<(String, u32)>,
    /// Paths with 5xx answers, most first.
    pub errors: Vec<PathStat>,
    /// Most requested paths.
    pub top: Vec<PathStat>,
    /// Slowest paths by average (only when the log has request times).
    pub slow: Vec<PathStat>,
    pub has_times: bool,
}

static ACCESS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"^\S+ \S+ \S+ \[([^\]]+)\] "(?:[A-Z]+) ([^ "]+)[^"]*" (\d{3}) \S+(?: "[^"]*" "[^"]*")?(.*)$"#).unwrap()
});

/// Paths without the query and with numeric/uuid segments as `{id}`.
fn path_key(p: &str) -> String {
    let p = p.split('?').next().unwrap_or(p);
    p.split('/')
        .map(|s| if !s.is_empty() && (s.chars().all(|c| c.is_ascii_digit()) || (s.len() >= 20 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))) { "{id}" } else { s })
        .collect::<Vec<_>>()
        .join("/")
}

/// One request of Caddy's access log (JSON, or the `console` encoder: time, level, logger, message, JSON).
#[derive(Debug, Clone, PartialEq)]
pub struct CaddyRequest {
    pub when: String,
    pub method: String,
    pub host: String,
    pub uri: String,
    pub status: u16,
    pub ms: Option<f64>,
    pub ip: String,
}

/// Caddy's `duration`: seconds as a number, or a Go duration string when `duration_format` is set.
fn caddy_ms(v: &serde_json::Value) -> Option<f64> {
    if let Some(s) = v.as_f64() {
        return Some(s * 1000.0);
    }
    let s = v.as_str()?.trim();
    for (suffix, k) in [("ms", 1.0), ("µs", 0.001), ("us", 0.001), ("ns", 0.000_001), ("s", 1000.0)] {
        if let Some(n) = s.strip_suffix(suffix) {
            return n.parse::<f64>().ok().map(|n| n * k);
        }
    }
    None
}

pub fn caddy_request(line: &str) -> Option<CaddyRequest> {
    let i = line.find('{')?;
    if !line[i..].contains("\"request\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&line[i..]).ok()?;
    let r = v.get("request")?;
    let when = match v.get("ts") {
        Some(t) if t.is_f64() || t.is_i64() => chrono::DateTime::from_timestamp_millis((t.as_f64()? * 1000.0) as i64)?.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string(),
        Some(t) if t.is_string() => t.as_str()?.chars().take(19).collect::<String>().replace('T', " "),
        _ => line[..i].chars().take(19).collect::<String>().replace('/', "-"),
    };
    let s = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Some(CaddyRequest {
        when,
        method: s("method"),
        host: s("host"),
        uri: s("uri"),
        status: v.get("status").and_then(|x| x.as_u64()).unwrap_or(0) as u16,
        ms: v.get("duration").and_then(caddy_ms),
        ip: { let c = s("client_ip"); if c.is_empty() { s("remote_ip") } else { c } },
    })
}

/// Caddy's JSON request lines as short readable lines (headers, cookies and tokens left out); other lines unchanged.
pub fn compact_caddy(text: &str) -> String {
    text.lines()
        .map(|l| {
            // Lines from a search start with the file name.
            let (prefix, rest) = match l.find(": ") {
                Some(p) if !l[..p].contains('{') && !l[..p].contains(' ') => (&l[..p + 2], &l[p + 2..]),
                _ => ("", l),
            };
            match caddy_request(rest) {
                Some(r) => format!("{prefix}{} {} {} {}{} {} {}", r.when, r.status, r.method, r.host, r.uri, r.ms.map(|m| format!("{m:.0} ms")).unwrap_or_default(), r.ip),
                None => l.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Statistics of the web server's newest requests (output of `web_access_command`).
pub fn access_stats(raw: &str) -> AccessStats {
    let (m, text) = split_meta(raw);
    let mut st = AccessStats { source: m.src, dir: m.dir, files: m.files, ..Default::default() };
    // (host, path) → count, 5xx, sum ms, n with ms, max ms
    type Counts = (u32, u32, f64, u32, f64);
    let mut paths: HashMap<(String, String), Counts> = HashMap::new();
    let mut hosts: HashMap<String, u32> = HashMap::new();
    for line in text.lines() {
        let (when, host, path, code, ms) = if let Some(r) = caddy_request(line) {
            // Websockets and other long-lived connections would swamp the averages.
            let ms = r.ms.filter(|m| *m < 300_000.0);
            (r.when, r.host, r.uri, r.status, ms)
        } else if let Some(c) = ACCESS.captures(line) {
            // Request time: the first decimal number in what follows the standard fields.
            let ms = c[4].split_whitespace().find_map(|w| w.trim_matches('"').parse::<f64>().ok().filter(|v| w.contains('.') && *v < 3600.0)).map(|s| s * 1000.0);
            (c[1].to_string(), String::new(), c[2].to_string(), c[3].parse().unwrap_or(0), ms)
        } else {
            continue;
        };
        st.lines += 1;
        if st.from.is_none() {
            st.from = Some(when.clone());
        }
        st.to = Some(when);
        if (200..600).contains(&code) {
            st.status[(code / 100 - 2) as usize] += 1;
        }
        *hosts.entry(host.clone()).or_default() += 1;
        let e = paths.entry((host, path_key(&path))).or_default();
        e.0 += 1;
        if code >= 500 {
            e.1 += 1;
        }
        if let Some(ms) = ms {
            st.has_times = true;
            e.2 += ms;
            e.3 += 1;
            e.4 = e.4.max(ms);
        }
    }
    let many = hosts.len() > 1;
    let all: Vec<PathStat> = paths
        .into_iter()
        .map(|((host, path), (count, errors, sum, n, max))| PathStat {
            path: if many && !host.is_empty() { format!("{host}{path}") } else { path },
            count,
            errors,
            avg_ms: (n > 0).then(|| sum / n as f64),
            max_ms: (n > 0).then_some(max),
        })
        .collect();
    let mut errors: Vec<PathStat> = all.iter().filter(|p| p.errors > 0).cloned().collect();
    errors.sort_by_key(|a| std::cmp::Reverse(a.errors));
    errors.truncate(20);
    let mut top = all.clone();
    top.sort_by_key(|a| std::cmp::Reverse(a.count));
    top.truncate(20);
    let mut slow: Vec<PathStat> = all.into_iter().filter(|p| p.avg_ms.is_some() && p.count >= 3).collect();
    slow.sort_by(|a, b| b.avg_ms.partial_cmp(&a.avg_ms).unwrap_or(std::cmp::Ordering::Equal));
    slow.truncate(20);
    let mut hosts: Vec<(String, u32)> = hosts.into_iter().filter(|(h, _)| !h.is_empty()).collect();
    hosts.sort_by_key(|a| std::cmp::Reverse(a.1));
    st.hosts = hosts;
    st.errors = errors;
    st.top = top;
    st.slow = slow;
    st
}

pub async fn web_stats(ssh: &SshSession, lines: u32) -> Result<AccessStats> {
    Ok(access_stats(&run(ssh, &web_access_command(lines, 14)?).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_laravel_errors() {
        let log = r#"[2026-11-09 10:00:01] production.ERROR: SQLSTATE[HY000] [2002] Connection refused (SQL: select * from `jobs` where `id` = 12) {"exception":"[object] (Illuminate\\Database\\QueryException(code: 2002): SQLSTATE[HY000] at /var/www/sinlog/vendor/laravel/framework/src/Illuminate/Database/Connection.php:801)"}
[2026-11-09 10:05:01] production.ERROR: SQLSTATE[HY000] [2002] Connection refused (SQL: select * from `jobs` where `id` = 99) {"exception":"[object] (Illuminate\\Database\\QueryException(code: 2002): SQLSTATE[HY000] at /var/www/sinlog/vendor/laravel/framework/src/Illuminate/Database/Connection.php:801)"}
[2026-11-09 09:00:00] production.WARNING: Ordine 'A-123' senza cliente
not a header line
[2026-11-08 23:59:59] local.ERROR: Undefined variable $x {"userId":3,"exception":"[object] (ErrorException(code: 0): Undefined variable $x at /var/www/sinlog/app/Http/Controllers/OrderController.php:42)"}"#;
        let g = group_errors(log);
        assert_eq!(g.len(), 3, "{g:#?}");
        assert_eq!(g[0].count, 2);
        assert_eq!(g[0].class.as_deref(), Some("Illuminate\\Database\\QueryException"));
        assert_eq!((g[0].first.as_str(), g[0].last.as_str()), ("2026-11-09 10:00:01", "2026-11-09 10:05:01"));
        assert!(g[0].sample.contains("= 99"), "{}", g[0].sample);
        assert!(g[0].at.as_deref().unwrap().ends_with("Connection.php:801"));
        let w = g.iter().find(|x| x.level == "WARNING").unwrap();
        assert_eq!(w.message, "Ordine '…' senza cliente");
        assert!(g.iter().any(|x| x.class.as_deref() == Some("ErrorException") && x.at.as_deref() == Some("/var/www/sinlog/app/Http/Controllers/OrderController.php:42")));
    }

    #[test]
    fn nginx_stats() {
        let log = r#"10.0.0.1 - - [09/Nov/2026:10:00:00 +0100] "GET /api/orders/123?x=1 HTTP/1.1" 200 512 "-" "curl/8" 0.120
10.0.0.1 - - [09/Nov/2026:10:00:01 +0100] "GET /api/orders/456 HTTP/1.1" 502 0 "-" "curl/8" 2.500
10.0.0.2 - - [09/Nov/2026:10:00:02 +0100] "POST /login HTTP/1.1" 302 0 "-" "Mozilla"  0.080
10.0.0.2 - - [09/Nov/2026:10:00:03 +0100] "GET /api/orders/789 HTTP/1.1" 200 10 "-" "Mozilla" 0.300
garbage"#;
        let s = access_stats(log);
        assert_eq!(s.lines, 4);
        assert_eq!(s.status, [2, 1, 0, 1]);
        assert_eq!(s.errors[0].path, "/api/orders/{id}");
        assert_eq!(s.top[0].count, 3);
        assert!(s.has_times);
        let o = &s.slow[0];
        assert_eq!(o.path, "/api/orders/{id}");
        assert!((o.avg_ms.unwrap() - 973.33).abs() < 0.1, "{o:?}");
        assert_eq!(s.from.as_deref(), Some("09/Nov/2026:10:00:00 +0100"));
    }

    #[test]
    fn caddy_stats_and_compact() {
        let console = "2026/10/30 13:39:09.352\t\x1b[34mINFO\x1b[0m\thttp.log.access.log0\thandled request\t{\"request\": {\"remote_ip\": \"100.100.36.87\", \"client_ip\": \"100.100.36.87\", \"method\": \"GET\", \"host\": \"a.example.it\", \"uri\": \"/api/orders/12?x=1\", \"headers\": {\"X-Xsrf-Token\": [\"segreto\"]}}, \"duration\": 0.25, \"size\": 43, \"status\": 200}";
        let json = r#"{"level":"error","ts":1794202275.5,"logger":"http.log.access","msg":"handled request","request":{"remote_ip":"10.0.0.1","method":"POST","host":"b.example.it","uri":"/login"},"duration":"1.5s","status":502}"#;
        let raw = format!("@@SRC caddy\n@@DIR /var/log/caddy\n@@FILE 1234 access.log\n{console}\n{console}\n{json}\nnot a request\n");
        let s = access_stats(&raw);
        assert_eq!(s.source.as_deref(), Some("caddy"));
        assert_eq!(s.files, vec![LogFile { name: "access.log".into(), size: 1234 }]);
        assert_eq!((s.lines, s.status), (3, [2, 0, 0, 1]));
        assert_eq!(s.hosts[0], ("a.example.it".to_string(), 2));
        assert_eq!(s.top[0].path, "a.example.it/api/orders/{id}");
        assert_eq!(s.errors[0].path, "b.example.it/login");
        assert_eq!(s.errors[0].max_ms, Some(1500.0));
        assert_eq!(s.from.as_deref(), Some("2026-10-30 13:39:09"));
        let c = compact_caddy(&format!("access.log: {console}\nplain line"));
        assert_eq!(c, "access.log: 2026-10-30 13:39:09 200 GET a.example.it/api/orders/12?x=1 250 ms 100.100.36.87\nplain line");
        assert!(!c.contains("segreto"));
    }

    #[test]
    fn laravel_errors_meta_and_cutoff() {
        let raw = "@@DIR /var/www/app/storage/logs\n@@NOW 2026-11-10 12:00:00\n@@FILE 2048 laravel-2026-11-10.log\n@@FILE 10 laravel-2026-11-09.log\n\
                   [2026-11-08 10:00:00] production.ERROR: vecchio\n[2026-11-09 13:00:00] production.ERROR: nuovo\n[2026-11-10T09:00:00.000000+01:00] production.ERROR: nuovo\n";
        let e = parse_laravel_errors(raw, 1);
        assert_eq!(e.dir.as_deref(), Some("/var/www/app/storage/logs"));
        assert_eq!(e.files.len(), 2);
        assert_eq!(e.files[0].size, 2048);
        assert_eq!(e.groups.len(), 1, "{:?}", e.groups);
        assert_eq!(e.groups[0].count, 2);
        assert!(!e.truncated);
    }

    #[test]
    fn commands_quote_and_validate() {
        assert!(LogKind::parse("journal", None).is_err());
        assert!(tail_command(&LogKind::Journal { unit: "x; rm -rf /".into() }, None, 10).is_err());
        assert!(tail_command(&LogKind::Laravel, None, 10).is_err());
        let c = search_command(&LogKind::Laravel, Some("/var/www/app"), "it's", false, 7, 100).unwrap();
        assert!(c.starts_with("timeout 50 sh -c '") && c.contains("-mtime -7"), "{c}");
        assert!(LogKind::parse("caddy", None).unwrap() == LogKind::Caddy);
        assert_eq!(normalize("Job 123 failed for 'abc' at 0xff"), "Job N failed for '…' at N");
        assert_eq!(normalize("Ordine 12 per a.b@c.it"), normalize("Ordine 99 per x@y.com"));
    }
}
