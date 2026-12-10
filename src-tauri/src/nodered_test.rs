//! Tests of Node-RED flows: suites of cases (a message sent into a node, the messages expected
//! out of others), saved per resource in Skipper and run on the Node-RED itself.
//!
//! A run never touches the flow under test: it copies its nodes, with new ids, into a temporary
//! tab (`POST /flow`, the other flows do not restart) marked `info = TEST_INFO`. In the copy:
//! - nodes that receive from outside (`mqtt in`, `http in`…) are disabled and injects lose
//!   their timers;
//! - nodes that write outside (`mqtt out`, `http request`, `e-mail`…) become stubs that let the
//!   message through;
//! - links to other flows are cut;
//! - debug nodes named `CAPTURE…` are wired where messages are expected.
//!
//! Messages come back through `/comms` (`drivers::nodered_live`, kept apart and whole). The tab
//! goes away at the end (`DELETE /flow/:id`), whatever happened; leftovers of an interrupted
//! run are removed by the next one. Isolation is a list of known types: subflow instances and
//! unknown contrib nodes are run as they are and reported as «not isolated».
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::drivers::nodered::{self, NodeRedHandle};
use crate::drivers::nodered_live::CAPTURE;
use crate::store::Store;

/// `info` of the temporary tabs.
pub const TEST_INFO: &str = "skipper-test";
const DEFAULT_TIMEOUT: u64 = 5_000;
const MAX_TIMEOUT: u64 = 60_000;
/// After the expected messages came: how long to wait for more (counts, `none`).
const GRACE: Duration = Duration::from_millis(400);

/// Nodes that receive from outside: disabled in the copy.
const FROM_OUTSIDE: &[&str] = &["mqtt in", "http in", "tcp in", "udp in", "websocket in", "watch", "serial in", "redis-in", "modbus-read", "modbus-getter", "influxdb in", "OpcUa-Client", "OpcUa-Event"];
/// Nodes that write outside: stubs letting the message through.
const TO_OUTSIDE: &[&str] = &[
    "mqtt out", "http request", "http response", "e-mail", "tcp out", "tcp request", "udp out", "websocket out", "exec", "file", "serial out", "serial request", "influxdb out", "influxdb batch", "redis-out", "redis-command", "modbus-write", "modbus-flex-write", "FINS Write",
];
/// Nodes that only work on the message.
const PURE: &[&str] = &[
    "inject", "debug", "function", "change", "switch", "range", "template", "delay", "trigger", "split", "join", "sort", "batch", "csv", "html", "json", "xml", "yaml", "link in", "link out", "link call", "catch", "status", "complete", "comment", "junction", "rbe", "filter", "random", "moment", "humanizer", "buffer-parser", "buffer-maker",
];

