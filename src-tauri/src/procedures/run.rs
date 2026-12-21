//! Runs a procedure on a server, as a job: sources, parameters, preconditions, steps, message.
//!
//! Events go to the UI through a channel; a confirm step, a sudo password or a stop waits for
//! `procedure_answer`. Secrets are masked in everything that leaves the run; the message for the
//! customer (which may contain them) is only sent to the UI at the end, never saved. A run that
//! stopped on a failed step can be resumed from that step while the app is open, with the same
//! values (a generated password is not generated again).
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::Instant;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::format::{Capture, Param, ParamType, Procedure, Production, Step, StepKind};
use super::redact::Redactor;
use super::template::{self, item_text, lookup, Missing, Mode};
use crate::error::AppError;
use crate::manager::AppState;
use crate::model::ConnectionConfig;
use crate::sinlog::runner::Runner;
use crate::ssh::SshSession;
use crate::store::ProcedureRunRow;
use crate::term::shell_quote;

/// Bytes of a step's stdout kept for its checks and capture.
const MAX_KEEP: usize = 512 * 1024;
/// Lines of output kept per step in the history.
const HISTORY_LINES: usize = 40;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Pending,
    Running,
    Ok,
    Confirmed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum WaitKind {
    Confirm,
    Sudo,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RenderedMessage {
    pub title: String,
    pub to: String,
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RunEvent {
    ServerStart { server_id: String, server_name: String, run_id: String, production: bool },
    StepStart { server_id: String, step: usize, command: String },
    Output { server_id: String, step: usize, text: String },
    StepEnd { server_id: String, step: usize, status: StepStatus, why: Option<String>, elapsed_ms: u64, exit_code: Option<u32> },
    Waiting { server_id: String, step: usize, kind: WaitKind, text: String, wrong: bool },
    ServerEnd { server_id: String, run_id: String, status: String, why: Option<String>, report: String, message: Option<RenderedMessage>, resume_from: Option<usize> },
    Finished { status: String },
}

pub type Emit = Arc<dyn Fn(RunEvent) + Send + Sync>;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub ok: bool,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub remember: bool,
}

/// Jobs waiting for the user.
static PENDING: LazyLock<StdMutex<HashMap<String, oneshot::Sender<Answer>>>> = LazyLock::new(Default::default);

pub fn answer(job_id: &str, a: Answer) -> bool {
    match PENDING.lock().unwrap().remove(job_id) {
        Some(tx) => tx.send(a).is_ok(),
        None => false,
    }
}

/// Shows `event` (a `Waiting`) and waits for the answer; None when the run is cancelled.
async fn ask(cx: &Ctx<'_>, event: RunEvent) -> Option<Answer> {
    let job_id = cx.job_id.as_str();
    let cancel = &cx.cancel;
    let (tx, rx) = oneshot::channel();
    // Registered before the event goes out: an immediate answer is never lost.
    PENDING.lock().unwrap().insert(job_id.to_string(), tx);
    (cx.emit)(event);
    let r = tokio::select! {
        a = rx => a.ok(),
        _ = cancel.cancelled() => None,
    };
    PENDING.lock().unwrap().remove(job_id);
    r
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepRec {
    pub title: String,
    pub status: Option<StepStatus>,
    pub why: Option<String>,
    pub elapsed_ms: u64,
    pub exit_code: Option<u32>,
    /// As run, secrets masked.
    pub command: String,
    /// Last lines of the output, masked.
    pub output: String,
}

/// Where the procedure came from and at which commit.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    /// `repo` | `draft`
    pub source: String,
    pub repo_sha: Option<String>,
    pub dirty: bool,
}

/// What a run keeps in memory for «Riprendi».
struct RunMem {
    procedure: Procedure,
    origin: Origin,
    server_id: String,
    /// Params, sources and captures (with the secrets).
    ctx: Value,
    secrets: Vec<String>,
    steps: Vec<StepRec>,
    started_at: String,
    params_shown: Vec<(String, String)>,
    ntfy: bool,
    /// The Laravel app chosen for the run (None = the server's default one).
    app: Option<String>,
}

static RUNS: LazyLock<StdMutex<HashMap<String, Arc<tokio::sync::Mutex<RunMem>>>>> = LazyLock::new(Default::default);

/// The server and its session.
pub struct Target {
    pub id: String,
    pub config: ConnectionConfig,
    pub ssh: Arc<SshSession>,
}

pub async fn target(state: &AppState, server_id: &str) -> Result<Target> {
    let (config, t) = state.ssh_target(server_id).await?;
    let ssh = state.ssh.get(&t).await?;
    Ok(Target { id: server_id.into(), config, ssh })
}

/// The server with the Laravel app chosen in the run dialog (name or folder of one of the
/// server's apps) as `{app}`; None or empty: the default one.
pub async fn target_app(state: &AppState, server_id: &str, app: Option<&str>) -> Result<Target> {
    let mut t = target(state, server_id).await?;
    if let Some(a) = app.map(str::trim).filter(|a| !a.is_empty()) {
        let sid = if t.config.server_id.is_empty() { server_id } else { &t.config.server_id };
        let server = state.store.get_server(sid).await?;
        let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
        t.config.app_path = server.resolve_app(&resources, Some(a))?;
    }
    Ok(t)
}

fn app_path(config: &ConnectionConfig) -> Option<String> {
    config.app_path.as_deref().map(|p| p.trim().trim_end_matches('/').to_string()).filter(|p| !p.is_empty())
}

/// The shell script of a command or artisan step (`{app}` expanded first, then the placeholders).
fn script_of(kind: StepKind, command: &str, ctx: &Value, app: Option<&str>, missing: Missing) -> Result<String> {
    let cmd = crate::sinlog::multicmd::expand(command, app);
    let rendered = template::render(&cmd, ctx, Mode::Shell, missing)?;
    Ok(match kind {
        StepKind::Artisan => {
            let app = app.ok_or_else(|| anyhow!("il server non ha il percorso dell'app Laravel"))?;
            format!("cd {} && php artisan {} --no-ansi --no-interaction", shell_quote(app), rendered.trim())
        }
        _ => rendered,
    })
}

struct Exec {
    stdout: String,
    stderr: String,
    exit_code: Option<u32>,
}

/// Runs `script` with a timeout that also stops it on the server; stdout chunks to `on_out`.
async fn exec(ssh: &Arc<SshSession>, script: &str, stdin: Option<String>, secs: u64, cancel: &CancellationToken, mut on_out: impl FnMut(&str)) -> Result<Exec> {
    let input = std::io::Cursor::new(stdin.map(|s| if s.ends_with('\n') { s } else { format!("{s}\n") }).unwrap_or_default().into_bytes());
    let mut kept: Vec<u8> = Vec::new();
    let mut carry: Vec<u8> = Vec::new();
    let runner = Runner::Ssh(ssh.clone());
    // The shell's pid (it becomes `timeout` with exec, leader of the command's process group):
    // «Ferma» stops the command on the server too, not only the SSH channel.
    let pidfile = format!("/tmp/.skipper-proc-{}", uuid::Uuid::new_v4().simple());
    let wrapped = format!("echo $$ > {pidfile}; {}", crate::git::with_timeout(script, secs));
    let r = runner
        .exec_stream(
            &wrapped,
            input,
            |chunk| {
                kept.extend_from_slice(chunk);
                if kept.len() > MAX_KEEP * 2 {
                    kept.drain(..kept.len() - MAX_KEEP);
                }
                carry.extend_from_slice(chunk);
                let valid = match std::str::from_utf8(&carry) {
                    Ok(_) => carry.len(),
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    Err(_) => carry.len(),
                };
                let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
                carry.drain(..valid);
                if !text.is_empty() {
                    on_out(&text);
                }
                Ok(())
            },
            cancel,
        )
        .await;
    let cleanup = if cancel.is_cancelled() {
        format!("p=$(cat {pidfile} 2>/dev/null) && [ -n \"$p\" ] && {{ kill -TERM -- -$p 2>/dev/null || kill -TERM $p 2>/dev/null; }}; rm -f {pidfile}")
    } else {
        format!("rm -f {pidfile}")
    };
    if let Err(e) = ssh.exec(&cleanup).await {
        log::warn!("procedura: pulizia sul server non riuscita: {e:#}");
    }
    let r = r?;
    if !carry.is_empty() {
        on_out(&String::from_utf8_lossy(&carry));
    }
    let (stdout, _) = crate::sinlog::multicmd::tail(String::from_utf8_lossy(&kept).into_owned(), MAX_KEEP);
    Ok(Exec { stdout, stderr: r.stderr, exit_code: r.exit_code })
}

/// The JSON object a command printed: its last line that is one (warnings before it don't
/// matter), else the whole output.
pub fn parse_json(stdout: &str) -> Option<Value> {
    for line in stdout.lines().rev() {
        let l = line.trim();
        if l.starts_with('{')
            && let Ok(v) = serde_json::from_str::<Value>(l)
        {
            return Some(v);
        }
    }
    serde_json::from_str(stdout.trim()).ok()
}

fn last_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.trim_end().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

// ---------- the SinLog API ----------

/// The secrets the sources read: sensitive values of the `.env` (the API token among them).
pub fn source_secrets(p: &Procedure, ctx: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for s in p.sources.iter().filter(|s| s.kind == StepKind::Env) {
        if let Some(m) = ctx.get(&s.id).and_then(|v| v.as_object()) {
            for (k, v) in m {
                if super::format::sensitive_key(k)
                    && let Some(v) = v.as_str().filter(|v| !v.is_empty())
                {
                    out.push(v.to_string());
                }
            }
        }
    }
    let api = p.api.is_some() || p.steps.iter().any(|s| s.kind == StepKind::Api) || p.sources.iter().any(|s| s.kind == StepKind::Api);
    if api
        && let Ok(tok) = template::render(&p.api_config().token, ctx, Mode::Raw, Missing::Error)
        && !tok.trim().is_empty()
    {
        out.push(tok.trim().to_string());
    }
    out
}

/// The values the sources read as the UI and the agents may see them: sensitive `.env` values masked.
pub fn shown_sources(p: &Procedure, ctx: &Value) -> Value {
    let mut out = Map::new();
    for s in &p.sources {
        let Some(v) = ctx.get(&s.id) else { continue };
        let v = match (s.kind, v) {
            (StepKind::Env, Value::Object(m)) => Value::Object(m.iter().map(|(k, x)| (k.clone(), if super::format::sensitive_key(k) { Value::String(crate::redact::MASK.into()) } else { x.clone() })).collect()),
            _ => v.clone(),
        };
        out.insert(s.id.clone(), v);
    }
    Value::Object(out)
}

pub struct ApiReply {
    pub status: u16,
    pub body: String,
    /// `PUT https://…/path` (no body).
    pub line: String,
}

/// Base URL of the API (`api.base` rendered), without the final `/`.
fn api_base(p: &Procedure, ctx: &Value) -> Result<String> {
    let base = template::render(&p.api_config().base, ctx, Mode::Raw, Missing::Error).map_err(|e| anyhow!("indirizzo dell'API: {e:#}"))?;
    let base = base.trim().trim_end_matches('/').to_string();
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        bail!("indirizzo dell'API non valido: «{base}» (APP_URL nel .env?)");
    }
    Ok(base)
}

