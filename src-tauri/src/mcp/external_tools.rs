//! «Accesso da Claude Code», beyond the fleet's reads: Skipper's manual, the Notes, and the
//! interface. Claude Code hands things over to the user: it opens a view, writes a query, a
//! command (without Enter) or a text in Skipper; nothing runs by itself. «Questo Mac» can be
//! named only to type a command or open its terminal and files: Claude Code already has the Mac.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use crate::procedures::agent::ProcSession;

use super::assistant::{self, arg};
use super::{tools, AgentEvent, Host};
use crate::model::ServerConfig;

/// The name Claude Code uses for this Mac.
pub const LOCAL: &str = "Questo Mac";
pub use super::assistant::OPEN_TEXT;
use super::assistant::open_text;

pub const NAMES: &[&str] = &["manual_search", "manual_read", "notes_search", "note_read", "note_write", "open_view", "open_query", "type_command", "start_investigation", OPEN_TEXT, INV_NOTE, INV_CLOSE];
/// An investigation already in Skipper (found with `investigation_list`): a finding in its
/// history, or its closing with the outcome. They write only in Skipper.
const INV_NOTE: &str = super::hosttools::NOTE;
const INV_CLOSE: &str = super::hosttools::CLOSE;
/// «Vede cosa hai aperto» (a setting, off by default): read from the main window.
pub const CONTEXT_NAMES: &[&str] = &["current_context", "terminals_list", "terminal_read", "texts_list", "text_read"];
/// Serial ports of «Questo Mac → Seriale»: read with «Vede cosa hai aperto», sent with «Propone
/// modifiche» (each sending approved by the user in Skipper).
pub const SERIAL_READ: &[&str] = &["serial_list", "serial_read"];
pub const SERIAL_SEND: &str = "serial_send";
/// Longest answer about the context (Claude Code saves longer ones to a file).
const CONTEXT_MAX: usize = 40_000;

/// What the user allowed in Impostazioni → Accesso da Claude Code.
#[derive(Debug, Clone, Copy, Default)]
pub struct Allowed {
    pub context: bool,
    /// Proposals (`propose_*`), each waiting for the user's approval in Skipper; never a shell.
    pub propose: bool,
    /// Skipper's procedures: described and checked at once, run as a batch the user approves.
    pub procedures: bool,
}

impl Allowed {
    pub fn from(s: &super::external::ExternalSettings) -> Self {
        Allowed { context: s.context, propose: s.propose, procedures: s.procedures }
    }
    pub fn has(&self, name: &str) -> bool {
        NAMES.contains(&name)
            || (self.context && (CONTEXT_NAMES.contains(&name) || SERIAL_READ.contains(&name)))
            || (self.propose && (super::propose::is_propose(name) || name == SERIAL_SEND || super::setup::NAMES.contains(&name)))
            || (self.procedures && PROCEDURE_NAMES.contains(&name))
    }
}

pub fn definitions(allowed: Allowed) -> Vec<Value> {
    let mut out = base_definitions();
    if allowed.context {
        out.extend(context_definitions());
        out.extend(super::serial_tools::read_definitions());
    }
    if allowed.propose {
        out.extend(propose_definitions());
        out.push(super::serial_tools::send_definition());
        out.extend(super::setup::definitions());
    }
    if allowed.procedures {
        out.extend(crate::procedures::agent::external_definitions());
    }
    out
}

pub use crate::procedures::agent::NAMES as PROCEDURE_NAMES;

/// One procedure session per server, opened on its first call (it keeps what the server's
/// sources said, as the API has a rate limit). Ended with the endpoint.
static PROCEDURES: LazyLock<StdMutex<HashMap<String, Arc<ProcSession>>>> = LazyLock::new(Default::default);

fn procedure_session(server: &ServerConfig) -> Arc<ProcSession> {
    PROCEDURES
        .lock()
        .unwrap()
        .entry(server.id.clone())
        .or_insert_with(|| Arc::new(ProcSession::new(format!("esterno-proc-{}", server.id), String::new(), server.id.clone(), server.name.clone(), server.production, String::new())))
        .clone()
}

/// The endpoint stops: the procedure sessions end and their batches waiting are refused.
pub fn end_procedures<H: Host>(host: &H) {
    let all: Vec<Arc<ProcSession>> = PROCEDURES.lock().unwrap().drain().map(|(_, s)| s).collect();
    crate::procedures::agent::end_sessions(host, &all);
}

