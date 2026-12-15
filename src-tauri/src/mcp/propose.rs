//! Changes proposed by an agent: nothing is written until the user approves it in Skipper.
//!
//! The tool call waits (at most `WAIT`) for the decision. The preview only reads (COUNT and the
//! rows a single-table UPDATE / DELETE would touch; a Redis key's type, TTL and value), so tables
//! without transactions are safe too. On approval the statements run in one transaction.
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::tools::{self, Output};
use super::files;
use super::{AgentEvent, AgentSession, Host};
use crate::drivers::sql::ResultSet;
use crate::drivers::OpenConnection;
use crate::model::DbKind;

/// How long a proposal waits for the user.
pub const WAIT: Duration = Duration::from_secs(600);
const MAX_ITEMS: usize = 50;
const PREVIEW_ROWS: usize = 20;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewItem {
    /// The statement or command.
    pub text: String,
    /// Rows it would touch (UPDATE / DELETE on one table).
    pub count: Option<u64>,
    /// Those rows, at most PREVIEW_ROWS (SQL) or the key's current value (Redis), unmasked: for the user.
    pub before: Option<Value>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    pub session: String,
    pub server_id: String,
    pub server_name: String,
    pub production: bool,
    pub agent: String,
    pub resource: String,
    pub resource_id: String,
    /// None for files.
    pub db_kind: Option<DbKind>,
    /// `sql` | `redis` | `file`.
    pub kind: String,
    pub reason: String,
    pub schema: Option<String>,
    pub db: Option<i64>,
    pub items: Vec<PreviewItem>,
    pub created: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub approve: bool,
    /// SQL edited by the user before approving (checked again).
    #[serde(default)]
    pub sql: Option<String>,
    /// Why it was rejected: the agent reads it.
    #[serde(default)]
    pub reason: Option<String>,
    /// Files as the user left them in the dialog (path as proposed → content).
    #[serde(default)]
    pub files: Option<Vec<EditedFile>>,
    /// Shell: the command as the user left it.
    #[serde(default)]
    pub command: Option<String>,
    /// MCP tool asked by a chat: allow it from now on (Servizi MCP permissions).
    #[serde(default)]
    pub always: bool,
    /// Shell: the following commands of the session run without asking for these minutes
    /// (dangerous ones excepted).
    #[serde(default)]
    pub auto_minutes: Option<u32>,
    /// New resource (`propose_resource`): the password typed by the user in the dialog, never
    /// seen by the agent.
    #[serde(default)]
    pub secret: Option<String>,
    /// «Rispondi…»: a question or a remark, neither approving nor rejecting (with `approve: false`).
    #[serde(default)]
    pub message: Option<String>,
}

/// A decision that does not approve, as the agent and the log see it.
pub struct NotApproved {
    /// For the agent.
    pub text: String,
    /// The user's words (the reason of a rejection, or the message).
    pub why: Option<String>,
    /// «Rispondi…»: not a rejection.
    pub reply: bool,
}

/// What the agent reads when `d` does not approve. `refused`: the sentence of a rejection
/// («L'utente ha RIFIUTATO il comando: NON è stato eseguito.»); `outcome`: what did not happen,
/// for a message («il comando NON è stato eseguito»). The tool call is the only way to the agent
/// (it is waiting inside it), so a message closes the request too: it answers and proposes again.
pub fn not_approved(d: &Decision, refused: &str, outcome: &str) -> NotApproved {
    let clean = |s: &Option<String>| s.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(String::from);
    if let Some(m) = clean(&d.message) {
        return NotApproved {
            text: format!("L'utente non ha né approvato né rifiutato: prima di decidere ti scrive: «{m}». Per ora {outcome}. Non è un rifiuto: rispondigli o tieni conto di quello che dice, poi, se ha ancora senso, riproponi (anche modificato). Non aggirarlo con altri strumenti."),
            why: Some(m),
            reply: true,
        };
    }
    let why = clean(&d.reason);
    NotApproved { text: format!("{refused}{}", why.as_deref().map(|r| format!(" Motivo: {r}")).unwrap_or_default()), why, reply: false }
}

