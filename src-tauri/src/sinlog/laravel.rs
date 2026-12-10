//! Laravel apps on the server: the `.env` (resources to add), migrations, artisan
//! commands (list for the terminal, scheduler, Horizon, a few safe maintenance actions).
//! Everything runs over SSH as the SSH user, in the app directory.
use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Serialize;

use crate::drivers::dump::sh_quote;
use crate::drivers::OpenConnection;
use crate::model::{ConnectionConfig, DbKind, InfluxOptions, MqttOptions};
use crate::ssh::{SshPool, SshTarget};

const ARTISAN_TIMEOUT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------- .env

/// Parses a `.env` like phpdotenv: `export`, quotes, comments, `${VAR}` in double-quoted
/// and unquoted values. Unparsable lines are skipped.
pub fn parse_env(text: &str) -> BTreeMap<String, String> {
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let l = line.trim_start();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l);
        let Some((k, v)) = l.split_once('=') else { continue };
        let key = k.trim().to_string();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let v = v.trim_start();
        let value = if let Some(rest) = v.strip_prefix('"') {
            // May span lines until the closing quote.
            let mut raw = rest.to_string();
            while !closing_quote(&raw, '"') {
                match lines.next() {
                    Some(n) => {
                        raw.push('\n');
                        raw.push_str(n);
                    }
                    None => break,
                }
            }
            let end = closing_index(&raw, '"').unwrap_or(raw.len());
            expand(&unescape(&raw[..end]), &vars)
        } else if let Some(rest) = v.strip_prefix('\'') {
            let end = rest.find('\'').unwrap_or(rest.len());
            rest[..end].to_string()
        } else {
            let v = match v.find(" #") {
                Some(i) => &v[..i],
                None => v,
            };
            expand(v.trim(), &vars)
        };
        vars.insert(key, value);
    }
    vars
}

