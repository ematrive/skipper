//! «Server MCP» of the user (Tracker, progetto-x…): other MCP servers, entered in Skipper or
//! imported from Claude Code (`~/.claude.json`). The Assistente's chat gets every server switched
//! on, with no confirmation (the user's choice), and «Servizi MCP» calls their tools directly
//! (http only, see `client`). The list lives in the settings; each server's configuration (URL
//! and headers with the token, or command, args and env) as Claude Code writes it, in the vault.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SETTING: &str = "mcp_servers";
const SECRET_KIND: &str = "mcp";
/// Skipper's own server: in the chat (`external::CHAT_NAME`) and in Claude Code (`external::NAME`).
const RESERVED: [&str; 2] = [super::external::CHAT_NAME, super::external::NAME];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// "http", "sse" or "stdio".
    pub kind: String,
    /// The URL (http, sse) or the command (stdio), to show.
    pub target: String,
    /// Imported from Claude Code.
    #[serde(default)]
    pub imported: bool,
    /// The configuration still holds `${VAR}` (Skipper does not have the shell's variables).
    #[serde(default)]
    pub env_vars: bool,
    /// An `Authorization` header is there.
    #[serde(default)]
    pub auth: bool,
    /// The tools not in `perms`: "allow" (chat, boxes and actions use them freely) or "ask".
    #[serde(default = "allow")]
    pub default_perm: String,
    /// Tool → "allow", "ask" or "deny".
    #[serde(default)]
    pub perms: std::collections::BTreeMap<String, String>,
}

fn allow() -> String {
    "allow".into()
}

pub const PERMS: &[&str] = &["allow", "ask", "deny"];

impl McpServer {
    /// What may be done with a tool: "allow", "ask" or "deny".
    pub fn perm(&self, tool: &str) -> &str {
        self.perms.get(tool).map(String::as_str).unwrap_or(if self.default_perm == "ask" { "ask" } else { "allow" })
    }

    /// The rules of Claude Code's settings for this server (allow, ask, deny).
    pub fn rules(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let p = |t: &str| format!("mcp__{}__{t}", self.name);
        let of = |v: &str| self.perms.iter().filter(|(_, x)| x.as_str() == v).map(|(t, _)| p(t)).collect::<Vec<_>>();
        let mut allow = of("allow");
        if self.default_perm != "ask" {
            allow = vec![p("*")];
        }
        (allow, of("ask"), of("deny"))
    }
}

/// What the form sends: `config` (JSON as in Claude Code) wins over `url` and `token`;
/// `token` None keeps the one saved, "" removes it.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerInput {
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub url: Option<String>,
    pub token: Option<String>,
    pub config: Option<String>,
}

pub async fn list(store: &crate::store::Store) -> Vec<McpServer> {
    store.get_setting::<Vec<McpServer>>(SETTING).await.ok().flatten().unwrap_or_default()
}

async fn save_list(store: &crate::store::Store, v: &[McpServer]) -> Result<()> {
    store.set_setting(SETTING, Some(&v.to_vec())).await
}

/// The configuration of a server, from the vault.
pub async fn config(id: &str) -> Result<Value> {
    let raw = crate::secrets::get(id, SECRET_KIND).await?.context("configurazione del server MCP non trovata: salvalo di nuovo")?;
    serde_json::from_str(&raw).context("configurazione del server MCP non valida")
}

/// The configuration as text (for «Modifica» → JSON).
pub async fn config_text(id: &str) -> Result<String> {
    Ok(serde_json::to_string_pretty(&config(id).await?)?)
}

/// The servers switched on, with their configuration (name → config) for the chat; the ones
/// whose configuration cannot be read are left out.
pub async fn enabled_configs(store: &crate::store::Store) -> Vec<(String, Value)> {
    let mut out = vec![];
    for s in list(store).await.into_iter().filter(|s| s.enabled) {
        match config(&s.id).await {
            Ok(c) => out.push((s.name, c)),
            Err(e) => log::warn!("server MCP {}: {e:#}", s.name),
        }
    }
    out
}

/// A name Claude Code takes as is (`mcp__<name>__<tool>`): letters, digits, `-` and `_`, no `__`.
pub fn sanitize_name(raw: &str) -> String {
    let mut s: String = raw.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches(|c| c == '-' || c == '_').to_string();
    if s.is_empty() { "server".into() } else { s }
}

fn check_name(name: &str, others: &[McpServer], id: Option<&str>) -> Result<()> {
    if name.is_empty() {
        bail!("dai un nome al server");
    }
    if sanitize_name(name) != name {
        bail!("nome non valido: solo lettere, cifre, «-» e «_» (per esempio {})", sanitize_name(name));
    }
    if RESERVED.iter().any(|r| name.eq_ignore_ascii_case(r)) {
        bail!("«{name}» è il nome di Skipper stesso: scegline un altro");
    }
    if others.iter().any(|s| Some(s.id.as_str()) != id && s.name.eq_ignore_ascii_case(name)) {
        bail!("c'è già un server MCP «{name}»");
    }
    Ok(())
}