/// The proposals of the agents, each with the server it is about.
fn propose_definitions() -> Vec<Value> {
    let server = json!({ "type": "string", "description": "Server name, as listed by `servers`." });
    super::propose::definitions()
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

pub(super) fn context_definitions() -> Vec<Value> {
    let ro = json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    let none = json!({ "type": "object", "properties": {}, "required": [], "additionalProperties": false });
    vec![
        json!({
            "name": "current_context",
            "title": "Cosa hai aperto",
            "description": "What the user has open in Skipper right now: the view in front (a terminal, a query, a log…) with its text, and the other open things (servers, tables, query tabs, terminals, texts), the most recent first. Use it when the user refers to «questo», «quello che ho aperto», «l'errore che vedo».",
            "inputSchema": none,
            "annotations": ro,
        }),
        json!({
            "name": "terminals_list",
            "title": "Terminali aperti",
            "description": "The terminals open in Skipper (on customer servers or on this Mac): id, server, tab title. Read one with `terminal_read`.",
            "inputSchema": none,
            "annotations": ro,
        }),
        json!({
            "name": "terminal_read",
            "title": "Leggi un terminale",
            "description": "The last lines (screen and scrollback) of a terminal open in Skipper, with personal data and secrets masked. Only reads: to hand a command over use `type_command`.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": "From `terminals_list`." }, "lines": { "type": "integer", "description": "How many lines (default 100, at most 500)." } }, "required": ["id"], "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": "texts_list",
            "title": "Testi",
            "description": "The texts open in Skipper's «Testi» (a text editor of this Mac): id, name, file path, unsaved changes, size. Read one with `text_read`.",
            "inputSchema": none,
            "annotations": ro,
        }),
        json!({
            "name": "text_read",
            "title": "Leggi un testo",
            "description": "The content of a text in Skipper's «Testi», as in the editor (also unsaved changes). Long texts: use `offset` to read on.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": "From `texts_list`." }, "offset": { "type": "integer", "description": "Character to start from (default 0)." } }, "required": ["id"], "additionalProperties": false },
            "annotations": ro,
        }),
    ]
}

fn base_definitions() -> Vec<Value> {
    let mut out: Vec<Value> = assistant::definitions().into_iter().filter(|t| t["name"].as_str().is_some_and(|n| NAMES.contains(&n))).collect();
    // This Mac is Claude Code's own: it can also run commands itself.
    for t in &mut out {
        if t["name"] == "type_command" {
            t["description"] = json!("Types one shell command (one line) into a new terminal tab in Skipper, on a server or on this Mac, WITHOUT pressing Enter: the user reads it and runs it. Use it for commands the user should run themselves (production, sudo, interactive); for this Mac you can also run commands yourself as usual.");
        }
    }
    let server = json!({ "type": "string", "description": "Server name, as listed by `servers`." });
    let id = json!({ "type": "string", "description": "The investigation's id, from `investigation_list`." });
    let w = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    out.push(json!({
        "name": INV_NOTE,
        "title": "Nota in un'indagine",
        "description": "Writes a finding in the history of an investigation of Skipper (id from `investigation_list`), visible to the user and, on a shared server, to the team: what you checked, what you found, the likely cause. Personal data is masked.",
        "inputSchema": { "type": "object", "properties": { "server": server, "id": id, "text": { "type": "string" } }, "required": ["server", "id", "text"], "additionalProperties": false },
        "annotations": w,
    }));
    out.push(json!({
        "name": INV_CLOSE,
        "title": "Chiudi un'indagine",
        "description": "Closes an investigation of Skipper (id from `investigation_list`). `outcome`: cause, evidence, what was fixed or what is left to do. `reply`: a draft reply to the customer in Italian, plain and without technical details, in the formality of `replyTone` from `investigation_get` (lei, tu or voi), without signature. Use it when the investigation is over or the user asks; again to update the outcome. The user can reopen it in Skipper. Personal data is masked.",
        "inputSchema": { "type": "object", "properties": { "server": server, "id": id, "outcome": { "type": "string" }, "reply": { "type": "string" } }, "required": ["server", "id", "outcome"], "additionalProperties": false },
        "annotations": w,
    }));
    out
}