/// The log entry of a decision that does not approve.
pub fn not_approved_action(n: &NotApproved, rejected: &str, subject: &str) -> String {
    if n.reply { format!("{subject}: messaggio dell'utente senza decidere") } else { rejected.to_string() }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EditedFile {
    pub path: String,
    pub content: String,
}

/// Write commands an agent may propose on Redis (no FLUSH*, CONFIG, EVAL, KEYS, RENAME…).
const REDIS_WRITE: &[&str] = &[
    "SET", "SETEX", "PSETEX", "SETNX", "GETDEL", "DEL", "UNLINK", "EXPIRE", "PEXPIRE", "EXPIREAT", "PEXPIREAT", "PERSIST", "HSET", "HMSET", "HSETNX", "HDEL", "HINCRBY",
    "HINCRBYFLOAT", "LPUSH", "RPUSH", "LREM", "LPOP", "RPOP", "LSET", "LTRIM", "SADD", "SREM", "SMOVE", "ZADD", "ZREM", "ZINCRBY", "ZREMRANGEBYSCORE", "ZREMRANGEBYRANK",
    "INCR", "INCRBY", "DECR", "DECRBY", "APPEND", "XADD", "XDEL", "XACK", "XTRIM",
];

pub fn is_propose(tool: &str) -> bool {
    matches!(tool, "propose_sql" | "propose_redis" | "propose_file" | "propose_api") || super::nodered::is_propose(tool)
}

pub fn definitions() -> Vec<Value> {
    let res = json!({ "type": "string", "description": "Resource name, as listed by `resources`." });
    let reason = json!({ "type": "string", "description": "Why this change fixes the problem, in the user's language: the user reads it before approving." });
    let w = json!({ "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false });
    vec![
        json!({
            "name": "propose_sql",
            "title": "Proponi una modifica SQL",
            "description": "Proposes INSERT / UPDATE / DELETE statements (UPDATE and DELETE need a WHERE; no DDL). Nothing is written now: Skipper shows the user the statements, the rows they touch and your reason, and the user approves, edits or rejects. The call waits for that decision (up to 10 minutes) and returns what happened: rows changed, or the rejection with the user's reason. Approved statements run in one transaction. Prefer precise WHERE clauses on primary keys.",
            "inputSchema": { "type": "object", "properties": { "resource": res, "sql": { "type": "string", "description": "One or more statements separated by ;" }, "reason": reason, "schema": { "type": "string" } }, "required": ["resource", "sql", "reason"], "additionalProperties": false },
            "annotations": w,
        }),
        json!({
            "name": "propose_redis",
            "title": "Proponi comandi Redis",
            "description": "Proposes Redis write commands (e.g. DEL of a stuck lock, EXPIRE, HSET, LREM; no FLUSH*, CONFIG, EVAL, RENAME). Nothing is written now: the user sees each key's current type, TTL and value and approves or rejects. The call waits for the decision (up to 10 minutes).",
            "inputSchema": { "type": "object", "properties": { "resource": res, "commands": { "type": "array", "items": { "type": "array", "items": { "type": "string" }, "minItems": 2 }, "description": "Each command as its arguments, e.g. [[\"DEL\", \"laravel_cache:lock:import\"]]" }, "reason": reason, "db": { "type": "integer" } }, "required": ["resource", "commands", "reason"], "additionalProperties": false },
            "annotations": w,
        }),
        json!({
            "name": "propose_file",
            "title": "Proponi modifiche ai file dell'app",
            "description": "Proposes changes to files of the application folder (PHP, Vue, JS, Blade, config…), up to 10 files together. Nothing is written now: Skipper shows the user the diff of each file and your reason; the user approves (possibly after editing), or rejects. The call waits for that decision (up to 10 minutes). On approval Skipper saves a backup and writes all the files or none. Use `edits` (exact replacements, like an Edit tool: each `old` must appear exactly once in the current file, include enough surrounding lines) for existing files, `content` for a new file. Paths are relative to the application folder. Files with secrets (.env, auth.json…), vendor/, node_modules/, storage/ and .git/ cannot be changed. After an approval, rebuilding or clearing caches (npm run build, php artisan view:clear) is a separate shell command the user must approve.",
            "inputSchema": { "type": "object", "properties": {
                "files": { "type": "array", "minItems": 1, "maxItems": 10, "items": { "type": "object", "properties": {
                    "path": { "type": "string", "description": "Relative to the application folder, e.g. app/Http/Controllers/OrderController.php" },
                    "edits": { "type": "array", "items": { "type": "object", "properties": { "old": { "type": "string" }, "new": { "type": "string" } }, "required": ["old", "new"], "additionalProperties": false } },
                    "content": { "type": "string", "description": "Whole content, for a new file (or a full rewrite)" }
                }, "required": ["path"], "additionalProperties": false } },
                "reason": reason
            }, "required": ["files", "reason"], "additionalProperties": false },
            "annotations": w,
        }),
        super::api::propose_definition(),
    ]
    .into_iter()
    .chain(super::nodered::propose_definitions())
    .collect()
}

/// Validates, previews, waits for the user, applies. The text tells the agent what happened.
pub async fn run<H: Host>(host: &H, session: &Arc<AgentSession>, tool: &str, args: &Value) -> Result<Output> {
    if tool == "propose_file" {
        return run_file(host, session, args).await;
    }
    if tool == "propose_api" {
        return run_api(host, session, args).await;
    }
    if super::nodered::is_propose(tool) {
        return super::nodered::run(host, session, tool, args).await;
    }
    let state = host.state();
    let name = args.get("resource").and_then(|v| v.as_str()).unwrap_or("");
    let c = tools::resource(state, session, name).await?;
    if c.read_only {
        bail!("la risorsa «{}» è in sola lettura (per esempio una replica): Skipper non vi applica modifiche. Proponile sulla risorsa principale", c.name);
    }
    let reason = args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow::anyhow!("manca «reason»: spiega all'utente perché serve la modifica"))?;
    let open = state.get_open(&c.id).await?;
    let (kind, items, schema, db) = if tool == "propose_sql" {
        if !matches!(c.kind, DbKind::Mysql | DbKind::Postgres | DbKind::Sqlite | DbKind::Mssql | DbKind::Oracle) {
            bail!("«{}» non è un database SQL", c.name);
        }
        let sql = args.get("sql").and_then(|v| v.as_str()).unwrap_or("");
        let stmts = checked_sql(sql)?;
        let schema = args.get("schema").and_then(|v| v.as_str()).map(String::from).filter(|s| !s.is_empty());
        let mut items = vec![];
        for s in &stmts {
            items.push(sql_preview(&open, schema.clone(), s).await);
        }
        ("sql", items, schema, None)
    } else {
        if c.kind != DbKind::Redis {
            bail!("«{}» non è Redis", c.name);
        }
        let cmds = checked_redis(args.get("commands"))?;
        let db = args.get("db").and_then(|v| v.as_i64()).or(c.redis_db).unwrap_or(0);
        let mut items = vec![];
        for cmd in &cmds {
            items.push(redis_preview(&open, db, cmd).await);
        }
        ("redis", items, None, Some(db))
    };
    let proposal = Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: session.id.clone(),
        server_id: session.server_id.clone(),
        server_name: session.server_name.clone(),
        production: session.production,
        agent: session.agent.clone(),
        resource: c.name.clone(),
        resource_id: c.id.clone(),
        db_kind: Some(c.kind),
        kind: kind.into(),
        reason: reason.to_string(),
        schema,
        db,
        items,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let rx = state.agents.add_pending(proposal.clone());
    host.emit(&AgentEvent::Proposal { proposal: proposal.clone() });
    let decision = tokio::time::timeout(WAIT, rx).await;
    state.agents.remove_pending(&proposal.id);
    host.emit(&AgentEvent::ProposalClosed { id: proposal.id.clone() });
    let what = proposal.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join("; ");
    let decision = match decision {
        Err(_) => {
            log(host, &proposal, "proposta senza risposta", &what, None).await;
            return Ok(Output { text: "Nessuna risposta dall'utente entro 10 minuti: la modifica NON è stata applicata.".into(), rows: None });
        }
        Ok(Err(_)) => return Ok(Output { text: "Accesso interrotto dall'utente: la modifica NON è stata applicata.".into(), rows: None }),
        Ok(Ok(d)) => d,
    };
    if !decision.approve {
        let n = not_approved(&decision, "L'utente ha RIFIUTATO la modifica: NON è stata applicata.", "la modifica NON è stata applicata");
        log(host, &proposal, &not_approved_action(&n, "proposta rifiutata", "proposta"), &what, n.why.as_deref()).await;
        return Ok(Output { text: n.text, rows: None });
    }
    let applied = if kind == "sql" {
        let edited = decision.sql.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let stmts = match edited {
            Some(sql) => checked_sql(sql)?,
            None => proposal.items.iter().map(|i| i.text.clone()).collect(),
        };
        // «Annulla» in production: the rows the statements are about to touch.
        let mut taken = vec![];
        if proposal.production {
            let def = proposal.schema.clone().filter(|s| !s.is_empty()).or_else(|| open.config.database.clone()).unwrap_or_default();
            let (targets, _) = crate::drivers::snapshot::targets(&stmts.join(";\n"), &def);
            for (schema, table, filter) in targets {
                if let Ok(Ok(crate::drivers::snapshot::Outcome::Taken(s))) = tokio::time::timeout(Duration::from_secs(20), crate::drivers::snapshot::take(&open, &schema, &table, &filter)).await {
                    taken.push(s);
                }
            }
        }
        let r = apply_sql(&open, proposal.schema.clone(), &stmts).await;
        let text = stmts.join(";\n");
        let log_id = log(host, &proposal, if edited.is_some() { "modifica approvata (corretta dall'utente)" } else { "modifica approvata" }, &text, r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
        if let (Some(id), true) = (log_id, r.is_ok()) {
            for s in &taken {
                let _ = host.state().store.add_snapshot(id, &proposal.resource_id, s).await;
            }
        }
        if let Err(e) = &r {
            failed(host, &proposal, &format!("{e:#}"));
        }
        let counts = r?;
        let total: u64 = counts.iter().sum();
        super::investigate::note_session(state, session, &format!("modifica SQL approvata su «{}»: {}", proposal.resource, short(&text))).await;
        Output {
            text: format!(
                "Approvata{} e applicata in una transazione: {}.{}",
                if edited.is_some() { " (con modifiche dell'utente)" } else { "" },
                counts.iter().enumerate().map(|(i, n)| format!("istruzione {}: {n} righe", i + 1)).collect::<Vec<_>>().join(", "),
                edited.map(|s| format!(" SQL eseguito: {s}")).unwrap_or_default()
            ),
            rows: Some(total as usize),
        }
    } else {
        let h = open.redis()?;
        let db = proposal.db.unwrap_or(0);
        let mut replies = vec![];
        let mut err = None;
        for item in &proposal.items {
            let args: Vec<Vec<u8>> = shell_words(&item.text).into_iter().map(String::into_bytes).collect();
            match h.exec(db, &args).await {
                Ok(r) => replies.push(json!({ "command": item.text, "reply": r })),
                Err(e) => {
                    err = Some(format!("{e:#}"));
                    replies.push(json!({ "command": item.text, "error": err }));
                    break;
                }
            }
        }
        log(host, &proposal, "comandi Redis approvati", &what, err.as_deref()).await;
        if let Some(e) = &err {
            failed(host, &proposal, e);
        } else {
            super::investigate::note_session(state, session, &format!("comandi Redis approvati su «{}»: {}", proposal.resource, short(&what))).await;
        }
        Output { text: json!({ "approved": true, "results": replies }).to_string(), rows: None }
    };
    Ok(applied)
}

/// Files: preview (old and new text, nothing written), wait, then backup and write all or none.
async fn run_file<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let reason = args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow::anyhow!("manca «reason»: spiega all'utente perché serve la modifica"))?;
    let reqs: Vec<files::FileRequest> = serde_json::from_value(args.get("files").cloned().unwrap_or(Value::Null)).context("«files» deve essere un elenco di { path, edits | content }")?;
    if reqs.is_empty() {
        bail!("nessun file");
    }
    if reqs.len() > files::MAX_FILES {
        bail!("troppi file: al massimo {} per proposta", files::MAX_FILES);
    }
    // One app per proposal (an investigation on all the apps may propose in any of them).
    let ws = session.workspace_for(&reqs[0].path).context("la cartella dell'app non è impostata nel server (Server → percorso dell'app) o non era raggiungibile all'avvio: non si possono proporre file")?;
    if reqs.iter().any(|r| session.workspace_for(&r.path).map(|w| &w.root) != Some(&ws.root)) {
        bail!("i file sono di app diverse: fai una proposta per ogni app (percorsi assoluti per le altre app)");
    }
    let other_app = session.work.as_ref().map(|w| &w.root) != Some(&ws.root);
    let fs = files::sftp(state, &session.server_id).await?;
    let mut items = vec![];
    let mut seen = std::collections::HashSet::new();
    for r in &reqs {
        let rel = files::relative(ws, &r.path)?;
        if !seen.insert(rel.clone()) {
            bail!("{rel} compare due volte: metti tutte le modifiche dello stesso file insieme");
        }
        let abs = files::resolve(&fs, ws, &rel).await?;
        let old = files::read_text(&fs, &abs).await?;
        let new = match (&r.content, &r.edits, &old) {
            (Some(c), _, _) => c.clone(),
            (None, Some(e), Some(o)) if !e.is_empty() => files::apply_edits(&rel, o, e)?,
            (None, _, None) => bail!("{rel} non esiste: per crearlo usa «content»"),
            _ => bail!("{rel}: servono «edits» o «content»"),
        };
        if new.len() > files::MAX_BYTES {
            bail!("{rel}: il contenuto proposto è troppo grande");
        }
        if old.as_deref() == Some(new.as_str()) {
            bail!("{rel}: la modifica non cambia nulla");
        }
        let is_new = old.is_none();
        items.push(PreviewItem {
            text: rel,
            count: None,
            before: Some(json!({ "old": old.clone().unwrap_or_default(), "new": new, "isNew": is_new, "abs": abs, "sha": old.as_deref().map(files::sha) })),
            note: is_new.then(|| "file nuovo".to_string()),
        });
    }
    let proposal = Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: session.id.clone(),
        server_id: session.server_id.clone(),
        server_name: session.server_name.clone(),
        production: session.production,
        agent: session.agent.clone(),
        resource: if other_app { format!("File dell'app «{}»", crate::model::app_name_from_path(&ws.configured)) } else { "File dell'app".into() },
        resource_id: session.server_id.clone(),
        db_kind: None,
        kind: "file".into(),
        reason: reason.to_string(),
        schema: Some(ws.root.clone()),
        db: None,
        items,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let what = proposal.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join(", ");
    let decision = match wait(host, &proposal).await {
        Err(text) => {
            if text.starts_with("Nessuna") {
                log(host, &proposal, "proposta senza risposta", &what, None).await;
            }
            return Ok(Output { text, rows: None });
        }
        Ok(d) => d,
    };
    if !decision.approve {
        let n = not_approved(&decision, "L'utente ha RIFIUTATO la modifica: nessun file è stato cambiato.", "nessun file è stato cambiato");
        log(host, &proposal, &not_approved_action(&n, "modifica ai file rifiutata", "modifica ai file"), &what, n.why.as_deref()).await;
        return Ok(Output { text: n.text, rows: None });
    }
    // The final texts: the user's when edited in the dialog.
    let edited: std::collections::HashMap<String, String> = decision.files.unwrap_or_default().into_iter().map(|f| (f.path, f.content)).collect();
    struct Plan {
        rel: String,
        abs: String,
        old: Option<String>,
        sha: Option<String>,
        proposed: String,
        content: String,
    }
    let mut plan = vec![];
    for it in &proposal.items {
        let b = it.before.as_ref().unwrap();
        let proposed = b["new"].as_str().unwrap_or("").to_string();
        let is_new = b["isNew"].as_bool().unwrap_or(false);
        plan.push(Plan {
            rel: it.text.clone(),
            abs: b["abs"].as_str().unwrap_or("").to_string(),
            old: (!is_new).then(|| b["old"].as_str().unwrap_or("").to_string()),
            sha: b["sha"].as_str().map(String::from),
            content: edited.get(&it.text).cloned().unwrap_or_else(|| proposed.clone()),
            proposed,
        });
    }
    let result: Result<Vec<String>> = async {
        let fs = files::sftp(state, &session.server_id).await?;
        // Nothing is written if any file changed after the preview.
        for p in &plan {
            let now = files::read_text(&fs, &p.abs).await?;
            match (&now, &p.sha) {
                (None, None) => {}
                (Some(t), Some(h)) if files::sha(t) == *h => {}
                (Some(_), None) => bail!("{} è stato creato da qualcun altro dopo la proposta: niente è stato scritto", p.rel),
                _ => bail!("{} è cambiato dopo la proposta: niente è stato scritto, chiedi all'agente di riproporla", p.rel),
            }
        }
        let mut backups = vec![];
        for p in &plan {
            backups.push(match &p.old {
                Some(o) => Some(files::backup(&session.ssh, &session.id, &p.rel, o).await?),
                None => None,
            });
        }
        let mut written: Vec<&Plan> = vec![];
        for p in &plan {
            if let Err(e) = files::write_text(&fs, &p.abs, &p.content).await {
                // All or none: the ones already written go back.
                for w in written {
                    let _ = match &w.old {
                        Some(o) => files::write_text(&fs, &w.abs, o).await,
                        None => files::remove(&fs, &w.abs).await,
                    };
                }
                return Err(e.context(format!("{}: scrittura non riuscita, i file già scritti sono stati ripristinati", p.rel)));
            }
            written.push(p);
        }
        let mut applied = session.applied.lock().unwrap();
        for (p, b) in plan.iter().zip(&backups) {
            // The «before» of a file stays the one of its first change in the session.
            let before = applied.iter().find(|a| a.abs == p.abs).map(|a| a.before.clone()).unwrap_or_else(|| p.old.clone());
            applied.retain(|a| a.abs != p.abs);
            applied.push(files::Applied { abs: p.abs.clone(), before, after: p.content.clone(), backup: b.clone() });
        }
        Ok(backups.into_iter().flatten().collect())
    }
    .await;
    let diffs = plan.iter().map(|p| format!("{}\n{}", p.rel, files::compact_diff(p.old.as_deref().unwrap_or(""), &p.content, 1500))).collect::<Vec<_>>().join("\n");
    let user_edited: Vec<&Plan> = plan.iter().filter(|p| p.content != p.proposed).collect();
    log(host, &proposal, if user_edited.is_empty() { "file modificati" } else { "file modificati (corretti dall'utente)" }, &diffs, result.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
    if let Err(e) = &result {
        failed(host, &proposal, &format!("{e:#}"));
    }
    let backups = result?;
    super::investigate::note_session(state, session, &format!("file modificati: {what}")).await;
    let mut text = format!("Approvata e applicata: {}.", plan.iter().map(|p| p.rel.as_str()).collect::<Vec<_>>().join(", "));
    if !backups.is_empty() {
        text.push_str(&format!(" Copia dei file precedenti sul server: {}.", backups.join(", ")));
    }
    for p in user_edited {
        text.push_str(&format!("\nL'utente ha CORRETTO {} prima di approvare; differenza tra la tua proposta e quanto scritto:\n{}", p.rel, files::compact_diff(&p.proposed, &p.content, 4000)));
    }
    text.push_str("\nSe servono una build o la pulizia delle cache, proponile come comando di shell: l'utente le approva nel terminale.");
    Ok(Output { text, rows: None })
}

/// A saved API request with a method that changes data: shown, approved, then sent.
async fn run_api<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let reason = args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow::anyhow!("manca «reason»: spiega all'utente perché serve la chiamata"))?;
    let p = super::api::prepare(state, session, args).await?;
    let method = p.request.method.trim().to_ascii_uppercase();
    let url = p.shown_url();
    let body = match &p.request.body {
        crate::api::Body::Json { text } | crate::api::Body::Text { text, .. } => Some(text.clone()),
        crate::api::Body::Form { fields } | crate::api::Body::Multipart { fields } => Some(fields.iter().filter(|f| f.enabled).map(|f| format!("{}={}", f.key, f.value)).collect::<Vec<_>>().join("\n")),
        crate::api::Body::File { path, .. } => Some(format!("(file {path})")),
        crate::api::Body::None => None,
    };
    let headers: Vec<String> = p.request.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()).map(|h| format!("{}: {}", h.key.trim(), h.value)).collect();
    let proposal = Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: session.id.clone(),
        server_id: session.server_id.clone(),
        server_name: session.server_name.clone(),
        production: session.production,
        agent: session.agent.clone(),
        resource: format!("API {}", p.label),
        resource_id: p.item.id.clone(),
        db_kind: None,
        kind: "api".into(),
        reason: reason.to_string(),
        schema: p.env_name.clone(),
        db: None,
        items: vec![PreviewItem { text: format!("{method} {url}"), count: None, before: Some(json!({ "body": body, "headers": headers, "environment": p.env_name })), note: None }],
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let what = proposal.items[0].text.clone();
    let decision = match wait(host, &proposal).await {
        Err(text) => {
            if text.starts_with("Nessuna") {
                log(host, &proposal, "proposta senza risposta", &what, None).await;
            }
            return Ok(Output { text, rows: None });
        }
        Ok(d) => d,
    };
    if !decision.approve {
        let n = not_approved(&decision, "L'utente ha RIFIUTATO la chiamata: NON è stata inviata.", "la chiamata NON è stata inviata");
        log(host, &proposal, &not_approved_action(&n, "chiamata API rifiutata", "chiamata API"), &what, n.why.as_deref()).await;
        return Ok(Output { text: n.text, rows: None });
    }
    let r = crate::api::run(state, &session.server_id, p.env_id.as_deref(), &p.request, Some(&p.item.id), Some(&format!("agente {}", session.agent))).await;
    let outcome = match &r {
        Ok(resp) if resp.status >= 400 => Some(format!("{} {}", resp.status, resp.status_text)),
        Ok(_) => None,
        Err(e) => Some(format!("{e:#}")),
    };
    log(host, &proposal, "chiamata API approvata", &format!("{what}{}", body.as_deref().map(|b| format!("\n{}", short(b))).unwrap_or_default()), outcome.as_deref()).await;
    if let Err(e) = &r {
        failed(host, &proposal, &format!("{e:#}"));
    }
    let resp = r?;
    super::investigate::note_session(state, session, &format!("chiamata API approvata: {what} → {}", resp.status)).await;
    Ok(Output { text: format!("Approvata e inviata. Risposta: {}", super::api::response_text(&resp, &url, &super::mask::Masker::new(None))), rows: None })
}