/// Checks a configuration and makes its `type` explicit; returns it with kind and target.
pub fn normalize(cfg: Value) -> Result<(Value, String, String)> {
    let Value::Object(mut o) = cfg else { bail!("la configurazione deve essere un oggetto JSON") };
    let s = |o: &serde_json::Map<String, Value>, k: &str| o.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    let kind = match s(&o, "type").as_str() {
        "" if o.contains_key("command") => "stdio".to_string(),
        "" => "http".to_string(),
        "streamable-http" | "streamableHttp" => "http".to_string(),
        k @ ("http" | "sse" | "stdio") => k.to_string(),
        k => bail!("tipo di server MCP non previsto: {k} (http, sse o stdio)"),
    };
    // What is shown (and kept in the settings, in clear): never arguments or a query, which may hold a token.
    let target = if kind == "stdio" {
        let c = s(&o, "command");
        if c.is_empty() {
            bail!("manca il comando del server (\"command\")");
        }
        c
    } else {
        let u = s(&o, "url");
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            bail!("URL non valido: deve cominciare con http:// o https://");
        }
        if let Some(h) = o.get("headers")
            && !h.as_object().is_some_and(|h| h.values().all(Value::is_string))
        {
            bail!("\"headers\" deve essere un oggetto di stringhe");
        }
        u.split(['?', '#']).next().unwrap_or("").to_string()
    };
    o.insert("type".into(), json!(kind));
    Ok((Value::Object(o), kind, target))
}

fn has_env_vars(cfg: &Value) -> bool {
    cfg.to_string().contains("${")
}

fn has_auth(cfg: &Value) -> bool {
    cfg.get("headers").and_then(Value::as_object).is_some_and(|h| h.keys().any(|k| k.eq_ignore_ascii_case("authorization")))
}

fn entry(id: String, name: String, enabled: bool, imported: bool, cfg: &Value, kind: String, target: String) -> McpServer {
    McpServer { id, name, enabled, kind, target, imported, env_vars: has_env_vars(cfg), auth: has_auth(cfg), default_perm: allow(), perms: Default::default() }
}

/// `Authorization: Bearer …` set (token not empty) or removed ("").
fn set_token(cfg: &mut Value, token: &str) {
    let o = cfg.as_object_mut().expect("object");
    let headers = o.entry("headers").or_insert_with(|| json!({}));
    let Some(h) = headers.as_object_mut() else { return };
    h.retain(|k, _| !k.eq_ignore_ascii_case("authorization"));
    let t = token.trim();
    if !t.is_empty() {
        let v = if t.to_ascii_lowercase().starts_with("bearer ") { t.to_string() } else { format!("Bearer {t}") };
        h.insert("Authorization".into(), json!(v));
    }
    if h.is_empty() {
        o.remove("headers");
    }
}

/// Saves a server from the form (new when `id` is None); returns the list.
pub async fn save(store: &crate::store::Store, input: ServerInput) -> Result<Vec<McpServer>> {
    let mut all = list(store).await;
    let name = input.name.trim().to_string();
    check_name(&name, &all, input.id.as_deref())?;
    let old = input.id.as_deref().and_then(|id| all.iter().position(|s| s.id == id));
    if input.id.is_some() && old.is_none() {
        bail!("server MCP non trovato");
    }
    let mut cfg = if let Some(c) = input.config.as_deref().filter(|c| !c.trim().is_empty()) {
        serde_json::from_str::<Value>(c).context("JSON della configurazione non valido")?
    } else if let Some(u) = input.url.as_deref() {
        let mut c = match old {
            Some(i) => config(&all[i].id).await.ok().filter(|c| c.get("type").and_then(Value::as_str) != Some("stdio")).unwrap_or_else(|| json!({ "type": "http" })),
            None => json!({ "type": "http" }),
        };
        c["url"] = json!(u.trim());
        c
    } else if let Some(i) = old {
        config(&all[i].id).await?
    } else {
        bail!("manca l'URL del server");
    };
    if let Some(t) = &input.token
        && cfg.is_object()
    {
        set_token(&mut cfg, t);
    }
    let (cfg, kind, target) = normalize(cfg)?;
    let id = input.id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    crate::secrets::set(&id, SECRET_KIND, &cfg.to_string()).await?;
    let imported = old.is_some_and(|i| all[i].imported);
    let mut e = entry(id, name, input.enabled, imported, &cfg, kind, target);
    if let Some(i) = old {
        // The permissions stay with the server.
        e.default_perm = all[i].default_perm.clone();
        e.perms = all[i].perms.clone();
    }
    match old {
        Some(i) => all[i] = e,
        None => all.push(e),
    }
    save_list(store, &all).await?;
    Ok(all)
}

