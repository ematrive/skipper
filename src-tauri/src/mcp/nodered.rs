//! Node-RED for the agents: `nodered_flows`, `nodered_flow` and `nodered_nodes` read;
//! `propose_nodered` changes nodes by id (or removes them), shown to the user flow by flow and
//! deployed only after the approval, exactly as previewed (the `rev` read then: a deploy from
//! the editor in the meantime makes it fail, nothing is overwritten). A copy of the flows is
//! saved before (see `crate::nodered`).
use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::mask::Masker;
use super::propose::{self, PreviewItem, Proposal};
use super::tools::{self, Output};
use super::{AgentEvent, AgentSession, Host};
use crate::drivers::nodered::{self as nr, Conflict};
use crate::manager::AppState;
use crate::model::{ConnectionConfig, DbKind};

pub const PROPOSE: &str = "propose_nodered";
pub const INJECT: &str = "nodered_inject";
pub const MODULE: &str = "propose_nodered_module";
pub const TEST_RUN: &str = "nodered_test_run";
pub const TEST_SAVE: &str = "nodered_test_save";
pub const TEST_DELETE: &str = "nodered_test_delete";
pub const COPY: &str = "nodered_copy_flow";
/// Text sent back per call: a flow that does not fit is listed and read by ids, never cut.
const MAX_TEXT: usize = 60_000;

fn ro() -> Value {
    json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false })
}

pub fn definitions() -> Vec<Value> {
    let res = json!({ "type": "string", "description": "Node-RED resource name, as listed by `resources`." });
    let schema = |props: Value, req: &[&str]| json!({ "type": "object", "properties": props, "required": req, "additionalProperties": false });
    vec![
        json!({
            "name": "nodered_flows", "title": "Flussi Node-RED",
            "description": "Node-RED: the flows (tabs) and subflows with id, label, number of nodes and node types; the number of config nodes; Node-RED's version. Start here.",
            "inputSchema": schema(json!({ "resource": res }), &["resource"]), "annotations": ro(),
        }),
        json!({
            "name": "nodered_flow", "title": "Nodi di un flusso Node-RED",
            "description": "Node-RED: the nodes of one flow or subflow (by id or label) as Node-RED's JSON, with the config nodes they use (brokers, servers…). Or, with `ids`, just those nodes of any flow. A flow too big for one answer comes back as a list of its nodes: then ask for them by `ids`. Personal data may be masked with •••.",
            "inputSchema": schema(json!({ "resource": res, "flow": { "type": "string", "description": "Flow (tab) or subflow id or label." }, "ids": { "type": "array", "items": { "type": "string" }, "description": "Only these nodes." } }), &["resource"]),
            "annotations": ro(),
        }),
        json!({
            "name": "nodered_debug", "title": "Debug di Node-RED",
            "description": "Node-RED: what the flows are doing, as the editor's Debug sidebar shows it: the recent messages of the debug nodes, the errors and warnings of the nodes (node.error/node.warn), the nodes whose status is red or yellow, and the last lines of Node-RED's own log (systemd journal or Docker) when Skipper knows its service. Skipper listens only while the resource is open (`listeningSince`): earlier messages are not known. Use it after a proposal was approved and deployed (or an inject started) to check that the flow works. Personal data may be masked with •••.",
            "inputSchema": schema(json!({
                "resource": res,
                "flow": { "type": "string", "description": "Only this flow (tab or subflow id or label)." },
                "node": { "type": "string", "description": "Only this node (id)." },
                "minutes": { "type": "number", "description": "Only the last N minutes." },
                "errorsOnly": { "type": "boolean", "description": "Only errors and warnings." },
                "limit": { "type": "integer", "description": "Messages, newest last (default 50, at most 200)." },
                "logLines": { "type": "integer", "description": "Lines of Node-RED's log (default 40, 0 = none, at most 300)." }
            }), &["resource"]),
            "annotations": ro(),
        }),
        json!({
            "name": "nodered_context", "title": "Contesto di Node-RED",
            "description": "Node-RED: context variables (global.get / flow.get / context.get in function nodes), as the editor's Context sidebar shows them: `scope` global, flow (`id` = flow id or label) or node (`id` = node id); all keys or one `key`. Values come as Node-RED encodes them (`msg` text and `format`); long values are cut. Read-only; personal data may be masked with •••.",
            "inputSchema": schema(json!({
                "resource": res,
                "scope": { "type": "string", "enum": ["global", "flow", "node"] },
                "id": { "type": "string", "description": "Flow (id or label) for scope flow, node id for scope node." },
                "key": { "type": "string", "description": "Only this variable." }
            }), &["resource", "scope"]),
            "annotations": ro(),
        }),
        json!({
            "name": "nodered_node_help", "title": "Documentazione di un nodo Node-RED",
            "description": "Node-RED: what a node type is and how to configure it, as the editor's Help sidebar and edit dialog know it, for core nodes and for modules installed from the palette: the help text, the properties with their defaults (which are required, which point to a config node of a given type, with the config nodes of that type that exist), the number of inputs and outputs, the credential fields, and up to 3 existing nodes of the type to look at with `nodered_flow`. For a `subflow:<id>` type: the subflow's description, its env properties and its inputs/outputs. Read it before using a type in a proposal.",
            "inputSchema": schema(json!({ "resource": res, "type": { "type": "string", "description": "Node type, e.g. `mqtt in`, `function`, `sinlog-agent`, `subflow:<id>`." } }), &["resource", "type"]),
            "annotations": ro(),
        }),
        json!({
            "name": "nodered_check", "title": "Controlla una modifica Node-RED",
            "description": "Node-RED: checks a change exactly as `propose_nodered` would apply it (same `nodes` and `remove`), without proposing or deploying anything. Errors block a proposal: node types not installed (a deploy with a missing type stops ALL the flows), wires to nodes that do not exist, repeated ids; only problems the change brings in count. Warnings: outputs not matching `wires`, required properties left empty, config node references that do not exist or have another type. New nodes sent without x/y get a place in the editor. Returns the changes flow by flow, errors and warnings.",
            "inputSchema": schema(json!({
                "resource": res,
                "nodes": { "type": "array", "items": { "type": "object" }, "description": "As in propose_nodered." },
                "remove": { "type": "array", "items": { "type": "string" }, "description": "As in propose_nodered." }
            }), &["resource"]),
            "annotations": ro(),
        }),
        json!({
            "name": "nodered_tests", "title": "Test dei flussi Node-RED",
            "description": "Node-RED: the test suites saved in Skipper for this resource (each: the flow under test, its cases and the last result). Run one with `nodered_test_run`, write or change one with `nodered_test_save`.",
            "inputSchema": schema(json!({ "resource": res }), &["resource"]), "annotations": ro(),
        }),
        json!({
            "name": "nodered_nodes", "title": "Nodi installati in Node-RED",
            "description": "Node-RED: installed modules with version, the latest version on npm (`outdated`) and the node types each provides: use only these types in proposals. Also Node-RED's own version and latest. To install or update a module use `propose_nodered_module`.",
            "inputSchema": schema(json!({ "resource": res }), &["resource"]), "annotations": ro(),
        }),
    ]
}