/// Shows the proposal and waits for the user; Err = the text for the agent (expired, interrupted).
pub(crate) async fn wait<H: Host>(host: &H, proposal: &Proposal) -> std::result::Result<Decision, String> {
    wait_for(host, proposal, WAIT).await
}

/// Like `wait`, for at most `limit` (the production check answers before its hook gives up).
pub(crate) async fn wait_for<H: Host>(host: &H, proposal: &Proposal, limit: Duration) -> std::result::Result<Decision, String> {
    let state = host.state();
    let rx = state.agents.add_pending(proposal.clone());
    host.emit(&AgentEvent::Proposal { proposal: proposal.clone() });
    let decision = tokio::time::timeout(limit, rx).await;
    state.agents.remove_pending(&proposal.id);
    host.emit(&AgentEvent::ProposalClosed { id: proposal.id.clone() });
    match decision {
        Err(_) => Err(format!("Nessuna risposta dall'utente entro {} minuti: la modifica NON è stata applicata.", limit.as_secs().div_ceil(60))),
        Ok(Err(_)) => Err("Accesso interrotto dall'utente: la modifica NON è stata applicata.".into()),
        Ok(Ok(d)) => Ok(d),
    }
}

pub(crate) fn short(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 200 { format!("{}…", one.chars().take(200).collect::<String>()) } else { one }
}