/// A request to the API through the server. The server first connects to its own web server
/// (127.0.0.1, with the real name for TLS and Host), then — if nothing answers there — to the
/// URL's host; the choice is kept in `run.dial` for the next requests. A 429 waits for
/// `Retry-After` (at most 60 s) and tries again (three times at most).
#[allow(clippy::too_many_arguments)]
pub async fn api_call(state: &AppState, p: &Procedure, t: &Target, ctx: &mut Value, method: &str, path: &str, body: Option<&Value>, secs: u64, cancel: &CancellationToken) -> Result<ApiReply> {
    use crate::api::{ApiRequest, Auth, Body, Via};
    let base = api_base(p, ctx)?;
    let token = template::render(&p.api_config().token, ctx, Mode::Raw, Missing::Error).map_err(|e| anyhow!("token dell'API: {e:#}"))?;
    if token.trim().is_empty() {
        bail!("token dell'API vuoto (AUTH_PROVISIONING_API_TOKEN o AUTH_INTERNAL_API_TOKEN nel .env?)");
    }
    let url = format!("{base}{path}");
    let mut req = ApiRequest {
        method: method.to_uppercase(),
        url: url.clone(),
        headers: vec![crate::api::Pair { key: "Accept".into(), value: "application/json".into(), enabled: true, file: false }],
        body: body.map(|b| Body::Json { text: b.to_string() }).unwrap_or_default(),
        auth: Auth::Bearer { token: token.trim().to_string(), prefix: String::new() },
        via: Via::Server,
        timeout_ms: Some(secs * 1000),
        follow_redirects: method.eq_ignore_ascii_case("GET"),
        ..Default::default()
    };
    let line = format!("{} {url}", method.to_uppercase());
    let known = ctx.get("run").and_then(|r| r.get("dial")).and_then(|d| d.as_str()).map(String::from);
    let mut attempts: Vec<Option<String>> = match known.as_deref() {
        Some("local") => vec![Some("127.0.0.1".into())],
        Some(_) => vec![None],
        None => vec![Some("127.0.0.1".into()), None],
    };
    let mut retries_429 = 0;
    loop {
        req.dial_host = attempts.first().cloned().flatten();
        let r = tokio::select! {
            r = crate::api::send(state, &t.id, &req) => r,
            _ = cancel.cancelled() => bail!("fermata"),
        };
        match r {
            Ok(resp) => {
                if known.is_none() {
                    ctx["run"]["dial"] = json!(if req.dial_host.is_some() { "local" } else { "host" });
                }
                if resp.status == 429 && retries_429 < 3 {
                    retries_429 += 1;
                    let wait = resp.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("retry-after")).and_then(|(_, v)| v.trim().parse::<u64>().ok()).unwrap_or(10).clamp(1, 60);
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(wait)) => {}
                        _ = cancel.cancelled() => bail!("fermata"),
                    }
                    continue;
                }
                let body = if resp.body_base64 { String::new() } else { resp.body };
                return Ok(ApiReply { status: resp.status, body, line });
            }
            // Only a first try on the server's own web server is repeated, and only when doing it
            // again can't write twice (a read, a dry run, or nothing listening).
            Err(e) if attempts.len() > 1 && known.is_none() && (method.eq_ignore_ascii_case("GET") || path.contains("dry_run=1") || format!("{e:#}").contains("non raggiungibile")) => {
                log::info!("procedura: {url} non raggiungibile da 127.0.0.1 sul server ({e:#}), provo con l'host");
                attempts.remove(0);
            }
            Err(e) => return Err(e),
        }
    }
}

// ---------- sources, values, preconditions ----------