/// How a test suite is written (description of `nodered_test_save`).
const TEST_FORMAT: &str = "Node-RED: saves a test suite in Skipper (not in Node-RED), to run with `nodered_test_run` as often as needed. Suite: {name, flow (tab id or label), description?, cases: [Case], stubs?: [node ids to replace with a pass-through stub], keep?: [node ids to keep real], id? (to replace)}. Case: {name, input: {node: id of the node the message goes into, or of an inject node to press; msg: {payload, topic, …} (empty: an inject sends its own)}, context?: {flow: {k: v}, global: {k: v}} set before the message, expect: [Expect], timeoutMs? (default 5000, max 60000)}. Expect: {node: id, port?: output port from 0 (default 0; a node without outputs: what it receives), input?: true for what the node receives, count?: exact number of messages (default at least one), none?: true for no message at all, msg?: pattern}. Pattern: partial — objects match on the keys given, arrays element by element, values equal; operators as objects whose keys start with $: {\"$type\":\"number\"}, {\"$regex\":\"^ok\"}, {\"$gt\":0,\"$lte\":100}, {\"$approx\":[21.5,0.5]}, {\"$contains\":\"x\"} (substring or array element), {\"$len\":3}, {\"$any\":true}, {\"$absent\":true}. A run copies the flow into a temporary tab: nodes receiving from outside (mqtt in, http in…) are disabled, nodes writing outside (mqtt out, http request, e-mail, file, exec…) become stubs that let the message through (so you can expect on them, e.g. the topic an mqtt out would publish), links to other flows are cut; subflow instances and unknown contrib nodes run as they are (add them to `stubs` if they talk to the outside). Write cases for the typical uses and the edge ones (wrong input, missing field, limits), one behaviour per case.";

/// The tools that wait for the user's approval (see `propose`).
pub fn is_propose(tool: &str) -> bool {
    matches!(tool, PROPOSE | INJECT | MODULE | TEST_RUN | TEST_SAVE | TEST_DELETE | COPY)
}

