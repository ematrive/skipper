//! Node-RED over its Admin HTTP API, through the server's SSH tunnel: the editor is shown in
//! Skipper on the tunnel's fixed local port (see `NodeRedOptions::local_port`), the agents read
//! the flows and propose changes that the user approves (`mcp/nodered.rs`).
//!
//! Deploys send the whole configuration with the `rev` read before (`Node-RED-API-Version: v2`):
//! if someone deployed from the editor in between, Node-RED answers 409 and nothing changes.
//! With `adminAuth` a token comes from `POST /auth/token` (client `node-red-admin`, the same the
//! `node-red-admin` command line tool uses) and is asked again when it expires.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};

use crate::model::NodeRedOptions;

#[derive(Clone)]
pub struct NodeRedHandle {
    http: reqwest::Client,
    /// `http://127.0.0.1:<local port>/<admin root>/`: also the editor's address.
    pub base: url::Url,
    username: String,
    password: String,
    /// adminAuth is on: requests carry `token`.
    pub auth: bool,
    token: std::sync::Arc<tokio::sync::Mutex<Option<String>>>,
    pub version: String,
    /// Reached through the SSH tunnel (the certificate is not checked).
    pub(super) tunneled: bool,
    /// What `/comms` said, while listening (`nodered_live`).
    pub live: std::sync::Arc<super::nodered_live::Live>,
    /// HTML of the node sets read so far (`node_html`).
    html: std::sync::Arc<tokio::sync::Mutex<HashMap<String, String>>>,
}

/// The whole configuration, as `GET /flows` (v2) returns it.
#[derive(Debug, Clone)]
pub struct Flows {
    pub rev: String,
    pub nodes: Vec<Value>,
}

/// Deploy refused because the flows changed since they were read.
#[derive(Debug)]
pub struct Conflict;

impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("i flussi sono cambiati dopo la lettura (un deploy dall'editor?): rileggili e riprova")
    }
}

impl std::error::Error for Conflict {}