/// `investigation_note` and `investigation_close` on an investigation named by id.
async fn investigation<H: Host>(host: &H, server: &ServerConfig, name: &str, args: &Value) -> Result<tools::Output> {
    use super::investigate;
    let state = host.state();
    let id = arg(args, "id").ok_or_else(|| anyhow!("manca «id»: trovalo con investigation_list"))?;
    let inv = investigate::get(state, id).await.map_err(|_| anyhow!("indagine inesistente: cercala con investigation_list"))?;
    if inv.server_id != server.id {
        bail!("l'indagine «{}» non è di «{}»", inv.title, server.name);
    }
    if name == INV_NOTE {
        let t = arg(args, "text").ok_or_else(|| anyhow!("manca «text»"))?;
        let t: String = crate::mcp::mask::free_text(t).chars().take(4000).collect();
        investigate::note(state, &inv.id, &format!("Claude Code: {t}")).await;
        return Ok(text("Nota aggiunta all'indagine."));
    }
    let outcome = crate::mcp::mask::free_text(arg(args, "outcome").ok_or_else(|| anyhow!("manca «outcome»"))?);
    let reply = arg(args, "reply").map(crate::mcp::mask::free_text);
    let inv = investigate::close(state, &inv.id, &outcome, reply.as_deref(), "Claude Code").await?;
    let shared = crate::team::investigations::publish(state, &inv.id).await;
    Ok(text(format!("Indagine «{}» chiusa con l'esito.{shared}", inv.title)))
}

fn text(s: impl Into<String>) -> tools::Output {
    tools::Output { text: s.into(), rows: None }
}

pub(super) fn is_local(name: &str) -> bool {
    name.eq_ignore_ascii_case(LOCAL) || name == "local"
}