/// The permissions of a server's tools (`perms` replaces the old ones; "allow" for a tool whose
/// default is already allow is kept, so a later default change does not touch it).
pub async fn set_perms(store: &crate::store::Store, id: &str, default_perm: &str, perms: std::collections::BTreeMap<String, String>) -> Result<Vec<McpServer>> {
    if !matches!(default_perm, "allow" | "ask") {
        bail!("permesso predefinito non valido: allow o ask");
    }
    if let Some((t, p)) = perms.iter().find(|(_, p)| !PERMS.contains(&p.as_str())) {
        bail!("permesso non valido per {t}: {p}");
    }
    let mut all = list(store).await;
    let s = all.iter_mut().find(|s| s.id == id).context("server MCP non trovato")?;
    s.default_perm = default_perm.to_string();
    s.perms = perms;
    save_list(store, &all).await?;
    Ok(all)
}

/// Records a call to a server in «Registro» (by its name or id; unknown servers are skipped).
#[allow(clippy::too_many_arguments)]
pub async fn record(store: &crate::store::Store, server: &str, tool: &str, origin: &str, args: &Value, ok: bool, error: Option<&str>, ms: Option<i64>, preview: Option<&str>) {
    let Some(s) = list(store).await.into_iter().find(|s| s.id == server || s.name == server) else { return };
    let a = args.to_string();
    let c = crate::store::McpCallNew { server_id: &s.id, server_name: &s.name, tool, origin, args: &a, ok, error, ms, preview };
    if let Err(e) = store.add_mcp_call(&c).await {
        log::warn!("registro MCP: {e:#}");
    }
}

/// One tool's permission (the others unchanged).
pub async fn set_perm(store: &crate::store::Store, id: &str, tool: &str, perm: &str) -> Result<Vec<McpServer>> {
    let s = list(store).await.into_iter().find(|s| s.id == id).context("server MCP non trovato")?;
    let mut perms = s.perms.clone();
    perms.insert(tool.to_string(), perm.to_string());
    set_perms(store, id, &s.default_perm, perms).await
}

pub async fn set_enabled(store: &crate::store::Store, id: &str, enabled: bool) -> Result<Vec<McpServer>> {
    let mut all = list(store).await;
    let s = all.iter_mut().find(|s| s.id == id).context("server MCP non trovato")?;
    s.enabled = enabled;
    save_list(store, &all).await?;
    Ok(all)
}

pub async fn delete(store: &crate::store::Store, id: &str) -> Result<Vec<McpServer>> {
    let mut all = list(store).await;
    all.retain(|s| s.id != id);
    save_list(store, &all).await?;
    crate::secrets::delete(id, SECRET_KIND).await?;
    Ok(all)
}

/// A server found in Claude Code's configuration (no header values: they hold the tokens).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidate {
    /// `name`, or `project#name` for a server of one project.
    pub key: String,
    pub name: String,
    pub kind: String,
    pub target: String,
    pub project: Option<String>,
    /// A server with this name is already in Skipper (importing updates it).
    pub exists: bool,
    pub env_vars: bool,
    pub auth: bool,
    /// Why it cannot be imported.
    pub error: Option<String>,
}

fn claude_json() -> Result<Value> {
    let p = dirs::home_dir().context("cartella home non trovata")?.join(".claude.json");
    let raw = std::fs::read_to_string(&p).with_context(|| format!("{} non trovato: Claude Code non è configurato su questo Mac", p.display()))?;
    serde_json::from_str(&raw).with_context(|| format!("{} non è JSON valido", p.display()))
}

/// The servers of `~/.claude.json`: user scope (`mcpServers`) and per project
/// (`projects.<path>.mcpServers`); Skipper itself (`connector`) is left out.
fn scan(v: &Value) -> Vec<(String, Option<String>, String, Value)> {
    let mut out = vec![];
    let mut add = |project: Option<&str>, servers: Option<&Value>| {
        for (name, cfg) in servers.and_then(Value::as_object).into_iter().flatten() {
            if RESERVED.iter().any(|r| sanitize_name(name).eq_ignore_ascii_case(r)) {
                continue;
            }
            let key = match project {
                Some(p) => format!("{p}#{name}"),
                None => name.clone(),
            };
            out.push((key, project.map(str::to_string), name.clone(), cfg.clone()));
        }
    };
    add(None, v.get("mcpServers"));
    for (p, pv) in v.get("projects").and_then(Value::as_object).into_iter().flatten() {
        add(Some(p), pv.get("mcpServers"));
    }
    out
}

