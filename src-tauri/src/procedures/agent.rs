//! «Usa Claude Code del Mac» for a procedure: Claude Code runs in the Mac's terminal, in a folder
//! with the user's request and files, and talks to Skipper through MCP with four tools only:
//! list, describe (params and the server's choices), check (dry run) and submit. A submitted
//! batch waits for ONE approval in Skipper, then runs item by item with the usual engine
//! (production log, history, generated passwords). Claude never sees a password nor the API
//! token: it gets each item's outcome, the texts for the customer stay in Skipper.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::format::{ParamType, Procedure};
use super::run::{self, RunEvent};
use crate::manager::AppState;
use crate::mcp::{Host, PROTOCOLS};

/// Items of one batch at most (the API has a rate limit; bigger lists go in several batches).
const MAX_ITEMS: usize = 200;
/// Bytes of an attached file at most.
const MAX_FILE: u64 = 50 * 1024 * 1024;

pub struct ProcSession {
    pub id: String,
    pub token: String,
    pub server_id: String,
    pub server_name: String,
    pub production: bool,
    pub started: String,
    /// The procedure chosen in Skipper (a starting point: the others can be used too).
    pub start_procedure: String,
    pub(crate) local_dir: StdMutex<Option<std::path::PathBuf>>,
    /// What the sources read, by procedure id (secrets included: memory only).
    sources: tokio::sync::Mutex<HashMap<String, Value>>,
    calls: StdMutex<u32>,
    slots: tokio::sync::Semaphore,
}

impl ProcSession {
    pub fn new(id: String, token: String, server_id: String, server_name: String, production: bool, start_procedure: String) -> Self {
        ProcSession {
            id,
            token,
            server_id,
            server_name,
            production,
            started: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            start_procedure,
            local_dir: Default::default(),
            sources: Default::default(),
            calls: Default::default(),
            slots: tokio::sync::Semaphore::new(1),
        }
    }

    /// Drops the folder on this Mac; batches still waiting are refused.
    pub fn end(&self) {
        if let Some(dir) = self.local_dir.lock().unwrap().take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let ids: Vec<String> = BATCHES.lock().unwrap().iter().filter(|(_, (b, _))| b.session == self.id).map(|(k, _)| k.clone()).collect();
        for id in ids {
            BATCHES.lock().unwrap().remove(&id);
        }
    }
}

// ---------- batches waiting for the user ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemView {
    pub procedure_id: String,
    pub title: String,
    /// `repo` | `draft`, and whether the file has changes not published.
    pub source: String,
    pub dirty: bool,
    /// What identifies the item (username, machine code…).
    pub key: String,
    /// Titles of the steps, in order.
    pub steps: Vec<String>,
    /// Params as label → value, secrets masked.
    pub values: Vec<(String, String)>,
    /// What the dry run said.
    pub check: Vec<run::CheckedStep>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchView {
    pub id: String,
    pub session: String,
    pub server_id: String,
    pub server_name: String,
    pub production: bool,
    pub note: String,
    pub created: String,
    pub items: Vec<BatchItemView>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub approve: bool,
    #[serde(default)]
    pub note: String,
    /// «Rispondi…»: a question or a remark, neither approving nor rejecting.
    #[serde(default)]
    pub message: String,
}

/// What the agent reads when the batch is not approved: a refusal with its note, or a message.
fn not_approved(d: &Decision) -> Value {
    let m = d.message.trim();
    if m.is_empty() {
        return json!({ "submitted": true, "approved": false, "note": d.note });
    }
    json!({ "submitted": true, "approved": false, "message": m, "hint": "Not a refusal: the user asks or clarifies before deciding. Nothing ran. Answer them, then submit the batch again (changed if needed) if it still makes sense." })
}

/// What the UI hears about batches (Tauri event `procedure-batch`).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BatchEvent {
    Pending { batch: BatchView },
    Gone { id: String },
    /// An event of the run of item `index`.
    Run { id: String, index: usize, event: RunEvent },
    Done { id: String, status: String },
}

