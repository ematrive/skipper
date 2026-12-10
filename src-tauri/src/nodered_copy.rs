//! Copy of a flow (tab) to another Node-RED, a «Node-RED di prova»: to try a production flow
//! (with the assistant, the flow tests) without touching it. The tab goes with the subflows it
//! uses (nested too) and the config nodes it references:
//! - a config node the target already has (same id, or same type and name) is reused, with its
//!   settings and credentials;
//! - the others are copied without credentials (`GET /flows` does not return them): passwords
//!   and tokens go in the target's editor.
//!
//! Copied again, the flow is updated by id (nodes no longer in the source are removed). The
//! types are checked on the target first: a missing module stops the copy and is named, with the
//! version the source has.
use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

use crate::drivers::nodered::{self as nr, NodeRedHandle};
use crate::error::CmdResult;
use crate::model::{ConnectionConfig, DbKind};
use crate::manager::AppState;
use crate::store::Store;

/// What goes to the target: `nodes` to add or replace by id, `remove` (nodes of the copied
/// containers the source no longer has).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub flow: String,
    pub label: String,
    pub nodes: Vec<Value>,
    pub remove: Vec<String>,
    /// The flow was already there (copied before): updated.
    pub replaced: bool,
    pub subflows: Vec<String>,
    /// Config nodes of the target used in place of the source's.
    pub reused: Vec<String>,
    /// Config nodes copied, without credentials.
    pub copied: Vec<String>,
}

fn id_of(n: &Value) -> &str {
    n.get("id").and_then(|v| v.as_str()).unwrap_or("")
}

fn type_of(n: &Value) -> &str {
    n.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

fn z_of(n: &Value) -> Option<&str> {
    n.get("z").and_then(|v| v.as_str()).filter(|z| !z.is_empty())
}

/// Name or label, else the id (`nr::node_label` adds the type).
fn title(n: &Value) -> String {
    name_of(n).or_else(|| n.get("label").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())).unwrap_or(id_of(n)).to_string()
}

fn name_of(n: &Value) -> Option<&str> {
    n.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

/// Global config nodes: no container, not a tab or subflow.
fn is_global_config(n: &Value) -> bool {
    z_of(n).is_none() && !matches!(type_of(n), "tab" | "subflow")
}

/// The ids a node points to with its top-level properties (config nodes are referenced so),
/// and with the `env` of a subflow instance (a property of type config node: `value`).
fn refs(n: &Value) -> impl Iterator<Item = &str> {
    n.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "id" | "z" | "type" | "wires")).flat_map(|(k, v)| match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) if k == "env" => a.iter().filter_map(|x| x.get("value").and_then(|v| v.as_str())).collect(),
        Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect(),
        _ => vec![],
    })
}

/// Every string equal to an old id becomes the new one (references only: the remapped nodes are
/// not copied).
fn remap(v: &mut Value, map: &HashMap<String, String>) {
    match v {
        Value::String(s) => {
            if let Some(n) = map.get(s.as_str()) {
                *s = n.clone();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| remap(x, map)),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| k.as_str() != "id").for_each(|(_, x)| remap(x, map)),
        _ => {}
    }
}