fn candidates(v: &Value, existing: &[McpServer]) -> Vec<ImportCandidate> {
    scan(v)
        .into_iter()
        .map(|(key, project, name, cfg)| {
            let clean = sanitize_name(&name);
            let exists = existing.iter().any(|s| s.name.eq_ignore_ascii_case(&clean));
            let (env_vars, auth) = (has_env_vars(&cfg), has_auth(&cfg));
            match normalize(cfg) {
                Ok((_, kind, target)) => ImportCandidate { key, name: clean, kind, target, project, exists, env_vars, auth, error: None },
                Err(e) => ImportCandidate { key, name: clean, kind: String::new(), target: String::new(), project, exists, env_vars, auth, error: Some(format!("{e:#}")) },
            }
        })
        .collect()
}

/// What can be imported from Claude Code.
pub async fn import_scan(store: &crate::store::Store) -> Result<Vec<ImportCandidate>> {
    Ok(candidates(&claude_json()?, &list(store).await))
}

/// Imports the servers chosen (`keys` of `import_scan`): a server with the same name is
/// updated, the others are added switched on. Returns the list.
pub async fn import_apply(store: &crate::store::Store, keys: &[String]) -> Result<Vec<McpServer>> {
    import_from(store, &claude_json()?, keys).await
}

async fn import_from(store: &crate::store::Store, v: &Value, keys: &[String]) -> Result<Vec<McpServer>> {
    let mut all = list(store).await;
    let mut added: Vec<String> = vec![];
    for (key, _, name, cfg) in scan(v) {
        if !keys.contains(&key) {
            continue;
        }
        let Ok((cfg, kind, target)) = normalize(cfg) else { continue };
        let mut name = sanitize_name(&name);
        // Two servers with one name in this import (two projects): the second gets a suffix.
        if added.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
            let base = name.clone();
            let mut n = 2;
            while added.iter().chain(all.iter().map(|s| &s.name)).any(|a| a.eq_ignore_ascii_case(&name)) {
                name = format!("{base}-{n}");
                n += 1;
            }
        }
        match all.iter().position(|s| s.name.eq_ignore_ascii_case(&name)) {
            Some(i) => {
                crate::secrets::set(&all[i].id, SECRET_KIND, &cfg.to_string()).await?;
                let s = &all[i];
                let (dp, perms) = (s.default_perm.clone(), s.perms.clone());
                all[i] = entry(s.id.clone(), s.name.clone(), s.enabled, true, &cfg, kind, target);
                all[i].default_perm = dp;
                all[i].perms = perms;
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                crate::secrets::set(&id, SECRET_KIND, &cfg.to_string()).await?;
                all.push(entry(id, name.clone(), true, true, &cfg, kind, target));
            }
        }
        added.push(name);
    }
    save_list(store, &all).await?;
    Ok(all)
}

/// A box of a server's dashboard in «Servizi MCP» («I miei task in corso»): a tool with its
/// form's values (`{{nome}}` asked when it runs), how to show the result and its size. The list
/// order is the dashboard's order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedCall {
    pub id: String,
    /// The server whose page shows the box; empty for a box of a personal dashboard (`board`).
    #[serde(default)]
    pub server_id: String,
    /// The personal dashboard («Dashboard» → its pill) the box is on (`boards`); empty on a server's page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub board: String,
    pub title: String,
    pub tool: String,
    #[serde(default)]
    pub values: std::collections::BTreeMap<String, String>,
    /// "auto", "table", "list" or "text".
    #[serde(default = "auto")]
    pub view: String,
    /// Width and height: 1 small, 2 medium, 3 large.
    #[serde(default = "two")]
    pub w: u8,
    #[serde(default = "two")]
    pub h: u8,
    /// A size dragged by its corner, in the grid's 6 columns and 52 px rows: wins over w/h.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gw: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gh: Option<u8>,
    /// Run again every so many minutes while the page is open (0: only by hand).
    #[serde(default)]
    pub refresh_min: u32,
    /// A box built by Claude (page chat): calls and a transformation, run by Skipper without Claude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<Recipe>,
    /// How its table is shown (`{ zebra, dense, sort: { col, dir }, hidden: [] }`), kept as the page sends it.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub table: Value,
    /// Buttons on each row: `[{ label, tool, args: { param: "{{campo}}" | value }, confirm? }]`.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub actions: Value,
    /// An alert (personal dashboards only): the box runs in the background (`board_alerts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<BoxAlert>,
}

/// «Avvisa se…»: `check` is the body of a JavaScript function of `value` (the transformation's
/// result) and `results`, run with the box every `every_min` minutes, also with the dashboard
/// closed: a non-empty string (the message) or `true` when the user is to be told, else nothing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BoxAlert {
    /// What it watches, for the user («Avvisa se gli ordini di oggi sono meno di 10»).
    pub text: String,
    pub check: String,
    #[serde(default = "alert_every")]
    pub every_min: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn alert_every() -> u32 {
    15
}
fn yes() -> bool {
    true
}

