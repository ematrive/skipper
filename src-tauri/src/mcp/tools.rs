//! The MCP tools: read-only access to the resources of the agent's server.
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::mask::Masker;
use super::secrets;
use super::AgentSession;
use crate::drivers::sql::ResultSet;
use crate::drivers::OpenConnection;
use crate::manager::AppState;
use crate::model::{ConnectionConfig, DbKind};

pub const RESOURCES_URI: &str = "connector://resources";

/// Result rows sent to the agent by default / at most.
const DEF_ROWS: usize = 200;
const MAX_ROWS: usize = 1000;
/// Text sent back per call (the agent's context is the limit).
const MAX_TEXT: usize = 60_000;
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Output {
    pub text: String,
    pub rows: Option<usize>,
}

fn ro() -> Value {
    json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false })
}

fn tool(name: &str, title: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": props, "required": required, "additionalProperties": false },
        "annotations": ro(),
    })
}

pub fn definitions() -> Vec<Value> {
    let res = json!({ "type": "string", "description": "Resource name, as listed by `resources`." });
    vec![
        tool("resources", "Risorse", "Lists the resources of this server the agent may read (databases, Redis, MQTT brokers, InfluxDB, Node-RED), with kind and default database. Call this first.", json!({}), &[]),
        tool(
            "db_schema",
            "Schema del database",
            "Without `table`: the tables and views of a schema (default: the resource's database) with estimated rows. With `table`: its columns, indexes and foreign keys.",
            json!({ "resource": res, "schema": { "type": "string" }, "table": { "type": "string" } }),
            &["resource"],
        ),
        tool(
            "db_query",
            "Query di lettura",
            "Runs ONE read-only SQL statement (SELECT, WITH…SELECT, SHOW, DESCRIBE, EXPLAIN) on a production database, in a read-only transaction, with a 30 s timeout. Writes are refused. Returns columns and rows (personal data may be masked). Prefer selective WHERE clauses and LIMIT.",
            json!({ "resource": res, "sql": { "type": "string" }, "schema": { "type": "string", "description": "Database/schema to run in (default: the resource's)." }, "limit": { "type": "integer", "minimum": 1, "maximum": MAX_ROWS, "description": "Max rows (default 200)." } }),
            &["resource", "sql"],
        ),
        tool(
            "db_explain",
            "Piano di esecuzione",
            "The execution plan of ONE read-only query (MySQL: EXPLAIN FORMAT=JSON, PostgreSQL: EXPLAIN FORMAT JSON, SQLite: EXPLAIN QUERY PLAN): full scans, unused indexes, filesort, temporary tables. `analyze` runs the query to get real rows and times (MySQL 8 / PostgreSQL), still read-only and with the 30 s timeout: use it only for queries that are not heavy.",
            json!({ "resource": res, "sql": { "type": "string" }, "schema": { "type": "string" }, "analyze": { "type": "boolean" } }),
            &["resource", "sql"],
        ),
        tool(
            "db_search",
            "Cerca un valore",
            "Searches a text value in every text column of every table of a schema (what a user says they cannot find, an order code…). `exact` uses = (fast, indexes) instead of contains.",
            json!({ "resource": res, "text": { "type": "string" }, "schema": { "type": "string" }, "exact": { "type": "boolean" } }),
            &["resource", "text"],
        ),
        tool(
            "laravel_failed_jobs",
            "Job falliti (Laravel)",
            "The most recent rows of Laravel's failed_jobs table: job class, queue, failed_at, exception and payload (shortened).",
            json!({ "resource": res, "schema": { "type": "string" }, "job": { "type": "string", "description": "Only this job class (displayName)." }, "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }),
            &["resource"],
        ),
        tool(
            "redis_scan",
            "Chiavi Redis",
            "Lists Redis keys matching a glob pattern (SCAN, never KEYS) with type and TTL.",
            json!({ "resource": res, "pattern": { "type": "string", "description": "Glob, e.g. `laravel_cache:*`." }, "db": { "type": "integer" }, "count": { "type": "integer", "minimum": 1, "maximum": 1000 } }),
            &["resource", "pattern"],
        ),
        tool("redis_get", "Valore Redis", "Reads a Redis key according to its type (string, hash, list, set, zset, stream), first 200 elements.", json!({ "resource": res, "key": { "type": "string" }, "db": { "type": "integer" } }), &["resource", "key"]),
        tool("redis_info", "INFO di Redis", "Redis INFO: memory, clients, keyspace, persistence.", json!({ "resource": res }), &["resource"]),
        tool(
            "laravel_queues",
            "Code Laravel (Redis)",
            "Laravel queues in Redis: pending, delayed and reserved jobs per queue.",
            json!({ "resource": res, "db": { "type": "integer" } }),
            &["resource"],
        ),
        tool(
            "mqtt_retained",
            "Valori MQTT",
            "The retained messages (last known values) under a topic filter, e.g. `sinlog/+/stato` or `macchine/#`.",
            json!({ "resource": res, "topic": { "type": "string" } }),
            &["resource", "topic"],
        ),
        tool(
            "mqtt_listen",
            "Ascolta MQTT",
            "Listens to a topic filter for some seconds (max 30) and returns the messages received (at most 200).",
            json!({ "resource": res, "topic": { "type": "string" }, "seconds": { "type": "integer", "minimum": 1, "maximum": 30 } }),
            &["resource", "topic"],
        ),
        tool(
            "influx_schema",
            "Schema InfluxDB",
            "InfluxDB 2.x: `what` = buckets | measurements | fields | tags | tagValues (bucket needed except for buckets; measurement for fields/tags/tagValues; tag for tagValues). `start` is a Flux duration like -30d.",
            json!({ "resource": res, "what": { "type": "string", "enum": ["buckets", "measurements", "fields", "tags", "tagValues"] }, "bucket": { "type": "string" }, "measurement": { "type": "string" }, "tag": { "type": "string" }, "start": { "type": "string" } }),
            &["resource", "what"],
        ),
        tool(
            "influx_query",
            "Query Flux",
            "Runs a read-only Flux query on InfluxDB 2.x (to() and packages that write or call out are refused). Use range() and aggregateWindow() to keep results small.",
            json!({ "resource": res, "flux": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": 5000 } }),
            &["resource", "flux"],
        ),
    ]
    .into_iter()
    .chain(super::api::definitions())
    .chain(super::nodered::definitions())
    .collect()
}

/// The resources an agent of this session may use.
pub async fn resources(state: &AppState, session: &AgentSession) -> Result<Vec<ConnectionConfig>> {
    let mut v: Vec<ConnectionConfig> = state
        .store
        .list_raw()
        .await?
        .into_iter()
        .filter(|c| c.server_id == session.server_id && !c.kind.is_files() && !c.kind.is_desktop() && c.agent.as_ref().is_none_or(|a| a.enabled))
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    Ok(v)
}

pub async fn instructions(state: &AppState, session: &AgentSession) -> String {
    let list = resources(state, session).await.unwrap_or_default();
    let names = list.iter().map(|c| format!("«{}» ({})", c.name, c.kind.label())).collect::<Vec<_>>().join(", ");
    if session.local {
        let investigation = if session.investigation.lock().unwrap().is_some() {
            " You are working on an investigation: call `investigation_brief` first (it has the customer's report and the screenshots), record each finding with `investigation_note` and, when it is over (cause found, fixed, or nothing more to do) or the user asks, close it with `investigation_close`, the outcome and the draft reply to the customer (`reply`, in the formality the brief says)."
        } else {
            " Skipper keeps the customer investigations of this server: `investigation_list` finds them (similar past cases too); to continue one, tie this session to it with `investigation_resume`, then `investigation_brief`, `investigation_note`, `investigation_close`."
        };
        return super::shell::instructions(&session.server_name, session.production, if names.is_empty() { "none offered" } else { &names }, state.agents.brave_active(&session.server_id)) + investigation;
    }
    let files = match &session.work {
        Some(w) => format!(
            "The application folder is {}{}. To change its files (code, views, components, config) call `propose_file` with the exact edits and a clear reason: \
             the user sees the diff in Skipper and approves, edits or rejects it, and Skipper writes the files. Your own file-editing tools are disabled \
             and shell commands that write need the user's approval: do not use sed, tee, redirections, git checkout or similar to change files. ",
            w.root,
            if w.project.label().is_empty() { String::new() } else { format!(" ({})", w.project.label()) }
        ),
        None => "No application folder is configured for this server: files cannot be proposed. ".into(),
    };
    let secret = session.work.as_ref().map(|w| secrets::patterns(&w.project).join(", ")).unwrap_or_else(|| ".env, auth.json, .npmrc".into());
    format!(
        "This MCP server is Skipper (the user's database client): it gives you READ-ONLY access to the resources of the server «{}»{}: {}. \
         When the user mentions Skipper or its resources, use these tools (call `resources` first); Skipper is not installed on this server. \
         Use these tools instead of command-line clients (mysql, redis-cli…). \
         For the server itself: `host_status` (services, disks, load), `laravel_errors` (what is failing, grouped), `logs_search` / `logs_tail`, \
         `web_stats`, `git_log` (what was deployed), `health_history` (when a problem started), `db_explain` for slow queries. \
         When working on an investigation, record each finding with `investigation_note` and, when it is over or the user asks, close it with `investigation_close` and the outcome; \
         `investigation_list` finds this server's investigations (similar past cases), `investigation_resume` ties this session to one to continue it. \
         NEVER read or print files with passwords, keys or tokens, nor look for credentials any other way (env, printenv, tinker, config:show, /proc/*/environ): \
         Skipper holds the credentials and you do not need them. Such files here: {secret}. \
         The HTTP requests the user saved for this server (API collection) are listed by `api_requests`: call GET ones with `api_call`, \
         the others with `propose_api` (Skipper fills in URLs and credentials). \
         Node-RED resources: `nodered_flows`, `nodered_flow`, `nodered_nodes` to read the flows, `nodered_debug` (debug messages, node errors and status, Node-RED's log) and `nodered_context` to see what they do; `nodered_node_help` documents a node type (help, properties, outputs, config nodes: read it before using a type) and `nodered_check` checks a change without proposing it; `nodered_tests` / `nodered_test_save` / `nodered_test_run` keep and run test suites of a flow (on an isolated temporary copy); `nodered_copy_flow` copies a flow (production too) to a «Node-RED di prova» to change and test it there; `propose_nodered` to change them, `nodered_inject` to start an inject node and `propose_nodered_module` to install or update a module of the palette (the user approves each). After a change, start it and check it with `nodered_debug`. \
         Reading tools never change data. If a fix needs a data change, call `propose_sql` or `propose_redis` with a clear reason: \
         the user reviews it in Skipper and approves, edits or rejects it; never try to write any other way. {files}\
         Personal data (e-mails, phones, tax codes, secrets) may come back masked with •••. \
         Keep queries selective (WHERE, LIMIT, time ranges): this is production.",
        session.server_name,
        if session.production { " (PRODUCTION)" } else { "" },
        if names.is_empty() { "none offered".into() } else { names }
    )
}

/// Short text of what a call did (panel, production log).
pub fn detail(args: &Value) -> String {
    let s = ["command", "sql", "flux", "text", "pattern", "key", "topic", "table", "what", "job", "request", "source", "path", "since"]
        .iter()
        .find_map(|k| args.get(*k).and_then(|v| v.as_str()).map(String::from))
        .or_else(|| args.get("files").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|f| f.get("path").and_then(|p| p.as_str())).collect::<Vec<_>>().join(", ")))
        .or_else(|| args.get("commands").and_then(|v| v.as_array()).map(|a| a.iter().map(|c| c.as_array().map(|x| x.iter().filter_map(|y| y.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default()).collect::<Vec<_>>().join("; ")))
        .unwrap_or_default();
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 300 {
        format!("{}…", one.chars().take(300).collect::<String>())
    } else {
        one
    }
}

fn arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

fn need<'a>(args: &'a Value, k: &str) -> Result<&'a str> {
    arg(args, k).ok_or_else(|| anyhow!("manca il parametro «{k}»"))
}

fn int(args: &Value, k: &str) -> Option<i64> {
    args.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

/// Compact JSON, cut to MAX_TEXT.
fn text(v: &Value) -> String {
    let s = v.to_string();
    if s.len() <= MAX_TEXT {
        return s;
    }
    let mut cut = MAX_TEXT;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}… [risultato tagliato a {} KB: restringi la richiesta]", &s[..cut], MAX_TEXT / 1000)
}

/// A result set for the agent: masked, and with as many rows as fit.
fn rows_text(mut rs: ResultSet, masker: &Masker, table: Option<&str>) -> Output {
    masker.result(table, &mut rs);
    let mut truncated = rs.truncated;
    let cols: Vec<&str> = rs.columns.iter().map(|c| c.name.as_str()).collect();
    let mut rows = rs.rows.clone();
    loop {
        let v = json!({ "columns": cols, "rows": rows, "truncated": truncated });
        let s = v.to_string();
        if s.len() <= MAX_TEXT || rows.len() <= 1 {
            let n = rows.len();
            return Output { text: text(&v), rows: Some(n) };
        }
        let keep = (rows.len() * MAX_TEXT / s.len()).max(1).min(rows.len() - 1);
        rows.truncate(keep);
        truncated = true;
    }
}

fn json_out(mut v: Value, masker: &Masker, rows: Option<usize>) -> Output {
    masker.json(&mut v);
    Output { text: text(&v), rows }
}

pub(crate) async fn resource(state: &AppState, session: &AgentSession, name: &str) -> Result<ConnectionConfig> {
    let list = resources(state, session).await?;
    list.iter()
        .find(|c| c.name.eq_ignore_ascii_case(name) || c.id == name)
        .cloned()
        .ok_or_else(|| anyhow!("risorsa «{name}» inesistente o non disponibile agli agenti. Disponibili: {}", list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")))
}

fn sql_kind(k: DbKind) -> Result<()> {
    if matches!(k, DbKind::Mysql | DbKind::Postgres | DbKind::Sqlite | DbKind::Mssql | DbKind::Oracle) {
        Ok(())
    } else {
        bail!("non è un database SQL ({})", k.label())
    }
}

fn default_schema(c: &ConnectionConfig, args: &Value) -> String {
    arg(args, "schema").map(String::from).unwrap_or_else(|| match c.kind {
        DbKind::Postgres => "public".into(),
        DbKind::Sqlite => "main".into(),
        DbKind::Mssql => "dbo".into(),
        _ => c.database.clone().unwrap_or_default(),
    })
}

pub async fn call(state: &AppState, session: &AgentSession, name: &str, args: &Value) -> Result<Output> {
    if name == "resources" {
        let list = resources(state, session).await?;
        let v: Vec<Value> = list.iter().map(|c| json!({ "name": c.name, "kind": c.kind.label(), "readOnly": c.read_only, "database": c.database, "redisDb": if c.kind == DbKind::Redis { json!(c.redis_db) } else { Value::Null } })).collect();
        let n = v.len();
        return Ok(Output { text: text(&json!({ "server": session.server_name, "production": session.production, "resources": v })), rows: Some(n) });
    }
    match name {
        "api_requests" => return super::api::list(state, session).await,
        "api_call" => return super::api::call(state, session, args).await,
        n if super::nodered::is_tool(n) => return super::nodered::call(state, session, n, args).await,
        _ => {}
    }
    let c = resource(state, session, need(args, "resource")?).await?;
    let masker = Masker::new(c.agent.as_ref());
    match name {
        "db_schema" => {
            sql_kind(c.kind)?;
            let open = state.get_open(&c.id).await?;
            let schema = default_schema(&c, args);
            match arg(args, "table") {
                Some(t) => {
                    let info = open.describe_table(&schema, t).await?;
                    Ok(Output { rows: Some(info.columns.len()), text: text(&serde_json::to_value(&info)?) })
                }
                None => {
                    let objs = open.list_objects(&schema).await?;
                    let v: Vec<Value> = objs.iter().filter(|o| o.kind == "table" || o.kind == "view").map(|o| json!({ "name": o.name, "kind": o.kind, "rows": o.row_estimate })).collect();
                    let n = v.len();
                    Ok(Output { text: text(&json!({ "schema": schema, "objects": v })), rows: Some(n) })
                }
            }
        }
        "db_query" => {
            sql_kind(c.kind)?;
            let sql = super::readonly::check(need(args, "sql")?)?;
            let limit = int(args, "limit").map(|l| l.clamp(1, MAX_ROWS as i64) as usize).unwrap_or(DEF_ROWS);
            let open = state.get_open(&c.id).await?;
            let rs = read_only(&open, arg(args, "schema").map(String::from), &sql, limit).await?;
            // The table, when the query reads only one (for `table.column` rules).
            let table = single_table(&sql);
            Ok(rows_text(rs, &masker, table.as_deref()))
        }
        "db_explain" => {
            sql_kind(c.kind)?;
            let sql = super::readonly::check(need(args, "sql")?)?;
            let body = sql.trim().trim_end_matches(';');
            if body.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("explain")) {
                bail!("passa la query senza EXPLAIN: lo aggiunge Skipper");
            }
            let analyze = args.get("analyze").and_then(|v| v.as_bool()).unwrap_or(false);
            let explain = explain_sql(c.kind, body, analyze)?;
            let open = state.get_open(&c.id).await?;
            let rs = read_only(&open, arg(args, "schema").map(String::from), &explain, 2000).await?;
            // One JSON document (MySQL, PostgreSQL) or a table of plan steps (SQLite).
            let plan: Vec<String> = rs.rows.iter().map(|r| r.iter().map(|v| v.clone().unwrap_or_default()).collect::<Vec<_>>().join(" | ")).collect();
            let n = plan.len();
            Ok(Output { text: text(&json!({ "statement": explain, "plan": plan.join("\n") })), rows: Some(n) })
        }
        "db_search" => {
            sql_kind(c.kind)?;
            let open = state.get_open(&c.id).await?;
            let req: crate::drivers::search::SearchRequest = serde_json::from_value(json!({
                "schema": default_schema(&c, args), "term": need(args, "text")?, "exact": args.get("exact").and_then(|v| v.as_bool()).unwrap_or(false), "limitPerTable": 20
            }))?;
            let cancel = CancellationToken::new();
            let found = std::sync::Mutex::new(Vec::<Value>::new());
            let mut run = Box::pin(crate::drivers::search::search(&open, &req, cancel.clone(), |ev| {
                if let crate::drivers::search::SearchEvent::Match { table, columns, mut result } = ev {
                    masker.result(Some(&table), &mut result);
                    let cols: Vec<&str> = result.columns.iter().map(|c| c.name.as_str()).collect();
                    found.lock().unwrap().push(json!({ "table": table, "matchedColumns": columns, "columns": cols, "rows": result.rows }));
                }
            }));
            // At the limit the search is cancelled and its current table finishes cleanly.
            let timed_out = tokio::select! {
                _ = &mut run => false,
                _ = tokio::time::sleep(Duration::from_secs(90)) => true,
            };
            if timed_out {
                cancel.cancel();
                let _ = tokio::time::timeout(Duration::from_secs(10), &mut run).await;
            }
            drop(run);
            let found = found.into_inner().unwrap();
            let n = found.len();
            Ok(Output { text: text(&json!({ "tables": found, "stoppedAfter90s": timed_out })), rows: Some(n) })
        }
        "laravel_failed_jobs" => {
            sql_kind(c.kind)?;
            let open = state.get_open(&c.id).await?;
            let limit = int(args, "limit").unwrap_or(10).clamp(1, 50) as usize;
            let page = open.failed_jobs(&default_schema(&c, args), arg(args, "job"), limit, 0).await?;
            let jobs: Vec<Value> = page
                .jobs
                .iter()
                .map(|j| json!({ "id": j.id, "queue": j.queue, "connection": j.connection, "job": j.job, "failedAt": j.failed_at, "exception": short(&j.exception, 4000), "payload": short(&j.payload, 3000) }))
                .collect();
            let n = jobs.len();
            Ok(json_out(json!({ "total": page.total, "jobs": jobs }), &masker, Some(n)))
        }
        "redis_scan" => {
            let open = redis(state, &c).await?;
            let db = int(args, "db").or(c.redis_db).unwrap_or(0);
            let count = int(args, "count").unwrap_or(200).clamp(1, 1000) as usize;
            let page = open.redis()?.scan(db, "0", need(args, "pattern")?, None, count).await?;
            let v = serde_json::to_value(&page)?;
            let n = v.get("keys").and_then(|k| k.as_array()).map(|a| a.len());
            Ok(json_out(v, &masker, n))
        }
        "redis_get" => {
            let open = redis(state, &c).await?;
            let db = int(args, "db").or(c.redis_db).unwrap_or(0);
            let key = crate::drivers::kv::RBytes::text(need(args, "key")?);
            let detail = open.redis()?.get(db, &key, "0", 200).await?;
            Ok(json_out(serde_json::to_value(&detail)?, &masker, None))
        }
        "redis_info" => {
            let open = redis(state, &c).await?;
            Ok(Output { text: short(&open.redis()?.info().await?, MAX_TEXT), rows: None })
        }
        "laravel_queues" => {
            let open = redis(state, &c).await?;
            let db = int(args, "db").or(c.redis_db).unwrap_or(0);
            let q = crate::drivers::kv_tools::laravel_queues(open.redis()?, db).await?;
            let n = q.len();
            Ok(json_out(serde_json::to_value(&q)?, &masker, Some(n)))
        }
        "mqtt_retained" | "mqtt_listen" => {
            if c.kind != DbKind::Mqtt {
                bail!("«{}» non è un broker MQTT", c.name);
            }
            let topic = need(args, "topic")?;
            crate::drivers::mqtt::check_topic(topic, true)?;
            let secs = if name == "mqtt_retained" { 2 } else { int(args, "seconds").unwrap_or(10).clamp(1, 30) as u64 };
            let msgs = mqtt_collect(state, &c, topic, Duration::from_secs(secs), name == "mqtt_retained").await?;
            let n = msgs.len();
            Ok(json_out(json!({ "messages": msgs, "seconds": secs }), &masker, Some(n)))
        }
        "influx_schema" | "influx_query" => {
            if c.kind != DbKind::Influx {
                bail!("«{}» non è InfluxDB", c.name);
            }
            let open = state.get_open(&c.id).await?;
            let h = open.influx()?;
            let cancel = CancellationToken::new();
            let guard = cancel.clone().drop_guard();
            let out = if name == "influx_query" {
                let limit = int(args, "limit").unwrap_or(1000).clamp(1, 5000) as usize;
                let r = tokio::time::timeout(Duration::from_secs(60), h.query(need(args, "flux")?, limit, &cancel)).await.map_err(|_| anyhow!("la query ha superato 60 secondi"))??;
                let rs = ResultSet { columns: r.columns, rows: r.rows, rows_affected: 0, truncated: r.truncated };
                rows_text(rs, &masker, None)
            } else if need(args, "what")? == "buckets" {
                let b = h.buckets().await?;
                let n = b.len();
                Output { text: text(&serde_json::to_value(&b)?), rows: Some(n) }
            } else {
                let mut req = args.clone();
                if req.get("start").is_none() {
                    req["start"] = json!("-30d");
                }
                let req: crate::drivers::influx::SchemaRequest = serde_json::from_value(req).context("parametri di influx_schema")?;
                let v = h.schema(&req, &cancel).await?;
                let n = v.len();
                Output { text: text(&json!(v)), rows: Some(n) }
            };
            drop(guard);
            Ok(out)
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

fn short(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}… [{} caratteri in tutto]", &s[..cut], s.chars().count())
}

async fn redis(state: &AppState, c: &ConnectionConfig) -> Result<std::sync::Arc<OpenConnection>> {
    if c.kind != DbKind::Redis {
        bail!("«{}» non è Redis", c.name);
    }
    state.get_open(&c.id).await
}

/// `FROM x` with no JOIN and no other FROM: the table (for `table.column` mask rules).
fn single_table(sql: &str) -> Option<String> {
    let code = super::readonly::code_only(sql);
    let up = code.to_ascii_uppercase();
    if up.matches(" FROM ").count() != 1 || up.contains(" JOIN ") {
        return None;
    }
    let i = up.find(" FROM ")? + 6;
    let t = code[i..].split_whitespace().next()?;
    let t = t.trim_matches(|c| c == '`' || c == '"' || c == '[' || c == ']' || c == ',' || c == ')');
    Some(t.rsplit('.').next().unwrap_or(t).trim_matches(|c| c == '`' || c == '"').to_string())
}

/// The EXPLAIN statement of a dialect (the same forms as the editor's «Spiega»).
pub(crate) fn explain_sql(kind: DbKind, sql: &str, analyze: bool) -> Result<String> {
    Ok(match kind {
        DbKind::Mysql if analyze => format!("EXPLAIN ANALYZE {sql}"),
        DbKind::Mysql => format!("EXPLAIN FORMAT=JSON {sql}"),
        DbKind::Postgres if analyze => format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {sql}"),
        DbKind::Postgres => format!("EXPLAIN (FORMAT JSON) {sql}"),
        DbKind::Sqlite => format!("EXPLAIN QUERY PLAN {sql}"),
        _ => bail!("il piano di esecuzione è disponibile per MySQL, PostgreSQL e SQLite"),
    })
}

/// One statement in a read-only transaction on a throwaway session; cancelled at the timeout.
pub(crate) async fn read_only(open: &OpenConnection, schema: Option<String>, sql: &str, limit: usize) -> Result<ResultSet> {
    let sid = format!("agent-{}", uuid::Uuid::new_v4());
    let (begin, end): (Option<&str>, Option<&str>) = match open.config.kind {
        DbKind::Mysql => (Some("START TRANSACTION READ ONLY"), Some("ROLLBACK")),
        DbKind::Postgres => (Some("BEGIN READ ONLY"), Some("ROLLBACK")),
        DbKind::Sqlite => (Some("PRAGMA query_only = ON"), Some("PRAGMA query_only = OFF")),
        // No session-level read-only transaction we can rely on: keyword check, then rollback.
        DbKind::Mssql => (None, Some("IF @@TRANCOUNT > 0 ROLLBACK")),
        DbKind::Oracle => (None, Some("ROLLBACK")),
        _ => bail!("non è un database SQL"),
    };
    let run = async {
        if let Some(b) = begin {
            let r = open.run_query(&sid, schema.clone(), b.into(), 1, &sid).await?;
            if let Some(e) = r.error {
                bail!(e);
            }
        }
        let out = open.run_query(&sid, schema.clone(), sql.to_string(), limit, &sid).await?;
        if let Some(e) = out.error {
            bail!(e);
        }
        Ok(out.results.into_iter().rev().find(|r| !r.columns.is_empty()).unwrap_or_default())
    };
    let r = match tokio::time::timeout(QUERY_TIMEOUT, run).await {
        Ok(r) => r,
        Err(_) => {
            let _ = open.cancel_query(&sid).await;
            Err(anyhow!("la query ha superato {} secondi ed è stata annullata: restringila (WHERE, LIMIT, indici)", QUERY_TIMEOUT.as_secs()))
        }
    };
    // Always: back to a clean state, then the session's connection is closed.
    if let Some(e) = end {
        let _ = tokio::time::timeout(Duration::from_secs(5), open.run_query(&sid, None, e.into(), 1, &format!("{sid}-end"))).await;
    }
    open.close_session(&sid).await;
    r
}

/// Messages on a topic filter for `wait`, on a client of its own (the user's subscriptions and
/// message list are not touched). `retained`: only retained ones, stop when they stop coming.
async fn mqtt_collect(state: &AppState, c: &ConnectionConfig, topic: &str, wait: Duration, retained: bool) -> Result<Vec<Value>> {
    let mut cfg = c.clone();
    let mut o = cfg.mqtt.clone().unwrap_or_default();
    o.client_id = format!("skipper-agent-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    o.clean_session = true;
    o.last_will = None;
    cfg.mqtt = Some(o);
    let secrets = state.secrets_for(&cfg, &Default::default()).await?;
    let open = crate::drivers::open(state.ssh.clone(), cfg, secrets).await?;
    let out = mqtt_messages(&open, topic, wait, retained).await;
    open.close().await;
    out
}

/// Messages on `topic` received by an open MQTT client within `wait`.
pub async fn mqtt_messages(open: &OpenConnection, topic: &str, wait: Duration, retained: bool) -> Result<Vec<Value>> {
    {
        let h = open.mqtt()?;
        let mut rx = h.events();
        h.subscribe(&[(topic.to_string(), 0)]).await?;
        let mut msgs = vec![];
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let next = tokio::time::timeout_at(deadline, rx.recv()).await;
            match next {
                Err(_) => break,
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(_)) => break,
                Ok(Ok(crate::drivers::mqtt::MqttEvent::Msg(m))) => {
                    if retained && !m.retain {
                        continue;
                    }
                    let payload = if m.payload.hex.is_some() { format!("(binario, {} byte in esadecimale) {}", m.payload.text.len(), short(m.payload.hex.as_deref().unwrap_or(""), 400)) } else { short(&m.payload.text, 4000) };
                    msgs.push(json!({ "topic": m.topic, "payload": payload, "retain": m.retain, "qos": m.qos, "at": chrono::DateTime::from_timestamp_millis(m.at_ms).map(|d| d.to_rfc3339()) }));
                    if msgs.len() >= 200 {
                        break;
                    }
                }
                Ok(Ok(_)) => {}
            }
        }
        Ok(msgs)
    }
}