/// Tells the user that an approved change was not applied.
pub(crate) fn failed<H: Host>(host: &H, p: &Proposal, message: &str) {
    let what = if p.kind == "file" { p.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join(", ") } else { p.resource.clone() };
    host.emit(&AgentEvent::ApplyFailed { session: p.session.clone(), agent: p.agent.clone(), what, message: message.to_string() });
}

pub(crate) async fn log<H: Host>(host: &H, p: &Proposal, action: &str, detail: &str, error: Option<&str>) -> Option<i64> {
    // Brave sessions are recorded on every server.
    // So are the Assistente's chats (their sessions are not in `sessions`).
    let local = p.session.starts_with(super::assistant::CHILD_PREFIX) || host.state().agents.sessions.lock().unwrap().get(&p.session).is_some_and(|s| s.local);
    if p.production || local {
        return host
            .state()
            .store
            .add_prod_log(&p.resource_id, &format!("{} / {}", p.server_name, p.resource), &format!("{}: {action}", super::log_actor(&p.agent)), &format!("{detail}\nMotivo dell'agente: {}", p.reason), error)
            .await
            .ok();
    }
    None
}

pub(crate) fn checked_sql(sql: &str) -> Result<Vec<String>> {
    let stmts = super::readonly::split(sql);
    if stmts.is_empty() {
        bail!("nessuna istruzione");
    }
    if stmts.len() > MAX_ITEMS {
        bail!("troppe istruzioni ({}): al massimo {MAX_ITEMS} per proposta", stmts.len());
    }
    for (i, s) in stmts.iter().enumerate() {
        super::readonly::check_write(s).map_err(|e| anyhow::anyhow!("istruzione {}: {e}", i + 1))?;
    }
    Ok(stmts)
}