impl BoxAlert {
    pub fn check(&mut self) -> Result<()> {
        self.text = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.text.is_empty() {
            bail!("l'avviso vuole «text»: cosa controlla, in una frase per l'utente («Avvisa se…»)");
        }
        if self.text.chars().count() > 200 {
            bail!("«text» dell'avviso troppo lungo (al massimo 200 caratteri)");
        }
        if self.check.trim().is_empty() {
            bail!("l'avviso vuole «check»: il corpo di una funzione JavaScript di value e results");
        }
        if self.check.len() > 4000 {
            bail!("«check» dell'avviso troppo lungo");
        }
        if self.every_min < 5 || self.every_min > 1440 {
            bail!("«everyMin» dell'avviso va da 5 a 1440 minuti");
        }
        Ok(())
    }
}

/// Checks the actions of a box: a list of `{label, tool, args?, server?}` (`server` the MCP server's
/// id, needed on a personal dashboard unless the action only opens a link).
pub fn check_actions(v: &Value, board: bool) -> Result<()> {
    if v.is_null() {
        return Ok(());
    }
    let Some(a) = v.as_array() else { bail!("«actions» deve essere un elenco") };
    if a.len() > 6 {
        bail!("al massimo 6 azioni per box");
    }
    for x in a {
        let s = |k: &str| x.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
        if s("label").is_empty() || s("tool").is_empty() {
            bail!("ogni azione vuole «label» e «tool»");
        }
        if x.get("args").is_some_and(|a| !a.is_object()) {
            bail!("«args» di un'azione deve essere un oggetto");
        }
        let link = x.get("args").and_then(Value::as_object).is_some_and(|a| a.len() == 1 && a.contains_key("url"));
        if board && !link && s("server").is_empty() {
            bail!("nelle dashboard ogni azione indica il server MCP del suo strumento («server»)");
        }
    }
    Ok(())
}

/// What a box built by Claude does: the MCP calls (`server` "skipper" for Skipper's own
/// `worklog_hours`, empty for the dashboard's server; `{{oggi}}`, `{{ieri}}`, `{{lunedi}}`,
/// `{{inizio_mese}}` in the arguments become dates), then `transform`, the body of a JavaScript
/// function of `results` run in a sandbox without network, whose value is drawn as `render`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub calls: Vec<RecipeCall>,
    #[serde(default)]
    pub transform: String,
    pub render: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeCall {
    /// "" the page's server, "skipper" Skipper itself, else the id of an MCP server (dashboards).
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub args: Value,
    /// A saved GET of the personal API collection («Questo Mac → API»), in place of a tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<ApiSource>,
}

/// A request of the personal API collection called by a box (`boards::api_call`): only reads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApiSource {
    /// The request's id.
    pub request: String,
    /// The environment's id (its variables and secrets).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub query: serde_json::Map<String, Value>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub path_params: serde_json::Map<String, Value>,
}

/// Where a recipe is: on a server's page (`server` "" means that server) or on a personal
/// dashboard (every call names its source).
pub enum Scope<'a> {
    Page,
    Board(&'a [McpServer]),
}

/// The dates a recipe may use in its arguments (`recipe.ts` `resolveDates`).
pub const DATES: &[&str] = &["oggi", "ieri", "lunedi", "inizio_mese"];

/// `{{…}}` other than a date: in an API call it could pull a variable of the environment (a token) into the request.
fn only_dates(v: &Value) -> bool {
    match v {
        Value::String(s) => {
            let mut rest = s.as_str();
            while let Some(i) = rest.find("{{") {
                let after = &rest[i + 2..];
                let Some(j) = after.find("}}") else { return false };
                if !DATES.contains(&after[..j].trim()) && !super::boards::is_var_ref(&after[..j]) {
                    return false;
                }
                rest = &after[j + 2..];
            }
            !rest.contains("{{")
        }
        Value::Array(a) => a.iter().all(only_dates),
        Value::Object(o) => o.iter().all(|(k, v)| !k.contains("{{") && only_dates(v)),
        _ => true,
    }
}

pub const RENDERS: &[&str] = &["table", "list", "kpi", "markdown", "bar", "line", "donut", "progress", "timeline", "status"];