type Waiting = HashMap<String, (BatchView, oneshot::Sender<Decision>)>;
static BATCHES: LazyLock<StdMutex<Waiting>> = LazyLock::new(Default::default);

/// A text for the customer (with the password) waiting to be sent: kept in memory until «Fatto»
/// or until Skipper quits, so that a reload of the window doesn't lose it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchMessage {
    pub key: String,
    pub batch: String,
    pub server_name: String,
    pub item: String,
    pub message: run::RenderedMessage,
}

static MESSAGES: LazyLock<StdMutex<Vec<BatchMessage>>> = LazyLock::new(Default::default);

pub fn messages() -> Vec<BatchMessage> {
    MESSAGES.lock().unwrap().clone()
}

pub fn message_done(key: &str) {
    MESSAGES.lock().unwrap().retain(|m| m.key != key);
}

/// What identifies an item: its username or code, else the first value.
fn item_key(p: &Procedure, values: &Map<String, Value>) -> String {
    ["username", "codice", "email"]
        .iter()
        .chain(p.params.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().iter())
        .find_map(|k| values.get(*k).and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty()).map(String::from))
        .unwrap_or_default()
}

pub fn pending() -> Vec<BatchView> {
    let mut v: Vec<BatchView> = BATCHES.lock().unwrap().values().map(|(b, _)| b.clone()).collect();
    v.sort_by(|a, b| a.created.cmp(&b.created));
    v
}

pub fn decide(id: &str, d: Decision) -> bool {
    match BATCHES.lock().unwrap().remove(id) {
        Some((_, tx)) => tx.send(d).is_ok(),
        None => false,
    }
}

fn emit<H: Host>(host: &H, e: BatchEvent) {
    if let Some(app) = host.app_handle() {
        let _ = tauri::Emitter::emit(&app, "procedure-batch", &e);
    }
}

// ---------- the session folder ----------