impl NodeRedHandle {
    /// `port` is the local end of the tunnel when `tunneled`, else Node-RED itself.
    pub async fn connect(host: &str, port: u16, tunneled: bool, username: &str, password: &str, o: &NodeRedOptions) -> Result<(Self, String)> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            // https through the tunnel: the address is 127.0.0.1, the certificate cannot match;
            // the SSH channel protects it. Without SSH the certificate is checked.
            .tls_danger_accept_invalid_certs(tunneled)
            .build()?;
        let root = o.path.trim().trim_matches('/');
        let base = format!("{}://{}:{port}/{}{}", if o.https { "https" } else { "http" }, url_host(host), root, if root.is_empty() { "" } else { "/" });
        let mut h = NodeRedHandle {
            http,
            base: url::Url::parse(&base).with_context(|| format!("indirizzo non valido: {base}"))?,
            username: username.trim().to_string(),
            password: password.to_string(),
            auth: false,
            token: Default::default(),
            version: String::new(),
            tunneled,
            live: Default::default(),
            html: Default::default(),
        };
        // Answers without a token: `{}` without adminAuth, `{"type":"credentials",…}` with it.
        let login = h.json(h.http.get(h.url("auth/login")?), "verifica di Node-RED").await.map_err(|e| anyhow!("{e:#}\nÈ Node-RED? Controlla indirizzo e porta (e il percorso se httpAdminRoot non è /)"))?;
        h.auth = login.get("type").and_then(|t| t.as_str()).is_some();
        if h.auth {
            if h.username.is_empty() {
                bail!("Node-RED chiede l'accesso (adminAuth): indica utente e password nella risorsa");
            }
            h.login().await?;
        }
        let settings = h.call(Method::GET, "settings", None, &[]).await?;
        h.version = settings.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let label = format!("Node-RED{}{}", if h.version.is_empty() { String::new() } else { format!(" {}", h.version) }, if h.auth { " · con accesso (adminAuth)" } else { " · senza accesso" });
        Ok((h, label))
    }

    pub fn close(&self) {
        self.live.stop();
    }

    /// The same Node-RED (and token) without the listening state: for the listening task, which
    /// must not keep the handle's state alive.
    pub fn detached(&self) -> Self {
        NodeRedHandle { live: Default::default(), ..self.clone() }
    }

    pub(super) async fn token(&self) -> Result<String> {
        let t = self.token.lock().await.clone();
        match t {
            Some(t) => Ok(t),
            None => self.login().await,
        }
    }

    pub(super) async fn forget_token(&self) {
        *self.token.lock().await = None;
    }

    fn url(&self, path: &str) -> Result<url::Url> {
        Ok(self.base.join(path)?)
    }

    /// A token for the user and password of the resource.
    async fn login(&self) -> Result<String> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", "node-red-admin")
            .append_pair("grant_type", "password")
            .append_pair("scope", "*")
            .append_pair("username", &self.username)
            .append_pair("password", &self.password)
            .finish();
        let rb = self.http.post(self.url("auth/token")?).header("content-type", "application/x-www-form-urlencoded").body(body);
        let resp = rb.send().await.map_err(|e| anyhow!("accesso a Node-RED: {e:#}"))?;
        if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
            bail!("Node-RED ha rifiutato utente e password");
        }
        let v: Value = serde_json::from_slice(&ok(resp, "accesso a Node-RED").await?.bytes().await?).context("accesso a Node-RED: risposta non valida")?;
        let token = v.get("access_token").and_then(|t| t.as_str()).ok_or_else(|| anyhow!("accesso a Node-RED: nessun token nella risposta"))?.to_string();
        *self.token.lock().await = Some(token.clone());
        Ok(token)
    }

    /// A request of the Admin API (v2), with the token; logs in again once if it expired.
    async fn send(&self, method: Method, path: &str, body: Option<&Value>, headers: &[(&str, &str)]) -> Result<reqwest::Response> {
        self.send_for(method, path, body, headers, None).await
    }

    /// Like `send`, waiting up to `timeout` instead of the client's 2 minutes.
    async fn send_for(&self, method: Method, path: &str, body: Option<&Value>, headers: &[(&str, &str)], timeout: Option<Duration>) -> Result<reqwest::Response> {
        let mut retried = false;
        loop {
            let mut rb = self.http.request(method.clone(), self.url(path)?).header("Node-RED-API-Version", "v2");
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("accept")) {
                rb = rb.header("accept", "application/json");
            }
            if let Some(t) = timeout {
                rb = rb.timeout(t);
            }
            for (k, v) in headers {
                rb = rb.header(*k, *v);
            }
            if let Some(b) = body {
                rb = rb.header("content-type", "application/json").body(serde_json::to_vec(b)?);
            }
            if self.auth {
                let token = self.token().await?;
                rb = rb.header("authorization", format!("Bearer {token}"));
            }
            let resp = rb.send().await.map_err(|e| if e.is_connect() || e.is_timeout() { anyhow!("Node-RED non raggiungibile ({e:#})") } else { anyhow!("{e:#}") })?;
            if resp.status() == StatusCode::UNAUTHORIZED && self.auth && !retried {
                retried = true;
                *self.token.lock().await = None;
                continue;
            }
            return Ok(resp);
        }
    }

    async fn call(&self, method: Method, path: &str, body: Option<&Value>, headers: &[(&str, &str)]) -> Result<Value> {
        let resp = ok(self.send(method, path, body, headers).await?, path).await?;
        let bytes = resp.bytes().await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).with_context(|| format!("{path}: risposta non valida"))
    }

    async fn json(&self, rb: reqwest::RequestBuilder, what: &str) -> Result<Value> {
        let resp = rb.send().await.map_err(|e| anyhow!("{what}: Node-RED non raggiungibile ({e:#})"))?;
        let bytes = ok(resp, what).await?.bytes().await?;
        serde_json::from_slice(&bytes).with_context(|| format!("{what}: la risposta non è di Node-RED"))
    }

    pub async fn ping(&self) -> Result<()> {
        self.call(Method::GET, "settings", None, &[]).await.map(|_| ())
    }

    pub async fn flows(&self) -> Result<Flows> {
        let v = self.call(Method::GET, "flows", None, &[]).await?;
        parse_flows(v)
    }

    /// The node sets as `GET /nodes` lists them (id `module/set`, module, version, types, enabled).
    pub async fn sets(&self) -> Result<Vec<Value>> {
        let v = self.call(Method::GET, "nodes", None, &[]).await?;
        Ok(match v {
            Value::Array(a) => a,
            _ => vec![],
        })
    }

    /// The HTML the editor loads for a set (`module/set`): definitions and help of its types.
    /// Kept for the life of the handle (a module updated is used after a restart, and a
    /// restart means a new connection).
    pub async fn node_html(&self, set: &str) -> Result<String> {
        if let Some(h) = self.html.lock().await.get(set) {
            return Ok(h.clone());
        }
        // Set ids are npm names (`@scope/module/set`): the `@` must stay as it is for the route.
        if !set.chars().all(|c| c.is_ascii_alphanumeric() || "@/._- ".contains(c)) {
            bail!("set di nodi non valido: «{set}»");
        }
        let path = format!("nodes/{set}");
        let resp = ok(self.send(Method::GET, &path, None, &[("accept", "text/html")]).await?, "nodes").await?;
        let text = resp.text().await?;
        self.html.lock().await.insert(set.to_string(), text.clone());
        Ok(text)
    }

    /// Installed node modules: module, version, node types.
    pub async fn nodes(&self) -> Result<Value> {
        let v = Value::Array(self.sets().await?);
        let mut modules: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        for set in v.as_array().into_iter().flatten() {
            if set.get("enabled") == Some(&Value::Bool(false)) {
                continue;
            }
            let module = set["module"].as_str().unwrap_or("").to_string();
            let e = modules.entry(module).or_insert_with(|| (set["version"].as_str().unwrap_or("").to_string(), vec![]));
            e.1.extend(set["types"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)));
        }
        Ok(Value::Array(modules.into_iter().map(|(m, (v, t))| json!({ "module": m, "version": v, "types": t })).collect()))
    }

    /// Context variables: `scope` global, flow (`id` = the flow) or node (`id` = the node); all
    /// the keys of each store, or one `key`. Values come as Node-RED encodes them for the editor
    /// (`{msg, format}`, long ones cut by Node-RED itself).
    pub async fn context(&self, scope: &str, id: Option<&str>, key: Option<&str>) -> Result<Value> {
        let seg = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
        let mut path = format!("context/{scope}");
        match (scope, id) {
            ("global", _) => {}
            ("flow" | "node", Some(id)) if !id.is_empty() => path.push_str(&format!("/{}", seg(id))),
            ("flow" | "node", _) => bail!("indica «id»: il flusso (scope flow) o il nodo (scope node)"),
            _ => bail!("«scope» è global, flow o node"),
        }
        if let Some(k) = key.filter(|k| !k.is_empty()) {
            path.push_str(&format!("/{}", seg(k)));
        }
        self.call(Method::GET, &path, None, &[]).await
    }

    /// Installs a module of the palette from npm (Node-RED runs npm), or another version of an
    /// installed one: that one is used after Node-RED restarts. Returns the module as loaded now.
    pub async fn install_module(&self, module: &str, version: Option<&str>) -> Result<Value> {
        check_module(module, version)?;
        let mut body = json!({ "module": module });
        if let Some(v) = version.map(str::trim).filter(|v| !v.is_empty()) {
            body["version"] = json!(v);
        }
        // npm may build native code (serialport…): minutes on a small server.
        let resp = self.send_for(Method::POST, "nodes", Some(&body), &[], Some(Duration::from_secs(900))).await;
        let r: Result<Value> = async { Ok(serde_json::from_slice(&ok(resp?, "nodes").await?.bytes().await?).unwrap_or(Value::Null)) }.await;
        r.map_err(|e| anyhow!("installazione di {module}: {e:#}\nSe la palette non è modificabile (editorTheme.palette.editable: false) o npm non arriva a internet, si installa a mano sul server"))
    }

    /// Adds a flow (tab) with its nodes (`POST /flow`): the other flows do not restart. Returns
    /// the new tab's id.
    pub async fn add_flow(&self, flow: &Value) -> Result<String> {
        let v = self.call(Method::POST, "flow", Some(flow), &[]).await?;
        v.get("id").and_then(|i| i.as_str()).map(str::to_string).ok_or_else(|| anyhow!("POST /flow: nessun id nella risposta"))
    }

    /// Removes a flow (tab) and its nodes (`DELETE /flow/:id`).
    pub async fn delete_flow(&self, id: &str) -> Result<()> {
        let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        ok(self.send(Method::DELETE, &format!("flow/{id}"), None, &[]).await?, "flow").await.map(|_| ())
    }

    /// Presses an inject node sending these properties instead of its own
    /// (`__user_inject_props__`, `[{p, v, vt}]`, Node-RED ≥ 2.1).
    pub async fn inject_with(&self, id: &str, props: Option<&[Value]>) -> Result<()> {
        let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        let body = props.map(|p| json!({ "__user_inject_props__": p }));
        ok(self.send(Method::POST, &format!("inject/{id}"), body.as_ref(), &[]).await?, "inject").await.map(|_| ())
    }

    /// Presses the button of an inject node (as in the editor).
    pub async fn inject(&self, id: &str) -> Result<()> {
        let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        ok(self.send(Method::POST, &format!("inject/{id}"), None, &[]).await?, "inject").await.map(|_| ())
    }

    /// Deploys the whole configuration; only the flows that changed are restarted. Err(Conflict)
    /// when `rev` is no longer the current one.
    pub async fn deploy(&self, nodes: &[Value], rev: &str) -> Result<String> {
        let body = json!({ "rev": rev, "flows": nodes });
        let resp = self.send(Method::POST, "flows", Some(&body), &[("Node-RED-Deployment-Type", "flows")]).await?;
        if resp.status() == StatusCode::CONFLICT {
            return Err(Conflict.into());
        }
        let v: Value = serde_json::from_slice(&ok(resp, "deploy").await?.bytes().await?).unwrap_or(Value::Null);
        Ok(v.get("rev").and_then(|r| r.as_str()).unwrap_or("").to_string())
    }
}