/// The copy of the tab `flow` (id or label) of `src` into `dst`.
pub fn plan(src: &[Value], flow: &str, dst: &[Value]) -> Result<Plan> {
    let tab = src
        .iter()
        .filter(|n| type_of(n) == "tab")
        .find(|n| id_of(n) == flow)
        .or_else(|| src.iter().filter(|n| type_of(n) == "tab").find(|n| n.get("label").and_then(|v| v.as_str()).is_some_and(|l| l.trim().eq_ignore_ascii_case(flow.trim()))))
        .ok_or_else(|| anyhow!("flusso «{flow}» inesistente nella sorgente: usa l'id o il nome di un tab"))?;
    let by_id: HashMap<&str, &Value> = src.iter().map(|n| (id_of(n), n)).collect();

    // Containers: the tab and the subflows its nodes use, nested ones too.
    let mut containers: Vec<&str> = vec![id_of(tab)];
    let mut i = 0;
    while i < containers.len() {
        let c = containers[i];
        for n in src.iter().filter(|n| z_of(n) == Some(c)) {
            if let Some(sf) = type_of(n).strip_prefix("subflow:")
                && !containers.contains(&sf)
            {
                if !by_id.get(sf).is_some_and(|s| type_of(s) == "subflow") {
                    bail!("il nodo «{}» usa il subflow {sf}, che nella sorgente non c'è", nr::node_label(n));
                }
                containers.push(sf);
            }
        }
        i += 1;
    }
    let mut out: Vec<Value> = Vec::new();
    for c in &containers {
        out.push((*by_id.get(c).unwrap()).clone());
        out.extend(src.iter().filter(|n| z_of(n) == Some(*c)).cloned());
    }

    // Global config nodes referenced, and those a copied one references (a broker's TLS
    // config): one the target has is reused as it is, its own references included.
    let dst_by_id: HashMap<&str, &Value> = dst.iter().map(|n| (id_of(n), n)).collect();
    let mut plan = Plan { flow: id_of(tab).to_string(), label: title(tab), replaced: dst_by_id.contains_key(id_of(tab)), ..Default::default() };
    plan.subflows = containers[1..].iter().map(|c| title(by_id[c])).collect();
    let mut map: HashMap<String, String> = HashMap::new();
    let mut seen = HashSet::new();
    let mut queue: Vec<String> = out.iter().flat_map(|n| refs(n).map(str::to_string).collect::<Vec<_>>()).collect();
    queue.reverse();
    let mut configs: Vec<Value> = Vec::new();
    while let Some(r) = queue.pop() {
        let Some(c) = by_id.get(r.as_str()).filter(|c| is_global_config(c)) else { continue };
        if !seen.insert(r.clone()) {
            continue;
        }
        let label = format!("{} «{}»", type_of(c), title(c));
        if let Some(d) = dst_by_id.get(id_of(c)) {
            if type_of(d) != type_of(c) || !is_global_config(d) {
                bail!("l'id {} del nodo di configurazione {label} nella destinazione è di un altro nodo ({})", id_of(c), type_of(d));
            }
            plan.reused.push(label);
        } else if let Some(d) = name_of(c).and_then(|name| dst.iter().find(|d| is_global_config(d) && type_of(d) == type_of(c) && name_of(d) == Some(name))) {
            map.insert(id_of(c).to_string(), id_of(d).to_string());
            plan.reused.push(label);
        } else {
            queue.extend(refs(c).map(str::to_string));
            plan.copied.push(label);
            configs.push((*c).clone());
        }
    }
    out.extend(configs);

    // The copied containers' ids must be theirs in the target too.
    let mine: HashSet<&str> = containers.iter().copied().collect();
    for n in &out {
        if let Some(d) = dst_by_id.get(id_of(n)) {
            let same_place = match (z_of(n), z_of(d)) {
                (Some(a), Some(b)) => a == b,
                (None, None) => type_of(n) == type_of(d),
                _ => false,
            };
            if !same_place && !is_global_config(n) {
                bail!("nella destinazione l'id {} è già di un altro nodo («{}», {}): la copia lo sovrascriverebbe", id_of(n), nr::node_label(d), type_of(d));
            }
        }
    }
    let copied: HashSet<&str> = out.iter().map(id_of).collect();
    plan.remove = dst.iter().filter(|d| z_of(d).is_some_and(|z| mine.contains(z)) && !copied.contains(id_of(d))).map(|d| id_of(d).to_string()).collect();

    for n in out.iter_mut() {
        remap(n, &map);
        if let Some(o) = n.as_object_mut() {
            o.remove("credentials");
        }
    }
    plan.nodes = out;
    Ok(plan)
}

/// A copy ready to deploy on the target.
pub struct Prepared {
    pub plan: Plan,
    pub before: nr::Flows,
    pub after: Vec<Value>,
    pub warnings: Vec<String>,
}