/// With the proposals: writing a suite changes only Skipper, but it is a write all the same
/// (Claude Code gets it with «Propone modifiche»).
pub fn propose_definitions() -> Vec<Value> {
    let res = json!({ "type": "string", "description": "Node-RED resource name, as listed by `resources`." });
    let schema = |props: Value, req: &[&str]| json!({ "type": "object", "properties": props, "required": req, "additionalProperties": false });
    vec![
        propose_definition(),
        inject_definition(),
        module_definition(),
        test_run_definition(),
        json!({
            "name": COPY, "title": "Copia un flusso su un Node-RED di prova",
            "description": "Node-RED: copies a flow (tab) of `resource` — production too, it is only read — to `to`, a Node-RED resource marked «Node-RED di prova» (a test instance outside production, on this server or another one: `toServer`), to change and test it there without touching the original. The tab goes with the subflows it uses and the config nodes it references: those the target already has (same id, or same type and name, e.g. its own MQTT broker) are reused, the others are copied WITHOUT credentials (the user types passwords and tokens in the target's editor). Copied again, the flow is updated (same ids). The node types are checked on the target first: if a module is missing the copy stops and names it with the source's version (install it with `propose_nodered_module` on the target). No approval: the target is a test Node-RED; a copy of its flows is saved first. Then work on `to` (`nodered_flow`, `propose_nodered`, `nodered_test_run`); a change meant for the original is proposed there, after the tests pass.",
            "inputSchema": schema(json!({
                "resource": res,
                "flow": { "type": "string", "description": "Flow (tab) id or label in `resource`." },
                "to": { "type": "string", "description": "Name of the «Node-RED di prova» resource to copy to." },
                "toServer": { "type": "string", "description": "Server of `to`, when it is not unique (default: any)." },
                "reason": { "type": "string", "description": "Why, in the user's language (logged)." }
            }), &["resource", "flow", "to", "reason"]),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true },
        }),
        json!({
            "name": TEST_SAVE, "title": "Salva un test di flusso Node-RED",
            "description": TEST_FORMAT,
            "inputSchema": schema(json!({ "resource": res, "suite": { "type": "object", "description": "The suite (with `id` to replace a saved one)." } }), &["resource", "suite"]),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": TEST_DELETE, "title": "Elimina un test di flusso Node-RED",
            "description": "Node-RED: deletes a test suite saved in Skipper (by id). Only the suite: the flows do not change.",
            "inputSchema": schema(json!({ "resource": res, "id": { "type": "string" } }), &["resource", "id"]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

fn test_run_definition() -> Value {
    json!({
        "name": TEST_RUN,
        "title": "Esegui i test di un flusso Node-RED",
        "description": "Node-RED: runs a test suite (`suite`: the id of a saved one, or a whole suite to run once without saving, same format as `nodered_test_save`) on the Node-RED: the flow is copied into a temporary tab (isolated, see `nodered_test_save`), each case sends its message and waits for the expected ones, then the tab is removed. The flows under test do not change and the other flows do not restart. Returns, per case, passed or not, what came out of each expected node and why it did not match, and the errors of the nodes. On a «Node-RED di prova» it runs at once; elsewhere the user approves the run in Skipper (it deploys a temporary tab); never on production (copy the flow to a test Node-RED). Skipper must be listening to the Node-RED (the resource open).",
        "inputSchema": { "type": "object", "properties": {
            "resource": { "type": "string", "description": "Node-RED resource name, as listed by `resources`." },
            "suite": { "description": "Id of a saved suite, or a suite object." },
            "reason": { "type": "string", "description": "Why, in the user's language (shown when the run needs approval)." }
        }, "required": ["resource", "suite"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true },
    })
}

/// `nodered_test_save` and `nodered_test_delete`: the suites kept in Skipper.
async fn test_suite(state: &AppState, session: &AgentSession, tool: &str, args: &Value) -> Result<Output> {
    let c = resource(state, session, args).await?;
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    match tool {
        TEST_SAVE => {
            let mut suite: crate::nodered_test::Suite = serde_json::from_value(args.get("suite").cloned().unwrap_or(Value::Null)).map_err(|e| anyhow!("suite non valida: {e}"))?;
            suite.last = None;
            let f = h.flows().await?;
            crate::nodered_test::validate(&f.nodes, &mut suite)?;
            let notes = crate::nodered_test::build(&f.nodes, &suite)?.notes;
            let s = crate::nodered_test::save(&state.store, &c.id, suite, &super::log_actor(&session.agent)).await?;
            Ok(out(&json!({ "saved": s.id, "cases": s.cases.len(), "notes": notes, "next": "eseguila con nodered_test_run" }), None))
        }
        TEST_DELETE => {
            let id = args.get("id").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("manca «id»"))?;
            if !crate::nodered_test::delete(&state.store, &c.id, id).await? {
                bail!("nessuna suite con id «{id}»");
            }
            Ok(Output { text: "Suite eliminata.".into(), rows: None })
        }
        _ => bail!("strumento sconosciuto: {tool}"),
    }
}

/// `nodered_test_run`: the suite, approval where needed, the run, the result (saved with a
/// saved suite).
async fn test_run<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let c = resource(state, session, args).await?;
    if c.production || session.production {
        bail!("i test non si lanciano su un Node-RED di produzione (deploy di un tab temporaneo): copia il flusso su un Node-RED di prova");
    }
    if c.read_only {
        bail!("la risorsa «{}» è in sola lettura", c.name);
    }
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    let masker = Masker::new(c.agent.as_ref());
    let flows = h.flows().await?;
    let (mut suite, saved) = match args.get("suite") {
        Some(Value::String(id)) => (crate::nodered_test::list(&state.store, &c.id).await?.into_iter().find(|s| &s.id == id).ok_or_else(|| anyhow!("nessuna suite con id «{id}»: vedi `nodered_tests`"))?, true),
        Some(v @ Value::Object(_)) => (serde_json::from_value::<crate::nodered_test::Suite>(v.clone()).map_err(|e| anyhow!("suite non valida: {e}"))?, false),
        _ => bail!("«suite»: l'id di una suite salvata o una suite intera"),
    };
    crate::nodered_test::validate(&flows.nodes, &mut suite)?;
    let built = crate::nodered_test::build(&flows.nodes, &suite)?;
    let flow = flows.nodes.iter().find(|n| n["id"] == json!(suite.flow)).map(nr::node_label).unwrap_or_default();
    let what = format!("Test «{}» ({} casi) sul flusso «{flow}»", suite.name, suite.cases.len());
    let reason = args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("provare il flusso");
    let proposal = action_proposal(session, &c, reason, vec![PreviewItem { text: what.clone(), count: None, before: Some(json!({ "action": "test", "notes": built.notes, "cases": suite.cases.iter().map(|x| x.name.clone()).collect::<Vec<_>>() })), note: None }]);
    if let Some(text) = decide(host, &proposal, &what, "test Node-RED rifiutato", free(&c, session)).await? {
        return Ok(Output { text, rows: None });
    }
    let r = crate::nodered_test::run(h, &suite, &super::log_actor(&session.agent)).await;
    if saved {
        let _ = crate::nodered_test::set_last(&state.store, &c.id, &suite.id, &r).await;
    }
    propose::log(host, &proposal, "test Node-RED eseguito", &format!("{what}: {} superati, {} falliti", r.passed, r.failed), r.error.as_deref()).await;
    let mut v = serde_json::to_value(&r)?;
    masker.json(&mut v);
    let head = match &r.error {
        Some(e) => format!("Test NON eseguito: {e}"),
        None if r.failed == 0 => format!("Tutti i {} casi superati.", r.passed),
        None => format!("{} casi superati, {} FALLITI.", r.passed, r.failed),
    };
    Ok(Output { text: format!("{head}\n{}", serde_json::to_string_pretty(&v)?), rows: Some(r.cases.len()) })
}

pub async fn run<H: Host>(host: &H, session: &Arc<AgentSession>, tool: &str, args: &Value) -> Result<Output> {
    match tool {
        INJECT => inject(host, session, args).await,
        MODULE => module(host, session, args).await,
        TEST_RUN => test_run(host, session, args).await,
        TEST_SAVE | TEST_DELETE => test_suite(host.state(), session, tool, args).await,
        COPY => copy_flow(host, session, args).await,
        _ => propose(host, session, args).await,
    }
}

/// `nodered_copy_flow`: a flow of the session's Node-RED to a «Node-RED di prova», anywhere.
async fn copy_flow<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let src_c = resource(state, session, args).await?;
    let reason = reason_of(args)?;
    let flow = args.get("flow").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «flow»"))?;
    let to = args.get("to").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «to»: il nome di una risorsa «Node-RED di prova»"))?;
    let to_server = args.get("toServer").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
    let targets = crate::nodered_copy::targets(&state.store, &src_c.id).await?;
    let found: Vec<_> = targets.iter().filter(|t| t.name.eq_ignore_ascii_case(to) && to_server.is_none_or(|s| t.server.eq_ignore_ascii_case(s))).collect();
    let list = || targets.iter().map(|t| if t.server.is_empty() { format!("«{}»", t.name) } else { format!("«{}» ({})", t.name, t.server) }).collect::<Vec<_>>().join(", ");
    let t = match found.as_slice() {
        [t] => *t,
        [] if targets.is_empty() => bail!("nessun Node-RED di prova: l'utente deve attivare «Node-RED di prova» in una risorsa Node-RED fuori dalla produzione"),
        [] => bail!("«{to}» non è un Node-RED di prova; quelli disponibili: {}", list()),
        _ => bail!("più Node-RED di prova si chiamano «{to}»: indica toServer ({})", list()),
    };
    let dst_c = state.store.get(&t.id).await?;
    if dst_c.agent.as_ref().is_some_and(|a| !a.enabled) {
        bail!("su «{}» gli agenti sono spenti (impostazioni della risorsa)", dst_c.name);
    }
    let src = state.get_open(&src_c.id).await?;
    let dst = state.get_open(&dst_c.id).await?;
    let target = if t.server.is_empty() { dst_c.name.clone() } else { format!("{} ({})", dst_c.name, t.server) };
    let what = format!("Copia del flusso «{flow}» di «{}» su «{target}»", src_c.name);
    let proposal = action_proposal(session, &dst_c, reason, vec![PreviewItem { text: what.clone(), count: None, before: Some(json!({ "action": "copy", "flow": flow, "from": src_c.name })), note: None }]);
    let from = format!("«{}» ({})", src_c.name, session.server_name);
    let r = crate::nodered_copy::copy(&state.store, src.nodered()?, flow, &dst_c, dst.nodered()?, &super::log_actor(&session.agent), &from, true).await;
    propose::log(host, &proposal, "copia di un flusso Node-RED (di prova, senza approvazione)", &what, r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
    let done = r?;
    told(host, &proposal, &what);
    let next = if dst_c.server_id == session.server_id {
        format!("Ora lavora su «{}»: nodered_flow, propose_nodered e nodered_test_run (senza approvazione).", dst_c.name)
    } else {
        format!("«{}» è su un altro server («{}»): ci lavori con gli stessi strumenti indicando quel server (Claude Code) o in una sessione dell'Assistente su quel server.", dst_c.name, t.server)
    };
    Ok(Output { text: format!("{}\n{next}", done.text(&target)), rows: Some(done.plan.nodes.len()) })
}

fn inject_definition() -> Value {
    json!({
        "name": INJECT,
        "title": "Avvia un inject di Node-RED",
        "description": "Node-RED: presses the button of an inject node, as in the editor, to run a flow (e.g. to test it after a change). The inject sends its configured payload and topic: it may write to databases, call APIs or move machines, so the user approves it in Skipper first (the call waits up to 10 minutes); on a resource marked «Node-RED di prova» (a test instance, never production) it starts at once. Then read what happened with `nodered_debug`.",
        "inputSchema": { "type": "object", "properties": {
            "resource": { "type": "string", "description": "Node-RED resource name, as listed by `resources`." },
            "node": { "type": "string", "description": "Id of the inject node." },
            "reason": { "type": "string", "description": "Why, in the user's language: the user reads it before approving." }
        }, "required": ["resource", "node", "reason"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": true },
    })
}

fn module_definition() -> Value {
    json!({
        "name": MODULE,
        "title": "Installa o aggiorna un modulo di Node-RED",
        "description": "Node-RED: installs a module of the palette from npm (e.g. node-red-contrib-modbus), or updates an installed one to `version` (default: the latest). Node-RED runs npm on the server. The user approves it in Skipper first (the call waits up to 10 minutes). A new module can be used at once; an updated one after Node-RED restarts (the user restarts it from Skipper). Check names and versions with `nodered_nodes`.",
        "inputSchema": { "type": "object", "properties": {
            "resource": { "type": "string", "description": "Node-RED resource name, as listed by `resources`." },
            "module": { "type": "string", "description": "npm package name." },
            "version": { "type": "string", "description": "Version to install (default: latest)." },
            "reason": { "type": "string", "description": "Why, in the user's language: the user reads it before approving." }
        }, "required": ["resource", "module", "reason"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true },
    })
}

async fn module<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let c = resource(state, session, args).await?;
    if c.read_only {
        bail!("la risorsa «{}» è in sola lettura: Skipper non vi installa niente", c.name);
    }
    let reason = reason_of(args)?;
    let name = args.get("module").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «module»"))?;
    let version = args.get("version").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
    nr::check_module(name, version)?;
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    let installed = h.nodes().await?.as_array().into_iter().flatten().find(|m| m["module"] == name).and_then(|m| m["version"].as_str().map(str::to_string));
    let target = match version {
        Some(v) => Some(v.to_string()),
        None => crate::npm::latest(name).await,
    };
    if let (Some(have), Some(t)) = (&installed, &target)
        && have == t
    {
        return Ok(Output { text: format!("{name} è già installato alla versione {have}: niente da fare."), rows: None });
    }
    let what = match (&installed, &target) {
        (Some(have), Some(t)) => format!("Aggiorna {name} da {have} a {t}"),
        (Some(have), None) => format!("Reinstalla {name} (ora {have})"),
        (None, Some(t)) => format!("Installa {name} {t}"),
        (None, None) => format!("Installa {name}"),
    };
    let proposal = action_proposal(session, &c, reason, vec![PreviewItem { text: what.clone(), count: None, before: Some(json!({ "action": "module", "module": name, "installed": installed, "version": target })), note: None }]);
    if let Some(text) = decide(host, &proposal, &what, "modulo Node-RED rifiutato", false).await? {
        return Ok(Output { text, rows: None });
    }
    let by = super::log_actor(&session.agent);
    let r = crate::nodered::install(&state.store, &c, h, name, target.as_deref(), &by).await;
    propose::log(host, &proposal, "modulo Node-RED approvato", &what, r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
    match r {
        Ok(i) if i.restart => Ok(Output { text: format!("Approvato e installato: {what}. Node-RED usa ancora la versione {} finché non viene riavviato: chiedi all'utente di riavviarlo (pulsante Riavvia nell'editor in Skipper).", i.version), rows: None }),
        Ok(i) => Ok(Output { text: format!("Approvato e installato: {name} {}. I suoi nodi si possono usare subito.", i.version), rows: None }),
        Err(e) => {
            propose::failed(host, &proposal, &format!("{e:#}"));
            Err(e)
        }
    }
}

/// A proposal of an action on a Node-RED resource (inject, module), shown with `items`.
fn action_proposal(session: &AgentSession, c: &ConnectionConfig, reason: &str, items: Vec<PreviewItem>) -> Proposal {
    Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: session.id.clone(),
        server_id: session.server_id.clone(),
        server_name: session.server_name.clone(),
        production: session.production,
        agent: session.agent.clone(),
        resource: c.name.clone(),
        resource_id: c.id.clone(),
        db_kind: Some(DbKind::NodeRed),
        kind: "nodered_action".into(),
        reason: reason.to_string(),
        schema: None,
        db: None,
        items,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    }
}

/// A «Node-RED di prova» outside production: the agents' writes and injects go without asking
/// (they are logged, copied and the user is told).
pub fn free(c: &ConnectionConfig, session: &AgentSession) -> bool {
    c.nodered.as_ref().is_some_and(|o| o.sandbox) && !c.production && !session.production
}

/// Tells the user about a change made without asking.
fn told<H: Host>(host: &H, p: &Proposal, what: &str) {
    host.emit(&AgentEvent::AppliedFree { session: p.session.clone(), agent: p.agent.clone(), resource: p.resource.clone(), what: what.to_string() });
}

/// Waits for the user: Ok(None) approved, Ok(Some(text)) for the agent (rejected, no answer).
/// `free`: a «Node-RED di prova», approved without asking.
async fn decide<H: Host>(host: &H, proposal: &Proposal, what: &str, rejected: &str, free: bool) -> Result<Option<String>> {
    if free {
        told(host, proposal, what);
        return Ok(None);
    }
    let decision = match propose::wait(host, proposal).await {
        Err(text) => {
            if text.starts_with("Nessuna") {
                propose::log(host, proposal, "proposta senza risposta", what, None).await;
            }
            return Ok(Some(text));
        }
        Ok(d) => d,
    };
    if decision.approve {
        return Ok(None);
    }
    let why = decision.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
    propose::log(host, proposal, rejected, what, why).await;
    Ok(Some(format!("L'utente ha RIFIUTATO: non è successo niente.{}", why.map(|r| format!(" Motivo: {r}")).unwrap_or_default())))
}

fn reason_of(args: &Value) -> Result<&str> {
    args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «reason»: spiega all'utente perché"))
}

async fn inject<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let c = resource(state, session, args).await?;
    if c.read_only {
        bail!("la risorsa «{}» è in sola lettura: Skipper non vi avvia niente", c.name);
    }
    let reason = reason_of(args)?;
    let id = args.get("node").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("manca «node»: l'id del nodo inject"))?;
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    let f = h.flows().await?;
    let node = f.nodes.iter().find(|n| n["id"].as_str() == Some(id)).ok_or_else(|| anyhow!("nessun nodo con id «{id}»"))?;
    if node["type"].as_str() != Some("inject") {
        bail!("«{}» non è un nodo inject (è {})", nr::node_label(node), node["type"].as_str().unwrap_or("?"));
    }
    let flow = f.nodes.iter().find(|n| n["id"] == node["z"]).map(nr::node_label).unwrap_or_default();
    // What it sends: the props of Node-RED ≥ 1.1, or the old payload/topic.
    let mut sends: Vec<Value> = node["props"].as_array().cloned().unwrap_or_default();
    if sends.is_empty() {
        sends.push(json!({ "p": "payload", "v": node["payload"], "vt": node["payloadType"] }));
        sends.push(json!({ "p": "topic", "v": node["topic"] }));
    }
    let shown: Vec<Value> = sends
        .iter()
        .map(|p| {
            let k = p["p"].as_str().unwrap_or("");
            let (v, t) = if k == "payload" && p.get("v").is_none() { (&node["payload"], &node["payloadType"]) } else if k == "topic" && p.get("v").is_none() { (&node["topic"], &Value::Null) } else { (&p["v"], &p["vt"]) };
            json!({ "property": format!("msg.{k}"), "value": v, "type": t })
        })
        .collect();
    let what = format!("Avvia «{}» nel flusso «{flow}»", nr::node_label(node));
    let proposal = action_proposal(session, &c, reason, vec![PreviewItem { text: what.clone(), count: None, before: Some(json!({ "action": "inject", "sends": shown })), note: None }]);
    let shown_node = node.clone();
    let free = free(&c, session);
    let done = if free { "inject Node-RED (di prova, senza approvazione)" } else { "inject Node-RED approvato" };
    if let Some(text) = decide(host, &proposal, &what, "inject Node-RED rifiutato", free).await? {
        return Ok(Output { text, rows: None });
    }
    // What starts is what the user saw: a deploy in the meantime may have changed the node.
    let now = h.flows().await?;
    if now.nodes.iter().find(|n| n["id"].as_str() == Some(id)) != Some(&shown_node) {
        let msg = "il nodo inject è cambiato (o è stato tolto) dopo l'anteprima: non l'ho avviato. Rileggilo e riproponi.";
        propose::log(host, &proposal, done, &what, Some(msg)).await;
        return Ok(Output { text: format!("Approvato ma NON avviato: {msg}"), rows: None });
    }
    let r = h.inject(id).await;
    propose::log(host, &proposal, done, &what, r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
    if let Err(e) = r {
        propose::failed(host, &proposal, &format!("{e:#}"));
        return Err(e);
    }
    Ok(Output { text: format!("{}: {what}. Guarda cosa è successo con nodered_debug (qualche secondo dopo).", if free { "Avviato senza approvazione (Node-RED di prova)" } else { "Approvato e avviato" }), rows: None })
}

pub fn propose_definition() -> Value {
    json!({
        "name": PROPOSE,
        "title": "Proponi modifiche ai flussi Node-RED",
        "description": "Proposes changes to Node-RED flows. `nodes`: complete node objects (as `nodered_flow` returns them) to add or replace BY ID: a node with an existing id replaces it (keep ids, `z`, `wires`, `x`/`y` of what you do not mean to change); a new node needs a new unique id (16 hex chars, like Node-RED's) and `z` = its flow, which may be a new tab in `nodes` ({\"id\",\"type\":\"tab\",\"label\"}). Nodes you do not send stay as they are; to delete nodes, tabs or subflows (with their nodes) list their ids in `remove`. Never send `credentials` (passwords are set in the editor) nor masked ••• values you changed. Building nodes: read `nodered_node_help` for each type you use (properties, defaults, outputs, config nodes); `wires` has one array per output (`[[\"idA\"],[]]`), even empty; config nodes (brokers, servers) have no `z` and are referenced by id in the property the help names; nodes sent without `x`/`y` get a place in the editor. Skipper checks the change first (same as `nodered_check`): node types not installed, wires to missing nodes or repeated ids refuse the proposal, other problems come back as warnings. Nothing changes now: Skipper shows the user the differences flow by flow and your reason; the call waits for the decision (up to 10 minutes). On a resource marked «Node-RED di prova» (a test instance, never production) the change is deployed at once, without asking: build, deploy and test there freely. On approval Skipper saves a copy of the flows and deploys (only the modified flows restart). If someone deployed from the editor in the meantime the deploy is refused: read again and propose again.",
        "inputSchema": { "type": "object", "properties": {
            "resource": { "type": "string", "description": "Node-RED resource name, as listed by `resources`." },
            "nodes": { "type": "array", "items": { "type": "object" }, "description": "Nodes to add or replace, by id." },
            "remove": { "type": "array", "items": { "type": "string" }, "description": "Ids of nodes, tabs or subflows to delete." },
            "reason": { "type": "string", "description": "Why this change, in the user's language: the user reads it before approving." }
        }, "required": ["resource", "reason"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false },
    })
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "nodered_flows" | "nodered_flow" | "nodered_nodes" | "nodered_debug" | "nodered_context" | "nodered_node_help" | "nodered_check" | "nodered_tests")
}

async fn resource(state: &AppState, session: &AgentSession, args: &Value) -> Result<ConnectionConfig> {
    let name = args.get("resource").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("manca «resource»"))?;
    let c = tools::resource(state, session, name).await?;
    if c.kind != DbKind::NodeRed {
        bail!("«{}» non è Node-RED", c.name);
    }
    Ok(c)
}

fn out(v: &Value, rows: Option<usize>) -> Output {
    Output { text: serde_json::to_string_pretty(v).unwrap_or_default(), rows }
}

pub async fn call(state: &AppState, session: &AgentSession, name: &str, args: &Value) -> Result<Output> {
    let c = resource(state, session, args).await?;
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    let masker = Masker::new(c.agent.as_ref());
    match name {
        "nodered_flows" => {
            let f = h.flows().await?;
            let (flows, config) = nr::summary(&f.nodes);
            let n = flows.len();
            Ok(out(&json!({ "version": h.version, "flows": flows, "configNodes": config, "totalNodes": f.nodes.len() }), Some(n)))
        }
        "nodered_nodes" => {
            let m = crate::nodered::modules(h).await?;
            let n = m.modules.len();
            Ok(out(&serde_json::to_value(&m)?, Some(n)))
        }
        "nodered_flow" => {
            let f = h.flows().await?;
            let ids: Vec<&str> = args.get("ids").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()).collect();
            let mut nodes = if !ids.is_empty() {
                let found: Vec<Value> = f.nodes.iter().filter(|n| ids.contains(&n["id"].as_str().unwrap_or(""))).cloned().collect();
                if found.is_empty() {
                    bail!("nessuno di questi id esiste");
                }
                found
            } else {
                let flow = args.get("flow").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("indica «flow» (id o nome) oppure «ids»"))?;
                nr::flow_nodes(&f.nodes, flow)?
            };
            nodes.iter_mut().for_each(|n| masker.json(n));
            let n = nodes.len();
            let text = serde_json::to_string_pretty(&nodes)?;
            if text.len() <= MAX_TEXT {
                return Ok(Output { text, rows: Some(n) });
            }
            // Too big: the list, to be read by ids (never a cut JSON the agent might send back).
            let list: Vec<Value> = nodes.iter().map(|n| json!({ "id": n["id"], "type": n["type"], "name": nr::node_label(n), "size": n.to_string().len() })).collect();
            Ok(out(&json!({ "tooBig": format!("il flusso è troppo grande per una risposta ({} caratteri): leggi i nodi che ti servono con `ids`", text.len()), "nodes": list }), Some(n)))
        }
        "nodered_debug" => debug(state, &c, h, &masker, args).await,
        "nodered_node_help" => node_help(h, &masker, args).await,
        "nodered_tests" => {
            let mut v = serde_json::to_value(crate::nodered_test::list(&state.store, &c.id).await?)?;
            masker.json(&mut v);
            let n = v.as_array().map_or(0, |a| a.len());
            Ok(out(&v, Some(n)))
        }
        "nodered_check" => {
            let p = prepare(h, &masker, args).await?;
            let diff: Vec<String> = p.diff.iter().map(diff_text).collect();
            Ok(out(&json!({ "changes": diff, "errors": p.check.errors, "warnings": p.check.warnings, "placed": p.placed, "ok": p.check.errors.is_empty() && !p.diff.is_empty() }), None))
        }
        "nodered_context" => {
            let scope = args.get("scope").and_then(|v| v.as_str()).unwrap_or("global");
            let mut id = args.get("id").and_then(|v| v.as_str()).map(str::to_string);
            if scope == "flow" {
                // A label is fine too.
                if let Some(x) = id.clone() {
                    let f = h.flows().await?;
                    if let Some(n) = f.nodes.iter().find(|n| matches!(n["type"].as_str(), Some("tab" | "subflow")) && n["label"].as_str().or(n["name"].as_str()) == Some(x.as_str())) {
                        id = n["id"].as_str().map(str::to_string);
                    }
                }
            }
            let key = args.get("key").and_then(|v| v.as_str());
            let mut v = h.context(scope, id.as_deref(), key).await?;
            mask_context(&mut v, key, &masker);
            Ok(out(&v, None))
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

/// Context as Node-RED returns it: `{store: {key: {msg, format}}}`, or `{msg, format}` for one
/// key. Masked by the variable's name (a «password» key is masked whatever its value) and
/// inside the values (JSON text, e-mails).
fn mask_context(v: &mut Value, key: Option<&str>, masker: &Masker) {
    let one = |name: &str, val: &mut Value| {
        let mut w = json!({ name: val["msg"].take() });
        masker.json(&mut w);
        val["msg"] = w[name].take();
    };
    match key.filter(|k| !k.is_empty()) {
        Some(k) => one(k, v),
        None => {
            for store in v.as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
                for (k, val) in store.as_object_mut().into_iter().flat_map(|o| o.iter_mut()) {
                    one(k, val);
                }
            }
        }
    }
}

fn local_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

async fn debug(state: &AppState, c: &ConnectionConfig, h: &nr::NodeRedHandle, masker: &Masker, args: &Value) -> Result<Output> {
    let live = h.live.snapshot();
    let f = h.flows().await?;
    let labels: HashMap<&str, String> = f.nodes.iter().filter_map(|n| Some((n["id"].as_str()?, nr::node_label(n)))).collect();
    let label = |id: &str| labels.get(id).cloned().unwrap_or_else(|| id.to_string());
    let flow = match args.get("flow").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        // By id, or the flow with that label.
        Some(x) => Some(f.nodes.iter().find(|n| matches!(n["type"].as_str(), Some("tab" | "subflow")) && (n["id"].as_str() == Some(x) || n["label"].as_str().or(n["name"].as_str()) == Some(x))).and_then(|n| n["id"].as_str()).ok_or_else(|| anyhow!("nessun flusso «{x}»"))?.to_string()),
        None => None,
    };
    let node = args.get("node").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let errors_only = args.get("errorsOnly").and_then(|v| v.as_bool()).unwrap_or(false);
    let from = args.get("minutes").and_then(|v| v.as_f64()).map(|m| chrono::Utc::now().timestamp_millis() - (m * 60_000.0) as i64);
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50).clamp(1, 200) as usize;
    let level = |l: u64| match l {
        0 => "debug",
        l if l <= 20 => "error",
        30 => "warn",
        _ => "info",
    };
    let picked: Vec<&crate::drivers::nodered_live::DebugMsg> = live
        .debug
        .iter()
        .filter(|m| flow.as_deref().is_none_or(|f| m.flow == f) && node.is_none_or(|n| m.id == n) && (!errors_only || (m.level > 0 && m.level <= 30)) && from.is_none_or(|t| m.at >= t))
        .collect();
    let skipped = picked.len().saturating_sub(limit);
    let mut messages: Vec<Value> = picked[skipped..]
        .iter()
        .map(|m| {
            let mut msg = Value::String(m.msg.clone());
            masker.json(&mut msg);
            json!({ "at": local_time(m.at), "level": level(m.level), "node": if m.name.is_empty() { label(&m.id) } else { m.name.clone() }, "nodeId": m.id, "type": m.kind, "flow": label(&m.flow), "property": m.property, "msg": msg, "format": m.format })
        })
        .collect();
    messages.iter_mut().for_each(|m| if m["property"] == "" { m.as_object_mut().map(|o| o.remove("property")); });
    let flow_of: HashMap<&str, &str> = f.nodes.iter().filter_map(|n| Some((n["id"].as_str()?, n["z"].as_str().unwrap_or("")))).collect();
    let status: Vec<Value> = live
        .status
        .iter()
        .filter(|(_, s)| matches!(s["fill"].as_str(), Some("red" | "yellow")))
        .filter(|(id, _)| flow.as_deref().is_none_or(|f| flow_of.get(id.as_str()) == Some(&f)) && node.is_none_or(|n| n == id.as_str()))
        .map(|(id, s)| json!({ "node": label(id), "nodeId": id, "flow": label(flow_of.get(id.as_str()).copied().unwrap_or("")), "fill": s["fill"], "text": s["text"] }))
        .collect();
    let lines = args.get("logLines").and_then(|v| v.as_u64()).unwrap_or(40).min(300) as usize;
    let log = if lines == 0 { Value::Null } else { service_log(state, c, lines, masker).await };
    Ok(out(
        &json!({
            "listening": { "connected": live.connected, "since": live.since.map(local_time), "error": live.error },
            "messages": messages,
            "older": skipped,
            "nodesWithProblems": status,
            "log": log,
        }),
        Some(messages.len()),
    ))
}

/// The last lines of Node-RED's own log, if Skipper knows (or finds) its service.
async fn service_log(state: &AppState, c: &ConnectionConfig, lines: usize, masker: &Masker) -> Value {
    let r: Result<Value> = async {
        let (_, target) = state.ssh_target(&c.id).await?;
        let ssh = state.ssh.get(&target).await?;
        let service = match c.nodered.as_ref().and_then(|o| o.service.clone()) {
            Some(s) => Some(s),
            None if matches!(c.host.as_str(), "127.0.0.1" | "localhost" | "::1") => crate::nodered::detect(&ssh, c.port).await?,
            None => None,
        };
        let Some(s) = service else { return Ok(json!("servizio di Node-RED non noto: impostalo nella risorsa")) };
        if !s.name.chars().all(|ch| ch.is_ascii_alphanumeric() || "_.@-".contains(ch)) {
            bail!("nome del servizio non valido");
        }
        let cmd = if s.kind == "docker" { format!("docker logs --tail {lines} --timestamps {} 2>&1", s.name) } else { format!("journalctl -u {} -n {lines} --no-pager -o short-iso 2>&1", s.name) };
        let o = ssh.exec(&cmd).await?;
        let mut v = json!({ "service": format!("{} {}", s.kind, s.name), "lines": o.stdout.lines().map(|l| masker.text(l)).collect::<Vec<_>>() });
        masker.json(&mut v["lines"]);
        Ok(v)
    }
    .await;
    r.unwrap_or_else(|e| json!(format!("log non letto: {e:#}")))
}

/// Values the agent sent back exactly as it read them masked get their real value again; any
/// other ••• is refused by `merge`.
fn unmask(proposed: &mut Value, real: &Value, masker: &Masker) {
    match (proposed, real) {
        (Value::Object(p), Value::Object(r)) => {
            for (k, v) in p.iter_mut() {
                if let Some(rv) = r.get(k) {
                    let mut masked = json!({ k.clone(): rv.clone() });
                    masker.json(&mut masked);
                    if masked[k.as_str()] == *v && *v != *rv {
                        *v = rv.clone();
                    } else {
                        unmask(v, rv, masker);
                    }
                }
            }
        }
        (Value::Array(p), Value::Array(r)) => p.iter_mut().zip(r.iter()).for_each(|(p, r)| unmask(p, r, masker)),
        _ => {}
    }
}

fn diff_text(d: &nr::FlowDiff) -> String {
    let mut parts = vec![];
    if !d.added.is_empty() {
        parts.push(format!("+{} {}", d.added.len(), if d.added.len() == 1 { "nodo" } else { "nodi" }));
    }
    if !d.changed.is_empty() {
        parts.push(format!("{} {}", d.changed.len(), if d.changed.len() == 1 { "modificato" } else { "modificati" }));
    }
    if !d.removed.is_empty() {
        parts.push(format!("−{} {}", d.removed.len(), if d.removed.len() == 1 { "rimosso" } else { "rimossi" }));
    }
    let what = match (d.id.is_empty(), d.status.as_str()) {
        (true, _) => "Nodi di configurazione".to_string(),
        (false, "added") => format!("Nuovo flusso «{}»", d.label),
        (false, "removed") => format!("Flusso «{}» eliminato", d.label),
        _ => format!("Flusso «{}»", d.label),
    };
    format!("{what}: {}", parts.join(", "))
}

/// A change as `propose_nodered` would apply it: the flows now, after, what differs and what
/// the check says.
struct Prepared {
    before: nr::Flows,
    after: Vec<Value>,
    diff: Vec<nr::FlowDiff>,
    check: nr::Check,
    placed: usize,
}

async fn prepare(h: &nr::NodeRedHandle, masker: &Masker, args: &Value) -> Result<Prepared> {
    let mut nodes: Vec<Value> = args.get("nodes").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let remove: Vec<String> = args.get("remove").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
    if nodes.is_empty() && remove.is_empty() {
        bail!("nessuna modifica: indica «nodes» e/o «remove»");
    }
    let before = h.flows().await?;
    let real: HashMap<&str, &Value> = before.nodes.iter().map(|n| (n["id"].as_str().unwrap_or(""), n)).collect();
    for n in nodes.iter_mut() {
        if let Some(r) = n.get("id").and_then(|v| v.as_str()).and_then(|id| real.get(id)) {
            unmask(n, r, masker);
        }
    }
    let mut after = nr::merge(&before.nodes, &nodes, &remove)?;
    let placed = nr::place_new(&before.nodes, &mut after);
    let diff = nr::diff(&before.nodes, &after);
    let touched: std::collections::HashSet<String> = nodes.iter().filter_map(|n| n["id"].as_str().map(str::to_string)).collect();
    let types: std::collections::HashSet<String> = nodes.iter().filter_map(|n| n["type"].as_str().map(str::to_string)).collect();
    let cat = crate::nodered_help::catalog(h, &types).await?;
    let check = nr::check(&before.nodes, &after, &touched, &cat.known, &cat.info);
    Ok(Prepared { before, after, diff, check, placed })
}

/// `nodered_node_help`: the help and definition of a type (see `crate::nodered_help`).
async fn node_help(h: &nr::NodeRedHandle, masker: &Masker, args: &Value) -> Result<Output> {
    let ty = args.get("type").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «type»"))?;
    let f = h.flows().await?;
    let examples = |ty: &str| -> Vec<Value> {
        f.nodes.iter().filter(|n| n["type"].as_str() == Some(ty)).take(3).map(|n| json!({ "id": n["id"], "name": nr::node_label(n), "flow": n["z"] })).collect()
    };
    if let Some(sf) = ty.strip_prefix("subflow:") {
        let s = f.nodes.iter().find(|n| n["type"] == "subflow" && n["id"] == sf).ok_or_else(|| anyhow!("subflow «{sf}» inesistente: vedi `nodered_flows`"))?;
        let mut v = json!({
            "type": ty, "subflow": s["name"], "info": s["info"], "env": s["env"],
            "inputs": s["in"].as_array().map_or(0, |a| a.len()), "outputs": s["out"].as_array().map_or(0, |a| a.len()),
            "instances": examples(ty),
            "note": "Le istanze hanno type `subflow:<id>` e le proprietà in `env` ([{name, type, value}]) solo dove cambiano il default.",
        });
        masker.json(&mut v);
        return Ok(out(&v, None));
    }
    let wanted: std::collections::HashSet<String> = [ty.to_string()].into();
    let cat = crate::nodered_help::catalog(h, &wanted).await?;
    let Some(set) = cat.sets.get(ty) else {
        let similar = nr::similar_types(&cat.known, ty, 10);
        bail!("il tipo «{ty}» non è installato in questo Node-RED{}. I tipi installati sono in `nodered_nodes`; un modulo si installa con `propose_nodered_module`", if similar.is_empty() { String::new() } else { format!(" (simili: {})", similar.join(", ")) });
    };
    let html = h.node_html(&set.set).await?;
    let mut help = crate::nodered_help::help_text(&html, ty).unwrap_or_else(|| "(questo nodo non ha un aiuto)".into());
    if help.chars().count() > 12_000 {
        help = format!("{}…", help.chars().take(12_000).collect::<String>());
    }
    let info = cat.info.get(ty);
    // Config nodes that could go in each property pointing to one.
    let mut config = serde_json::Map::new();
    for p in info.into_iter().flat_map(|i| &i.props) {
        if let Some(ct) = &p.config_type {
            let list: Vec<Value> = f.nodes.iter().filter(|n| n["type"].as_str() == Some(ct.as_str())).map(|n| json!({ "id": n["id"], "name": nr::node_label(n) })).collect();
            config.insert(p.name.clone(), json!({ "type": ct, "existing": list }));
        }
    }
    let mut v = json!({
        "type": ty, "module": set.module, "version": set.version,
        "definition": info.map(|i| serde_json::to_value(i).unwrap_or(Value::Null)).unwrap_or_else(|| json!("definizione non leggibile dall'HTML del modulo: guarda i nodi esistenti di questo tipo")),
        "configNodes": config,
        "examples": examples(ty),
        "help": help,
    });
    masker.json(&mut v);
    Ok(out(&v, None))
}

pub async fn propose<H: Host>(host: &H, session: &Arc<AgentSession>, args: &Value) -> Result<Output> {
    let state = host.state();
    let c = resource(state, session, args).await?;
    if c.read_only {
        bail!("la risorsa «{}» è in sola lettura: Skipper non vi applica modifiche", c.name);
    }
    let reason = args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «reason»: spiega all'utente perché serve la modifica"))?;
    let open = state.get_open(&c.id).await?;
    let h = open.nodered()?;
    let masker = Masker::new(c.agent.as_ref());
    // The snapshot the user approves: deployed as it is, with this rev.
    let Prepared { before, after, diff, check, placed } = prepare(h, &masker, args).await?;
    if diff.is_empty() {
        return Ok(Output { text: "Nessuna differenza rispetto ai flussi attuali: niente da proporre.".into(), rows: None });
    }
    if !check.errors.is_empty() {
        bail!("proposta NON inviata, la modifica romperebbe Node-RED:\n- {}\nCorreggi e riprova (puoi verificare prima con `nodered_check`).", check.errors.join("\n- "));
    }
    let items: Vec<PreviewItem> = diff
        .iter()
        .map(|d| PreviewItem {
            text: diff_text(d),
            count: Some((d.added.len() + d.changed.len() + d.removed.len()) as u64),
            before: Some(serde_json::to_value(d).unwrap_or(Value::Null)),
            note: (!d.dangling.is_empty()).then(|| format!("Collegamenti a nodi inesistenti: {}", d.dangling.join(", "))),
        })
        .chain((!check.warnings.is_empty()).then(|| PreviewItem { text: "Avvisi del controllo".into(), count: None, before: None, note: Some(check.warnings.join("\n")) }))
        .collect();
    let proposal = Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: session.id.clone(),
        server_id: session.server_id.clone(),
        server_name: session.server_name.clone(),
        production: session.production,
        agent: session.agent.clone(),
        resource: c.name.clone(),
        resource_id: c.id.clone(),
        db_kind: Some(DbKind::NodeRed),
        kind: "nodered".into(),
        reason: reason.to_string(),
        schema: None,
        db: None,
        items,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let what = proposal.items.iter().filter(|i| i.before.is_some()).map(|i| i.text.as_str()).collect::<Vec<_>>().join("; ");
    let extra = format!(
        "{}{}",
        if placed > 0 { format!(" Skipper ha posizionato {placed} nodi nuovi senza x/y.") } else { String::new() },
        if check.warnings.is_empty() { String::new() } else { format!(" Avvisi del controllo:\n- {}", check.warnings.join("\n- ")) }
    );
    let free = free(&c, session);
    if free {
        told(host, &proposal, &what);
    } else {
        let decision = match propose::wait(host, &proposal).await {
            Err(text) => {
                if text.starts_with("Nessuna") {
                    propose::log(host, &proposal, "proposta senza risposta", &what, None).await;
                }
                return Ok(Output { text, rows: None });
            }
            Ok(d) => d,
        };
        if !decision.approve {
            let why = decision.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
            propose::log(host, &proposal, "modifica Node-RED rifiutata", &what, why).await;
            return Ok(Output { text: format!("L'utente ha RIFIUTATO la modifica: i flussi NON sono cambiati.{}", why.map(|r| format!(" Motivo: {r}")).unwrap_or_default()), rows: None });
        }
    }
    let by = super::log_actor(&session.agent);
    let saved = if free { crate::nodered::save_free_copy(&state.store, &c.id, &before.nodes, &before.rev, &by, reason).await } else { crate::nodered::save_copy(&state.store, &c.id, &before.nodes, &before.rev, &by, reason).await };
    let saved = match saved {
        Ok(id) => id,
        Err(e) => {
            let msg = format!("copia dei flussi non salvata, deploy non fatto: {e:#}");
            propose::failed(host, &proposal, &msg);
            bail!(msg);
        }
    };
    let r = h.deploy(&after, &before.rev).await;
    let error = r.as_ref().err().map(|e| format!("{e:#}"));
    propose::log(host, &proposal, if free { "modifica Node-RED (di prova, senza approvazione)" } else { "modifica Node-RED approvata" }, &what, error.as_deref()).await;
    match r {
        Ok(_) => {
            super::investigate::note_session(state, session, &format!("Node-RED «{}»: {what}", c.name)).await;
            Ok(Output { text: format!("{} (deploy dei soli flussi modificati): {what}. Skipper ha salvato una copia dei flussi precedenti.{extra}", if free { "Pubblicata senza approvazione (Node-RED di prova)" } else { "Approvata e pubblicata" }), rows: None })
        }
        Err(e) => {
            let _ = crate::nodered::drop_copy(&state.store, &c.id, &saved).await;
            propose::failed(host, &proposal, &format!("{e:#}"));
            if e.downcast_ref::<Conflict>().is_some() {
                return Ok(Output { text: format!("NON pubblicata: {e}. Rileggi i flussi con nodered_flow e riproponi."), rows: None });
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_masked_by_name_and_inside() {
        let masker = Masker::new(None);
        let mut v = json!({ "memory": { "dbPassword": { "msg": "hunter2", "format": "string[7]" }, "counter": { "msg": "3", "format": "number" }, "cfg": { "msg": "{\"token\":\"abc\",\"n\":1}", "format": "Object" } } });
        mask_context(&mut v, None, &masker);
        assert_ne!(v["memory"]["dbPassword"]["msg"], "hunter2");
        assert_eq!(v["memory"]["counter"]["msg"], "3");
        assert!(!v["memory"]["cfg"]["msg"].as_str().unwrap().contains("abc"));
        assert_eq!(v["memory"]["cfg"]["format"], "Object");
        let mut one = json!({ "msg": "hunter2", "format": "string[7]" });
        mask_context(&mut one, Some("password"), &masker);
        assert_ne!(one["msg"], "hunter2");
    }

    #[test]
    fn masked_values_sent_back_unchanged_get_the_real_ones() {
        let masker = Masker::new(None);
        let real = json!({ "id": "a", "type": "e-mail", "name": "Avvisi", "to": "mario.rossi@example.com", "password": "segreta", "props": [{ "email": "a@b.it" }] });
        let mut read = real.clone();
        masker.json(&mut read);
        assert!(read.to_string().contains(nr::MASK), "{read}");
        // The agent renames the node and sends back the rest as it read it.
        let mut proposed = read.clone();
        proposed["name"] = json!("Avvisi forni");
        unmask(&mut proposed, &real, &masker);
        assert!(!proposed.to_string().contains(nr::MASK), "{proposed}");
        assert_eq!((proposed["to"].as_str(), proposed["name"].as_str()), (Some("mario.rossi@example.com"), Some("Avvisi forni")));
        // A masked value changed by the agent stays masked: merge refuses it.
        let mut changed = read.clone();
        changed["to"] = json!(format!("{} e altri", read["to"].as_str().unwrap()));
        unmask(&mut changed, &real, &masker);
        assert!(nr::merge(std::slice::from_ref(&real), &[changed], &[]).is_err());
    }
}