/// Runs the sources: their values by id, or the message of the first that failed.
pub async fn run_sources(state: &AppState, p: &Procedure, t: &Target, ctx: &mut Value, cancel: &CancellationToken) -> Result<()> {
    let app = app_path(&t.config);
    for s in &p.sources {
        let what = if s.title.is_empty() { s.id.clone() } else { s.title.clone() };
        let fail = |detail: String| -> anyhow::Error {
            match &s.fail_message {
                Some(m) => anyhow!("{m}\n\n{what}: {detail}"),
                None => anyhow!("{what}: {detail}"),
            }
        };
        match s.kind {
            StepKind::Env => {
                let app = app.as_deref().ok_or_else(|| anyhow!("il server non ha il percorso dell'app Laravel"))?;
                let out = exec(&t.ssh, &format!("cat -- {}", shell_quote(&format!("{app}/.env"))), None, s.timeout_secs, cancel, |_| {}).await?;
                if out.exit_code != Some(0) {
                    return Err(fail(format!("lettura di {app}/.env non riuscita: {}", out.stderr.trim())));
                }
                let vars = crate::sinlog::laravel::parse_env(&out.stdout);
                ctx[&s.id] = Value::Object(vars.into_iter().map(|(k, v)| (k, Value::String(v))).collect());
                continue;
            }
            StepKind::Api => {
                let path = template::render(&s.path, ctx, Mode::Raw, Missing::Error)?;
                let r = api_call(state, p, t, ctx, "GET", &path, None, s.timeout_secs, cancel).await.map_err(|e| fail(format!("{e:#}")))?;
                if !(200..300).contains(&r.status) {
                    let body = last_lines(&Redactor::new(source_secrets(p, ctx).iter().map(String::as_str)).mask(&r.body), 6);
                    return Err(fail(format!("HTTP {}: {}", r.status, body.trim())));
                }
                ctx[&s.id] = parse_json(&r.body).ok_or_else(|| fail("la risposta non è JSON".into()))?;
                continue;
            }
            _ => {}
        }
        let script = script_of(s.kind, &s.command, ctx, app.as_deref(), Missing::Error)?;
        let out = exec(&t.ssh, &script, None, s.timeout_secs, cancel, |_| {}).await?;
        if out.exit_code == Some(124) {
            return Err(fail(format!("nessuna risposta in {} s", s.timeout_secs)));
        }
        if out.exit_code != Some(0) {
            let err = last_lines(&format!("{}\n{}", out.stdout, out.stderr), 6);
            return Err(fail(format!("codice di uscita {}: {}", out.exit_code.map(|c| c.to_string()).unwrap_or("?".into()), err.trim())));
        }
        let v = match s.capture {
            Capture::Json => parse_json(&out.stdout).ok_or_else(|| fail("l'output non è JSON".into()))?,
            _ => Value::String(out.stdout.trim().to_string()),
        };
        ctx[&s.id] = v;
    }
    Ok(())
}