fn checked_redis(v: Option<&Value>) -> Result<Vec<Vec<String>>> {
    let cmds: Vec<Vec<String>> = v.cloned().map(serde_json::from_value).transpose()?.unwrap_or_default();
    if cmds.is_empty() {
        bail!("nessun comando");
    }
    if cmds.len() > MAX_ITEMS {
        bail!("troppi comandi: al massimo {MAX_ITEMS}");
    }
    for c in &cmds {
        let name = c.first().map(|n| n.to_ascii_uppercase()).unwrap_or_default();
        if !REDIS_WRITE.contains(&name.as_str()) {
            bail!("«{name}» non si può proporre (ammessi: {})", REDIS_WRITE.join(", "));
        }
        if c.len() < 2 {
            bail!("{name} senza chiave");
        }
    }
    Ok(cmds)
}

/// A Redis command as one line (arguments with spaces or quotes are quoted) and back.
fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|a| if a.is_empty() || a.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\') { format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")) } else { a.clone() })
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_words(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => cur.extend(chars.next()),
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn rs_json(rs: &ResultSet) -> Value {
    json!({ "columns": rs.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), "rows": rs.rows, "truncated": rs.truncated })
}

/// Rows a statement would touch, with SELECTs only.
async fn sql_preview(open: &OpenConnection, schema: Option<String>, stmt: &str) -> PreviewItem {
    let mut item = PreviewItem { text: stmt.to_string(), count: None, before: None, note: None };
    let Some((table, filter)) = super::readonly::target(stmt) else {
        item.note = Some(if stmt.trim_start().to_ascii_uppercase().starts_with("INSERT") { "inserimento di nuove righe".into() } else { "anteprima non disponibile per questa forma di istruzione".into() });
        return item;
    };
    match tools::read_only(open, schema.clone(), &format!("SELECT COUNT(*) FROM {table} WHERE {filter}"), 1).await {
        Ok(rs) => item.count = rs.rows.first().and_then(|r| r.first().cloned().flatten()).and_then(|v| v.parse().ok()),
        Err(e) => item.note = Some(format!("conteggio non riuscito: {e:#}")),
    }
    if item.count.unwrap_or(1) > 0
        && let Ok(rs) = tools::read_only(open, schema, &format!("SELECT * FROM {table} WHERE {filter}"), PREVIEW_ROWS).await
    {
        item.before = Some(rs_json(&rs));
    }
    item
}