/// An npm package name and version as Node-RED's palette accepts them.
pub fn check_module(module: &str, version: Option<&str>) -> Result<()> {
    if module.is_empty() || module.len() > 214 || !module.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-".contains(c)) {
        bail!("nome del modulo non valido: «{module}»");
    }
    if let Some(v) = version.map(str::trim).filter(|v| !v.is_empty())
        && !v.chars().all(|c| c.is_ascii_alphanumeric() || ".-^~+".contains(c))
    {
        bail!("versione non valida: «{v}»");
    }
    Ok(())
}

/// The body of an error, readable (`{"code","message"}` or `{"error"}`).
async fn ok(resp: reqwest::Response, what: &str) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let message = v.get("message").or_else(|| v.get("error")).and_then(|m| m.as_str()).map(str::to_string).unwrap_or_else(|| body.trim().chars().take(300).collect());
    Err(match status {
        StatusCode::UNAUTHORIZED => anyhow!("{what}: accesso negato da Node-RED (utente o password?)"),
        StatusCode::FORBIDDEN => anyhow!("{what}: l'utente non ha i permessi (in adminAuth serve permissions: \"*\" per il deploy)"),
        _ => anyhow!("{what}: {status} {message}"),
    })
}

fn url_host(h: &str) -> String {
    if h.contains(':') && !h.starts_with('[') { format!("[{h}]") } else { h.to_string() }
}

pub fn parse_flows(v: Value) -> Result<Flows> {
    match v {
        // v1 (very old Node-RED, or a proxy dropping the header): no rev.
        Value::Array(nodes) => Ok(Flows { rev: String::new(), nodes }),
        Value::Object(mut o) => {
            let rev = o.get("rev").and_then(|r| r.as_str()).unwrap_or("").to_string();
            let Some(Value::Array(nodes)) = o.remove("flows") else { bail!("risposta di /flows senza «flows»") };
            Ok(Flows { rev, nodes })
        }
        _ => bail!("risposta di /flows non valida"),
    }
}

// ---------------------------------------------------------------- flows: summary, merge, diff

fn id_of(n: &Value) -> &str {
    n.get("id").and_then(|v| v.as_str()).unwrap_or("")
}