/// The folder on this Mac (request, files, MCP configuration) and the command for the terminal.
pub fn prepare(s: &ProcSession, url: &str, procedure: &Procedure, request: &str, files: &[String]) -> Result<(std::path::PathBuf, String)> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::localenv::CACHE_DIR);
    let dir = base.join(format!("procedura-{}", &s.id[..8.min(s.id.len())]));
    std::fs::create_dir_all(dir.join("allegati"))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let mut names = Vec::new();
    for f in files {
        let src = crate::ssh::expand_tilde(f.trim());
        let meta = std::fs::metadata(&src).with_context(|| format!("file {}", src.display()))?;
        if !meta.is_file() {
            bail!("{} non è un file", src.display());
        }
        if meta.len() > MAX_FILE {
            bail!("{} è troppo grande (al massimo 50 MB)", src.display());
        }
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let mut target = name.clone();
        let mut k = 2;
        while names.contains(&target) {
            target = format!("{k}-{name}");
            k += 1;
        }
        std::fs::copy(&src, dir.join("allegati").join(&target)).with_context(|| format!("copia di {}", src.display()))?;
        names.push(target);
    }
    let mcp = json!({ "mcpServers": { "connector": { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {}", s.token) } } } });
    // Skipper's tools and reading the attachments go without asking; anything else (Bash to
    // read a spreadsheet, …) asks the user in the terminal.
    // `ask` wins over an `allow` of the user's own settings: every shell command is asked.
    let settings = json!({ "permissions": { "defaultMode": "default", "allow": ["mcp__connector__*", "Read(./**)", "Glob", "Grep"], "ask": ["Bash"], "deny": ["Edit", "Write", "NotebookEdit", "WebFetch", "WebSearch"] }, "enabledPlugins": crate::mcp::plugin::off() });
    let list = if names.is_empty() { "(nessun file)".to_string() } else { names.iter().map(|n| format!("- allegati/{n}")).collect::<Vec<_>>().join("\n") };
    let brief = format!(
        "# Procedure di Skipper sul server «{server}»{prod}\n\n\
         Lavori per l'utente di Skipper: dalla sua richiesta e dai file allegati devi capire quali procedure eseguire sul server e con quali dati, \
         e farle eseguire a Skipper. Non hai accesso al server: solo gli strumenti MCP di Skipper.\n\n\
         ## Richiesta dell'utente\n\n{request}\n\n\
         ## File allegati (cartella `allegati/`)\n\n{list}\n\n\
         ## Procedura scelta come punto di partenza\n\n`{pid}` — {ptitle}\n\n\
         ## Come lavorare\n\n\
         1. `procedure_list` per vedere le procedure disponibili; parti da `{pid}` ma usane altre se la richiesta lo chiede (ad esempio prima le macchine, poi gli utenti).\n\
         2. `procedure_describe` per ogni procedura che userai: parametri, valori ammessi sul server, controlli.\n\
         3. Leggi i file e prepara i valori di ogni esecuzione. **Non inventare dati**: se un valore manca, è ambiguo o non corrisponde alle scelte del server, chiedi all'utente qui nel terminale.\n\
         4. `procedure_check` per controllarli senza scrivere (prova a vuoto sul server); correggi o chiedi finché tutto passa.\n\
         5. Mostra all'utente un riepilogo e poi `procedure_submit` con tutte le esecuzioni: l'utente le approva **una volta sola** in Skipper, poi Skipper le esegue in ordine.\n\
         6. Alla fine riassumi l'esito di ogni esecuzione.\n\n\
         Regole:\n\
         - Le password non le scegli tu: Skipper le genera e le mette nei testi per il cliente, che restano in Skipper (tu non li vedi).\n\
         - Non cercare credenziali e non provare a raggiungere il server in altri modi.\n\
         - Se ti serve un comando (per esempio python per leggere un foglio Excel), chiedi il permesso: l'utente decide.\n\
         - Rispondi in italiano.\n",
        server = s.server_name,
        prod = if s.production { " (PRODUZIONE)" } else { "" },
        request = if request.trim().is_empty() { "(nessun testo: guarda i file allegati)" } else { request.trim() },
        pid = procedure.id,
        ptitle = procedure.title,
    );
    for (name, body) in [("mcp.json", mcp.to_string()), ("settings.json", settings.to_string()), ("CLAUDE.md", brief)] {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dir.join(name))?;
        f.write_all(body.as_bytes())?;
    }
    let d = dir.to_string_lossy();
    let q = |name: &str| crate::term::shell_quote(&format!("{d}/{name}"));
    let command = format!(
        "cd {} && MCP_TOOL_TIMEOUT=3600000 CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT=3600000 claude {} --strict-mcp-config --mcp-config {} --settings {} --tools Read,Glob,Grep,Bash",
        crate::term::shell_quote(&d),
        crate::term::shell_quote("Leggi CLAUDE.md e svolgi la richiesta dell'utente con le procedure di Skipper."),
        q("mcp.json"),
        q("settings.json")
    );
    Ok((dir, command))
}

// ---------- tools ----------

pub fn definitions() -> Vec<Value> {
    let item = json!({
        "type": "object",
        "description": "Values by param name. enum: the value; multi: a list of values, or of \"VALUE:SUB1,SUB2\" / {\"value\": …, \"sub\": […]} for the items with sub-choices; bool: true/false. Never a password: Skipper generates it.",
        "additionalProperties": true,
    });
    vec![
        json!({
            "name": "procedure_list",
            "title": "Procedure",
            "description": "Lists the procedures of the repository (id, title, description). The one the user chose is marked `start`.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "procedure_describe",
            "title": "Descrivi una procedura",
            "description": "The params of a procedure with the values the server allows (read now on the server), the preconditions and the steps. Call it before preparing values.",
            "inputSchema": { "type": "object", "properties": { "procedure": { "type": "string", "description": "Procedure id." } }, "required": ["procedure"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "procedure_check",
            "title": "Controlla i valori",
            "description": "Checks sets of values without writing anything: validation, preconditions and the procedure's dry-run steps on the server. Returns the outcome of each item.",
            "inputSchema": { "type": "object", "properties": { "procedure": { "type": "string" }, "items": { "type": "array", "items": item, "minItems": 1 } }, "required": ["procedure", "items"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "procedure_submit",
            "title": "Esegui (con approvazione)",
            "description": "Submits the runs to the user: every item is checked again, then the whole batch waits for ONE approval in Skipper and runs in order. Returns each item's outcome (or the user's refusal with a note, or a message to answer before submitting again). Items run in the given order: put what others depend on first (machines before the users who use them).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "items": { "type": "array", "minItems": 1, "items": { "type": "object", "properties": { "procedure": { "type": "string" }, "values": item }, "required": ["procedure", "values"], "additionalProperties": false } },
                    "note": { "type": "string", "description": "For the user: what the batch does and where the data comes from." },
                },
                "required": ["items"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
        }),
    ]
}

/// The same tools for «Accesso da Claude Code»: each names its server.
pub fn external_definitions() -> Vec<Value> {
    let server = json!({ "type": "string", "description": "Server name, as listed by `servers`." });
    definitions()
        .into_iter()
        .map(|mut t| {
            t["inputSchema"]["properties"]["server"] = server.clone();
            let mut req = vec![json!("server")];
            req.extend(t["inputSchema"]["required"].as_array().cloned().unwrap_or_default());
            t["inputSchema"]["required"] = Value::Array(req);
            t
        })
        .collect()
}

pub const NAMES: &[&str] = &["procedure_list", "procedure_describe", "procedure_check", "procedure_submit"];

/// One call of a procedure tool, as in a session of its own (one at a time, except the submit
/// that waits for the user).
pub async fn call_tool<H: Host>(host: &H, s: &ProcSession, name: &str, args: &Value) -> Result<String> {
    *s.calls.lock().unwrap() += 1;
    if name == "procedure_submit" {
        return call(host, s, name, args).await;
    }
    let _slot = s.slots.acquire().await;
    call(host, s, name, args).await
}

/// Ends these sessions: their batches waiting are refused and
/// leave the approval panel.
pub fn end_sessions<H: Host>(host: &H, sessions: &[Arc<ProcSession>]) {
    for s in sessions {
        let ids: Vec<String> = BATCHES.lock().unwrap().iter().filter(|(_, (b, _))| b.session == s.id).map(|(k, _)| k.clone()).collect();
        s.end();
        for id in ids {
            emit(host, BatchEvent::Gone { id });
        }
    }
}

fn instructions(s: &ProcSession) -> String {
    format!(
        "This MCP server is Skipper. You run Skipper's procedures on the server «{}»{}: describe them, check values with a dry run, then submit them for the user's single approval. \
         Never invent data and never provide passwords. Read CLAUDE.md in your folder for the request. Answer in Italian.",
        s.server_name,
        if s.production { " (PRODUCTION)" } else { "" }
    )
}

/// A procedure by id: the repository first, then the drafts.
async fn find(state: &AppState, id: &str) -> Result<(Procedure, run::Origin)> {
    for source in ["repo", "draft"] {
        if let Ok(x) = super::load(state, source, id).await {
            return Ok(x);
        }
    }
    let ids: Vec<String> = super::list_all(state).await.unwrap_or_default().into_iter().filter(|i| i.error.is_none()).map(|i| i.id).collect();
    bail!("procedura «{id}» inesistente o non valida. Disponibili: {}", ids.join(", "))
}

/// What the sources read for `p` (once per session: the API has a rate limit).
async fn sources(state: &AppState, s: &ProcSession, p: &Procedure, fresh: bool) -> Result<Value> {
    let mut cache = s.sources.lock().await;
    if !fresh && let Some(v) = cache.get(&p.id) {
        return Ok(v.clone());
    }
    let t = run::target(state, &s.server_id).await?;
    let v = run::read_sources(state, p, &t, &CancellationToken::new()).await?;
    cache.insert(p.id.clone(), v.clone());
    Ok(v)
}

/// The agent's values in the engine's shape; a password param can't be given.
fn normalize(p: &Procedure, values: &Value) -> Result<Map<String, Value>> {
    let Some(m) = values.as_object() else { bail!("values deve essere un oggetto {{parametro: valore}}") };
    let mut out = Map::new();
    for (k, v) in m {
        let Some(x) = p.params.iter().find(|x| x.name == *k) else {
            bail!("«{k}» non è un parametro di «{}»: {}", p.id, p.params.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", "));
        };
        let v = match x.kind {
            ParamType::Password => {
                if !(v.is_null() || v.as_str() == Some("")) {
                    if x.generate.is_some() {
                        bail!("«{k}» è una password: non va indicata, la genera Skipper");
                    }
                    bail!("«{k}» è un segreto: non va indicato, va scritto a mano in Skipper");
                }
                continue;
            }
            ParamType::Multi => Value::Array(
                v.as_array()
                    .cloned()
                    .unwrap_or_else(|| vec![v.clone()])
                    .into_iter()
                    .map(|it| match it {
                        Value::String(s) => match s.split_once(':') {
                            Some((a, b)) => json!({ "value": a.trim(), "sub": b.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>() }),
                            None => json!({ "value": s.trim() }),
                        },
                        other => other,
                    })
                    .collect(),
            ),
            ParamType::Bool => Value::Bool(match v {
                Value::Bool(b) => *b,
                Value::String(s) => matches!(s.trim().to_lowercase().as_str(), "true" | "si" | "sì" | "yes" | "1"),
                Value::Number(n) => n.as_i64() == Some(1),
                _ => false,
            }),
            _ => match v {
                Value::Number(n) => Value::String(n.to_string()),
                other => other.clone(),
            },
        };
        out.insert(k.clone(), v);
    }
    // A password without `generate` would have to be typed: not through an agent.
    if let Some(x) = p.params.iter().find(|x| x.is_secret() && x.generate.is_none() && x.required) {
        bail!("«{}» chiede la password «{}», che va scritta a mano: esegui questa procedura da Skipper", p.id, x.label());
    }
    Ok(out)
}

fn describe(p: &Procedure, src: &Value, start: &str) -> Value {
    let checks = run::preconditions(p, src);
    let red = super::redact::Redactor::new(run::source_secrets(p, src).iter().map(String::as_str));
    let params: Vec<Value> = p
        .params
        .iter()
        .map(|x| {
            let mut o = json!({
                "name": x.name, "label": x.label(), "type": x.kind, "required": x.required,
            });
            if let Some(d) = &x.default {
                o["default"] = json!(d);
            }
            if let Some(m) = x.max {
                o["max"] = json!(m);
            }
            if let Some(r) = &x.pattern {
                o["pattern"] = json!(r);
            }
            if !x.help.is_empty() {
                o["help"] = json!(x.help);
            }
            if let Some(s) = &x.suggest {
                o["suggest"] = json!(s);
            }
            if x.is_secret() {
                o["note"] = json!(if x.generate.is_some() { "Generated by Skipper: do not provide it." } else { "A secret the user types in Skipper: do not provide it." });
            }
            if x.source.is_some() || !x.options.is_empty() {
                o["choices"] = Value::Array(run::choices(x, src));
            }
            if let Some(sub) = x.sub_source.as_deref().and_then(|s| super::template::lookup(src, s)) {
                o["subChoices"] = Value::Array(run::choice_values(Some(sub), None).into_iter().map(Value::String).collect());
                o["note"] = json!("Items with sub=true need sub-choices: \"VALUE:SUB1,SUB2\".");
            }
            o
        })
        .collect();
    red.mask_json(&json!({
        "id": p.id,
        "title": p.title,
        "description": p.description,
        "start": p.id == start,
        "params": params,
        "preconditions": checks,
        "steps": p.steps.iter().map(|s| json!({ "title": s.label(), "writes": !s.read_only && s.kind != super::format::StepKind::Confirm, "always": s.always })).collect::<Vec<_>>(),
        "message": p.message.as_ref().map(|_| "At the end Skipper prepares a text for the customer (with the password): it stays in Skipper."),
    }))
}

/// Checks the items of one procedure; `(all ok, results)`.
async fn check_items(state: &AppState, s: &ProcSession, p: &Procedure, items: &[Map<String, Value>]) -> Result<(bool, Vec<Value>)> {
    let src = sources(state, s, p, false).await?;
    let t = run::target(state, &s.server_id).await?;
    let mut all = true;
    let mut out = vec![];
    for (i, values) in items.iter().enumerate() {
        let r = run::check_only(state, p, &t, &src, values, &CancellationToken::new()).await;
        let (ok, v) = match r {
            Ok(steps) => {
                let ok = steps.iter().all(|x| x.ok);
                (ok, json!({ "index": i, "ok": ok, "steps": steps }))
            }
            Err(e) => (false, json!({ "index": i, "ok": false, "error": format!("{e:#}") })),
        };
        all &= ok;
        out.push(v);
    }
    Ok((all, out))
}

async fn call<H: Host>(host: &H, s: &ProcSession, name: &str, args: &Value) -> Result<String> {
    let state = host.state();
    match name {
        "procedure_list" => {
            let list: Vec<Value> = super::list_all(state)
                .await?
                .into_iter()
                .filter(|i| i.error.is_none())
                .map(|i| json!({ "id": i.id, "folder": i.folder, "title": i.title, "description": i.description, "source": i.source, "start": i.id == s.start_procedure }))
                .collect();
            Ok(json!({ "server": s.server_name, "production": s.production, "procedures": list }).to_string())
        }
        "procedure_describe" => {
            let id = args.get("procedure").and_then(|v| v.as_str()).unwrap_or("");
            let (p, _) = find(state, id).await?;
            let src = sources(state, s, &p, true).await?;
            Ok(describe(&p, &src, &s.start_procedure).to_string())
        }
        "procedure_check" => {
            let id = args.get("procedure").and_then(|v| v.as_str()).unwrap_or("");
            let (p, _) = find(state, id).await?;
            let items = args.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            if items.is_empty() || items.len() > MAX_ITEMS {
                bail!("da 1 a {MAX_ITEMS} elementi");
            }
            let mut vals = vec![];
            for (i, it) in items.iter().enumerate() {
                vals.push(normalize(&p, it).map_err(|e| anyhow!("elemento {i}: {e:#}"))?);
            }
            let (all, out) = check_items(state, s, &p, &vals).await?;
            if s.production {
                let _ = state.store.add_prod_log(&s.server_id, &s.server_name, "Claude Code (procedure)", &format!("controllo di «{}»: {} elementi, {}", p.title, vals.len(), if all { "tutti ok" } else { "con errori" }), None).await;
            }
            Ok(json!({ "ok": all, "items": out }).to_string())
        }
        "procedure_submit" => submit(host, s, args).await,
        other => bail!("strumento sconosciuto: {other}"),
    }
}

async fn submit<H: Host>(host: &H, s: &ProcSession, args: &Value) -> Result<String> {
    let state = host.state();
    let items = args.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if items.is_empty() || items.len() > MAX_ITEMS {
        bail!("da 1 a {MAX_ITEMS} elementi per lotto");
    }
    let note = args.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    // Load, normalise and check everything again: what the user approves passed the dry run.
    let mut procs: HashMap<String, (Procedure, run::Origin)> = HashMap::new();
    let mut parsed: Vec<(String, Map<String, Value>)> = vec![];
    for (i, it) in items.iter().enumerate() {
        let id = it.get("procedure").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !procs.contains_key(&id) {
            procs.insert(id.clone(), find(state, &id).await.map_err(|e| anyhow!("elemento {i}: {e:#}"))?);
        }
        let p = &procs[&id].0;
        let values = normalize(p, it.get("values").unwrap_or(&Value::Null)).map_err(|e| anyhow!("elemento {i}: {e:#}"))?;
        parsed.push((id, values));
    }
    let t = run::target(state, &s.server_id).await?;
    let mut views = vec![];
    let mut failed = vec![];
    for (i, (id, values)) in parsed.iter().enumerate() {
        let p = &procs[id].0;
        let src = sources(state, s, p, false).await?;
        let checked = run::check_only(state, p, &t, &src, values, &CancellationToken::new()).await;
        let (vals, _) = run::check_values(p, values, &src).unwrap_or_default();
        let shown = run::shown_params(p, &vals);
        match checked {
            Ok(steps) => {
                if let Some(st) = steps.iter().find(|x| !x.ok) {
                    failed.push(json!({ "index": i, "procedure": id, "error": st.why }));
                }
                let origin = &procs[id].1;
                views.push(BatchItemView {
                    procedure_id: id.clone(),
                    title: p.title.clone(),
                    source: origin.source.clone(),
                    dirty: origin.dirty,
                    key: item_key(p, values),
                    steps: p.steps.iter().map(|s| s.label()).collect(),
                    values: shown,
                    check: steps,
                });
            }
            Err(e) => failed.push(json!({ "index": i, "procedure": id, "error": format!("{e:#}") })),
        }
    }
    if !failed.is_empty() {
        return Ok(json!({ "submitted": false, "reason": "Alcuni elementi non passano il controllo: correggili (o chiedi all'utente) e riprova.", "failed": failed }).to_string());
    }
    let batch = BatchView {
        id: uuid::Uuid::new_v4().to_string(),
        session: s.id.clone(),
        server_id: s.server_id.clone(),
        server_name: s.server_name.clone(),
        production: s.production,
        note,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        items: views,
    };
    let (tx, rx) = oneshot::channel();
    BATCHES.lock().unwrap().insert(batch.id.clone(), (batch.clone(), tx));
    emit(host, BatchEvent::Pending { batch: batch.clone() });
    let decision = rx.await;
    emit(host, BatchEvent::Gone { id: batch.id.clone() });
    let d = match decision {
        Ok(d) => d,
        Err(_) => bail!("lotto annullato (sessione chiusa)"),
    };
    if !d.approve {
        return Ok(not_approved(&d).to_string());
    }
    // The batch runs as a job of its own: «Ferma» in Skipper stops it.
    let cancel = state.jobs.start(&batch.id);
    let bid = batch.id.clone();
    let mut results = vec![];
    let mut fresh: HashMap<String, Value> = HashMap::new();
    for (i, (id, values)) in parsed.iter().enumerate() {
        let (p, origin) = &procs[id];
        if cancel.is_cancelled() {
            results.push(json!({ "index": i, "procedure": id, "status": "skipped" }));
            continue;
        }
        // The sources are read again once per procedure (things may have changed since the
        // check), then shared by its items.
        if !fresh.contains_key(id) {
            match sources(state, s, p, true).await {
                Ok(v) => {
                    fresh.insert(id.clone(), v);
                }
                Err(e) => {
                    results.push(json!({ "index": i, "procedure": id, "status": "failed", "error": format!("{e:#}") }));
                    continue;
                }
            }
        }
        let host_app = host.app_handle();
        let app2 = host_app.clone();
        let bid2 = bid.clone();
        let (key, server_name, bid3) = (item_key(p, values), s.server_name.clone(), bid.clone());
        let emit_fn: run::Emit = Arc::new(move |e| {
            if let RunEvent::ServerEnd { message: Some(m), .. } = &e {
                MESSAGES.lock().unwrap().push(BatchMessage { key: format!("{bid3}:{i}"), batch: bid3.clone(), server_name: server_name.clone(), item: key.clone(), message: m.clone() });
            }
            if let Some(a) = &app2 {
                let _ = tauri::Emitter::emit(a, "procedure-batch", &BatchEvent::Run { id: bid2.clone(), index: i, event: e });
            }
        });
        let cx = run::Ctx { app: host_app, state, emit: emit_fn, cancel: cancel.clone(), job_id: bid.clone() };
        let (status, why) = run::run_fresh_with(&cx, p, origin, &s.server_id, values, false, fresh.get(id), None).await;
        let key = item_key(p, values);
        results.push(json!({ "index": i, "procedure": id, "key": key, "status": status, "error": why }));
    }
    state.jobs.finish(&bid);
    let ok = results.iter().all(|r| r["status"] == "ok");
    emit(host, BatchEvent::Done { id: bid.clone(), status: if cancel.is_cancelled() { "cancelled".into() } else if ok { "ok".into() } else { "failed".into() } });
    Ok(json!({
        "submitted": true,
        "approved": true,
        "note": d.note,
        "results": results,
        "messages": "I testi per il cliente (con le password) sono in Skipper, nel pannello «Messaggi da inviare»: non li vedi.",
    })
    .to_string())
}

/// One JSON-RPC message of a procedure session.
pub async fn rpc<H: Host>(host: &H, s: &Arc<ProcSession>, m: Value) -> Option<Value> {
    let id = m.get("id").cloned()?;
    let method = m.get("method").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let params = m.get("params").cloned().unwrap_or(Value::Null);
    let result: std::result::Result<Value, (i64, String)> = match method.as_str() {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("");
            let version = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[0] };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "connector", "title": "Skipper (procedure)", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions(s),
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            // One call at a time: the checks share the server's rate limit.
            let out = if name == "procedure_submit" {
                call(host, s, &name, &args).await
            } else {
                let _slot = s.slots.acquire().await;
                call(host, s, &name, &args).await
            };
            *s.calls.lock().unwrap() += 1;
            Ok(match out {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": format!("Errore: {e:#}") }], "isError": true }),
            })
        }
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => Err((-32601, format!("metodo non supportato: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_not_approved() {
        let r = not_approved(&Decision { approve: false, note: "no".into(), message: "  ".into() });
        assert_eq!(r["note"], "no");
        assert!(r.get("message").is_none());
        let r = not_approved(&Decision { approve: false, note: String::new(), message: " la 3 prima? ".into() });
        assert_eq!(r["message"], "la 3 prima?");
        assert!(r["hint"].as_str().unwrap().starts_with("Not a refusal"));
    }

    #[test]
    fn values_from_the_agent() {
        let p = super::super::format::parse(super::super::format::tests_pilot()).unwrap();
        let v = normalize(&p, &json!({ "firstname": "Mario", "profili": ["RSX:S1, S2", "GUT"], "operatore_generico": "sì", "codice_gestionale": 1234 })).unwrap();
        assert_eq!(v["profili"], json!([{ "value": "RSX", "sub": ["S1", "S2"] }, { "value": "GUT" }]));
        assert_eq!(v["operatore_generico"], json!(true));
        assert_eq!(v["codice_gestionale"], json!("1234"));
        // The PIN is a secret typed in Skipper: never from an agent, but the procedure runs without it.
        assert!(normalize(&p, &json!({ "pin": 123456 })).unwrap_err().to_string().contains("scritto a mano"));
        assert!(normalize(&p, &json!({ "pin": "" })).is_ok());
        assert!(normalize(&p, &json!({ "password": "segreta123" })).unwrap_err().to_string().contains("la genera Skipper"));
        assert!(normalize(&p, &json!({ "boh": 1 })).unwrap_err().to_string().contains("non è un parametro"));
        let names: Vec<String> = definitions().iter().filter_map(|d| d["name"].as_str().map(String::from)).collect();
        assert_eq!(names, ["procedure_list", "procedure_describe", "procedure_check", "procedure_submit"]);
    }
}