impl Recipe {
    pub fn check(&self, scope: Scope) -> Result<()> {
        if self.calls.is_empty() || self.calls.len() > 8 {
            bail!("da 1 a 8 chiamate");
        }
        if !RENDERS.contains(&self.render.as_str()) {
            bail!("render non previsto: {} (uno di {})", self.render, RENDERS.join(", "));
        }
        for c in &self.calls {
            match (&c.api, c.tool.trim().is_empty()) {
                (Some(_), false) => bail!("una chiamata usa uno strumento («tool») oppure una richiesta API («api»), non tutti e due"),
                (None, true) => bail!("ogni chiamata vuole il nome dello strumento (o una richiesta API in «api»)"),
                _ => {}
            }
            if let Some(a) = &c.api {
                if matches!(scope, Scope::Page) {
                    bail!("le richieste API si usano solo nelle dashboard personali");
                }
                if a.request.trim().is_empty() {
                    bail!("manca la richiesta API («api.request»)");
                }
                if !a.query.values().all(only_dates) || !a.path_params.values().all(only_dates) || a.query.keys().any(|k| k.contains("{{")) {
                    bail!("in «query» e «pathParams» niente {{{{variabili}}}} dell'ambiente: solo valori, le date {{{{oggi}}}}, {{{{ieri}}}}, {{{{lunedi}}}}, {{{{inizio_mese}}}} e le variabili della dashboard {{{{var.nome}}}}");
                }
                continue;
            }
            if let Scope::Board(servers) = scope {
                if c.server.is_empty() {
                    bail!("nelle dashboard ogni chiamata indica il suo server MCP («server»)");
                }
                if c.server != "skipper" {
                    let s = servers.iter().find(|s| s.id == c.server).ok_or_else(|| anyhow::anyhow!("server MCP «{}» inesistente", c.server))?;
                    if !s.enabled {
                        bail!("il server MCP «{}» è spento", s.name);
                    }
                    if s.kind != "http" {
                        bail!("«{}» è un server {}: Skipper non lo chiama da solo, quindi non può stare in un box (si usa solo in chat)", s.name, if s.kind == "stdio" { "avviato con un comando" } else { "SSE" });
                    }
                }
            }
        }
        if self.calls.iter().any(|c| c.server == "skipper" && !SKIPPER_BOX_TOOLS.contains(&c.tool.as_str())) {
            bail!("da Skipper si possono chiamare solo {}", SKIPPER_BOX_TOOLS.join(", "));
        }
        if self.transform.len() > 20_000 {
            bail!("trasformazione troppo lunga");
        }
        Ok(())
    }
}

fn auto() -> String {
    "auto".into()
}
fn two() -> u8 {
    2
}

const SAVED: &str = "mcp_saved_calls";

pub async fn saved_list(store: &crate::store::Store) -> Vec<SavedCall> {
    store.get_setting::<Vec<SavedCall>>(SAVED).await.ok().flatten().unwrap_or_default()
}

/// Adds or replaces (same id) a saved call; returns the list.
pub async fn saved_save(store: &crate::store::Store, mut c: SavedCall) -> Result<Vec<SavedCall>> {
    c.title = c.title.trim().to_string();
    c.gw = c.gw.map(|v| v.clamp(1, 6));
    c.gh = c.gh.map(|v| v.clamp(2, 14));
    if c.title.is_empty() {
        bail!("dai un nome alla chiamata");
    }
    if let Some(r) = &c.recipe {
        if c.board.is_empty() {
            r.check(Scope::Page)?;
            if !super::boards::used_vars(r).is_empty() {
                bail!("le variabili {{{{var.…}}}} ci sono solo nelle dashboard personali");
            }
        } else {
            r.check(Scope::Board(&list(store).await))?;
            let vars = super::boards::list(store).await.into_iter().find(|b| b.id == c.board).map(|b| b.vars).unwrap_or_default();
            if let Some(n) = super::boards::used_vars(r).into_iter().find(|n| !vars.iter().any(|v| &v.name == n)) {
                bail!("la variabile «{n}» non c'è nella dashboard: aggiungila prima con dashboard_set_vars");
            }
        }
    }
    if !c.board.is_empty() {
        c.server_id.clear();
        if c.recipe.is_none() {
            bail!("i box delle dashboard sono ricette");
        }
    }
    check_actions(&c.actions, !c.board.is_empty())?;
    if let Some(al) = &mut c.alert {
        if c.board.is_empty() {
            bail!("gli avvisi si mettono solo sui box delle dashboard personali");
        }
        al.check()?;
    }
    if c.id.is_empty() {
        c.id = uuid::Uuid::new_v4().to_string();
    }
    let mut all = saved_list(store).await;
    match all.iter().position(|x| x.id == c.id) {
        Some(i) => all[i] = c,
        None => all.push(c),
    }
    store.set_setting(SAVED, Some(&all)).await?;
    Ok(all)
}

/// The dashboard order: the boxes in `ids` in that order, the others where they were.
pub async fn saved_reorder(store: &crate::store::Store, ids: &[String]) -> Result<Vec<SavedCall>> {
    let mut all = saved_list(store).await;
    let pos: Vec<usize> = all.iter().enumerate().filter(|(_, c)| ids.contains(&c.id)).map(|(i, _)| i).collect();
    let mut moved: Vec<SavedCall> = ids.iter().filter_map(|id| all.iter().find(|c| &c.id == id).cloned()).collect();
    if moved.len() == pos.len() {
        for (slot, c) in pos.into_iter().zip(moved.drain(..)) {
            all[slot] = c;
        }
        store.set_setting(SAVED, Some(&all)).await?;
    }
    Ok(all)
}