/// `servers`: the fleet's (agents allowed, SSH).
pub async fn call<H: Host>(host: &H, servers: &[ServerConfig], allowed: Allowed, name: &str, args: &Value) -> Result<tools::Output> {
    if !allowed.has(name) {
        bail!("{name} non è consentito: si attiva in Skipper, Impostazioni → Accesso da Claude Code");
    }
    if CONTEXT_NAMES.contains(&name) {
        return context(host, name, args).await;
    }
    if SERIAL_READ.contains(&name) || name == SERIAL_SEND {
        return Ok(text(super::serial_tools::call(host, name, args).await?));
    }
    if PROCEDURE_NAMES.contains(&name) {
        let wanted = arg(args, "server").ok_or_else(|| anyhow!("manca «server»: chiama prima `servers`"))?;
        let server = servers
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(wanted) || s.id == wanted)
            .ok_or_else(|| anyhow!("server «{wanted}» inesistente o senza accesso degli agenti. Disponibili: {}", servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let mut args = args.clone();
        if let Some(m) = args.as_object_mut() {
            m.remove("server");
        }
        return Ok(text(crate::procedures::agent::call_tool(host, &procedure_session(server), name, &args).await?));
    }
    match name {
        "manual_search" | "manual_read" => return assistant::manual_call(name, args),
        "notes_search" | "note_read" | "note_write" => return assistant::notes(host, name, args).await,
        _ => {}
    }
    if name == INV_NOTE || name == INV_CLOSE {
        let wanted = arg(args, "server").ok_or_else(|| anyhow!("manca «server»: chiama prima `servers`"))?;
        let server = servers
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(wanted) || s.id == wanted)
            .ok_or_else(|| anyhow!("server «{wanted}» inesistente o senza accesso degli agenti. Disponibili: {}", servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let out = investigation(host, server, name, args).await;
        if out.is_ok() {
            host.emit(&AgentEvent::Investigation { id: arg(args, "id").unwrap_or("").to_string() });
        }
        return out;
    }
    let (action, reply) = if name == OPEN_TEXT {
        open_text(args)?
    } else {
        let wanted = arg(args, "server").ok_or_else(|| anyhow!("manca «server»: chiama prima `servers`, oppure «{LOCAL}»"))?;
        if is_local(wanted) {
            local_action(name, args)?
        } else {
            let server = servers
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(wanted) || s.id == wanted)
                .ok_or_else(|| anyhow!("server «{wanted}» inesistente o senza accesso degli agenti. Disponibili: {}, {LOCAL}", servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
            assistant::ui_action(host.state(), server, name, args).await?
        }
    };
    host.emit(&AgentEvent::External { action });
    Ok(text(reply))
}

/// Masked like the other tools' free text: secrets, then e-mails, phones, tax codes, IBANs.
fn masked(s: &str) -> String {
    crate::sinlog::logs::mask(s)
}

/// A long text cut at `max` characters (on a char boundary), saying where to go on.
fn cut(s: &str, from: usize, max: usize) -> String {
    let total = s.chars().count();
    let part: String = s.chars().skip(from).take(max).collect();
    if from + max < total {
        format!("{part}\n… (caratteri {from}-{} di {total}: continua con offset {})", from + max, from + max)
    } else {
        part
    }
}

/// The context tools: asked to the main window, masked here.
pub(super) async fn context<H: Host>(host: &H, name: &str, args: &Value) -> Result<tools::Output> {
    let v = super::uiquery::ask(host, name, args.clone()).await?;
    let from = if name == "text_read" { args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize } else { 0 };
    Ok(text(mask_context(v, from).to_string()))
}

/// Masks the text fields only (ids stay as they are: a masked id could not be read back), and
/// cuts the long ones.
fn mask_context(mut v: Value, from: usize) -> Value {
    for k in ["text", "front"] {
        if let Some(t) = v.get(k).and_then(Value::as_str) {
            v[k] = json!(cut(&masked(t), from, CONTEXT_MAX));
        }
    }
    for k in ["title", "name", "detail", "where", "status"] {
        if let Some(t) = v.get(k).and_then(Value::as_str) {
            v[k] = json!(masked(t));
        }
    }
    for list in ["terminals", "texts", "open"] {
        if let Some(items) = v.get_mut(list).and_then(Value::as_array_mut) {
            for it in items.iter_mut() {
                for k in ["title", "name", "detail", "where", "status"] {
                    if let Some(t) = it.get(k).and_then(Value::as_str) {
                        it[k] = json!(masked(t));
                    }
                }
            }
        }
    }
    v
}

/// This Mac: a command typed without Enter, its terminal or its files.
pub(super) fn local_action(name: &str, args: &Value) -> Result<(Value, &'static str)> {
    match name {
        "type_command" => Ok((json!({ "kind": "command", "serverId": "local", "command": assistant::clean_command(arg(args, "command").ok_or_else(|| anyhow!("manca `command`"))?)? }), "Comando scritto in un terminale di Questo Mac senza Invio: lo lancia l'utente.")),
        "open_view" => match arg(args, "view").unwrap_or("terminal") {
            v @ ("terminal" | "files") => Ok((json!({ "kind": "view", "view": v, "serverId": "local", "path": arg(args, "path") }), "Aperto in Skipper.")),
            v => bail!("su {LOCAL} si aprono solo terminal e files, non «{v}»"),
        },
        _ => bail!("{name} non vale per {LOCAL}: nomina un server"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_only_terminal_and_files() {
        let (a, _) = local_action("type_command", &json!({ "command": "ls -la" })).unwrap();
        assert_eq!(a["serverId"], "local");
        assert_eq!(a["command"], "ls -la");
        assert!(local_action("type_command", &json!({ "command": "ls\nrm -rf /" })).is_err());
        assert!(local_action("open_view", &json!({ "view": "files", "path": "/tmp" })).is_ok());
        assert!(local_action("open_view", &json!({ "view": "host" })).is_err());
        assert!(local_action("open_query", &json!({ "resource": "x", "sql": "select 1" })).is_err());
        assert!(is_local("questo mac") && is_local("local") && !is_local("cliente"));
    }

    #[test]
    fn open_text_needs_text_or_absolute_path() {
        assert_eq!(open_text(&json!({ "text": "select 1", "name": "a.sql" })).unwrap().0["name"], "a.sql");
        assert_eq!(open_text(&json!({ "path": "/Users/x/a.txt" })).unwrap().0["path"], "/Users/x/a.txt");
        assert!(open_text(&json!({ "path": "a.txt" })).is_err());
        let home = open_text(&json!({ "path": "~/note.txt" })).unwrap().0;
        assert_eq!(home["path"], format!("{}/note.txt", crate::localenv::home()));
        assert!(open_text(&json!({})).is_err());
    }

    #[test]
    fn context_only_when_allowed() {
        let off = Allowed::default();
        assert!(!definitions(off).iter().any(|t| t["name"] == "terminal_read"));
        assert!(off.has("manual_search") && !off.has("terminal_read") && !off.has("propose_sql"));
        let on = Allowed { context: true, propose: false, procedures: false };
        let d = definitions(on);
        assert!(CONTEXT_NAMES.iter().all(|n| d.iter().any(|t| t["name"] == *n)));
        assert!(d.iter().filter(|t| CONTEXT_NAMES.contains(&t["name"].as_str().unwrap())).all(|t| t["annotations"]["readOnlyHint"] == true));
    }

    #[test]
    fn proposals_only_when_allowed_and_never_a_shell() {
        let off = Allowed::default();
        assert!(!off.has("propose_sql") && !definitions(off).iter().any(|t| { let n = t["name"].as_str().unwrap(); n.starts_with("propose") || crate::mcp::propose::is_propose(n) }));
        let on = Allowed { context: false, propose: true, procedures: false };
        assert!(on.has("propose_sql") && on.has("propose_file") && !on.has("shell_exec"));
        let d = definitions(on);
        let sql = d.iter().find(|t| t["name"] == "propose_sql").unwrap();
        assert_eq!(sql["inputSchema"]["required"][0], "server");
        assert!(!d.iter().any(|t| t["name"] == "shell_exec"));
    }

    #[test]
    fn context_ids_stay_and_text_fields_are_masked() {
        // A UUID with long digit runs (it looks like a phone number to the masking).
        let id = "local:3331234567-4444-5555-6666-777788889999";
        let v = mask_context(json!({ "terminals": [{ "id": id, "title": "ssh mario.rossi@example.com", "server": "Questo Mac" }] }), 0);
        assert_eq!(v["terminals"][0]["id"], id);
        assert!(!v["terminals"][0]["title"].as_str().unwrap().contains("mario.rossi@example.com"));
        let v = mask_context(json!({ "open": [{ "title": "t", "detail": "3331234567" }], "front": "x" }), 0);
        assert!(!v["open"][0]["detail"].as_str().unwrap().contains("3331234567"));
    }

    #[test]
    fn procedures_only_when_allowed() {
        let off = Allowed { context: true, propose: true, procedures: false };
        assert!(!off.has("procedure_submit") && !definitions(off).iter().any(|t| t["name"] == "procedure_list"));
        let on = Allowed { procedures: true, ..Default::default() };
        assert!(on.has("procedure_submit") && !on.has("propose_sql"), "a switch of its own");
        let d = definitions(on);
        for n in PROCEDURE_NAMES {
            let t = d.iter().find(|t| t["name"] == *n).unwrap();
            assert_eq!(t["inputSchema"]["required"][0], "server", "{n}");
        }
    }

    #[test]
    fn context_text_is_masked_and_cut() {
        assert!(!masked("mario.rossi@example.com password=segreto123").contains("mario.rossi@example.com"));
        assert!(!masked("export DB_PASSWORD=segreto123").contains("segreto123"));
        let long = "x".repeat(10);
        assert_eq!(cut(&long, 0, 20), long);
        let c = cut(&long, 2, 4);
        assert!(c.starts_with("xxxx\n") && c.contains("offset 6"));
    }

    #[test]
    fn definitions_are_the_guide_and_the_interface() {
        let d = definitions(Allowed::default());
        let names: Vec<&str> = d.iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names.len(), NAMES.len(), "{names:?}");
        assert!(!names.iter().any(|n| n.starts_with("propose") || crate::mcp::propose::is_propose(n) || *n == "shell_exec" || *n == "request_access"));
        let tc = d.iter().find(|t| t["name"] == "type_command").unwrap();
        assert!(tc["inputSchema"]["properties"]["server"]["description"].as_str().unwrap().contains(LOCAL));
        assert!(tc["description"].as_str().unwrap().contains("run commands yourself"));
        // The chat has «Questo Mac» too, but no shell of its own on it.
        let chat = assistant::definitions();
        let tc = chat.iter().find(|t| t["name"] == "type_command").unwrap();
        assert!(tc["inputSchema"]["properties"]["server"]["description"].as_str().unwrap().contains(LOCAL));
        assert!(!tc["description"].as_str().unwrap().contains("yourself"));
    }
}