/// Values of a list in the context (strings, or objects with value/code, or with `field`).
pub fn choice_values(list: Option<&Value>, field: Option<&str>) -> Vec<String> {
    list.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .map(|x| match x {
                    Value::Object(m) => match field {
                        Some(f) => m.get(f).map(item_text).unwrap_or_default(),
                        None => m.get("value").or_else(|| m.get("code")).map(item_text).unwrap_or_default(),
                    },
                    other => item_text(other),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The choices of a param as `{value, label, sub}` (what the dialog and the agents show).
pub fn choices(x: &super::format::Param, ctx: &Value) -> Vec<Value> {
    if !x.options.is_empty() {
        return x.options.iter().map(|o| json!({ "value": o, "label": o })).collect();
    }
    let Some(list) = x.source.as_deref().and_then(|s| lookup(ctx, s)).and_then(|v| v.as_array()) else { return vec![] };
    let values = choice_values(Some(&Value::Array(list.clone())), x.choice_value.as_deref());
    list.iter()
        .zip(values)
        .map(|(it, value)| {
            let label = match (&x.choice_label, it) {
                (Some(tpl), Value::Object(_)) => template::render(tpl, it, Mode::Raw, Missing::Placeholder).unwrap_or_else(|_| value.clone()),
                (_, Value::Object(m)) => m.get("label").map(item_text).unwrap_or_else(|| value.clone()),
                _ => value.clone(),
            };
            let sub = it.get("sections").or_else(|| it.get("sub")).and_then(|v| v.as_bool()).unwrap_or(false);
            json!({ "value": value, "label": label, "sub": sub })
        })
        .collect()
}

fn generate_password(len: usize, symbols: bool) -> Result<String> {
    const ALNUM: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    const SYM: &[u8] = b"!#%+-=?@_";
    let alphabet: Vec<u8> = if symbols { [ALNUM, SYM].concat() } else { ALNUM.to_vec() };
    let n = alphabet.len();
    let limit = 256 - (256 % n);
    loop {
        let mut out = String::with_capacity(len);
        while out.len() < len {
            let mut buf = [0u8; 64];
            getrandom::fill(&mut buf).map_err(|e| anyhow!("generatore casuale: {e}"))?;
            for b in buf {
                if (b as usize) < limit && out.len() < len {
                    out.push(alphabet[b as usize % n] as char);
                }
            }
        }
        let has = |f: fn(&char) -> bool| out.chars().any(|c| f(&c));
        if has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase) && has(char::is_ascii_digit) {
            return Ok(out);
        }
    }
}

fn email_ok(s: &str) -> bool {
    let Some((user, domain)) = s.split_once('@') else { return false };
    !user.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !s.chars().any(|c| c.is_whitespace()) && !domain.contains('@')
}

/// Checks the values typed in the dialog against the params (and the sources' lists), fills
/// defaults and generates the passwords. Returns the values and the secrets.
/// `max` and `pattern` of a typed value; the message of a wrong format carries the param's help.
fn check_text(x: &Param, s: &str) -> Result<()> {
    let label = x.label();
    if let Some(m) = x.max
        && s.chars().count() > m
    {
        bail!("{label}: al massimo {m} caratteri");
    }
    if let Some(re) = &x.pattern {
        let re = regex::Regex::new(&format!("^(?:{re})$"))?;
        if !re.is_match(s) {
            if x.help.is_empty() {
                bail!("{label}: formato non valido");
            }
            bail!("{label}: formato non valido ({})", x.help.trim_end_matches('.'));
        }
    }
    Ok(())
}

pub fn check_values(p: &Procedure, input: &Map<String, Value>, ctx: &Value) -> Result<(Map<String, Value>, Vec<String>)> {
    let mut out = Map::new();
    let mut secrets = Vec::new();
    for x in &p.params {
        let label = x.label();
        let raw = input.get(&x.name).filter(|v| !v.is_null());
        let v = match x.kind {
            ParamType::Bool => Value::Bool(raw.and_then(|v| v.as_bool()).unwrap_or(false)),
            ParamType::Password => {
                let typed = raw.and_then(|v| v.as_str()).unwrap_or("").to_string();
                let pw = match (&x.generate, typed.is_empty()) {
                    (Some(g), true) => generate_password(g.length, g.symbols)?,
                    (_, false) => {
                        // Typed by hand (a PIN): the same limits as a text.
                        check_text(x, &typed)?;
                        typed
                    }
                    (None, true) if x.required => bail!("{label}: obbligatoria"),
                    (None, true) => String::new(),
                };
                if !pw.is_empty() {
                    secrets.push(pw.clone());
                }
                Value::String(pw)
            }
            ParamType::Multi => {
                let allowed = choice_values(x.source.as_deref().and_then(|s| lookup(ctx, s)), x.choice_value.as_deref());
                let subs = choice_values(x.sub_source.as_deref().and_then(|s| lookup(ctx, s)), None);
                let mut items: Vec<Value> = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for it in raw.and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                    let value = match &it {
                        Value::Object(m) => m.get("value").or_else(|| m.get("code")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        Value::String(s) => s.clone(),
                        _ => String::new(),
                    };
                    if value.is_empty() {
                        continue;
                    }
                    if !allowed.contains(&value) {
                        bail!("{label}: «{value}» non è tra le scelte del server");
                    }
                    if !seen.insert(value.clone()) {
                        bail!("{label}: «{value}» ripetuto");
                    }
                    let sub: Vec<String> = it.get("sub").and_then(|s| s.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
                    for s in &sub {
                        if !subs.contains(s) {
                            bail!("{label}: «{s}» non è tra le scelte del server");
                        }
                    }
                    items.push(json!({ "value": value, "sub": sub }));
                }
                if items.is_empty() && x.required {
                    bail!("{label}: scegline almeno uno");
                }
                Value::Array(items)
            }
            _ => {
                let mut s = raw.map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => item_text(other),
                })
                .unwrap_or_default();
                if x.kind != ParamType::Text {
                    s = s.trim().to_string();
                }
                if s.is_empty() {
                    s = x.default.clone().unwrap_or_default();
                }
                if s.is_empty() {
                    if x.required {
                        bail!("{label}: obbligatorio");
                    }
                } else {
                    check_text(x, &s)?;
                    if x.kind == ParamType::Email && !email_ok(&s) {
                        bail!("{label}: indirizzo email non valido");
                    }
                    if x.kind == ParamType::Enum {
                        let allowed = if x.options.is_empty() { choice_values(x.source.as_deref().and_then(|src| lookup(ctx, src)), x.choice_value.as_deref()) } else { x.options.clone() };
                        if !allowed.contains(&s) {
                            bail!("{label}: «{s}» non è tra le scelte");
                        }
                    }
                }
                Value::String(s)
            }
        };
        out.insert(x.name.clone(), v);
    }
    Ok((out, secrets))
}

fn major(v: &str) -> Option<u64> {
    let s = v.trim().trim_start_matches(['v', 'V']);
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub title: String,
    pub ok: bool,
    pub value: String,
    pub message: Option<String>,
}

pub fn preconditions(p: &Procedure, ctx: &Value) -> Vec<CheckResult> {
    p.preconditions
        .iter()
        .map(|c| {
            let value = template::render(&c.value, ctx, Mode::Raw, Missing::Error);
            let (ok, value) = match value {
                Err(e) => (false, format!("{e:#}")),
                Ok(v) => {
                    let mut ok = true;
                    if let Some(eq) = &c.equals {
                        ok &= v == *eq;
                    }
                    if !c.one_of.is_empty() {
                        ok &= c.one_of.contains(&v);
                    }
                    if let Some(min) = &c.min_version
                        && let (Some(have), Some(want)) = (major(&v), major(min))
                    {
                        ok &= have >= want;
                    }
                    (ok, v)
                }
            };
            let message = (!ok).then(|| if c.message.is_empty() { format!("{}: «{value}»", c.title) } else { template::render(&c.message, ctx, Mode::Raw, Missing::Placeholder).unwrap_or_else(|_| c.message.clone()) });
            CheckResult { title: c.title.clone(), ok, value, message }
        })
        .collect()
}

/// Params as shown in the report and history: secrets masked.
pub fn shown_params(p: &Procedure, values: &Map<String, Value>) -> Vec<(String, String)> {
    p.params
        .iter()
        .map(|x| {
            let v = values.get(&x.name).cloned().unwrap_or(Value::Null);
            let text = if x.is_secret() {
                if v.as_str().is_some_and(|s| !s.is_empty()) { crate::redact::MASK.to_string() } else { String::new() }
            } else {
                match &v {
                    Value::Array(a) => a.iter().map(item_text).collect::<Vec<_>>().join(", "),
                    Value::Bool(b) => if *b { "sì" } else { "no" }.into(),
                    other => item_text(other),
                }
            };
            (x.label().to_string(), text)
        })
        .collect()
}

/// Rendered commands of the steps, for the confirmation before running (secrets can't be in a
/// command; values read by the steps are shown as ‹passo.campo›).
pub fn preview(p: &Procedure, ctx: &Value, app: Option<&str>) -> Vec<String> {
    p.steps
        .iter()
        .map(|s| match s.kind {
            StepKind::Confirm => format!("[conferma] {}", s.label()),
            StepKind::Api => {
                let path = template::render(&s.path, ctx, Mode::Raw, Missing::Placeholder).unwrap_or_else(|e| format!("{e:#}"));
                let mut line = format!("{} {path}", s.method.to_uppercase());
                if let Some(b) = &s.body {
                    let body = template::render_value(b, ctx, Missing::Placeholder).map(|v| serde_json::to_string_pretty(&v).unwrap_or_default()).unwrap_or_else(|e| format!("{e:#}"));
                    line.push('\n');
                    line.push_str(&body);
                }
                line
            }
            kind => {
                let cmd = script_of(kind, &s.command, ctx, app.or(Some("{app}")), Missing::Placeholder).unwrap_or_else(|e| format!("{e:#}"));
                match kind {
                    StepKind::Sudo => format!("[sudo] {cmd}"),
                    _ => cmd,
                }
            }
        })
        .zip(&p.steps)
        .map(|(line, s)| if s.always { format!("[sempre] {line}") } else { line })
        .collect()
}

// ---------- the run ----------

pub struct Ctx<'a> {
    /// None in the tests (no ntfy).
    pub app: Option<tauri::AppHandle>,
    pub state: &'a AppState,
    pub emit: Emit,
    pub cancel: CancellationToken,
    pub job_id: String,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The server context with what the sources read (secrets included: memory only). A batch reads
/// them once for all its items.
pub async fn read_sources(state: &AppState, p: &Procedure, t: &Target, cancel: &CancellationToken) -> Result<Value> {
    if t.config.production && p.production == Production::Forbid {
        bail!("questa procedura non si esegue sui server di produzione");
    }
    if p.requires_app && app_path(&t.config).is_none() {
        bail!("il server non ha il percorso dell'app Laravel: impostalo in Modifica server");
    }
    let mut ctx = json!({ "server": { "id": t.id, "name": t.config.name } });
    run_sources(state, p, t, &mut ctx, cancel).await?;
    Ok(ctx)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedStep {
    pub title: String,
    pub ok: bool,
    pub why: Option<String>,
}

/// Checks one set of values without writing anything: values, preconditions, then the
/// read-only steps up to the first one that writes (the dry runs). Passwords are generated for
/// the check and thrown away.
pub async fn check_only(state: &AppState, p: &Procedure, t: &Target, sources: &Value, values: &Map<String, Value>, cancel: &CancellationToken) -> Result<Vec<CheckedStep>> {
    let mut ctx = sources.clone();
    let (vals, mut secrets) = check_values(p, values, &ctx)?;
    secrets.extend(source_secrets(p, &ctx));
    let red = Redactor::new(secrets.iter().map(String::as_str));
    for (k, v) in vals {
        ctx[&k] = v;
    }
    let failed: Vec<String> = preconditions(p, &ctx).into_iter().filter(|c| !c.ok).filter_map(|c| c.message).collect();
    if !failed.is_empty() {
        bail!("{}", red.mask(&failed.join("\n")));
    }
    let app = app_path(&t.config);
    let mut out = Vec::new();
    for step in p.steps.iter().take_while(|s| s.read_only && matches!(s.kind, StepKind::Api | StepKind::Command | StepKind::Artisan)) {
        let exec_out: Result<Exec> = async {
            if step.kind == StepKind::Api {
                let path = template::render(&step.path, &ctx, Mode::Raw, Missing::Error)?;
                let body = step.body.as_ref().map(|b| template::render_value(b, &ctx, Missing::Error)).transpose()?;
                let r = api_call(state, p, t, &mut ctx, &step.method, &path, body.as_ref(), step.timeout_secs, cancel).await?;
                let code = if (200..300).contains(&r.status) { 0 } else { r.status as u32 };
                Ok(Exec { stdout: r.body, stderr: format!("HTTP {}", r.status), exit_code: Some(code) })
            } else {
                let script = script_of(step.kind, &step.command, &ctx, app.as_deref(), Missing::Error)?;
                let stdin = step.stdin.as_ref().map(|tpl| template::render(tpl, &ctx, Mode::Raw, Missing::Error)).transpose()?;
                exec(&t.ssh, &script, stdin, step.timeout_secs, cancel, |_| {}).await
            }
        }
        .await;
        let why = match exec_out {
            Ok(o) => judge(step, &o, &mut ctx),
            Err(e) => Some(format!("{e:#}")),
        };
        let ok = why.is_none();
        out.push(CheckedStep { title: step.label(), ok, why: why.map(|w| red.mask(&w).into_owned()) });
        if !ok && step.stop_on_fail {
            break;
        }
    }
    Ok(out)
}

/// Starts a fresh run of `p` on one server. Returns the run's final status.
pub async fn run_fresh(cx: &Ctx<'_>, p: &Procedure, origin: &Origin, server_id: &str, values: &Map<String, Value>, ntfy: bool, app: Option<&str>) -> String {
    run_fresh_with(cx, p, origin, server_id, values, ntfy, None, app).await.0
}

/// `run_fresh` with the sources already read (`sources`, from `read_sources`). Returns the
/// final status and the masked reason.
#[allow(clippy::too_many_arguments)]
pub async fn run_fresh_with(cx: &Ctx<'_>, p: &Procedure, origin: &Origin, server_id: &str, values: &Map<String, Value>, ntfy: bool, sources: Option<&Value>, app: Option<&str>) -> (String, Option<String>) {
    let run_id = uuid::Uuid::new_v4().to_string();
    let started_at = now();
    // Server, sources, values and preconditions: a failure here ends the run before any step.
    type Prepared = (Target, Value, Vec<String>, Vec<(String, String)>);
    let prepared: Result<Prepared> = async {
        let t = target_app(cx.state, server_id, app).await?;
        (cx.emit)(RunEvent::ServerStart { server_id: server_id.into(), server_name: t.config.name.clone(), run_id: run_id.clone(), production: t.config.production });
        if t.config.production && p.production == Production::Forbid {
            bail!("questa procedura non si esegue sui server di produzione");
        }
        if p.requires_app && app_path(&t.config).is_none() {
            bail!("il server non ha il percorso dell'app Laravel: impostalo in Modifica server");
        }
        let mut ctx = match sources {
            Some(s) => s.clone(),
            None => {
                let mut ctx = json!({ "server": { "id": server_id, "name": t.config.name } });
                run_sources(cx.state, p, &t, &mut ctx, &cx.cancel).await?;
                ctx
            }
        };
        let (vals, mut secrets) = check_values(p, values, &ctx)?;
        secrets.extend(source_secrets(p, &ctx));
        let shown = shown_params(p, &vals);
        for (k, v) in vals {
            ctx[&k] = v;
        }
        let failed: Vec<String> = preconditions(p, &ctx).into_iter().filter(|c| !c.ok).filter_map(|c| c.message).collect();
        if !failed.is_empty() {
            bail!("{}", failed.join("\n"));
        }
        Ok((t, ctx, secrets, shown))
    }
    .await;
    let (t, ctx, secrets, shown) = match prepared {
        Ok(x) => x,
        Err(e) => {
            let why = format!("{e:#}");
            let name = cx.state.store.get(server_id).await.map(|c| c.name).unwrap_or_else(|_| server_id.to_string());
            let mem = RunMem { procedure: p.clone(), origin: origin.clone(), server_id: server_id.into(), ctx: Value::Null, secrets: vec![], steps: blank_steps(p), started_at, params_shown: vec![], ntfy, app: app.map(str::to_string) };
            let report = report(&mem, &name, false, "failed", Some(&why), &Redactor::default());
            save(cx.state, &run_id, &mem, &name, false, "failed", Some(&why), &report, &Redactor::default()).await;
            (cx.emit)(RunEvent::ServerEnd { server_id: server_id.into(), run_id, status: "failed".into(), why: Some(why.clone()), report, message: None, resume_from: None });
            return ("failed".into(), Some(why));
        }
    };
    let mem = RunMem { procedure: p.clone(), origin: origin.clone(), server_id: server_id.into(), ctx, secrets, steps: blank_steps(p), started_at, params_shown: shown, ntfy, app: app.map(str::to_string) };
    let mem = Arc::new(tokio::sync::Mutex::new(mem));
    RUNS.lock().unwrap().insert(run_id.clone(), mem.clone());
    let status = steps(cx, &run_id, &mem, &t, 0).await;
    let why = {
        let m = mem.lock().await;
        m.steps.iter().filter(|s| s.status == Some(StepStatus::Failed)).filter_map(|s| s.why.clone()).next()
    };
    (status, why)
}

/// Resumes a run from `from` (a failed or skipped step).
pub async fn run_resume(cx: &Ctx<'_>, run_id: &str, from: usize) -> Result<String> {
    let mem = RUNS.lock().unwrap().get(run_id).cloned().ok_or_else(|| anyhow!("questa esecuzione non si può più riprendere (Skipper è stato chiuso?): ricominciala"))?;
    let (server_id, app) = {
        let m = mem.lock().await;
        (m.server_id.clone(), m.app.clone())
    };
    let t = target_app(cx.state, &server_id, app.as_deref()).await?;
    (cx.emit)(RunEvent::ServerStart { server_id: server_id.clone(), server_name: t.config.name.clone(), run_id: run_id.into(), production: t.config.production });
    {
        let m = mem.lock().await;
        if from >= m.procedure.steps.len() {
            bail!("passo {} inesistente", from + 1);
        }
    }
    Ok(steps(cx, run_id, &mem, &t, from).await)
}

fn blank_steps(p: &Procedure) -> Vec<StepRec> {
    p.steps.iter().map(|s| StepRec { title: s.label(), status: Some(StepStatus::Pending), ..Default::default() }).collect()
}

async fn steps(cx: &Ctx<'_>, run_id: &str, mem: &Arc<tokio::sync::Mutex<RunMem>>, t: &Target, from: usize) -> String {
    let mut m = mem.lock().await;
    let red = Redactor::new(m.secrets.iter().map(String::as_str));
    let server_id = m.server_id.clone();
    let name = t.config.name.clone();
    let production = t.config.production;
    let app = app_path(&t.config);
    for s in m.steps.iter_mut().skip(from) {
        *s = StepRec { title: s.title.clone(), status: Some(StepStatus::Pending), ..Default::default() };
    }
    save(cx.state, run_id, &m, &name, production, "running", None, "", &red).await;
    let mut stop_at: Option<usize> = None;
    let mut cancelled = false;
    let n = m.procedure.steps.len();
    for i in from..n {
        if cx.cancel.is_cancelled() {
            cancelled = true;
        }
        let step = m.procedure.steps[i].clone();
        if (cancelled || stop_at.is_some()) && !step.always {
            m.steps[i].status = Some(StepStatus::Skipped);
            (cx.emit)(RunEvent::StepEnd { server_id: server_id.clone(), step: i, status: StepStatus::Skipped, why: None, elapsed_ms: 0, exit_code: None });
            continue;
        }
        let started = Instant::now();
        // A cleanup step has its own token: «Ferma» (before or during it) doesn't stop it, its timeout does.
        let cleanup;
        let scx = if step.always {
            cleanup = Ctx { app: cx.app.clone(), state: cx.state, emit: cx.emit.clone(), cancel: CancellationToken::new(), job_id: cx.job_id.clone() };
            &cleanup
        } else {
            cx
        };
        let outcome = run_step(scx, &mut m, &step, i, t, app.as_deref(), &red).await;
        let rec = &mut m.steps[i];
        rec.elapsed_ms = started.elapsed().as_millis() as u64;
        let (status, why) = match outcome {
            StepOutcome::Done { status, why } => (status, why),
            StepOutcome::Cancelled(why) => {
                if !step.always {
                    cancelled = true;
                }
                (StepStatus::Failed, Some(why))
            }
        };
        rec.status = Some(status);
        rec.why = why.as_deref().map(|w| red.mask(w).into_owned());
        let exit_code = rec.exit_code;
        (cx.emit)(RunEvent::StepEnd { server_id: server_id.clone(), step: i, status, why: rec.why.clone(), elapsed_ms: rec.elapsed_ms, exit_code });
        if production && step.kind != StepKind::Confirm && !step.read_only {
            let detail = format!("«{}» passo {} «{}»: {}", m.procedure.title, i + 1, step.label(), m.steps[i].command);
            crate::commands::prod_log(cx.state, &server_id, "Procedura", detail, m.steps[i].why.clone().filter(|_| status == StepStatus::Failed)).await;
        }
        if status == StepStatus::Failed && step.stop_on_fail && !cancelled && stop_at.is_none() {
            stop_at = Some(i);
        }
    }
    let any_failed = m.steps.iter().any(|s| s.status == Some(StepStatus::Failed));
    let status = if cancelled { "cancelled" } else if any_failed { "failed" } else { "ok" };
    let message = match (&m.procedure.message, status) {
        (Some(msg), "ok") => {
            let r = |tpl: &str| template::render(tpl, &m.ctx, Mode::Raw, Missing::Placeholder).unwrap_or_else(|e| format!("{e:#}"));
            Some(RenderedMessage { title: if msg.title.is_empty() { "Messaggio".into() } else { msg.title.clone() }, to: r(&msg.to), subject: r(&msg.subject), body: r(&msg.body) })
        }
        _ => None,
    };
    let why = if cancelled { Some("fermata".to_string()) } else { stop_at.map(|i| format!("fermata al passo {}", i + 1)) };
    let report = report(&m, &name, production, status, why.as_deref(), &red);
    save(cx.state, run_id, &m, &name, production, status, why.as_deref(), &report, &red).await;
    if m.ntfy {
        let kind = if status == "ok" { crate::notify::AlertKind::Recovered } else { crate::notify::AlertKind::Warn };
        let title = format!("Procedura «{}» {}", m.procedure.title, if status == "ok" { "completata" } else { "con errori" });
        let body = red.mask(&format!("{name}: {}", why.clone().unwrap_or_else(|| "ok".into()))).into_owned();
        let alert = crate::notify::Alert::new(crate::notify::AlertKind::Runbook, Some(server_id.clone()), title, body).with_style(kind);
        if let Some(app) = &cx.app
            && let Err(e) = crate::notify::publish_all(app, &[alert]).await
        {
            log::warn!("ntfy: {e:#}");
        }
    }
    // With cleanup steps the run has already undone what the first steps prepared: start over.
    let has_always = m.procedure.steps.iter().any(|s| s.always);
    let resume_from = (status != "ok" && !has_always).then(|| m.steps.iter().position(|s| matches!(s.status, Some(StepStatus::Failed) | Some(StepStatus::Skipped)))).flatten();
    if status == "ok" {
        RUNS.lock().unwrap().remove(run_id);
    }
    (cx.emit)(RunEvent::ServerEnd { server_id, run_id: run_id.into(), status: status.into(), why, report, message, resume_from });
    status.into()
}

enum StepOutcome {
    Done { status: StepStatus, why: Option<String> },
    Cancelled(String),
}

async fn run_step(cx: &Ctx<'_>, m: &mut RunMem, step: &Step, i: usize, t: &Target, app: Option<&str>, red: &Redactor) -> StepOutcome {
    let server_id = m.server_id.clone();
    if step.kind == StepKind::Confirm {
        let note = template::render(&step.note, &m.ctx, Mode::Raw, Missing::Placeholder).unwrap_or_else(|_| step.note.clone());
        (cx.emit)(RunEvent::StepStart { server_id: server_id.clone(), step: i, command: String::new() });
        return match ask(cx, RunEvent::Waiting { server_id, step: i, kind: WaitKind::Confirm, text: red.mask(&note).into_owned(), wrong: false }).await {
            Some(a) if a.ok => StepOutcome::Done { status: StepStatus::Confirmed, why: None },
            _ => StepOutcome::Cancelled("fermata dall'utente".into()),
        };
    }
    if step.kind == StepKind::Api {
        return api_step(cx, m, step, i, t, red).await;
    }
    let script = match script_of(step.kind, &step.command, &m.ctx, app, Missing::Error) {
        Ok(s) => s,
        Err(e) => return StepOutcome::Done { status: StepStatus::Failed, why: Some(format!("{e:#}")) },
    };
    let shown = red.mask(&script).into_owned();
    m.steps[i].command = if step.kind == StepKind::Sudo { format!("sudo: {shown}") } else { shown.clone() };
    (cx.emit)(RunEvent::StepStart { server_id: server_id.clone(), step: i, command: m.steps[i].command.clone() });
    let stdin = match &step.stdin {
        Some(tpl) => match template::render(tpl, &m.ctx, Mode::Raw, Missing::Error) {
            Ok(s) => Some(s),
            Err(e) => return StepOutcome::Done { status: StepStatus::Failed, why: Some(format!("{e:#}")) },
        },
        None => None,
    };
    let out = if step.kind == StepKind::Sudo {
        match sudo(cx, &server_id, i, t, &crate::git::with_timeout(&script, step.timeout_secs), &m.procedure.title).await {
            Ok(Some(o)) => {
                let text = red.mask(&format!("{}{}", o.stdout, o.stderr)).into_owned();
                if !text.is_empty() {
                    (cx.emit)(RunEvent::Output { server_id: server_id.clone(), step: i, text });
                }
                Ok(o)
            }
            Ok(None) => return StepOutcome::Cancelled("sudo annullato".into()),
            Err(e) => Err(e),
        }
    } else {
        let emit = cx.emit.clone();
        let sid = server_id.clone();
        exec(&t.ssh, &script, stdin, step.timeout_secs, &cx.cancel, move |text| {
            emit(RunEvent::Output { server_id: sid.clone(), step: i, text: red.mask(text).into_owned() });
        })
        .await
    };
    let out = match out {
        Ok(o) => o,
        Err(e) if cx.cancel.is_cancelled() => return StepOutcome::Cancelled(format!("{e:#}")),
        Err(e) => return StepOutcome::Done { status: StepStatus::Failed, why: Some(format!("{e:#}")) },
    };
    m.steps[i].exit_code = out.exit_code;
    m.steps[i].output = red.mask(&last_lines(&format!("{}{}", out.stdout, if out.stderr.trim().is_empty() { String::new() } else { format!("\n{}", out.stderr) }), HISTORY_LINES)).into_owned();
    let why = judge(step, &out, &mut m.ctx);
    StepOutcome::Done { status: if why.is_some() { StepStatus::Failed } else { StepStatus::Ok }, why }
}

/// A request to the SinLog API. The body (which may hold a password) is never shown nor kept:
/// the step shows `METHOD url`, the output is the answer (masked).
async fn api_step(cx: &Ctx<'_>, m: &mut RunMem, step: &Step, i: usize, t: &Target, red: &Redactor) -> StepOutcome {
    let server_id = m.server_id.clone();
    let fail = |e: anyhow::Error| StepOutcome::Done { status: StepStatus::Failed, why: Some(format!("{e:#}")) };
    let path = match template::render(&step.path, &m.ctx, Mode::Raw, Missing::Error) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let body = match step.body.as_ref().map(|b| template::render_value(b, &m.ctx, Missing::Error)).transpose() {
        Ok(b) => b,
        Err(e) => return fail(e),
    };
    let line = match api_base(&m.procedure, &m.ctx) {
        Ok(b) => format!("{} {b}{path}", step.method.to_uppercase()),
        Err(e) => return fail(e),
    };
    m.steps[i].command = red.mask(&line).into_owned();
    (cx.emit)(RunEvent::StepStart { server_id: server_id.clone(), step: i, command: m.steps[i].command.clone() });
    let procedure = m.procedure.clone();
    let r = api_call(cx.state, &procedure, t, &mut m.ctx, &step.method, &path, body.as_ref(), step.timeout_secs, &cx.cancel).await;
    let r = match r {
        Ok(r) => r,
        Err(e) if cx.cancel.is_cancelled() => return StepOutcome::Cancelled(format!("{e:#}")),
        Err(e) => return fail(e),
    };
    let shown = red.mask(&format!("HTTP {}\n{}", r.status, r.body)).into_owned();
    (cx.emit)(RunEvent::Output { server_id, step: i, text: shown.clone() });
    m.steps[i].output = last_lines(&shown, HISTORY_LINES);
    // An HTTP status that isn't 2xx is the step's «exit code» (judged like a command's).
    let code = if (200..300).contains(&r.status) { 0 } else { r.status as u32 };
    m.steps[i].exit_code = Some(code);
    let out = Exec { stdout: r.body, stderr: format!("HTTP {}", r.status), exit_code: Some(code) };
    let why = judge(step, &out, &mut m.ctx);
    StepOutcome::Done { status: if why.is_some() { StepStatus::Failed } else { StepStatus::Ok }, why: why.map(|w| red.mask(&w).into_owned()) }
}

/// Sudo with the password asked during the run when needed. None = the user gave up.
async fn sudo(cx: &Ctx<'_>, server_id: &str, i: usize, t: &Target, script: &str, title: &str) -> Result<Option<Exec>> {
    let mut pw: Option<String> = None;
    let mut remember = false;
    loop {
        match crate::sinlog::units::sudo_run(&cx.state.sudo, server_id, &t.ssh, script, pw.as_deref(), remember, &format!("eseguire la procedura «{title}» con sudo")).await {
            Ok(o) => return Ok(Some(Exec { stdout: o.stdout, stderr: o.stderr, exit_code: o.exit_code })),
            Err(AppError::SudoPassword { message, wrong }) => {
                match ask(cx, RunEvent::Waiting { server_id: server_id.into(), step: i, kind: WaitKind::Sudo, text: message, wrong }).await {
                    Some(a) if a.ok && a.password.as_deref().is_some_and(|p| !p.is_empty()) => {
                        pw = a.password;
                        remember = a.remember;
                    }
                    _ => return Ok(None),
                }
            }
            Err(e) => return Err(anyhow!("{e}")),
        }
    }
}

/// Why a step failed (None = ok); stores its capture in the context.
fn judge(step: &Step, out: &Exec, ctx: &mut Value) -> Option<String> {
    let captured = match step.capture {
        Capture::None => None,
        Capture::Text => Some(Value::String(out.stdout.trim().to_string())),
        Capture::Json => parse_json(&out.stdout),
    };
    if let (Some(v), false) = (&captured, step.id.is_empty()) {
        ctx[&step.id] = v.clone();
    }
    let status_msg = || -> Option<String> {
        let st = captured.as_ref()?.get("status")?.as_str()?;
        let tpl = step.status_messages.get(st)?;
        Some(template::render(tpl, ctx, Mode::Raw, Missing::Placeholder).unwrap_or_else(|_| tpl.clone()))
    };
    if out.exit_code == Some(124) {
        return Some(format!("nessuna risposta in {} s (il comando è stato fermato)", step.timeout_secs));
    }
    if step.capture == Capture::Json && captured.is_none() {
        return Some(status_msg().unwrap_or_else(|| format!("l'output non è JSON (codice di uscita {})", out.exit_code.map(|c| c.to_string()).unwrap_or("?".into()))));
    }
    if step.expect.exit0 && out.exit_code != Some(0) {
        if let Some(m) = status_msg() {
            return Some(m);
        }
        let err = last_lines(out.stderr.trim(), 3);
        return Some(format!("codice di uscita {}{}", out.exit_code.map(|c| c.to_string()).unwrap_or("?".into()), if err.is_empty() { String::new() } else { format!(": {err}") }));
    }
    if let Some(c) = step.expect.contains.as_deref().map(str::trim).filter(|c| !c.is_empty())
        && !format!("{}\n{}", out.stdout, out.stderr).contains(c)
    {
        return Some(format!("l'output non contiene «{c}»"));
    }
    if let Some(v) = &captured {
        for (path, want) in &step.expect.json {
            let got = lookup(v, path).map(item_text).unwrap_or_default();
            if got != *want {
                return Some(status_msg().unwrap_or_else(|| format!("{path} = «{got}» (atteso «{want}»)")));
            }
        }
    }
    None
}

// ---------- report and history ----------

const LABEL: &[(StepStatus, &str)] = &[
    (StepStatus::Pending, "da fare"),
    (StepStatus::Running, "in corso"),
    (StepStatus::Ok, "ok"),
    (StepStatus::Confirmed, "confermato"),
    (StepStatus::Failed, "fallito"),
    (StepStatus::Skipped, "saltato"),
];

fn label(s: Option<StepStatus>) -> &'static str {
    s.and_then(|s| LABEL.iter().find(|(k, _)| *k == s).map(|(_, l)| *l)).unwrap_or("da fare")
}

fn report(m: &RunMem, server: &str, production: bool, status: &str, why: Option<&str>, red: &Redactor) -> String {
    let p = &m.procedure;
    let cell = |s: &str| s.replace('|', "\\|").replace('\n', " ");
    let mut out = vec![format!("# Procedura «{}»{}", p.title, if p.version.is_empty() { String::new() } else { format!(" (versione {})", p.version) }), String::new()];
    let when = chrono::Local::now().format("%d/%m/%Y %H:%M");
    let sha = match (&m.origin.repo_sha, m.origin.source.as_str()) {
        (_, "draft") => " · bozza locale".to_string(),
        (Some(s), _) => format!(" · repository {s}{}", if m.origin.dirty { " con modifiche non pubblicate" } else { "" }),
        _ => String::new(),
    };
    out.push(format!("Server **{server}**{} · {when} con Skipper{sha}", if production { " (produzione)" } else { "" }));
    out.push(String::new());
    out.push(format!(
        "Esito: **{}**{}",
        match status {
            "ok" => "completata",
            "cancelled" => "fermata",
            _ => "con errori",
        },
        why.map(|w| format!(" — {w}")).unwrap_or_default()
    ));
    if !m.params_shown.is_empty() {
        out.push(String::new());
        out.push("## Dati".into());
        out.push(String::new());
        for (k, v) in &m.params_shown {
            if !v.is_empty() {
                out.push(format!("- {k}: {v}"));
            }
        }
    }
    out.push(String::new());
    out.push("## Passi".into());
    out.push(String::new());
    out.push("| # | Passo | Esito | Tempo |".into());
    out.push("|---|---|---|---|".into());
    for (i, s) in m.steps.iter().enumerate() {
        let t = if s.elapsed_ms > 0 { format!("{:.1} s", s.elapsed_ms as f64 / 1000.0) } else { String::new() };
        let title = if p.steps.get(i).is_some_and(|x| x.always) { format!("{} (sempre)", s.title) } else { s.title.clone() };
        out.push(format!("| {} | {} | {}{} | {t} |", i + 1, cell(&title), label(s.status), s.why.as_deref().map(|w| format!(": {}", cell(w))).unwrap_or_default()));
    }
    for (i, s) in m.steps.iter().enumerate().filter(|(_, s)| s.status == Some(StepStatus::Failed) && !s.command.is_empty()) {
        out.push(String::new());
        out.push(format!("### Passo {}: {}", i + 1, s.title));
        out.push(String::new());
        if let Some(c) = s.exit_code {
            out.push(format!("Codice di uscita {c}"));
            out.push(String::new());
        }
        out.push("```".into());
        out.push(s.command.clone());
        if !s.output.trim().is_empty() {
            out.push(String::new());
            out.push(s.output.trim_end().to_string());
        }
        out.push("```".into());
    }
    red.mask(&out.join("\n")).into_owned()
}

#[allow(clippy::too_many_arguments)]
async fn save(state: &AppState, run_id: &str, m: &RunMem, server: &str, production: bool, status: &str, why: Option<&str>, report: &str, red: &Redactor) {
    let data = json!({
        "params": m.params_shown.iter().map(|(k, v)| json!({"label": k, "value": v})).collect::<Vec<_>>(),
        "steps": m.steps,
        "why": why,
        "report": report,
        "source": m.origin.source,
    });
    let row = ProcedureRunRow {
        id: run_id.into(),
        procedure_id: m.procedure.id.clone(),
        procedure_version: m.procedure.version.clone(),
        title: m.procedure.title.clone(),
        repo_sha: m.origin.repo_sha.clone(),
        dirty: m.origin.dirty,
        server_id: m.server_id.clone(),
        server_name: server.into(),
        production,
        started_at: m.started_at.clone(),
        ended_at: (status != "running").then(now),
        status: status.into(),
        data: red.mask_json(&data),
    };
    if let Err(e) = state.store.save_procedure_run(&row).await {
        log::warn!("storico della procedura non salvato: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisioning_token_falls_back_to_internal() {
        let p = super::super::format::parse(super::super::format::tests_pilot()).unwrap();
        let tok = |env: Value| {
            let ctx = json!({ "env": env });
            let t = template::render(&p.api_config().token, &ctx, Mode::Raw, Missing::Error).unwrap_or_default();
            assert!(t.is_empty() || source_secrets(&p, &ctx).contains(&t));
            t
        };
        assert_eq!(tok(json!({"AUTH_INTERNAL_API_TOKEN": "int"})), "int");
        assert_eq!(tok(json!({"AUTH_PROVISIONING_API_TOKEN": "prov"})), "prov");
        assert_eq!(tok(json!({"AUTH_INTERNAL_API_TOKEN": "int", "AUTH_PROVISIONING_API_TOKEN": "prov"})), "prov");
        assert_eq!(tok(json!({"AUTH_INTERNAL_API_TOKEN": "int", "AUTH_PROVISIONING_API_TOKEN": ""})), "int");
        assert_eq!(tok(json!({"APP_URL": "https://x"})), "");
    }

    #[test]
    fn passwords() {
        for _ in 0..20 {
            let p = generate_password(16, false).unwrap();
            assert_eq!(p.len(), 16);
            assert!(p.chars().all(|c| c.is_ascii_alphanumeric()));
            assert!(!p.contains(['0', 'O', 'l', '1', 'I']));
        }
        assert!(generate_password(20, true).unwrap().len() == 20);
    }

    #[test]
    fn json_after_warnings() {
        assert_eq!(parse_json("PHP Warning: x\n{\"status\":\"ok\"}\n").unwrap()["status"], "ok");
        assert_eq!(parse_json("{\n \"a\": 1\n}").unwrap()["a"], 1);
        assert!(parse_json("nulla").is_none());
    }

    #[test]
    fn values_and_preconditions() {
        let p = super::super::format::parse(super::super::format::tests_pilot()).unwrap();
        let ctx = json!({"meta": {"data": {
            "auth_mode": "standalone", "app_version": "v2.3.0", "app_url": "https://x.example.com",
            "users": {
                "lingue": [{"value": "it", "label": "Italiano"}], "temi": [{"value": "light", "label": "Chiaro"}],
                "profili": [{"code": "OPX", "label": "Operatore", "sections": true}, {"code": "ARO", "label": "Amm.", "sections": false}],
            },
            "sezioni": [{"code": "S1", "label": "Sezione 1"}],
        }}});
        assert!(preconditions(&p, &ctx).iter().all(|c| c.ok));
        let mut sat = ctx.clone();
        sat["meta"]["data"]["auth_mode"] = json!("satellite");
        sat["meta"]["data"]["app_version"] = json!("1.9.1");
        let bad: Vec<_> = preconditions(&p, &sat).into_iter().filter(|c| !c.ok).collect();
        assert_eq!(bad.len(), 2);
        assert!(bad[1].message.as_ref().unwrap().contains("SSO"));

        let input: Map<String, Value> = serde_json::from_value(json!({
            "firstname": " Zoë ", "lastname": "D'Angelo", "email": "z@x.it", "username": "z.dangelo", "theme": "light",
            "profili": [{"value": "OPX", "sub": ["S1"]}],
        }))
        .unwrap();
        let (vals, secrets) = check_values(&p, &input, &ctx).unwrap();
        assert_eq!(vals["firstname"], "Zoë");
        assert_eq!(vals["lingua"], "it"); // default
        assert_eq!(secrets.len(), 1);
        assert_eq!(vals["password"].as_str().unwrap(), secrets[0]);

        let mut c = ctx.clone();
        for (k, v) in vals {
            c[&k] = v;
        }
        let mut shown = c.clone();
        shown["password"] = json!(crate::redact::MASK);
        let cmds = preview(&p, &shown, Some("/srv/app"));
        assert!(cmds[1].starts_with("PUT /api/provisioning/v1/users/z.dangelo\n{"), "{}", cmds[1]);
        assert!(cmds[1].contains("\"sections\": [\n") && !cmds[1].contains("\"pin\"") && !cmds[1].contains(&secrets[0]), "{}", cmds[1]);
        let choices = choices(p.params.iter().find(|x| x.name == "profili").unwrap(), &ctx);
        assert_eq!(choices[0], json!({"value": "OPX", "label": "Operatore", "sub": true}));

        let mut wrong = input.clone();
        wrong.insert("profili".into(), json!([{"value": "XXX"}]));
        assert!(check_values(&p, &wrong, &ctx).unwrap_err().to_string().contains("XXX"));
        let mut wrong = input.clone();
        wrong.insert("email".into(), json!("no"));
        assert!(check_values(&p, &wrong, &ctx).is_err());

        // The PIN: at least 6 digits, a secret (masked everywhere), optional.
        let mut pin = input.clone();
        pin.insert("pin".into(), json!("1234"));
        let e = check_values(&p, &pin, &ctx).unwrap_err().to_string();
        assert!(e.contains("PIN: formato non valido (Almeno 6 cifre"), "{e}");
        pin.insert("pin".into(), json!("12345a"));
        assert!(check_values(&p, &pin, &ctx).is_err());
        pin.insert("pin".into(), json!("123456"));
        let (vals, secrets) = check_values(&p, &pin, &ctx).unwrap();
        assert_eq!(vals["pin"], "123456");
        assert!(secrets.contains(&"123456".to_string()) && secrets.len() == 2);
    }

    #[test]
    fn judge_status_messages() {
        let p = super::super::format::parse(super::super::format::tests_pilot()).unwrap();
        let step = &p.steps[0];
        let mut ctx = json!({});
        ctx["username"] = json!("m.rossi");
        let out = Exec { stdout: "{\"status\":\"unchanged\",\"data\":{\"id\":3}}".into(), stderr: "HTTP 200".into(), exit_code: Some(0) };
        assert!(judge(step, &out, &mut ctx).unwrap().contains("m.rossi esiste già"));
        assert_eq!(ctx["check"]["data"]["id"], 3);
        let ok = Exec { stdout: "{\"status\":\"created\"}".into(), stderr: "HTTP 200".into(), exit_code: Some(0) };
        assert!(judge(step, &ok, &mut ctx).is_none());
        let invalid = Exec { stdout: "{\"status\":\"invalid\",\"errors\":{\"email\":[\"x\"]}}".into(), stderr: "HTTP 422".into(), exit_code: Some(422) };
        assert!(judge(step, &invalid, &mut ctx).unwrap().contains("email"));
        let not_json = Exec { stdout: "<html>Bad gateway</html>".into(), stderr: "HTTP 502".into(), exit_code: Some(502) };
        assert!(judge(step, &not_json, &mut ctx).unwrap().contains("non è JSON"));
    }
}