pub async fn saved_delete(store: &crate::store::Store, id: &str) -> Result<Vec<SavedCall>> {
    let mut all = saved_list(store).await;
    all.retain(|x| x.id != id);
    store.set_setting(SAVED, Some(&all)).await?;
    Ok(all)
}


/// Skipper's own tools a box can call (server "skipper"): they only read, so a box with them
/// refreshes by itself and its alert runs with the dashboard closed.
pub const SKIPPER_BOX_TOOLS: [&str; 3] = [crate::worklog::tool::HOURS, crate::news::tool::READ, crate::news::tool::CATEGORIES];

/// A box's call to Skipper itself: its JSON as text.
pub async fn skipper_box_call(state: &crate::manager::AppState, tool: &str, args: &Value) -> Result<String> {
    if tool == crate::worklog::tool::HOURS {
        crate::worklog::tool::call(state, tool, args).await
    } else if crate::news::tool::NAMES.contains(&tool) {
        crate::news::tool::call(state, tool, args).await
    } else {
        bail!("da Skipper si possono chiamare solo {}", SKIPPER_BOX_TOOLS.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> crate::store::Store {
        let dir = std::env::temp_dir().join(format!("connector-mcp-servers-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::store::Store::open(&dir.join("t.db")).await.unwrap()
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name(" Progetto X "), "Progetto-X");
        assert_eq!(sanitize_name("a__b"), "a_b");
        assert_eq!(sanitize_name("@@"), "server");
        assert!(check_name("connector", &[], None).is_err());
        assert!(check_name("skipper", &[], None).is_err(), "the name of Skipper in Claude Code");
        assert!(check_name("tele scope", &[], None).is_err());
        assert!(check_name("tracker", &[], None).is_ok());
    }

    #[test]
    fn normalizes() {
        let (c, k, t) = normalize(json!({ "url": "https://t.example/mcp" })).unwrap();
        assert_eq!((k.as_str(), t.as_str(), c["type"].as_str()), ("http", "https://t.example/mcp", Some("http")));
        let (_, k, t) = normalize(json!({ "command": "npx", "args": ["-y", "x"] })).unwrap();
        assert_eq!((k.as_str(), t.as_str()), ("stdio", "npx"));
        let (c, _, t) = normalize(json!({ "url": "https://t.example/mcp?key=segreto" })).unwrap();
        assert_eq!((t.as_str(), c["url"].as_str()), ("https://t.example/mcp", Some("https://t.example/mcp?key=segreto")));
        assert!(normalize(json!({ "type": "http", "url": "ftp://x" })).is_err());
        assert!(normalize(json!({ "type": "ws", "url": "https://x" })).is_err());
        assert!(normalize(json!({ "url": "https://x", "headers": { "a": 1 } })).is_err());
        assert!(normalize(json!("x")).is_err());
    }

    #[tokio::test]
    async fn form_keeps_and_changes_the_token() {
        let st = store().await;
        let all = save(&st, ServerInput { name: "tracker".into(), enabled: true, url: Some("https://t.example/mcp".into()), token: Some("abc".into()), ..Default::default() }).await.unwrap();
        let id = all[0].id.clone();
        assert!(all[0].auth);
        assert_eq!(config(&id).await.unwrap()["headers"]["Authorization"], "Bearer abc");
        // A new URL, token untouched.
        save(&st, ServerInput { id: Some(id.clone()), name: "tracker".into(), enabled: true, url: Some("https://t2.example/mcp".into()), token: None, ..Default::default() }).await.unwrap();
        let c = config(&id).await.unwrap();
        assert_eq!((c["url"].as_str(), c["headers"]["Authorization"].as_str()), (Some("https://t2.example/mcp"), Some("Bearer abc")));
        // Token removed.
        let all = save(&st, ServerInput { id: Some(id.clone()), name: "tracker".into(), enabled: false, url: Some("https://t2.example/mcp".into()), token: Some("".into()), ..Default::default() }).await.unwrap();
        assert!(!all[0].auth && !all[0].enabled);
        assert!(config(&id).await.unwrap().get("headers").is_none());
        assert!(save(&st, ServerInput { name: "Tracker".into(), url: Some("https://x".into()), ..Default::default() }).await.is_err(), "same name");
        assert!(enabled_configs(&st).await.is_empty());
        set_enabled(&st, &id, true).await.unwrap();
        assert_eq!(enabled_configs(&st).await[0].0, "tracker");
        assert!(delete(&st, &id).await.unwrap().is_empty());
        assert!(config(&id).await.is_err());
    }

    #[tokio::test]
    async fn permissions() {
        let st = store().await;
        let all = save(&st, ServerInput { name: "tracker".into(), enabled: true, url: Some("https://t.example/mcp".into()), ..Default::default() }).await.unwrap();
        let id = all[0].id.clone();
        assert_eq!(all[0].perm("log_hours"), "allow", "as before: everything allowed");
        assert_eq!(all[0].rules(), (vec!["mcp__tracker__*".to_string()], vec![], vec![]));
        let all = set_perm(&st, &id, "log_hours", "ask").await.unwrap();
        let all2 = set_perm(&st, &id, "delete_task", "deny").await.unwrap();
        let s = &all2[0];
        assert_eq!((s.perm("log_hours"), s.perm("delete_task"), s.perm("list")), ("ask", "deny", "allow"));
        assert_eq!(s.rules(), (vec!["mcp__tracker__*".to_string()], vec!["mcp__tracker__log_hours".to_string()], vec!["mcp__tracker__delete_task".to_string()]));
        let _ = all;
        // Writes with confirmation: only the tools allowed one by one.
        let all = set_perms(&st, &id, "ask", [("list_tasks".to_string(), "allow".to_string())].into()).await.unwrap();
        assert_eq!((all[0].perm("list_tasks"), all[0].perm("other")), ("allow", "ask"));
        assert_eq!(all[0].rules().0, vec!["mcp__tracker__list_tasks".to_string()]);
        assert!(set_perms(&st, &id, "deny", Default::default()).await.is_err());
        // The permissions stay when the server is saved again.
        let all = save(&st, ServerInput { id: Some(id.clone()), name: "tracker".into(), enabled: true, url: Some("https://t2.example/mcp".into()), ..Default::default() }).await.unwrap();
        assert_eq!(all[0].default_perm, "ask");
    }

    #[tokio::test]
    async fn boxes_keep_their_order() {
        let st = store().await;
        let mk = |t: &str, srv: &str| SavedCall { id: String::new(), server_id: srv.into(), board: String::new(), title: t.into(), tool: "x".into(), values: Default::default(), view: auto(), w: 2, h: 2, gw: None, gh: None, refresh_min: 0, recipe: None, table: Value::Null, actions: Value::Null, alert: None };
        for (t, s) in [("a", "s1"), ("b", "s2"), ("c", "s1"), ("d", "s1")] {
            saved_save(&st, mk(t, s)).await.unwrap();
        }
        let all = saved_list(&st).await;
        let id = |t: &str| all.iter().find(|c| c.title == t).unwrap().id.clone();
        // The boxes of s1 reordered: s2's box stays where it was.
        let out = saved_reorder(&st, &[id("d"), id("a"), id("c")]).await.unwrap();
        assert_eq!(out.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["d", "b", "a", "c"]);
        // Old saved calls (no view/size) still read.
        let old: SavedCall = serde_json::from_value(json!({ "id": "1", "serverId": "s", "title": "t", "tool": "x" })).unwrap();
        assert_eq!((old.view.as_str(), old.w, old.h, old.refresh_min, old.table.is_null()), ("auto", 2, 2, 0, true));
    }

    #[tokio::test]
    async fn imports_from_claude_code() {
        let st = store().await;
        let v = json!({
            "mcpServers": {
                "tracker": { "type": "http", "url": "https://t.example/mcp", "headers": { "Authorization": "Bearer segreto" } },
                "connector": { "type": "http", "url": "http://127.0.0.1:47823/mcp" },
                "rotto": { "type": "ws" }
            },
            "projects": {
                "/Users/e/progetto": { "mcpServers": { "progetto x": { "command": "node", "args": ["srv.js"], "env": { "KEY": "${PROGETTO_KEY}" } } } },
                "/Users/e/altro": { "mcpServers": { "tracker": { "type": "http", "url": "https://t2.example/mcp" } } }
            }
        });
        let c = candidates(&v, &[]);
        assert_eq!(c.len(), 4, "connector is Skipper itself");
        assert!(!serde_json::to_string(&c).unwrap().contains("segreto"), "no header values");
        let t = c.iter().find(|x| x.key == "tracker").unwrap();
        assert!(t.auth && t.error.is_none() && t.project.is_none());
        assert!(c.iter().find(|x| x.key == "rotto").unwrap().error.is_some());
        let tr = c.iter().find(|x| x.key == "/Users/e/progetto#progetto x").unwrap();
        assert!(tr.env_vars && tr.kind == "stdio" && tr.name == "progetto-x");

        let keys: Vec<String> = c.iter().map(|x| x.key.clone()).collect();
        let all = import_from(&st, &v, &keys).await.unwrap();
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["tracker", "tracker-2", "progetto-x"]);
        assert!(all.iter().all(|s| s.imported && s.enabled));
        // Again: updated, not added.
        assert_eq!(import_from(&st, &v, &["tracker".to_string()]).await.unwrap().len(), 3);
        assert!(candidates(&v, &all).iter().find(|x| x.key == "tracker").unwrap().exists);
    }
}