fn closing_index(s: &str, q: char) -> Option<usize> {
    let mut esc = false;
    for (i, c) in s.char_indices() {
        if esc {
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == q {
            return Some(i);
        }
    }
    None
}

fn closing_quote(s: &str, q: char) -> bool {
    closing_index(s, q).is_some()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push_str("\u{0}$"),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `${VAR}` from the variables defined above (escaped `\$` stays literal).
fn expand(s: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        if rest[..i].ends_with('\u{0}') {
            out.push_str(&rest[..i - 1]);
            out.push_str("${");
            rest = &rest[i + 2..];
            continue;
        }
        out.push_str(&rest[..i]);
        match rest[i + 2..].find('}') {
            Some(j) => {
                let name = &rest[i + 2..i + 2 + j];
                out.push_str(vars.get(name).map(String::as_str).unwrap_or(""));
                rest = &rest[i + 3 + j..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.replace('\u{0}', "")
}

/// A resource found in the `.env`, ready to be created (password included).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnvResource {
    pub kind: DbKind,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub database: Option<String>,
    pub redis_db: Option<i64>,
    pub password: Option<String>,
    pub mqtt: Option<MqttOptions>,
    pub influx: Option<InfluxOptions>,
    /// The `.env` keys it comes from (shown to the user).
    pub source: String,
    /// The server already has a resource pointing at the same place.
    pub exists: bool,
}

fn val(vars: &BTreeMap<String, String>, k: &str) -> Option<String> {
    vars.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "null" && v != "(null)")
}

fn port_of(vars: &BTreeMap<String, String>, k: &str, default: u16) -> u16 {
    val(vars, k).and_then(|p| p.parse().ok()).unwrap_or(default)
}

/// Databases (`DB_HOST` and any `<PREFIX>DB_HOST`), Redis, MQTT and InfluxDB from the `.env`.
pub fn resources_from_env(vars: &BTreeMap<String, String>) -> Vec<EnvResource> {
    let mut out = vec![];
    // Databases: every `…DB_HOST` key, or DB_CONNECTION=sqlite.
    // `REPORT_DB_HOST` yes, `INFLUXDB_HOST` / `MONGODB_HOST` no: the prefix is empty or ends with `_`.
    let mut prefixes: Vec<String> = vars.keys().filter_map(|k| k.strip_suffix("DB_HOST").filter(|p| p.is_empty() || p.ends_with('_')).map(|p| format!("{p}DB_"))).collect();
    if !prefixes.contains(&"DB_".to_string()) && val(vars, "DB_CONNECTION").is_some() {
        prefixes.insert(0, "DB_".into());
    }
    for p in prefixes {
        let driver = val(vars, &format!("{p}CONNECTION")).unwrap_or_else(|| "mysql".into());
        let kind = match driver.as_str() {
            "pgsql" | "postgres" | "postgresql" => DbKind::Postgres,
            "sqlsrv" => DbKind::Mssql,
            "oracle" => DbKind::Oracle,
            "sqlite" => continue, // a file on the server: not reachable as a resource
            _ => DbKind::Mysql,
        };
        let Some(host) = val(vars, &format!("{p}HOST")) else { continue };
        let database = val(vars, &format!("{p}DATABASE"));
        let label = p.trim_end_matches("DB_").trim_end_matches('_').to_lowercase();
        out.push(EnvResource {
            kind,
            name: database.clone().filter(|_| label.is_empty()).unwrap_or_else(|| if label.is_empty() { "database".into() } else { label.clone() }),
            host,
            port: port_of(vars, &format!("{p}PORT"), kind.default_port()),
            username: val(vars, &format!("{p}USERNAME")).unwrap_or_default(),
            database,
            redis_db: None,
            password: val(vars, &format!("{p}PASSWORD")),
            mqtt: None,
            influx: None,
            source: format!("{p}*"),
            exists: false,
        });
    }
    // Redis: the default connection (queues, cache).
    let uses_redis = ["REDIS_HOST", "REDIS_URL"].iter().any(|k| val(vars, k).is_some())
        || ["QUEUE_CONNECTION", "CACHE_STORE", "CACHE_DRIVER", "SESSION_DRIVER", "BROADCAST_DRIVER"].iter().any(|k| val(vars, k).as_deref() == Some("redis"));
    if uses_redis {
        out.push(EnvResource {
            kind: DbKind::Redis,
            name: "redis".into(),
            host: val(vars, "REDIS_HOST").unwrap_or_else(|| "127.0.0.1".into()),
            port: port_of(vars, "REDIS_PORT", 6379),
            username: val(vars, "REDIS_USERNAME").unwrap_or_default(),
            database: None,
            redis_db: Some(val(vars, "REDIS_DB").and_then(|d| d.parse().ok()).unwrap_or(0)),
            password: val(vars, "REDIS_PASSWORD"),
            mqtt: None,
            influx: None,
            source: "REDIS_*".into(),
            exists: false,
        });
    }
    // MQTT (php-mqtt/laravel-client and the common MQTT_* names).
    if let Some(host) = val(vars, "MQTT_HOST").or_else(|| val(vars, "MQTT_BROKER")) {
        let tls = ["MQTT_TLS_ENABLED", "MQTT_TLS"].iter().any(|k| matches!(val(vars, k).as_deref(), Some("true" | "1" | "on" | "yes")));
        out.push(EnvResource {
            kind: DbKind::Mqtt,
            name: "mqtt".into(),
            host,
            port: port_of(vars, "MQTT_PORT", if tls { 8883 } else { 1883 }),
            username: val(vars, "MQTT_AUTH_USERNAME").or_else(|| val(vars, "MQTT_USERNAME")).or_else(|| val(vars, "MQTT_USER")).unwrap_or_default(),
            database: None,
            redis_db: None,
            password: val(vars, "MQTT_AUTH_PASSWORD").or_else(|| val(vars, "MQTT_PASSWORD")),
            mqtt: Some(MqttOptions { tls, ..Default::default() }),
            influx: None,
            source: "MQTT_*".into(),
            exists: false,
        });
    }
    // InfluxDB 2.x (laravel-skeleton: INFLUX_URL, INFLUX_API_TOKEN, INFLUX_ORG).
    if let Some(url) = val(vars, "INFLUX_URL") {
        let (https, host, port) = split_http_url(&url);
        out.push(EnvResource {
            kind: DbKind::Influx,
            name: "influx".into(),
            host,
            port: port.unwrap_or(8086),
            username: String::new(),
            database: None,
            redis_db: None,
            password: val(vars, "INFLUX_API_TOKEN").or_else(|| val(vars, "INFLUX_TOKEN")),
            mqtt: None,
            influx: Some(InfluxOptions { org: val(vars, "INFLUX_ORG").unwrap_or_default(), https, tls_insecure: false }),
            source: "INFLUX_*".into(),
            exists: false,
        });
    }
    out
}

/// `https://host:port/path` → (https, host, port).
fn split_http_url(url: &str) -> (bool, String, Option<u16>) {
    let (https, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (scheme.eq_ignore_ascii_case("https"), rest),
        None => (false, url),
    };
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    // [::1]:8086
    if let Some(v6) = authority.strip_prefix('[') {
        let (h, tail) = v6.split_once(']').unwrap_or((v6, ""));
        return (https, h.to_string(), tail.strip_prefix(':').and_then(|p| p.parse().ok()));
    }
    match authority.rsplit_once(':') {
        Some((h, p)) => (https, h.to_string(), p.parse().ok()),
        None => (https, authority.to_string(), None),
    }
}

fn same_place(r: &EnvResource, c: &ConnectionConfig) -> bool {
    let local = |h: &str| matches!(h, "127.0.0.1" | "localhost" | "::1" | "");
    let host_eq = r.host == c.host || (local(&r.host) && local(&c.host));
    let port = if c.port == 0 { c.kind.default_port() } else { c.port };
    r.kind == c.kind && host_eq && r.port == port && (r.kind != DbKind::Mysql && r.kind != DbKind::Postgres || r.database.as_deref().unwrap_or("") == c.database.as_deref().unwrap_or(""))
}

pub fn mark_existing(found: &mut [EnvResource], existing: &[ConnectionConfig]) {
    for r in found {
        r.exists = existing.iter().any(|c| same_place(r, c));
    }
}

fn app_dir(app: &str) -> Result<&str> {
    let app = app.trim().trim_end_matches('/');
    if app.is_empty() {
        bail!("manca il percorso dell'app Laravel (Modifica server → Percorso app Laravel)");
    }
    Ok(app)
}

/// Reads `<app>/.env` over SSH.
pub async fn read_env(pool: &SshPool, t: &SshTarget, app: &str) -> Result<BTreeMap<String, String>> {
    let app = app_dir(app)?;
    let out = pool.get(t).await?.exec(&format!("cat -- {}", sh_quote(&format!("{app}/.env")))).await?;
    if out.exit_code != Some(0) {
        bail!("lettura di {app}/.env non riuscita: {}", out.stderr.trim());
    }
    Ok(parse_env(&out.stdout))
}

// ---------------------------------------------------------------- artisan

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdOutput {
    pub ok: bool,
    pub output: String,
}

/// `php artisan <args>` in the app directory (stdin closed, no colours, timeout).
pub async fn artisan(pool: &SshPool, t: &SshTarget, app: &str, args: &str) -> Result<CmdOutput> {
    let app = app_dir(app)?;
    let cmd = format!("cd -- {} && php artisan {args} --no-ansi --no-interaction </dev/null 2>&1", sh_quote(app));
    let out = tokio::time::timeout(ARTISAN_TIMEOUT, async { pool.get(t).await?.exec(&cmd).await })
        .await
        .map_err(|_| anyhow!("php artisan {args}: nessuna risposta in {} s", ARTISAN_TIMEOUT.as_secs()))??;
    Ok(CmdOutput { ok: out.exit_code == Some(0), output: out.stdout + &out.stderr })
}

/// What the Host view needs to show one button per pair: app down (`php artisan down`) and Horizon.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaravelState {
    pub down: bool,
    /// "running", "paused", "inactive", "missing" (not installed); None when the answer is not understood.
    pub horizon: Option<String>,
}

pub async fn app_state(pool: &SshPool, t: &SshTarget, app: &str) -> Result<LaravelState> {
    let app = app_dir(app)?;
    let cmd = format!(
        "cd -- {} && {{ if [ -e storage/framework/down ]; then echo @@DOWN; fi; php artisan horizon:status --no-ansi --no-interaction </dev/null 2>&1; }}",
        sh_quote(app)
    );
    let out = tokio::time::timeout(ARTISAN_TIMEOUT, async { pool.get(t).await?.exec(&cmd).await })
        .await
        .map_err(|_| anyhow!("stato dell'app: nessuna risposta in {} s", ARTISAN_TIMEOUT.as_secs()))??;
    Ok(parse_app_state(&(out.stdout + &out.stderr)))
}

pub fn parse_app_state(out: &str) -> LaravelState {
    let low = out.to_lowercase();
    let horizon = if low.contains("horizon is running") {
        Some("running")
    } else if low.contains("horizon is paused") {
        Some("paused")
    } else if low.contains("horizon is inactive") {
        Some("inactive")
    } else if low.contains("not defined") || low.contains("no commands defined") {
        Some("missing")
    } else {
        None
    };
    LaravelState { down: out.lines().any(|l| l.trim() == "@@DOWN"), horizon: horizon.map(String::from) }
}

/// Maintenance commands runnable from the Host view (anything else goes in the terminal).
pub const SAFE_ACTIONS: &[&str] = &["schedule:list", "horizon:status", "horizon:pause", "horizon:continue", "queue:restart", "optimize:clear", "down", "up", "about", "migrate:status"];

/// Read-only ones: no confirmation, not in the production log.
pub fn is_read_only(action: &str) -> bool {
    matches!(action, "schedule:list" | "horizon:status" | "about" | "migrate:status")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtisanArg {
    pub name: String,
    pub required: bool,
    pub array: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtisanOpt {
    /// Without the leading `--`.
    pub name: String,
    pub shortcut: Option<String>,
    /// Takes a value (`--opt=value`) or is a flag.
    pub accept_value: bool,
    pub value_required: bool,
    pub description: String,
    pub default: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtisanCommand {
    pub name: String,
    pub description: String,
    pub arguments: Vec<ArtisanArg>,
    pub options: Vec<ArtisanOpt>,
}

/// Options every command has: not worth showing in the form.
const COMMON_OPTS: &[&str] = &["help", "quiet", "verbose", "version", "ansi", "no-ansi", "no-interaction", "env", "silent"];

fn scalar(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null | serde_json::Value::Bool(false) => None,
        serde_json::Value::String(s) if s.is_empty() => None,
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(a) if a.is_empty() => None,
        o => Some(o.to_string()),
    }
}

/// The output of `php artisan list --format=json` (Symfony console), hidden commands left out.
pub fn parse_artisan_list(json: &str) -> Result<Vec<ArtisanCommand>> {
    // Deprecation notices may precede the JSON.
    let start = json.find('{').ok_or_else(|| anyhow!("risposta di artisan list non valida: {}", json.chars().take(300).collect::<String>()))?;
    let v: serde_json::Value = serde_json::from_str(&json[start..]).map_err(|e| anyhow!("risposta di artisan list non valida: {e}"))?;
    let mut out = vec![];
    for c in v["commands"].as_array().cloned().unwrap_or_default() {
        if c["hidden"].as_bool() == Some(true) {
            continue;
        }
        let name = c["name"].as_str().unwrap_or_default().to_string();
        if name.is_empty() || name == "_complete" || name == "completion" {
            continue;
        }
        let def = &c["definition"];
        let arguments = def["arguments"]
            .as_object()
            .map(|m| {
                m.values()
                    .map(|a| ArtisanArg {
                        name: a["name"].as_str().unwrap_or_default().into(),
                        required: a["is_required"].as_bool().unwrap_or(false),
                        array: a["is_array"].as_bool().unwrap_or(false),
                        description: a["description"].as_str().unwrap_or_default().into(),
                    })
                    .filter(|a| a.name != "command")
                    .collect()
            })
            .unwrap_or_default();
        let options = def["options"]
            .as_object()
            .map(|m| {
                m.values()
                    .map(|o| ArtisanOpt {
                        name: o["name"].as_str().unwrap_or_default().trim_start_matches("--").into(),
                        shortcut: o["shortcut"].as_str().filter(|s| !s.is_empty()).map(String::from),
                        accept_value: o["accept_value"].as_bool().unwrap_or(false),
                        value_required: o["is_value_required"].as_bool().unwrap_or(false),
                        description: o["description"].as_str().unwrap_or_default().into(),
                        default: scalar(&o["default"]),
                    })
                    .filter(|o| !COMMON_OPTS.contains(&o.name.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        out.push(ArtisanCommand { name, description: c["description"].as_str().unwrap_or_default().into(), arguments, options });
    }
    if out.is_empty() {
        bail!("artisan list non ha restituito comandi");
    }
    Ok(out)
}

// ---------------------------------------------------------------- migrations

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Migrations {
    /// Migrations in the table: (name, batch), newest batch first.
    pub ran: Vec<(String, i64)>,
    /// Files in database/migrations not in the table; None = files not readable.
    pub pending: Option<Vec<String>>,
    /// Why the files could not be read.
    pub files_note: Option<String>,
}

pub async fn migrations(pool: &SshPool, conn: &OpenConnection, schema: Option<&str>) -> Result<Migrations> {
    let k = conn.config.kind;
    let q = |s: &str| crate::drivers::sql::quote_ident(k, s);
    let table = match schema.filter(|s| !s.is_empty() && k != DbKind::Sqlite) {
        Some(s) => format!("{}.{}", q(s), q("migrations")),
        None => q("migrations"),
    };
    let rs = conn.fetch(format!("SELECT migration, batch FROM {table} ORDER BY batch DESC, id DESC"), 100_000).await?;
    let ran: Vec<(String, i64)> = rs
        .maps()
        .into_iter()
        .map(|m| {
            let g = |c: &str| m.get(c).cloned().flatten().unwrap_or_default();
            (g("migration"), g("batch").parse().unwrap_or(0))
        })
        .collect();
    let (pending, files_note) = match (&conn.ssh, conn.config.app_path.as_deref().filter(|p| !p.trim().is_empty())) {
        (Some(t), Some(app)) => {
            let dir = format!("{}/database/migrations", app.trim_end_matches('/'));
            match pool.get(t).await?.exec(&format!("ls -1 -- {}", sh_quote(&dir))).await {
                Ok(o) if o.exit_code == Some(0) => {
                    let done: std::collections::HashSet<&str> = ran.iter().map(|(m, _)| m.as_str()).collect();
                    let mut p: Vec<String> = o.stdout.lines().filter_map(|f| f.trim().strip_suffix(".php")).filter(|f| !done.contains(f)).map(String::from).collect();
                    p.sort();
                    (Some(p), None)
                }
                Ok(o) => (None, Some(format!("{dir}: {}", o.stderr.trim()))),
                Err(e) => (None, Some(format!("{e:#}"))),
            }
        }
        (None, _) => (None, Some("risorsa senza SSH: si vede solo la tabella".into())),
        (_, None) => (None, Some("manca il percorso dell'app Laravel: si vede solo la tabella".into())),
    };
    Ok(Migrations { ran, pending, files_note })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_state_from_output() {
        let s = parse_app_state("@@DOWN\n\n   INFO  Horizon is paused.\n");
        assert_eq!(s, LaravelState { down: true, horizon: Some("paused".into()) });
        let s = parse_app_state("Horizon is running.\n");
        assert_eq!(s, LaravelState { down: false, horizon: Some("running".into()) });
        let s = parse_app_state("\n  ERROR  Command \"horizon:status\" is not defined.\n");
        assert_eq!(s, LaravelState { down: false, horizon: Some("missing".into()) });
        assert_eq!(parse_app_state("PHP Fatal error").horizon, None);
    }

    const ENV: &str = r#"
APP_NAME="Sin Log"
# commento
export DB_CONNECTION=mysql
DB_HOST=127.0.0.1
DB_PORT=3307
DB_DATABASE=sinlog
DB_USERNAME=sinlog
DB_PASSWORD="p@ss \"word\" #1"
REPORT_DB_HOST=10.0.0.5
INFLUXDB_HOST=10.0.0.9
MONGODB_HOST=10.0.0.8
REPORT_DB_DATABASE=report
REPORT_DB_USERNAME=ro
REPORT_DB_PASSWORD='lit${X}'
REDIS_HOST=127.0.0.1
REDIS_PASSWORD=null
REDIS_PORT=6379 # porta
QUEUE_CONNECTION=redis
MQTT_HOST=localhost
MQTT_AUTH_USERNAME=${DB_USERNAME}
MQTT_AUTH_PASSWORD=segreta
INFLUX_URL=http://localhost:8087/
INFLUX_API_TOKEN=tok==
INFLUX_ORG=acme
MULTI="riga1
riga2"
"#;

    #[test]
    fn env_parsing() {
        let v = parse_env(ENV);
        assert_eq!(v["APP_NAME"], "Sin Log");
        assert_eq!(v["DB_PASSWORD"], "p@ss \"word\" #1");
        assert_eq!(v["REPORT_DB_PASSWORD"], "lit${X}");
        assert_eq!(v["REDIS_PORT"], "6379");
        assert_eq!(v["MQTT_AUTH_USERNAME"], "sinlog");
        assert_eq!(v["MULTI"], "riga1\nriga2");
        assert_eq!(v["DB_CONNECTION"], "mysql");
    }

    #[test]
    fn resources() {
        let r = resources_from_env(&parse_env(ENV));
        let db = r.iter().find(|r| r.source == "DB_*").unwrap();
        assert_eq!((db.kind, db.name.as_str(), db.port, db.password.as_deref()), (DbKind::Mysql, "sinlog", 3307, Some("p@ss \"word\" #1")));
        assert_eq!(r.iter().filter(|r| r.kind == DbKind::Mysql).count(), 2, "{r:?}");
        let rep = r.iter().find(|r| r.source == "REPORT_DB_*").unwrap();
        assert_eq!((rep.name.as_str(), rep.host.as_str(), rep.port), ("report", "10.0.0.5", 3306));
        let redis = r.iter().find(|r| r.kind == DbKind::Redis).unwrap();
        assert_eq!((redis.password.clone(), redis.redis_db), (None, Some(0)));
        let mqtt = r.iter().find(|r| r.kind == DbKind::Mqtt).unwrap();
        assert_eq!((mqtt.username.as_str(), mqtt.port), ("sinlog", 1883));
        let influx = r.iter().find(|r| r.kind == DbKind::Influx).unwrap();
        assert_eq!((influx.host.as_str(), influx.port, influx.password.as_deref()), ("localhost", 8087, Some("tok==")));
        assert_eq!(influx.influx.as_ref().map(|o| (o.org.as_str(), o.https)), Some(("acme", false)));
    }

    #[test]
    fn http_urls() {
        assert_eq!(split_http_url("https://influx.example.com"), (true, "influx.example.com".into(), None));
        assert_eq!(split_http_url("http://[::1]:8086/api"), (false, "::1".into(), Some(8086)));
        assert_eq!(split_http_url("10.0.0.1:9999"), (false, "10.0.0.1".into(), Some(9999)));
    }

    #[test]
    fn artisan_list() {
        let json = r#"Deprecated: something
{"application":{"name":"Laravel"},"commands":[
 {"name":"queue:retry","description":"Retry a failed queue job","hidden":false,"definition":{"arguments":{"id":{"name":"id","is_required":false,"is_array":true,"description":"The ID","default":[]}},
  "options":{"help":{"name":"--help","shortcut":"-h","accept_value":false,"is_value_required":false,"description":"","default":false},
   "queue":{"name":"--queue","shortcut":"","accept_value":true,"is_value_required":true,"description":"Retry all","default":null}}}},
 {"name":"_complete","hidden":true,"definition":{}}]}"#;
        let c = parse_artisan_list(json).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].arguments[0].name, "id");
        assert!(c[0].arguments[0].array);
        assert_eq!(c[0].options.len(), 1);
        assert_eq!(c[0].options[0].name, "queue");
        assert!(c[0].options[0].accept_value);
    }
}