fn type_of(n: &Value) -> &str {
    n.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

fn z_of(n: &Value) -> Option<&str> {
    n.get("z").and_then(|v| v.as_str()).filter(|z| !z.is_empty())
}

/// Tabs and subflows contain nodes (`z`).
fn is_container(n: &Value) -> bool {
    matches!(type_of(n), "tab" | "subflow")
}

/// What a node is called in a list: its name, else label/topic, else its type.
pub fn node_label(n: &Value) -> String {
    for k in ["name", "label", "topic"] {
        if let Some(s) = n.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            return format!("{s} ({})", type_of(n));
        }
    }
    type_of(n).to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowSummary {
    pub id: String,
    /// `tab` | `subflow`.
    pub kind: String,
    pub label: String,
    pub disabled: bool,
    pub nodes: usize,
    /// Node types used, with how many.
    pub types: BTreeMap<String, usize>,
}

/// The tabs and subflows in their order, and how many config nodes (no `z`) there are.
pub fn summary(nodes: &[Value]) -> (Vec<FlowSummary>, usize) {
    let mut out: Vec<FlowSummary> = nodes
        .iter()
        .filter(|n| is_container(n))
        .map(|n| FlowSummary {
            id: id_of(n).into(),
            kind: type_of(n).into(),
            label: n.get(if type_of(n) == "tab" { "label" } else { "name" }).and_then(|v| v.as_str()).unwrap_or("").into(),
            disabled: n.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false),
            nodes: 0,
            types: BTreeMap::new(),
        })
        .collect();
    let pos: HashMap<String, usize> = out.iter().enumerate().map(|(i, f)| (f.id.clone(), i)).collect();
    let mut config = 0;
    for n in nodes.iter().filter(|n| !is_container(n)) {
        match z_of(n).and_then(|z| pos.get(z)) {
            Some(&i) => {
                out[i].nodes += 1;
                *out[i].types.entry(type_of(n).to_string()).or_default() += 1;
            }
            None => config += 1,
        }
    }
    (out, config)
}

/// The container (by id, or a tab by its label) and its nodes, plus the config nodes they use.
pub fn flow_nodes(nodes: &[Value], wanted: &str) -> Result<Vec<Value>> {
    let c = nodes
        .iter()
        .filter(|n| is_container(n))
        .find(|n| id_of(n) == wanted)
        .or_else(|| nodes.iter().filter(|n| is_container(n)).find(|n| n.get("label").or_else(|| n.get("name")).and_then(|v| v.as_str()).is_some_and(|l| l.trim().eq_ignore_ascii_case(wanted.trim()))))
        .ok_or_else(|| anyhow!("flusso «{wanted}» inesistente: usa l'id o il nome di `nodered_flows`"))?;
    let id = id_of(c).to_string();
    let mut out = vec![c.clone()];
    out.extend(nodes.iter().filter(|n| z_of(n) == Some(id.as_str())).cloned());
    // Config nodes referenced by a property (broker, server, ui group…).
    let config: HashMap<&str, &Value> = nodes.iter().filter(|n| !is_container(n) && z_of(n).is_none()).map(|n| (id_of(n), n)).collect();
    let mut seen = HashSet::new();
    let mut i = 0;
    while i < out.len() {
        let refs: Vec<String> = out[i].as_object().into_iter().flatten().filter(|(k, _)| *k != "id" && *k != "z").filter_map(|(_, v)| v.as_str().map(str::to_string)).collect();
        for r in refs {
            if let Some(c) = config.get(r.as_str())
                && seen.insert(r.clone())
            {
                out.push((*c).clone());
            }
        }
        i += 1;
    }
    Ok(out)
}