/// Plans the copy and checks it on the target; a type the target lacks stops it, with the
/// module (and version) that has it in the source.
pub async fn prepare(src: &NodeRedHandle, flow: &str, dst: &NodeRedHandle) -> Result<Prepared> {
    let from = src.flows().await?;
    let before = dst.flows().await?;
    let plan = plan(&crate::nodered_test::without_tests(&from.nodes), flow, &crate::nodered_test::without_tests(&before.nodes))?;
    let after = nr::merge(&before.nodes, &plan.nodes, &plan.remove)?;
    let touched: HashSet<String> = plan.nodes.iter().map(|n| id_of(n).to_string()).collect();
    let types: HashSet<String> = plan.nodes.iter().map(|n| type_of(n).to_string()).filter(|t| !t.starts_with("subflow:")).collect();
    let cat = crate::nodered_help::catalog(dst, &types).await?;
    let missing: Vec<&String> = types.iter().filter(|t| !cat.known.contains(*t) && !matches!(t.as_str(), "tab" | "subflow" | "group" | "junction")).collect();
    if !missing.is_empty() {
        let source = crate::nodered_help::catalog(src, &HashSet::new()).await?;
        let mut modules: Vec<String> = missing.iter().map(|t| source.sets.get(*t).map_or_else(|| format!("tipo «{t}» (modulo sconosciuto)"), |s| format!("{} {} (tipo «{t}»)", s.module, s.version))).collect();
        modules.sort();
        modules.dedup();
        bail!("la destinazione non ha questi moduli, installali prima (propose_nodered_module o Moduli nell'editor):\n- {}", modules.join("\n- "));
    }
    let check = nr::check(&before.nodes, &after, &touched, &cat.known, &cat.info);
    if !check.errors.is_empty() {
        bail!("copia non fatta, romperebbe il Node-RED di destinazione:\n- {}", check.errors.join("\n- "));
    }
    Ok(Prepared { plan, before, after, warnings: check.warnings })
}

/// Copies are allowed only to a «Node-RED di prova» outside production.
pub async fn check_target(store: &Store, dst: &ConnectionConfig) -> Result<()> {
    if dst.kind != DbKind::NodeRed {
        bail!("«{}» non è Node-RED", dst.name);
    }
    let server_production = match dst.server_id.as_str() {
        "" => false,
        id => store.get_server(id).await.map(|s| s.production).unwrap_or(true),
    };
    if !dst.nodered.as_ref().is_some_and(|o| o.sandbox) || dst.production || server_production {
        bail!("«{}» non è un Node-RED di prova: un flusso si copia solo su una risorsa Node-RED con «Node-RED di prova» attivo, fuori dalla produzione", dst.name);
    }
    if dst.read_only {
        bail!("la risorsa «{}» è in sola lettura", dst.name);
    }
    Ok(())
}

/// What a copy did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    #[serde(flatten)]
    pub plan: Plan,
    pub warnings: Vec<String>,
}

impl Done {
    pub fn text(&self, to: &str) -> String {
        let mut s = format!("Flusso «{}» {} su «{to}» ({} nodi", self.plan.label, if self.plan.replaced { "aggiornato" } else { "copiato" }, self.plan.nodes.len());
        if !self.plan.remove.is_empty() {
            s += &format!(", {} tolti", self.plan.remove.len());
        }
        s += ").";
        if !self.plan.subflows.is_empty() {
            s += &format!(" Subflow: {}.", self.plan.subflows.join(", "));
        }
        if !self.plan.reused.is_empty() {
            s += &format!(" Configurazioni già presenti, riusate: {}.", self.plan.reused.join(", "));
        }
        if !self.plan.copied.is_empty() {
            s += &format!(" Configurazioni copiate SENZA credenziali (password e token vanno inseriti nell'editor di «{to}»): {}.", self.plan.copied.join(", "));
        }
        if !self.warnings.is_empty() {
            s += &format!("\nAvvisi:\n- {}", self.warnings.join("\n- "));
        }
        s
    }
}