async fn redis_preview(open: &OpenConnection, db: i64, cmd: &[String]) -> PreviewItem {
    let mut item = PreviewItem { text: command_line(cmd), count: None, before: None, note: None };
    let Ok(h) = open.redis() else { return item };
    let key = crate::drivers::kv::RBytes::text(cmd[1].clone());
    match h.get(db, &key, "0", 20).await {
        Ok(d) => item.before = serde_json::to_value(&d).ok(),
        Err(e) => item.note = Some(format!("{e:#}")),
    }
    item
}

/// The statements in one transaction; rows changed by each.
pub async fn apply_sql(open: &OpenConnection, schema: Option<String>, stmts: &[String]) -> Result<Vec<u64>> {
    let k = open.config.kind;
    let sid = format!("agent-write-{}", uuid::Uuid::new_v4());
    let (begin, commit, rollback) = match k {
        DbKind::Mysql => (Some("START TRANSACTION"), Some("COMMIT"), "ROLLBACK"),
        DbKind::Postgres | DbKind::Sqlite => (Some("BEGIN"), Some("COMMIT"), "ROLLBACK"),
        DbKind::Mssql => (Some("BEGIN TRANSACTION"), Some("COMMIT"), "IF @@TRANCOUNT > 0 ROLLBACK"),
        // A new Oracle session autocommits each statement: turn it off so that a failure
        // undoes the earlier ones too; COMMIT / ROLLBACK go through end_transaction.
        DbKind::Oracle => (None, None, "ROLLBACK"),
        _ => bail!("non è un database SQL"),
    };
    let oracle = k == DbKind::Oracle;
    if oracle {
        open.set_autocommit(&sid, false).await?;
    }
    let run = async {
        let exec = |sql: String| {
            let sid = sid.clone();
            let schema = schema.clone();
            async move {
                let out = open.run_query(&sid, schema, sql, 1, &sid).await?;
                if let Some(e) = out.error {
                    bail!(e);
                }
                Ok::<u64, anyhow::Error>(out.results.last().map(|r| r.rows_affected).unwrap_or(0))
            }
        };
        if let Some(b) = begin {
            exec(b.into()).await?;
        }
        let mut counts = vec![];
        for (i, s) in stmts.iter().enumerate() {
            counts.push(exec(s.clone()).await.map_err(|e| anyhow::anyhow!("istruzione {}: {e:#} (nessuna modifica applicata)", i + 1))?);
        }
        if let Some(c) = commit {
            exec(c.into()).await?;
        }
        if oracle {
            open.end_transaction(&sid, true).await?;
        }
        Ok(counts)
    };
    let r = match tokio::time::timeout(Duration::from_secs(60), run).await {
        Ok(r) => r,
        Err(_) => {
            let _ = open.cancel_query(&sid).await;
            Err(anyhow::anyhow!("la modifica ha superato 60 secondi ed è stata annullata"))
        }
    };
    if r.is_err() {
        if oracle {
            let _ = tokio::time::timeout(Duration::from_secs(5), open.end_transaction(&sid, false)).await;
        } else {
            let _ = tokio::time::timeout(Duration::from_secs(5), open.run_query(&sid, None, rollback.into(), 1, &format!("{sid}-rb"))).await;
        }
    }
    open.close_session(&sid).await;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(reason: Option<&str>, message: Option<&str>) -> Decision {
        serde_json::from_value(serde_json::json!({ "approve": false, "reason": reason, "message": message })).unwrap()
    }

    #[test]
    fn not_approved_texts() {
        let refused = "L'utente ha RIFIUTATO il comando: NON è stato eseguito.";
        let outcome = "il comando NON è stato eseguito";
        let n = not_approved(&decision(None, None), refused, outcome);
        assert!(!n.reply && n.why.is_none() && n.text == refused);
        let n = not_approved(&decision(Some(" troppo largo "), Some("  ")), refused, outcome);
        assert!(!n.reply && n.text.ends_with("Motivo: troppo largo"));
        assert_eq!(not_approved_action(&n, "comando rifiutato", "comando"), "comando rifiutato");
        let n = not_approved(&decision(None, Some("perché anche vendor?")), refused, outcome);
        assert!(n.reply && n.why.as_deref() == Some("perché anche vendor?"));
        assert!(n.text.contains("«perché anche vendor?»") && n.text.contains("Per ora il comando NON è stato eseguito") && !n.text.contains("RIFIUTATO"));
        assert_eq!(not_approved_action(&n, "comando rifiutato", "comando"), "comando: messaggio dell'utente senza decidere");
        // Without «message» (older front ends) it still parses.
        let d: Decision = serde_json::from_value(serde_json::json!({ "approve": false })).unwrap();
        assert!(d.message.is_none());
    }

    #[test]
    fn redis_lines() {
        let a = vec!["SET".to_string(), "k 1".into(), "va\"l".into(), "".into()];
        let l = command_line(&a);
        assert_eq!(l, r#"SET "k 1" "va\"l" """#);
        assert_eq!(shell_words(&l), a);
        assert!(checked_redis(Some(&json!([["FLUSHALL", "x"]]))).is_err());
        assert!(checked_redis(Some(&json!([["del", "lock:import"]]))).is_ok());
        assert!(checked_sql("UPDATE t SET a = 1 WHERE id = 1; DELETE FROM t").is_err());
    }
}