/// The configuration after a proposal. Each node of `changed` replaces the node with its id
/// where it is (a node moved to another flow keeps its place in the list too) or, when new, is
/// added: new tabs and subflows after the existing ones, then the other new nodes. Nothing else
/// changes: a node goes away only when its id is in `remove`, and removing a tab or subflow takes
/// its nodes with it. A proposal can never wipe what the agent did not send.
pub fn merge(current: &[Value], changed: &[Value], remove: &[String]) -> Result<Vec<Value>> {
    let mut ids = HashSet::new();
    for n in changed {
        let id = id_of(n);
        if id.is_empty() || type_of(n).is_empty() {
            bail!("ogni nodo deve avere «id» e «type»: {}", short_json(n));
        }
        if !ids.insert(id.to_string()) {
            bail!("id ripetuto nei nodi proposti: {id}");
        }
        if n.get("credentials").is_some() {
            bail!("il nodo {id} contiene «credentials»: password e token si inseriscono nell'editor di Node-RED, non nelle proposte");
        }
        if n.to_string().contains(MASK) {
            bail!("il nodo {id} contiene «{MASK}», un valore mascherato: rileggi il nodo e lascia i valori come sono");
        }
    }
    let remove: HashSet<&str> = remove.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let existing: HashMap<&str, &Value> = current.iter().map(|n| (id_of(n), n)).collect();
    for r in &remove {
        if !existing.contains_key(r) {
            bail!("da rimuovere: «{r}» inesistente");
        }
        if ids.contains(*r) {
            bail!("«{r}» è sia da rimuovere sia tra i nodi proposti");
        }
    }
    let by_id: HashMap<&str, &Value> = changed.iter().map(|n| (id_of(n), n)).collect();
    let gone = |n: &Value| remove.contains(id_of(n)) || z_of(n).is_some_and(|z| remove.contains(z));
    let mut out: Vec<Value> = current.iter().filter(|n| !gone(n)).map(|n| by_id.get(id_of(n)).map_or_else(|| n.clone(), |c| (*c).clone())).collect();
    out.extend(changed.iter().filter(|n| is_container(n) && !existing.contains_key(id_of(n))).cloned());
    out.extend(changed.iter().filter(|n| !is_container(n) && !existing.contains_key(id_of(n))).cloned());
    // Every node of a flow must be in a flow that exists after the change.
    let containers: HashSet<&str> = out.iter().filter(|n| is_container(n)).map(id_of).collect();
    for n in out.iter().filter(|n| !is_container(n)) {
        if let Some(z) = z_of(n)
            && !containers.contains(z)
        {
            if remove.contains(z) {
                bail!("il nodo {} è nel flusso {z}, che stai rimuovendo", id_of(n));
            }
            bail!("il nodo {}: «z» = {z} non è un flusso (tab) né un subflow esistente o proposto", id_of(n));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ checks before a deploy

/// What a change would break: `errors` stop the proposal (a node type Node-RED does not have
/// stops *all* the flows at the deploy), `warnings` go with it.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Types every Node-RED has without a node set.
const BUILTIN: [&str; 4] = ["tab", "subflow", "group", "junction"];

fn wires_of(n: &Value) -> impl Iterator<Item = &str> {
    n.get("wires").and_then(|w| w.as_array()).into_iter().flatten().flat_map(|o| o.as_array().into_iter().flatten()).filter_map(|t| t.as_str())
}

/// Installed types whose name is close to `ty` (ignoring case, spaces and dashes).
pub fn similar_types(known: &HashSet<String>, ty: &str, max: usize) -> Vec<String> {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let t = norm(ty);
    let mut out: Vec<String> = known.iter().filter(|k| { let k = norm(k); !t.is_empty() && !k.is_empty() && (k.contains(&t) || t.contains(&k)) }).cloned().collect();
    out.sort();
    out.truncate(max);
    out
}

/// Problems that make a configuration fail as a whole, each as a line (equal lines = the same
/// problem, so the ones already there before a change can be told apart).
fn blocking(nodes: &[Value], known: &HashSet<String>) -> Vec<String> {
    let ids: HashSet<&str> = nodes.iter().map(id_of).collect();
    let subflows: HashSet<&str> = nodes.iter().filter(|n| type_of(n) == "subflow").map(id_of).collect();
    let mut seen = HashSet::new();
    let mut out = vec![];
    for n in nodes {
        let (id, ty) = (id_of(n), type_of(n));
        if !seen.insert(id) {
            out.push(format!("id ripetuto: {id}"));
        }
        let ok = BUILTIN.contains(&ty) || known.contains(ty) || ty.strip_prefix("subflow:").is_some_and(|s| subflows.contains(s));
        if !ok {
            let similar = similar_types(known, ty, 5);
            let hint = if similar.is_empty() { String::new() } else { format!(" (tipi simili installati: {})", similar.join(", ")) };
            out.push(format!("{} [{id}]: il tipo «{ty}» non è installato in questo Node-RED: col deploy si fermerebbero TUTTI i flussi{hint}. Usa i tipi di `nodered_nodes` o installa il modulo con `propose_nodered_module`", node_label(n)));
        }
        for w in wires_of(n) {
            if !ids.contains(w) {
                out.push(format!("{} [{id}]: collegato a «{w}», che non esiste", node_label(n)));
            }
        }
    }
    out
}

/// Errors the change brings in (not those already in `before`), and warnings on the nodes it
/// touches: outputs not matching the wires, required properties left empty, references to
/// config nodes that do not exist or are of another type.
pub fn check(before: &[Value], after: &[Value], touched: &HashSet<String>, known: &HashSet<String>, info: &HashMap<String, crate::nodered_help::TypeInfo>) -> Check {
    let old: HashSet<String> = blocking(before, known).into_iter().collect();
    let errors = blocking(after, known).into_iter().filter(|e| !old.contains(e)).collect();
    let by_id: HashMap<&str, &Value> = after.iter().map(|n| (id_of(n), n)).collect();
    let mut warnings = vec![];
    for n in after.iter().filter(|n| touched.contains(id_of(n)) && !is_container(n)) {
        let (id, ty) = (id_of(n), type_of(n));
        let label = format!("{} [{id}]", node_label(n));
        let wires = n.get("wires").and_then(|w| w.as_array()).map(|w| w.len());
        let expected = match ty.strip_prefix("subflow:") {
            Some(sf) => by_id.get(sf).map(|s| s.get("out").and_then(|o| o.as_array()).map_or(0, |o| o.len())),
            None => info.get(ty).filter(|i| !i.config).and_then(|i| i.fixed_outputs()),
        };
        if let Some(e) = expected
            && wires.unwrap_or(0) != e
            && (e > 0 || wires.is_some_and(|w| w > 0))
        {
            warnings.push(format!("{label}: il tipo ha {e} uscite ma «wires» ne ha {} (serve un array per uscita, anche vuoto)", wires.unwrap_or(0)));
        }
        let Some(i) = info.get(ty) else { continue };
        for p in &i.props {
            let v = n.get(&p.name);
            // Left out, a property with a default is fine (Node-RED's own nodes leave some
            // out); one without a default, or sent empty, is not.
            let empty = match v {
                None | Some(Value::Null) => p.default.as_deref().is_none_or(|d| d == "\"\"" || d == "''"),
                Some(v) => v.as_str().is_some_and(|s| s.is_empty()),
            };
            if p.required && empty && p.name != "name" {
                warnings.push(format!("{label}: «{}» è obbligatoria ed è vuota", p.name));
            }
            if let (Some(ct), Some(r)) = (&p.config_type, v.and_then(|v| v.as_str()).filter(|s| !s.is_empty())) {
                match by_id.get(r) {
                    None => warnings.push(format!("{label}: «{}» punta al nodo di configurazione «{r}», che non esiste (serve un {ct})", p.name)),
                    Some(c) if type_of(c) != ct => warnings.push(format!("{label}: «{}» punta a «{r}», che è un {} e non un {ct}", p.name, type_of(c))),
                    _ => {}
                }
            }
        }
    }
    Check { errors, warnings }
}

/// Gives a place in the editor to the new nodes sent without `x`/`y`: to the right of what is
/// in their flow, a column per step along the wires. Returns how many were placed.
pub fn place_new(before: &[Value], after: &mut [Value]) -> usize {
    let old: HashSet<&str> = before.iter().map(id_of).collect();
    let lacks = |n: &Value| !is_container(n) && z_of(n).is_some() && !old.contains(id_of(n)) && (n.get("x").is_none_or(|v| !v.is_number()) || n.get("y").is_none_or(|v| !v.is_number()));
    let todo: Vec<usize> = (0..after.len()).filter(|&i| lacks(&after[i])).collect();
    if todo.is_empty() {
        return 0;
    }
    let ids: HashMap<String, usize> = todo.iter().map(|&i| (id_of(&after[i]).to_string(), i)).collect();
    // Depth along the wires among the nodes to place.
    let mut depth: HashMap<usize, usize> = todo.iter().map(|&i| (i, 0)).collect();
    for _ in 0..todo.len() {
        let mut changed = false;
        for &i in &todo {
            let d = depth[&i];
            for w in wires_of(&after[i]).filter_map(|w| ids.get(w)).copied().collect::<Vec<_>>() {
                if depth[&w] < d + 1 && d + 1 < todo.len() {
                    depth.insert(w, d + 1);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut rows: HashMap<(String, usize), usize> = HashMap::new();
    let mut base: HashMap<String, (f64, f64)> = HashMap::new();
    for &i in &todo {
        let z = z_of(&after[i]).unwrap_or("").to_string();
        let (bx, by) = *base.entry(z.clone()).or_insert_with(|| {
            let placed: Vec<(f64, f64)> = after.iter().filter(|n| z_of(n) == Some(z.as_str()) && !lacks(n)).filter_map(|n| Some((n.get("x")?.as_f64()?, n.get("y")?.as_f64()?))).collect();
            let x = placed.iter().map(|p| p.0).fold(f64::NAN, f64::max);
            let y = placed.iter().map(|p| p.1).fold(f64::NAN, f64::min);
            (if x.is_nan() { 150.0 } else { x + 220.0 }, if y.is_nan() { 80.0 } else { y })
        });
        let d = depth[&i];
        let row = rows.entry((z, d)).or_insert(0);
        after[i]["x"] = json!(bx + d as f64 * 200.0);
        after[i]["y"] = json!(by + *row as f64 * 60.0);
        *row += 1;
    }
    todo.len()
}

/// What `Masker` puts in place of personal data.
pub const MASK: &str = "•••";

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NodeChange {
    pub id: String,
    pub label: String,
    /// Changed properties: (name, before, after), shortened.
    pub fields: Vec<(String, String, String)>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowDiff {
    /// Tab/subflow id, or empty for the config nodes.
    pub id: String,
    pub label: String,
    /// `added` | `removed` | `changed`.
    pub status: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<NodeChange>,
    /// Wires to nodes that do not exist after the change.
    pub dangling: Vec<String>,
}

/// Flows in their order (id, label) and the nodes of each (key "" = config nodes).
type Grouped = (Vec<(String, String)>, HashMap<String, Vec<Value>>);

/// What changes, flow by flow (only flows with differences).
pub fn diff(before: &[Value], after: &[Value]) -> Vec<FlowDiff> {
    let group = |nodes: &[Value]| -> Grouped {
        let mut order = vec![];
        let mut map: HashMap<String, Vec<Value>> = HashMap::new();
        for n in nodes {
            if is_container(n) {
                let label = n.get(if type_of(n) == "tab" { "label" } else { "name" }).and_then(|v| v.as_str()).unwrap_or("").to_string();
                order.push((id_of(n).to_string(), label));
                map.entry(id_of(n).to_string()).or_default().push(n.clone());
            } else {
                map.entry(z_of(n).unwrap_or("").to_string()).or_default().push(n.clone());
            }
        }
        (order, map)
    };
    let (ob, mb) = group(before);
    let (oa, ma) = group(after);
    let after_ids: HashSet<&str> = after.iter().map(id_of).collect();
    let mut keys: Vec<(String, String)> = oa.clone();
    for k in &ob {
        if !keys.iter().any(|(id, _)| id == &k.0) {
            keys.push(k.clone());
        }
    }
    keys.push((String::new(), "Nodi di configurazione".into()));
    let mut out = vec![];
    for (id, label) in keys {
        let b = mb.get(&id).cloned().unwrap_or_default();
        let a = ma.get(&id).cloned().unwrap_or_default();
        let bm: HashMap<&str, &Value> = b.iter().map(|n| (id_of(n), n)).collect();
        let am: HashMap<&str, &Value> = a.iter().map(|n| (id_of(n), n)).collect();
        let mut d = FlowDiff { id: id.clone(), label, ..Default::default() };
        d.status = if !id.is_empty() && b.is_empty() { "added" } else if !id.is_empty() && a.is_empty() { "removed" } else { "changed" }.into();
        for n in &a {
            match bm.get(id_of(n)) {
                None => d.added.push(node_label(n)),
                Some(old) if *old != n => {
                    let fields = changed_fields(old, n);
                    if !fields.is_empty() {
                        d.changed.push(NodeChange { id: id_of(n).into(), label: node_label(n), fields });
                    }
                }
                _ => {}
            }
            for w in n.get("wires").and_then(|w| w.as_array()).into_iter().flatten().flat_map(|o| o.as_array().into_iter().flatten()).filter_map(|t| t.as_str()) {
                if !after_ids.contains(w) {
                    d.dangling.push(format!("{} → {w}", node_label(n)));
                }
            }
        }
        for n in &b {
            if !am.contains_key(id_of(n)) {
                d.removed.push(node_label(n));
            }
        }
        if !d.added.is_empty() || !d.removed.is_empty() || !d.changed.is_empty() {
            out.push(d);
        }
    }
    out
}

/// Properties that differ (layout `x`/`y` only when nothing else changed: moved nodes).
fn changed_fields(a: &Value, b: &Value) -> Vec<(String, String, String)> {
    let empty = serde_json::Map::new();
    let (ao, bo) = (a.as_object().unwrap_or(&empty), b.as_object().unwrap_or(&empty));
    let mut keys: Vec<&String> = ao.keys().chain(bo.keys()).collect();
    keys.sort();
    keys.dedup();
    let show = |v: Option<&Value>| match v {
        None => "—".to_string(),
        Some(Value::String(s)) => short(s, 400),
        Some(v) => short(&v.to_string(), 400),
    };
    let all: Vec<(String, String, String)> = keys.into_iter().filter(|k| ao.get(*k) != bo.get(*k)).map(|k| (k.clone(), show(ao.get(k)), show(bo.get(k)))).collect();
    if all.iter().all(|(k, _, _)| k == "x" || k == "y" || k == "w" || k == "h") {
        return all;
    }
    all.into_iter().filter(|(k, _, _)| !matches!(k.as_str(), "x" | "y" | "w" | "h")).collect()
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

fn short_json(v: &Value) -> String {
    short(&v.to_string(), 200)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Value> {
        serde_json::from_value(json!([
            { "id": "t1", "type": "tab", "label": "Forni" },
            { "id": "t2", "type": "tab", "label": "Allarmi" },
            { "id": "b1", "type": "mqtt-broker", "name": "Broker" },
            { "id": "n1", "type": "mqtt in", "z": "t1", "broker": "b1", "topic": "forni/#", "wires": [["n2"]] },
            { "id": "n2", "type": "function", "z": "t1", "name": "Calcola", "func": "return msg;", "wires": [[]] },
            { "id": "n3", "type": "debug", "z": "t2", "wires": [] },
        ]))
        .unwrap()
    }

    #[test]
    fn flows_v1_and_v2() {
        let f = parse_flows(json!({ "rev": "abc", "flows": [{ "id": "a", "type": "tab" }] })).unwrap();
        assert_eq!((f.rev.as_str(), f.nodes.len()), ("abc", 1));
        assert_eq!(parse_flows(json!([{ "id": "a" }])).unwrap().rev, "");
        assert!(parse_flows(json!("x")).is_err());
    }

    #[test]
    fn summary_counts_nodes_per_flow() {
        let (s, config) = summary(&sample());
        assert_eq!(s.iter().map(|f| (f.label.as_str(), f.nodes)).collect::<Vec<_>>(), vec![("Forni", 2), ("Allarmi", 1)]);
        assert_eq!(config, 1);
        assert_eq!(s[0].types["function"], 1);
    }

    #[test]
    fn flow_by_label_with_its_config_nodes() {
        let f = flow_nodes(&sample(), "forni").unwrap();
        assert_eq!(f.iter().map(id_of).collect::<Vec<_>>(), vec!["t1", "n1", "n2", "b1"]);
        assert!(flow_nodes(&sample(), "nessuno").is_err());
    }

    #[test]
    fn merge_upserts_by_id_and_keeps_the_rest() {
        let changed: Vec<Value> = serde_json::from_value(json!([
            { "id": "n2", "type": "function", "z": "t1", "name": "Calcola", "func": "msg.payload *= 2;\nreturn msg;", "wires": [["n4"]] },
            { "id": "n4", "type": "debug", "z": "t1", "wires": [] },
        ]))
        .unwrap();
        let out = merge(&sample(), &changed, &[]).unwrap();
        // n1 stays (not sent is not deleted), n2 in its place, n4 added at the end.
        assert_eq!(out.iter().map(id_of).collect::<Vec<_>>(), vec!["t1", "t2", "b1", "n1", "n2", "n3", "n4"]);
        let d = diff(&sample(), &out);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].label.as_str(), d[0].added.len(), d[0].removed.len(), d[0].changed.len()), ("Forni", 1, 0, 1));
        assert_eq!(d[0].changed[0].fields.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), vec!["func", "wires"]);
        assert!(d[0].dangling.is_empty());
        // Renaming a tab changes only the tab.
        let out = merge(&sample(), &[json!({ "id": "t1", "type": "tab", "label": "Forni 2" })], &[]).unwrap();
        assert_eq!(out.len(), sample().len());
        assert_eq!(diff(&sample(), &out)[0].changed[0].fields[0].0, "label");
    }

    #[test]
    fn merge_adds_a_tab_and_removes_one() {
        let changed: Vec<Value> = serde_json::from_value(json!([
            { "id": "t3", "type": "tab", "label": "Nuovo" },
            { "id": "n5", "type": "inject", "z": "t3", "wires": [["manca"]] },
        ]))
        .unwrap();
        let out = merge(&sample(), &changed, &["t2".into(), "n1".into()]).unwrap();
        assert_eq!(out.iter().map(id_of).collect::<Vec<_>>(), vec!["t1", "b1", "n2", "t3", "n5"]);
        let d = diff(&sample(), &out);
        let status: Vec<(&str, &str)> = d.iter().map(|f| (f.label.as_str(), f.status.as_str())).collect();
        assert_eq!(status, vec![("Forni", "changed"), ("Nuovo", "added"), ("Allarmi", "removed")]);
        assert_eq!(d[1].dangling, vec!["inject → manca"]);
    }

    #[test]
    fn merge_refuses_bad_proposals() {
        let bad: Vec<Value> = serde_json::from_value(json!([{ "id": "x", "type": "debug", "z": "nope" }])).unwrap();
        assert!(merge(&sample(), &bad, &[]).is_err());
        assert!(merge(&sample(), &[], &["zzz".into()]).is_err());
        let noid: Vec<Value> = serde_json::from_value(json!([{ "type": "debug", "z": "t1" }])).unwrap();
        assert!(merge(&sample(), &noid, &[]).is_err());
        let creds = vec![json!({ "id": "b1", "type": "mqtt-broker", "credentials": { "password": "x" } })];
        assert!(merge(&sample(), &creds, &[]).is_err());
        let masked = vec![json!({ "id": "n2", "type": "function", "z": "t1", "func": "msg.to = '•••';" })];
        assert!(merge(&sample(), &masked, &[]).is_err());
        // A node moved into a tab being removed.
        let into_removed = vec![json!({ "id": "n1", "type": "mqtt in", "z": "t2" })];
        assert!(merge(&sample(), &into_removed, &["t2".into()]).is_err());
        // Moving n3 from t2 to t1: one copy, in its place.
        let out = merge(&sample(), &[json!({ "id": "n3", "type": "debug", "z": "t1" })], &[]).unwrap();
        assert_eq!(out.iter().filter(|n| id_of(n) == "n3").count(), 1);
        assert_eq!(z_of(&out[5]), Some("t1"));
    }

    #[test]
    fn config_node_replaced_in_place() {
        let changed: Vec<Value> = serde_json::from_value(json!([{ "id": "b1", "type": "mqtt-broker", "name": "Broker", "broker": "10.0.0.5" }])).unwrap();
        let out = merge(&sample(), &changed, &[]).unwrap();
        assert_eq!(out.iter().map(id_of).collect::<Vec<_>>(), sample().iter().map(id_of).collect::<Vec<_>>());
        let d = diff(&sample(), &out);
        assert_eq!((d[0].id.as_str(), d[0].changed[0].fields[0].0.as_str()), ("", "broker"));
    }

    fn known() -> HashSet<String> {
        ["mqtt in", "mqtt-broker", "function", "debug", "inject"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn check_blocks_only_what_the_change_brings() {
        let info: HashMap<String, crate::nodered_help::TypeInfo> = HashMap::new();
        let touched: HashSet<String> = ["n9".to_string()].into();
        let mut after = sample();
        after.push(json!({ "id": "n9", "type": "mqtt-in", "z": "t1", "wires": [["manca"]] }));
        let c = check(&sample(), &after, &touched, &known(), &info);
        assert_eq!(c.errors.len(), 2, "{:?}", c.errors);
        assert!(c.errors[0].contains("«mqtt-in» non è installato") && c.errors[0].contains("mqtt in"), "{}", c.errors[0]);
        assert!(c.errors[1].contains("«manca»"));
        // A wire already broken before is not the change's fault.
        let mut before = sample();
        before[4]["wires"] = json!([["vecchio"]]);
        let mut after = before.clone();
        after[5]["name"] = json!("x");
        assert!(check(&before, &after, &touched, &known(), &info).errors.is_empty());
        // subflow instances are known when the subflow exists.
        let mut after = sample();
        after.push(json!({ "id": "sf", "type": "subflow", "name": "S", "out": [{}, {}] }));
        after.push(json!({ "id": "n9", "type": "subflow:sf", "z": "t1", "wires": [[]] }));
        let c = check(&sample(), &after, &touched, &known(), &info);
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        assert!(c.warnings[0].contains("2 uscite"), "{:?}", c.warnings);
    }

    #[test]
    fn check_warns_on_properties() {
        let mqtt = crate::nodered_help::register_info(include_str!("../../tests/fixtures/nodered/mqtt.html"), "mqtt in").unwrap();
        let info: HashMap<String, crate::nodered_help::TypeInfo> = [("mqtt in".to_string(), mqtt)].into();
        let touched: HashSet<String> = ["n1".to_string()].into();
        let mut after = sample();
        after[3]["broker"] = json!("n2");
        after[3]["datatype"] = json!("");
        let c = check(&sample(), &after, &touched, &known(), &info);
        assert!(c.errors.is_empty());
        assert!(c.warnings.iter().any(|w| w.contains("«datatype» è obbligatoria")), "{:?}", c.warnings);
        assert!(c.warnings.iter().any(|w| w.contains("è un function e non un mqtt-broker")), "{:?}", c.warnings);
        after[3]["broker"] = json!("nessuno");
        assert!(check(&sample(), &after, &touched, &known(), &info).warnings.iter().any(|w| w.contains("non esiste")));
    }

    #[test]
    fn new_nodes_get_a_place() {
        let mut after = sample();
        after[3]["x"] = json!(100);
        after[3]["y"] = json!(40);
        after.push(json!({ "id": "a", "type": "inject", "z": "t1", "wires": [["b"]] }));
        after.push(json!({ "id": "b", "type": "debug", "z": "t1", "wires": [] }));
        after.push(json!({ "id": "c", "type": "debug", "z": "t2", "x": 5, "y": 5, "wires": [] }));
        assert_eq!(place_new(&sample(), &mut after), 2);
        assert_eq!((after[6]["x"].as_f64(), after[6]["y"].as_f64()), (Some(320.0), Some(40.0)));
        assert_eq!((after[7]["x"].as_f64(), after[7]["y"].as_f64()), (Some(520.0), Some(40.0)));
        assert_eq!(after[8]["x"], json!(5));
    }

    #[test]
    fn moved_nodes_only_show_the_layout() {
        let mut after = sample();
        after[4]["x"] = json!(300);
        let d = diff(&sample(), &after);
        assert_eq!(d[0].changed[0].fields.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), vec!["x"]);
    }
}