fn key(resource_id: &str) -> String {
    format!("nodered_tests:{resource_id}")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Suite {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// The tab under test (id; a label is accepted when saving).
    pub flow: String,
    #[serde(default)]
    pub description: String,
    pub cases: Vec<Case>,
    /// Ids of more nodes to replace with a stub (e.g. a contrib node writing to a PLC).
    #[serde(default)]
    pub stubs: Vec<String>,
    /// Ids of nodes to keep as they are even if they write outside.
    #[serde(default)]
    pub keep: Vec<String>,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<RunResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    pub name: String,
    pub input: Input,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Context>,
    pub expect: Vec<Expect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    /// The node the message goes into (or an inject node, pressed).
    pub node: String,
    /// The message's properties (`payload`, `topic`…); empty: an inject sends its own.
    #[serde(default)]
    pub msg: Map<String, Value>,
}

/// Context set before the message (the copy has its own flow context; global is shared).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    #[serde(default)]
    pub flow: Map<String, Value>,
    #[serde(default)]
    pub global: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Expect {
    pub node: String,
    /// The output port; default: 0, or what the node receives when it has no outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<usize>,
    /// What the node receives instead of what it sends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub input: bool,
    /// Exactly this many messages (default: at least one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// No message at all.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub none: bool,
    /// Pattern one of the messages must match (see `matches`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msg: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub at: String,
    pub by: String,
    pub passed: usize,
    pub failed: usize,
    pub ms: u64,
    pub cases: Vec<CaseResult>,
    /// Nodes stubbed, disabled, not isolated, links cut, shared global context…
    pub notes: Vec<String>,
    /// The run could not happen (the cases did not run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CaseResult {
    pub name: String,
    pub ok: bool,
    pub problems: Vec<String>,
    /// Per expectation: the messages that came (at most 5).
    pub received: Vec<Received>,
    /// Errors and warnings of the nodes of the copy while the case ran.
    pub errors: Vec<String>,
    pub ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Received {
    pub node: String,
    pub what: String,
    pub count: usize,
    pub msgs: Vec<Value>,
}

// -------------------------------------------------------------------------------- matching

fn show(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 120 { format!("{}…", s.chars().take(120).collect::<String>()) } else { s }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn is_operator(o: &Map<String, Value>) -> bool {
    !o.is_empty() && o.keys().all(|k| k.starts_with('$'))
}

/// Whether `value` matches `pattern`: objects as a subset of keys, arrays element by element
/// (same length), other values equal (numbers as numbers). An object whose keys all start with
/// `$` is an operator: `$type`, `$regex`, `$gt`/`$gte`/`$lt`/`$lte`, `$approx: [v, tolerance]`,
/// `$contains` (substring, or an element matching), `$len`, `$any`, `$absent` (the key is not
/// there). Err: where and why it does not match.
pub fn matches(pattern: &Value, value: Option<&Value>, path: &str) -> std::result::Result<(), String> {
    if let Value::Object(p) = pattern
        && is_operator(p)
    {
        if p.get("$absent") == Some(&Value::Bool(true)) {
            return match value {
                None => Ok(()),
                Some(v) => Err(format!("{path}: doveva mancare, vale {}", show(v))),
            };
        }
        let Some(v) = value else { return Err(format!("{path}: manca")) };
        for (op, arg) in p {
            let num = |a: &Value| a.as_f64().ok_or_else(|| format!("{path}: {op} vuole un numero"));
            let vn = || v.as_f64().ok_or_else(|| format!("{path}: atteso un numero, arrivato {}", show(v)));
            match op.as_str() {
                "$any" => {}
                "$type" => {
                    if arg.as_str() != Some(type_name(v)) {
                        return Err(format!("{path}: atteso tipo {}, arrivato {} ({})", arg.as_str().unwrap_or("?"), type_name(v), show(v)));
                    }
                }
                "$regex" => {
                    let re = regex::Regex::new(arg.as_str().unwrap_or("")).map_err(|e| format!("{path}: $regex non valida: {e}"))?;
                    let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                    if !re.is_match(&s) {
                        return Err(format!("{path}: {} non corrisponde a /{}/", show(v), arg.as_str().unwrap_or("")));
                    }
                }
                "$gt" | "$gte" | "$lt" | "$lte" => {
                    let (x, a) = (vn()?, num(arg)?);
                    let ok = match op.as_str() {
                        "$gt" => x > a,
                        "$gte" => x >= a,
                        "$lt" => x < a,
                        _ => x <= a,
                    };
                    if !ok {
                        return Err(format!("{path}: {x} non è {} {a}", &op[1..]));
                    }
                }
                "$approx" => {
                    let (t, tol) = match arg.as_array().map(|a| a.as_slice()) {
                        Some([t, tol]) => (num(t)?, num(tol)?),
                        _ => return Err(format!("{path}: $approx vuole [valore, tolleranza]")),
                    };
                    let x = vn()?;
                    if (x - t).abs() > tol {
                        return Err(format!("{path}: {x} non è {t} ± {tol}"));
                    }
                }
                "$len" => {
                    let n = match v {
                        Value::String(s) => s.chars().count(),
                        Value::Array(a) => a.len(),
                        Value::Object(o) => o.len(),
                        _ => return Err(format!("{path}: $len su un {}", type_name(v))),
                    };
                    if Some(n as u64) != arg.as_u64() {
                        return Err(format!("{path}: lunghezza {n}, attesa {arg}"));
                    }
                }
                "$contains" => {
                    let ok = match (v, arg) {
                        (Value::String(s), Value::String(a)) => s.contains(a.as_str()),
                        (Value::Array(items), a) => items.iter().any(|i| matches(a, Some(i), path).is_ok()),
                        _ => false,
                    };
                    if !ok {
                        return Err(format!("{path}: {} non contiene {}", show(v), show(arg)));
                    }
                }
                _ => return Err(format!("{path}: operatore sconosciuto {op}")),
            }
        }
        return Ok(());
    }
    let Some(v) = value else { return Err(format!("{path}: manca (atteso {})", show(pattern))) };
    match (pattern, v) {
        (Value::Object(p), Value::Object(o)) => {
            for (k, pv) in p {
                matches(pv, o.get(k), &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        (Value::Array(p), Value::Array(a)) => {
            if p.len() != a.len() {
                return Err(format!("{path}: {} elementi, attesi {}", a.len(), p.len()));
            }
            for (i, (pv, av)) in p.iter().zip(a).enumerate() {
                matches(pv, Some(av), &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => Ok(()),
        (p, v) if p == v => Ok(()),
        (p, v) => Err(format!("{path}: atteso {}, arrivato {}", show(p), show(v))),
    }
}

// ------------------------------------------------------------------------------- the copy

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

fn sid(n: &Value) -> &str {
    n.get("id").and_then(|v| v.as_str()).unwrap_or("")
}

fn stype(n: &Value) -> &str {
    n.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

pub fn is_test_tab(n: &Value) -> bool {
    stype(n) == "tab" && n.get("info").and_then(|v| v.as_str()) == Some(TEST_INFO)
}

/// The flows without the temporary tabs of the tests (what the copies and `nodered_last` keep).
pub fn without_tests(nodes: &[Value]) -> Vec<Value> {
    let tabs: HashSet<&str> = nodes.iter().filter(|n| is_test_tab(n)).map(sid).collect();
    if tabs.is_empty() {
        return nodes.to_vec();
    }
    nodes.iter().filter(|n| !tabs.contains(sid(n)) && n.get("z").and_then(|z| z.as_str()).is_none_or(|z| !tabs.contains(z))).cloned().collect()
}

/// Where messages are caught.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// The capture node (in the copy).
    pub capture: String,
    /// The node of the flow (original id).
    pub node: String,
    /// Output port, or None for what the node receives.
    pub port: Option<usize>,
}

impl Point {
    fn what(&self, label: &str) -> String {
        match self.port {
            Some(p) => format!("uscita {} di {label}", p + 1),
            None => format!("ingresso di {label}"),
        }
    }
}

#[derive(Debug, Default)]
pub struct Built {
    /// The nodes of the temporary tab (no `z`: `POST /flow` sets it).
    pub nodes: Vec<Value>,
    /// Per case, the inject node to press.
    pub triggers: Vec<String>,
    pub points: Vec<Point>,
    /// Per case, per expectation: index in `points`.
    pub wanted: Vec<Vec<usize>>,
    pub notes: Vec<String>,
}

fn label(n: &Value) -> String {
    format!("{} [{}]", nodered::node_label(n), sid(n))
}

fn wires_mut(n: &mut Value) -> &mut Vec<Value> {
    if !n.get("wires").is_some_and(|w| w.is_array()) {
        n["wires"] = json!([]);
    }
    n["wires"].as_array_mut().unwrap()
}

/// The temporary tab for `suite`, from the flows as they are now.
pub fn build(flows: &[Value], suite: &Suite) -> Result<Built> {
    let tab = flows
        .iter()
        .find(|n| stype(n) == "tab" && (sid(n) == suite.flow || n.get("label").and_then(|l| l.as_str()) == Some(suite.flow.as_str())))
        .ok_or_else(|| anyhow!("il flusso «{}» non c'è più: la suite va aggiornata", suite.flow))?;
    let tab_id = sid(tab);
    let src: Vec<&Value> = flows.iter().filter(|n| n.get("z").and_then(|z| z.as_str()) == Some(tab_id) && stype(n) != "group").collect();
    let by_old: HashMap<&str, &Value> = src.iter().map(|n| (sid(n), *n)).collect();
    if suite.cases.is_empty() {
        bail!("la suite non ha casi");
    }
    for c in &suite.cases {
        if !by_old.contains_key(c.input.node.as_str()) {
            bail!("caso «{}»: il nodo d'ingresso «{}» non è nel flusso", c.name, c.input.node);
        }
        if c.expect.is_empty() {
            bail!("caso «{}»: nessuna attesa", c.name);
        }
        for e in &c.expect {
            if !by_old.contains_key(e.node.as_str()) {
                bail!("caso «{}»: il nodo «{}» non è nel flusso", c.name, e.node);
            }
        }
    }
    let map: HashMap<String, String> = src.iter().map(|n| (sid(n).to_string(), new_id())).collect();
    let stubs: HashSet<&str> = suite.stubs.iter().map(String::as_str).collect();
    let keep: HashSet<&str> = suite.keep.iter().map(String::as_str).collect();
    let (mut stubbed, mut disabled, mut loose, mut cut) = (vec![], vec![], vec![], vec![]);
    let mut out: Vec<Value> = vec![];
    let remap_list = |v: &Value, cut: &mut Vec<String>, who: &str| -> Value {
        Value::Array(
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| {
                    let id = x.as_str()?;
                    match map.get(id) {
                        Some(n) => Some(json!(n)),
                        None => {
                            cut.push(format!("{who} → {id}"));
                            None
                        }
                    }
                })
                .collect(),
        )
    };
    for n in &src {
        let old = sid(n);
        let ty = stype(n);
        let mut c = (*n).clone();
        let o = c.as_object_mut().unwrap();
        o.insert("id".into(), json!(map[old]));
        o.remove("z");
        o.remove("g");
        if let Some(w) = o.get("wires").cloned() {
            let w: Vec<Value> = w.as_array().into_iter().flatten().map(|port| remap_list(port, &mut vec![], "")).collect();
            o.insert("wires".into(), Value::Array(w));
        }
        for k in ["links", "scope"] {
            if let Some(v) = o.get(k).filter(|v| v.is_array()).cloned() {
                o.insert(k.into(), remap_list(&v, &mut cut, &label(n)));
            }
        }
        let keep_it = keep.contains(old);
        if !keep_it && (stubs.contains(old) || TO_OUTSIDE.contains(&ty)) {
            let outputs = o.get("wires").and_then(|w| w.as_array()).map_or(0, |w| w.len());
            let stub = json!({
                "id": map[old], "type": "function", "name": format!("stub: {}", nodered::node_label(n)),
                "func": "return msg;", "outputs": outputs, "wires": o.get("wires").cloned().unwrap_or(json!([])),
                "x": o.get("x").cloned().unwrap_or(json!(0)), "y": o.get("y").cloned().unwrap_or(json!(0)),
            });
            stubbed.push(label(n));
            out.push(stub);
            continue;
        }
        if !keep_it && FROM_OUTSIDE.contains(&ty) {
            o.insert("d".into(), json!(true));
            disabled.push(label(n));
        } else if ty == "inject" {
            o.insert("once".into(), json!(false));
            o.insert("repeat".into(), json!(""));
            o.insert("crontab".into(), json!(""));
        } else if !keep_it && !PURE.contains(&ty) && o.get("d") != Some(&Value::Bool(true)) {
            loose.push(label(n));
        }
        out.push(c);
    }
    let max_y = out.iter().filter_map(|n| n.get("y").and_then(|y| y.as_f64())).fold(0.0, f64::max);
    let mut built = Built::default();
    let mut extra: Vec<Value> = vec![];
    // Triggers (and context setters), one per case.
    for (i, c) in suite.cases.iter().enumerate() {
        let target = &map[&c.input.node];
        let is_inject = stype(by_old[c.input.node.as_str()]) == "inject";
        if is_inject && c.context.is_none() {
            built.triggers.push(target.clone());
            continue;
        }
        if is_inject {
            bail!("caso «{}»: il contesto si imposta solo con un ingresso che non è un inject", c.name);
        }
        let y = max_y + 80.0 + i as f64 * 60.0;
        let mut first = target.clone();
        if let Some(ctx) = &c.context {
            let id = new_id();
            let data = json!({ "flow": ctx.flow, "global": ctx.global });
            extra.push(json!({
                "id": id, "type": "function", "name": format!("__skipper_ctx:{i}"), "outputs": 1, "x": 340, "y": y,
                "func": format!("const d = {data};\nfor (const [k, v] of Object.entries(d.flow)) flow.set(k, v);\nfor (const [k, v] of Object.entries(d.global)) global.set(k, v);\nreturn msg;"),
                "wires": [[target]],
            }));
            first = id;
        }
        let id = new_id();
        extra.push(json!({ "id": id, "type": "inject", "name": format!("__skipper_in:{i}"), "props": [{ "p": "payload" }], "payload": "", "payloadType": "date", "x": 120, "y": y, "wires": [[first]] }));
        built.triggers.push(id);
    }
    // Capture nodes.
    let mut nodes = out;
    nodes.extend(extra);
    let pos_all: HashMap<String, usize> = nodes.iter().enumerate().map(|(i, n)| (sid(n).to_string(), i)).collect();
    for c in &suite.cases {
        let mut idx = vec![];
        for e in &c.expect {
            let copy = &nodes[pos_all[&map[&e.node]]];
            let outputs = copy.get("wires").and_then(|w| w.as_array()).map_or(0, |w| w.len());
            let port = if e.input {
                None
            } else {
                match e.port {
                    Some(p) if p >= outputs => bail!("caso «{}»: {} ha {outputs} uscite, non c'è l'uscita {}", c.name, label(by_old[e.node.as_str()]), p + 1),
                    Some(p) => Some(p),
                    None if outputs > 0 => Some(0),
                    None => None,
                }
            };
            if let Some(k) = built.points.iter().position(|p| p.node == e.node && p.port == port) {
                idx.push(k);
                continue;
            }
            let k = built.points.len();
            let cap = new_id();
            let y = max_y + 80.0 + k as f64 * 40.0;
            built.points.push(Point { capture: cap.clone(), node: e.node.clone(), port });
            idx.push(k);
            let target = map[&e.node].clone();
            match port {
                Some(p) => {
                    let n = &mut nodes[pos_all[&target]];
                    wires_mut(n)[p].as_array_mut().unwrap().push(json!(cap));
                }
                None => {
                    // Wherever a message goes into the node, it goes to the capture too.
                    let mut any = false;
                    for n in nodes.iter_mut() {
                        for port in wires_mut(n).iter_mut() {
                            let list = port.as_array_mut().unwrap();
                            if list.iter().any(|t| t.as_str() == Some(target.as_str())) {
                                list.push(json!(cap));
                                any = true;
                            }
                        }
                    }
                    if !any {
                        built.notes.push(format!("a {} non arriva nessun filo: l'attesa non vedrà messaggi", label(by_old[e.node.as_str()])));
                    }
                }
            }
            nodes.push(json!({ "id": cap, "type": "debug", "name": format!("{CAPTURE}:{k}"), "active": true, "tosidebar": true, "console": false, "tostatus": false, "complete": "true", "targetType": "full", "x": 700, "y": y, "wires": [] }));
        }
        built.wanted.push(idx);
    }
    if !stubbed.is_empty() {
        built.notes.push(format!("sostituiti da uno stub che lascia passare il messaggio: {}", stubbed.join(", ")));
    }
    if !disabled.is_empty() {
        built.notes.push(format!("disattivati (ricevono dall'esterno): {}", disabled.join(", ")));
    }
    if !cut.is_empty() {
        built.notes.push(format!("collegamenti verso altri flussi tagliati: {}", cut.join(", ")));
    }
    if !loose.is_empty() {
        built.notes.push(format!("NON isolati, girano come sono (subflow o nodi che Skipper non conosce: se parlano con l'esterno, mettili in «stubs»): {}", loose.join(", ")));
    }
    built.nodes = nodes;
    Ok(built)
}

/// The properties of an inject (`__user_inject_props__`) for a message.
fn inject_props(msg: &Map<String, Value>) -> Vec<Value> {
    msg.iter()
        .map(|(k, v)| match v {
            Value::String(s) => json!({ "p": k, "v": s, "vt": "str" }),
            Value::Number(n) => json!({ "p": k, "v": n.to_string(), "vt": "num" }),
            Value::Bool(b) => json!({ "p": k, "v": b.to_string(), "vt": "bool" }),
            v => json!({ "p": k, "v": v.to_string(), "vt": "json" }),
        })
        .collect()
}

// -------------------------------------------------------------------------------- running

/// One run at a time per Node-RED (the copies are found and removed by their tab).
static RUNNING: std::sync::Mutex<Option<HashSet<String>>> = std::sync::Mutex::new(None);

struct Running(String);

impl Running {
    fn start(key: &str) -> Result<Self> {
        let mut r = RUNNING.lock().unwrap();
        if !r.get_or_insert_with(HashSet::new).insert(key.to_string()) {
            bail!("su questo Node-RED sta già girando un test: aspetta che finisca");
        }
        Ok(Running(key.to_string()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(r) = RUNNING.lock().unwrap().as_mut() {
            r.remove(&self.0);
        }
    }
}

/// Removes the temporary tabs left by interrupted runs.
pub async fn clean(h: &NodeRedHandle) -> Result<usize> {
    let f = h.flows().await?;
    let old: Vec<String> = f.nodes.iter().filter(|n| is_test_tab(n)).map(|n| sid(n).to_string()).collect();
    for id in &old {
        h.delete_flow(id).await?;
    }
    Ok(old.len())
}

/// Runs the suite on the Node-RED of `h` (which must be listening to `/comms`).
pub async fn run(h: &NodeRedHandle, suite: &Suite, by: &str) -> RunResult {
    let started = Instant::now();
    let mut r = RunResult { at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), by: by.to_string(), ..Default::default() };
    if let Err(e) = run_inner(h, suite, &mut r).await {
        r.error = Some(format!("{e:#}"));
    }
    r.passed = r.cases.iter().filter(|c| c.ok).count();
    r.failed = r.cases.len() - r.passed;
    r.ms = started.elapsed().as_millis() as u64;
    r
}

async fn run_inner(h: &NodeRedHandle, suite: &Suite, r: &mut RunResult) -> Result<()> {
    if !h.live.listening() || !h.live.snapshot().connected {
        bail!("Skipper non sta ascoltando questo Node-RED (/comms): apri la risorsa e riprova");
    }
    let _one = Running::start(h.base.as_str())?;
    clean(h).await?;
    let flows = h.flows().await?;
    let built = build(&flows.nodes, suite)?;
    r.notes = built.notes.clone();
    if !suite.cases.iter().all(|c| c.context.as_ref().is_none_or(|x| x.global.is_empty())) {
        r.notes.push("il contesto global è condiviso con i flussi veri: i valori impostati dai casi restano".into());
    }
    let tab = h.add_flow(&json!({ "label": format!("[test] {}", suite.name), "info": TEST_INFO, "disabled": false, "nodes": built.nodes, "configs": [] })).await?;
    let caps: Vec<String> = built.points.iter().map(|p| p.capture.clone()).collect();
    let outcome = run_cases(h, suite, &built, &tab, &caps, r).await;
    let removed = h.delete_flow(&tab).await;
    h.live.take_captures(&caps);
    outcome?;
    removed.map_err(|e| anyhow!("il tab di prova «[test] {}» non è stato tolto ({e:#}): lo toglie il prossimo test", suite.name))
}

async fn run_cases(h: &NodeRedHandle, suite: &Suite, built: &Built, tab: &str, caps: &[String], r: &mut RunResult) -> Result<()> {
    // Labels of the nodes for the results.
    let flows = h.flows().await?;
    let names: HashMap<&str, String> = flows.nodes.iter().map(|n| (sid(n), nodered::node_label(n))).collect();
    tokio::time::sleep(Duration::from_millis(150)).await;
    for (i, c) in suite.cases.iter().enumerate() {
        let start = Instant::now();
        let timeout = Duration::from_millis(c.timeout_ms.unwrap_or(DEFAULT_TIMEOUT).clamp(100, MAX_TIMEOUT));
        h.live.take_captures(caps);
        let seq0 = h.live.seq();
        let props = inject_props(&c.input.msg);
        h.inject_with(&built.triggers[i], (!props.is_empty()).then_some(props.as_slice())).await?;
        let want = &built.wanted[i];
        let mut got: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let mut satisfied_at: Option<Instant> = None;
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            for (id, list) in h.live.take_captures(caps) {
                got.entry(id).or_default().extend(list.into_iter().map(|(_, v)| v));
            }
            let all = c.expect.iter().zip(want).all(|(e, &k)| {
                let n = got.get(&built.points[k].capture).map_or(0, |v| v.len());
                e.none || n >= e.count.unwrap_or(1).max(1)
            });
            if all && satisfied_at.is_none() {
                satisfied_at = Some(Instant::now());
            }
            if satisfied_at.is_some_and(|t| t.elapsed() >= GRACE) || start.elapsed() >= timeout {
                break;
            }
        }
        let mut cr = CaseResult { name: c.name.clone(), ms: start.elapsed().as_millis() as u64, ..Default::default() };
        for (e, &k) in c.expect.iter().zip(want) {
            let p = &built.points[k];
            let name = names.get(p.node.as_str()).cloned().unwrap_or_else(|| p.node.clone());
            let what = p.what(&name);
            let msgs = got.get(&p.capture).cloned().unwrap_or_default();
            if e.none {
                if !msgs.is_empty() {
                    cr.problems.push(format!("{what}: non doveva arrivare niente, sono arrivati {} messaggi", msgs.len()));
                }
            } else if msgs.is_empty() {
                cr.problems.push(format!("{what}: nessun messaggio entro {} ms", timeout.as_millis()));
            } else {
                if let Some(n) = e.count
                    && msgs.len() != n
                {
                    cr.problems.push(format!("{what}: {} messaggi, attesi {n}", msgs.len()));
                }
                if let Some(pat) = &e.msg {
                    let first_err = msgs.iter().map(|m| matches(pat, Some(m), "msg")).find(|x| x.is_ok());
                    if first_err.is_none() {
                        let why = matches(pat, msgs.first(), "msg").err().unwrap_or_default();
                        cr.problems.push(format!("{what}: {why}{}", if msgs.len() > 1 { format!(" (e così gli altri {} messaggi)", msgs.len() - 1) } else { String::new() }));
                    }
                }
            }
            cr.received.push(Received { node: p.node.clone(), what, count: msgs.len(), msgs: msgs.into_iter().take(5).collect() });
        }
        cr.errors = h.live.snapshot().debug.iter().filter(|d| d.seq > seq0 && d.flow == tab && d.level >= 20).map(|d| format!("{} {}: {}", if d.level == 20 { "errore" } else { "avviso" }, if d.name.is_empty() { &d.kind } else { &d.name }, d.msg)).collect();
        cr.ok = cr.problems.is_empty() && !cr.errors.iter().any(|e| e.starts_with("errore"));
        if !cr.errors.is_empty() && cr.problems.is_empty() && !cr.ok {
            cr.problems.push("un nodo ha dato errore".into());
        }
        r.cases.push(cr);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------- storage

pub async fn list(store: &Store, resource_id: &str) -> Result<Vec<Suite>> {
    Ok(store.get_setting(&key(resource_id)).await?.unwrap_or_default())
}

static SAVING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Checks a suite against the flows (the tab by id or label, the nodes in it) and gives it an
/// id if new.
pub fn validate(flows: &[Value], suite: &mut Suite) -> Result<()> {
    if suite.name.trim().is_empty() {
        bail!("la suite non ha un nome");
    }
    let tab = flows
        .iter()
        .find(|n| stype(n) == "tab" && (sid(n) == suite.flow || n.get("label").and_then(|l| l.as_str()).is_some_and(|l| l.eq_ignore_ascii_case(suite.flow.trim()))))
        .ok_or_else(|| anyhow!("flusso «{}» inesistente: indica l'id o il nome di un tab (non un subflow)", suite.flow))?;
    if is_test_tab(tab) {
        bail!("«{}» è un tab temporaneo di un test", suite.flow);
    }
    suite.flow = sid(tab).to_string();
    build(flows, suite)?;
    for c in &suite.cases {
        if c.timeout_ms.is_some_and(|t| t > MAX_TIMEOUT) {
            bail!("caso «{}»: timeoutMs al massimo {MAX_TIMEOUT}", c.name);
        }
    }
    if suite.id.is_empty() {
        suite.id = uuid::Uuid::new_v4().to_string();
    }
    Ok(())
}

/// Saves (adds or replaces by id) a suite already validated; keeps its last result if it had
/// one and the new one has none.
pub async fn save(store: &Store, resource_id: &str, mut suite: Suite, by: &str) -> Result<Suite> {
    let _one = SAVING.lock().await;
    let mut all = list(store, resource_id).await?;
    suite.updated = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    suite.by = by.to_string();
    match all.iter_mut().find(|s| s.id == suite.id) {
        Some(old) => {
            if suite.last.is_none() {
                suite.last = old.last.take();
            }
            *old = suite.clone();
        }
        None => all.push(suite.clone()),
    }
    store.set_setting(&key(resource_id), Some(&all)).await?;
    Ok(suite)
}

pub async fn set_last(store: &Store, resource_id: &str, suite_id: &str, result: &RunResult) -> Result<()> {
    let _one = SAVING.lock().await;
    let mut all = list(store, resource_id).await?;
    if let Some(s) = all.iter_mut().find(|s| s.id == suite_id) {
        s.last = Some(result.clone());
        store.set_setting(&key(resource_id), Some(&all)).await?;
    }
    Ok(())
}

pub async fn delete(store: &Store, resource_id: &str, suite_id: &str) -> Result<bool> {
    let _one = SAVING.lock().await;
    let mut all = list(store, resource_id).await?;
    let n = all.len();
    all.retain(|s| s.id != suite_id);
    store.set_setting(&key(resource_id), Some(&all)).await?;
    Ok(all.len() != n)
}

/// Removes the suites of a deleted resource.
pub async fn forget(store: &Store, resource_id: &str) -> Result<()> {
    store.set_setting::<Vec<Suite>>(&key(resource_id), None).await
}

// ------------------------------------------------------------------------------- commands

#[tauri::command]
pub async fn nodered_tests(state: tauri::State<'_, crate::manager::AppState>, id: String) -> crate::error::CmdResult<Vec<Suite>> {
    Ok(list(&state.store, &id).await?)
}

/// Runs a saved suite from the editor's «Test» panel (the user asked: no approval; never on
/// production).
#[tauri::command]
pub async fn nodered_test_run(state: tauri::State<'_, crate::manager::AppState>, id: String, suite_id: String) -> crate::error::CmdResult<RunResult> {
    let c = state.store.get(&id).await?;
    if c.production {
        return Err(anyhow!("i test non si lanciano su un Node-RED di produzione: copia il flusso su un Node-RED di prova").into());
    }
    if c.read_only {
        return Err(anyhow!("la risorsa è in sola lettura").into());
    }
    let suite = list(&state.store, &id).await?.into_iter().find(|s| s.id == suite_id).ok_or_else(|| anyhow!("suite inesistente"))?;
    let open = state.get_open(&id).await?;
    let h = open.nodered()?;
    let r = run(h, &suite, "Skipper").await;
    set_last(&state.store, &id, &suite_id, &r).await?;
    Ok(r)
}

#[tauri::command]
pub async fn nodered_test_delete(state: tauri::State<'_, crate::manager::AppState>, id: String, suite_id: String) -> crate::error::CmdResult<()> {
    delete(&state.store, &id, &suite_id).await?;
    Ok(())
}

/// Adds a suite from its JSON (an export): checked against the flows of now.
#[tauri::command]
pub async fn nodered_test_import(state: tauri::State<'_, crate::manager::AppState>, id: String, json: String) -> crate::error::CmdResult<Suite> {
    let mut suite: Suite = serde_json::from_str(&json).map_err(|e| anyhow!("non è una suite di test: {e}"))?;
    suite.last = None;
    let open = state.get_open(&id).await?;
    let f = open.nodered()?.flows().await?;
    if list(&state.store, &id).await?.iter().any(|s| s.id == suite.id) {
        suite.id = String::new();
    }
    validate(&f.nodes, &mut suite)?;
    Ok(save(&state.store, &id, suite, "Importata").await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOWS: &str = r#"[
        { "id": "t1", "type": "tab", "label": "Ricette" },
        { "id": "t2", "type": "tab", "label": "Altro" },
        { "id": "b1", "type": "mqtt-broker", "broker": "emqx" },
        { "id": "gr", "type": "group", "z": "t1", "nodes": ["fn"] },
        { "id": "in", "type": "mqtt in", "z": "t1", "broker": "b1", "topic": "r/#", "x": 100, "y": 100, "wires": [["fn"]] },
        { "id": "tick", "type": "inject", "z": "t1", "once": true, "repeat": "5", "x": 100, "y": 160, "wires": [["fn"]] },
        { "id": "fn", "type": "function", "z": "t1", "g": "gr", "name": "Calcola", "func": "return [msg, null];", "outputs": 2, "x": 300, "y": 100, "wires": [["out", "lo"], []] },
        { "id": "out", "type": "mqtt out", "z": "t1", "broker": "b1", "x": 500, "y": 100, "wires": [] },
        { "id": "lo", "type": "link out", "z": "t1", "links": ["li2"], "x": 500, "y": 160, "wires": [] },
        { "id": "sf1", "type": "subflow:abc", "z": "t1", "x": 500, "y": 220, "wires": [] },
        { "id": "li2", "type": "link in", "z": "t2", "wires": [] },
        { "id": "c", "type": "catch", "z": "t1", "scope": ["fn", "li2"], "x": 100, "y": 300, "wires": [[]] }
    ]"#;

    const SUITE: &str = r#"{
        "name": "Calcolo", "flow": "Ricette",
        "cases": [
            { "name": "valore", "input": { "node": "fn", "msg": { "payload": 2 } }, "expect": [{ "node": "fn", "msg": { "payload": 2 } }, { "node": "out" }, { "node": "fn", "port": 1, "none": true }] },
            { "name": "dal timer", "input": { "node": "tick" }, "expect": [{ "node": "fn" }] },
            { "name": "contesto", "input": { "node": "fn", "msg": {} }, "context": { "flow": { "k": 1 } }, "expect": [{ "node": "out" }] }
        ]
    }"#;

    fn flows() -> Vec<Value> {
        serde_json::from_str(FLOWS).unwrap()
    }

    fn suite() -> Suite {
        serde_json::from_str(SUITE).unwrap()
    }

    fn j(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn the_copy_is_isolated_and_wired_to_the_captures() {
        let mut s = suite();
        validate(&flows(), &mut s).unwrap();
        assert_eq!(s.flow, "t1");
        let b = build(&flows(), &s).unwrap();
        let by_name = |name: &str| b.nodes.iter().find(|n| n["name"].as_str().is_some_and(|x| x.starts_with(name))).unwrap_or_else(|| panic!("{name}"));
        let old_ids: HashSet<String> = flows().iter().map(|n| sid(n).to_string()).collect();
        // New ids everywhere, no z, no group.
        assert!(b.nodes.iter().all(|n| !old_ids.contains(sid(n)) && n.get("z").is_none() && n.get("g").is_none() && stype(n) != "group"), "{:#?}", b.nodes);
        let mqtt_in = b.nodes.iter().find(|n| stype(n) == "mqtt in").unwrap();
        assert_eq!(mqtt_in["d"], true);
        let tick = b.nodes.iter().find(|n| stype(n) == "inject" && n["once"] == false && n["repeat"] == "").unwrap();
        let stub = by_name("stub: mqtt out");
        assert_eq!(stub["type"], "function");
        let calc = by_name("Calcola");
        // Output 0 of Calcola: the mqtt out stub, the link out, and the capture of port 0.
        let port0: Vec<&str> = calc["wires"][0].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(port0.len(), 4, "{calc}");
        assert!(port0.contains(&sid(stub)));
        // «out» has no outputs: its capture is on what goes into it (from Calcola's port 0).
        assert_eq!(b.points.iter().filter(|p| p.port.is_none() && p.node == "out").count(), 1);
        // Port 1 captured once, even if two cases.
        assert_eq!(b.points.len(), 3);
        assert_eq!(b.wanted, vec![vec![0, 1, 2], vec![0], vec![1]]);
        // Triggers: a new inject for case 1, the flow's own inject for case 2, inject → context setter for case 3.
        assert_eq!(b.triggers[1], sid(tick));
        let ctx = by_name("__skipper_ctx:2");
        assert_eq!(ctx["wires"][0][0], calc["id"]);
        assert!(ctx["func"].as_str().unwrap().contains("flow.set(k, v)"));
        // Links to the other flow cut; catch scope remapped.
        let lo = b.nodes.iter().find(|n| stype(n) == "link out").unwrap();
        assert_eq!(lo["links"], json!([]));
        let c = b.nodes.iter().find(|n| stype(n) == "catch").unwrap();
        assert_eq!(c["scope"], json!([calc["id"]]));
        let notes = b.notes.join("\n");
        assert!(notes.contains("stub") && notes.contains("disattivati") && notes.contains("tagliati") && notes.contains("NON isolati") && notes.contains("subflow:abc"), "{notes}");
        // Capture debug nodes.
        assert_eq!(b.nodes.iter().filter(|n| n["name"].as_str().is_some_and(|x| x.starts_with(CAPTURE))).count(), 3);
    }

    #[test]
    fn bad_suites() {
        let mut s = suite();
        s.cases[0].expect[0].node = "nessuno".into();
        assert!(validate(&flows(), &mut s).is_err());
        let mut s = suite();
        s.cases[0].expect[0].port = Some(5);
        assert!(build(&flows(), &s).unwrap_err().to_string().contains("2 uscite"));
        let mut s = suite();
        s.flow = "Altro".into();
        assert!(validate(&flows(), &mut s).is_err(), "nodes of another flow");
        let mut s = suite();
        s.keep = vec!["out".into()];
        let b = build(&flows(), &s).unwrap();
        assert!(b.nodes.iter().any(|n| stype(n) == "mqtt out"));
    }

    #[test]
    fn test_tabs_are_not_part_of_the_flows() {
        let mut f = flows();
        f.push(json!({ "id": "tt", "type": "tab", "label": "[test] x", "info": TEST_INFO }));
        f.push(json!({ "id": "n", "type": "debug", "z": "tt" }));
        assert_eq!(without_tests(&f), flows());
    }

    #[test]
    fn patterns() {
        let v = json!({ "payload": { "temp": 21.5, "unit": "C", "tags": ["a", "b"], "n": 3 }, "topic": "forno/1" });
        assert!(matches(&j(r#"{ "payload": { "temp": 21.5 } }"#), Some(&v), "msg").is_ok());
        assert!(matches(&j(r#"{ "payload": { "n": 3.0 } }"#), Some(&v), "msg").is_ok());
        assert!(matches(&j(r#"{ "topic": { "$regex": "^forno/\\d+$" }, "payload": { "temp": { "$approx": [21, 1] }, "tags": { "$contains": "b" }, "unit": { "$type": "string" } } }"#), Some(&v), "msg").is_ok());
        assert!(matches(&j(r#"{ "payload": { "missing": { "$absent": true }, "n": { "$gte": 3, "$lt": 4 }, "tags": { "$len": 2 } } }"#), Some(&v), "msg").is_ok());
        assert_eq!(matches(&j(r#"{ "payload": { "temp": 20 } }"#), Some(&v), "msg").unwrap_err(), "msg.payload.temp: atteso 20, arrivato 21.5");
        assert_eq!(matches(&j(r#"{ "payload": { "x": 1 } }"#), Some(&v), "msg").unwrap_err(), "msg.payload.x: manca (atteso 1)");
        assert!(matches(&j(r#"{ "payload": { "tags": ["a"] } }"#), Some(&v), "msg").unwrap_err().contains("2 elementi, attesi 1"));
        assert!(matches(&j(r#"{ "payload": { "n": { "$gt": 5 } } }"#), Some(&v), "msg").unwrap_err().contains("non è gt 5"));
        assert!(matches(&j(r#"{ "topic": { "$any": true } }"#), Some(&v), "msg").is_ok());
        assert!(matches(&j(r#"{ "topic": { "$absent": true } }"#), Some(&v), "msg").is_err());
        let mut props = inject_props(&serde_json::from_value(j(r#"{ "payload": { "a": 1 }, "topic": "t", "n": 2, "b": true }"#)).unwrap());
        props.sort_by_key(|p| p["p"].as_str().unwrap_or("").to_string());
        assert_eq!(props, vec![
            j(r#"{ "p": "b", "v": "true", "vt": "bool" }"#),
            j(r#"{ "p": "n", "v": "2", "vt": "num" }"#),
            j(r#"{ "p": "payload", "v": "{\"a\":1}", "vt": "json" }"#),
            j(r#"{ "p": "topic", "v": "t", "vt": "str" }"#),
        ]);
    }
}