/// Copies `flow` of `src` to the test Node-RED `dst`: a copy of the target's flows first (as for
/// a deploy of an agent there), then the deploy (only the changed flows restart).
/// `free`: an agent's copy without approval (kept among the 10 automatic copies of the target).
#[allow(clippy::too_many_arguments)]
pub async fn copy(store: &Store, src: &NodeRedHandle, flow: &str, dst_c: &ConnectionConfig, dst: &NodeRedHandle, by: &str, from: &str, free: bool) -> Result<Done> {
    check_target(store, dst_c).await?;
    let p = prepare(src, flow, dst).await?;
    let reason = format!("copia del flusso «{}» da {from}", p.plan.label);
    let saved = if free { crate::nodered::save_free_copy(store, &dst_c.id, &p.before.nodes, &p.before.rev, by, &reason).await? } else { crate::nodered::save_copy(store, &dst_c.id, &p.before.nodes, &p.before.rev, by, &reason).await? };
    if let Err(e) = dst.deploy(&p.after, &p.before.rev).await {
        let _ = crate::nodered::drop_copy(store, &dst_c.id, &saved).await;
        return Err(e);
    }
    Ok(Done { plan: p.plan, warnings: p.warnings })
}

/// The Node-RED resources a flow can be copied to (test ones, outside production), with the
/// server's name.
pub async fn targets(store: &Store, except: &str) -> Result<Vec<Target>> {
    let servers: HashMap<String, (String, bool)> = store.list_servers().await?.into_iter().map(|s| (s.id, (s.name, s.production))).collect();
    let mut out: Vec<Target> = store
        .list_raw()
        .await?
        .into_iter()
        .filter(|c| c.id != except && c.kind == DbKind::NodeRed && c.nodered.as_ref().is_some_and(|o| o.sandbox) && !c.production && !c.read_only)
        .filter(|c| !servers.get(&c.server_id).is_some_and(|(_, p)| *p))
        .map(|c| Target { server: servers.get(&c.server_id).map(|(n, _)| n.clone()).unwrap_or_default(), id: c.id, name: c.name })
        .collect();
    out.sort_by_key(|t| (t.server.to_lowercase(), t.name.to_lowercase()));
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    pub name: String,
    pub server: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyOptions {
    /// The tabs of the source.
    pub flows: Vec<FlowRef>,
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowRef {
    pub id: String,
    pub label: String,
}

#[tauri::command]
pub async fn nodered_copy_options(state: State<'_, AppState>, id: String) -> CmdResult<CopyOptions> {
    let open = state.get_open(&id).await?;
    let f = open.nodered()?.flows().await?;
    let flows = crate::nodered_test::without_tests(&f.nodes).iter().filter(|n| type_of(n) == "tab").map(|n| FlowRef { id: id_of(n).to_string(), label: title(n) }).collect();
    Ok(CopyOptions { flows, targets: targets(&state.store, &id).await? })
}

#[tauri::command]
pub async fn nodered_copy_flow(state: State<'_, AppState>, id: String, flow: String, target: String) -> CmdResult<String> {
    let src_c = state.store.get(&id).await?;
    let dst_c = state.store.get(&target).await?;
    check_target(&state.store, &dst_c).await?;
    let src = state.get_open(&id).await?;
    let dst = state.get_open(&target).await?;
    let from = format!("«{}»", src_c.name);
    let done = copy(&state.store, src.nodered()?, &flow, &dst_c, dst.nodered()?, "Skipper", &from, false).await?;
    Ok(done.text(&dst_c.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn src() -> Vec<Value> {
        vec![
            json!({ "id": "t1", "type": "tab", "label": "Forni" }),
            json!({ "id": "n1", "type": "mqtt in", "z": "t1", "topic": "f/#", "broker": "b1", "x": 100, "y": 50, "wires": [["n2"]] }),
            json!({ "id": "n2", "type": "subflow:s1", "z": "t1", "x": 300, "y": 50, "wires": [], "env": [{ "name": "DB", "type": "conf-type", "value": "db1" }] }),
            json!({ "id": "db1", "type": "MySQLdatabase", "name": "Ricette" }),
            json!({ "id": "s1", "type": "subflow", "name": "Filtro", "in": [], "out": [] }),
            json!({ "id": "s1n", "type": "subflow:s2", "z": "s1", "x": 10, "y": 10, "wires": [] }),
            json!({ "id": "s2", "type": "subflow", "name": "Interno", "in": [], "out": [] }),
            json!({ "id": "s2n", "type": "function", "z": "s2", "func": "return msg;", "x": 10, "y": 10, "wires": [] }),
            json!({ "id": "b1", "type": "mqtt-broker", "name": "Impianto", "broker": "10.0.0.5", "tls": "tls1" }),
            json!({ "id": "tls1", "type": "tls-config", "name": "Certificati" }),
            json!({ "id": "b2", "type": "mqtt-broker", "name": "Non usato" }),
            json!({ "id": "t2", "type": "tab", "label": "Altro" }),
            json!({ "id": "o1", "type": "debug", "z": "t2", "x": 1, "y": 1, "wires": [] }),
        ]
    }

    #[test]
    fn copies_tab_subflows_and_used_configs() {
        let p = plan(&src(), "Forni", &[]).unwrap();
        let ids: HashSet<&str> = p.nodes.iter().map(id_of).collect();
        assert_eq!(ids, ["t1", "n1", "n2", "s1", "s1n", "s2", "s2n", "b1", "tls1", "db1"].into());
        assert_eq!(p.subflows, vec!["Filtro", "Interno"]);
        assert_eq!(p.copied.len(), 3, "{:?}", p.copied);
        assert!(p.reused.is_empty() && p.remove.is_empty() && !p.replaced);
    }

    #[test]
    fn reuses_target_config_by_name_and_remaps() {
        let dst = vec![json!({ "id": "bX", "type": "mqtt-broker", "name": "Impianto", "broker": "localhost" })];
        let p = plan(&src(), "t1", &dst).unwrap();
        let n1 = p.nodes.iter().find(|n| id_of(n) == "n1").unwrap();
        assert_eq!(n1["broker"], "bX");
        assert!(!p.nodes.iter().any(|n| id_of(n) == "b1" || id_of(n) == "tls1"), "the broker is reused, so its TLS is not needed… but it was queued: {:?}", p.nodes.iter().map(id_of).collect::<Vec<_>>());
        assert_eq!(p.reused, vec!["mqtt-broker «Impianto»"]);
    }

    #[test]
    fn copied_again_updates_and_removes_stale_nodes() {
        let mut dst = plan(&src(), "t1", &[]).unwrap().nodes;
        dst.push(json!({ "id": "old", "type": "debug", "z": "t1", "x": 1, "y": 1, "wires": [] }));
        let p = plan(&src(), "t1", &dst).unwrap();
        assert!(p.replaced);
        assert_eq!(p.remove, vec!["old"]);
        assert_eq!(p.reused, vec!["mqtt-broker «Impianto»", "MySQLdatabase «Ricette»"], "the configs copied the first time are there now (the broker with its TLS)");
        assert!(p.copied.is_empty());
    }

    #[test]
    fn refuses_an_id_used_by_another_node_and_unknown_flows() {
        let dst = vec![json!({ "id": "t9", "type": "tab", "label": "X" }), json!({ "id": "n1", "type": "debug", "z": "t9", "x": 1, "y": 1, "wires": [] })];
        let e = plan(&src(), "t1", &dst).unwrap_err().to_string();
        assert!(e.contains("n1"), "{e}");
        assert!(plan(&src(), "Nessuno", &[]).is_err());
    }

    #[test]
    fn credentials_never_copied() {
        let mut s = src();
        s.iter_mut().find(|n| n["id"] == "b1").unwrap()["credentials"] = json!({ "password": "x" });
        let p = plan(&s, "t1", &[]).unwrap();
        assert!(!p.nodes.iter().any(|n| n.get("credentials").is_some()));
    }
}
