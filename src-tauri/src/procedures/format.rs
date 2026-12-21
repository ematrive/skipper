//! The procedure file: one TOML per procedure in the repository (`<repo>/procedure/<id>.toml`).
//!
//! ```toml
//! format = 1
//! id = "app-utente-nuovo"
//! version = "1.0.0"
//! title = "Nuovo utente"
//! requires_app = true
//!
//! [[params]]            # asked in the run dialog
//! name = "email"
//! type = "email"
//!
//! [[sources]]           # read-only, run before the dialog: they fill menus and preconditions
//! id = "options"
//! kind = "artisan"
//! command = "app:user-options --json"
//!
//! [[preconditions]]
//! value = "{{options.auth_mode}}"
//! equals = "standalone"
//!
//! [[steps]]
//! id = "create"
//! kind = "artisan"
//! command = "app:user-create --email={{email}} --password-stdin --json"
//! stdin = "{{password}}"
//! capture = "json"
//! expect = { json = { status = "created" } }
//!
//! [message]             # shown at the end, never saved
//! body = "…"
//! ```
//!
//! Secrets (`password` params, sensitive values of the `.env`) may only appear in `stdin`, in the
//! body of an `api` step and in the message: never in a command line, where `ps` and the shell
//! history of the server would see them, nor in the path of a request (web server logs).
//!
//! Format 2 adds the SinLog API (provisioning):
//!
//! ```toml
//! format = 2
//! [api]                 # optional: these are the defaults
//! base = "{{env.APP_URL}}"
//! token = "{{env.AUTH_PROVISIONING_API_TOKEN|or:env.AUTH_INTERNAL_API_TOKEN}}"
//!
//! [[sources]]
//! id = "env"
//! kind = "env"          # the .env of the app (sensitive values are secrets)
//!
//! [[sources]]
//! id = "meta"
//! kind = "api"          # GET, JSON
//! path = "/api/provisioning/v1/meta"
//!
//! [[steps]]
//! id = "create"
//! kind = "api"
//! method = "PUT"
//! path = "/api/provisioning/v1/users/{{username|url}}"
//! body = { email = "{{email}}", password = "{{password}}", profili = "{{profili|pairs:code,sections}}" }
//! capture = "json"
//! ```
//!
//! A body string that is a single `{{…}}` keeps the value's type (yes/no, list, object); keys
//! whose value is empty are left out.
//!
//! Format 3 adds the steps that always run (cleanup), even after a failed step, a cancelled
//! confirmation or «Ferma»:
//!
//! ```toml
//! format = 3
//! [[steps]]
//! title = "Ripristina i container"
//! command = "docker start {{stopped}}"
//! always = true
//! stop_on_fail = false
//! ```
use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::template;

pub const FORMAT: u32 = 3;
/// The first format with `api`/`env` sources and steps.
pub const FORMAT_API: u32 = 2;
/// The first format with `always` steps.
pub const FORMAT_ALWAYS: u32 = 3;
/// Names the engine puts in the context itself.
pub const RESERVED: &[&str] = &["app", "server", "run"];

fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn default_timeout() -> u64 {
    60
}
fn is_default_timeout(t: &u64) -> bool {
    *t == 60
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Production {
    /// Asks for an explicit confirmation (default).
    #[default]
    Confirm,
    /// Never on a production server.
    Forbid,
    /// Like any other server.
    Allow,
}

fn is_default_prod(p: &Production) -> bool {
    *p == Production::Confirm
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Procedure {
    pub format: u32,
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "is_default_prod")]
    pub production: Production,
    /// Needs the Laravel path of the server (`{app}`, `artisan` steps).
    #[serde(default, skip_serializing_if = "is_false")]
    pub requires_app: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preconditions: Vec<Precondition>,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    /// Where `api` sources and steps go, and with which token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<ApiConfig>,
}

fn default_base() -> String {
    "{{env.APP_URL}}".into()
}
fn default_token() -> String {
    // The core's rule (InternalTokenAuth::expectedToken in sinlog-v6/core): the dedicated token when
    // it is set, else the internal one (old cores, or new ones not configured yet).
    "{{env.AUTH_PROVISIONING_API_TOKEN|or:env.AUTH_INTERNAL_API_TOKEN}}".into()
}

/// The SinLog API of the server: called through the SSH tunnel (from the server itself).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ApiConfig {
    /// Base URL (template), usually the app's `APP_URL`.
    #[serde(default = "default_base")]
    pub base: String,
    /// Bearer token (template; a secret: only in the header).
    #[serde(default = "default_token")]
    pub token: String,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self { base: default_base(), token: default_token() }
    }
}

impl Procedure {
    pub fn api_config(&self) -> ApiConfig {
        self.api.clone().unwrap_or_default()
    }
}

/// A `.env` key whose value is a secret (masked, never in a command).
pub fn sensitive_key(k: &str) -> bool {
    let k = k.to_ascii_uppercase();
    ["TOKEN", "PASSWORD", "PASS", "SECRET", "KEY", "PRIVATE", "CREDENTIAL"].iter().any(|w| k.contains(w))
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    #[default]
    String,
    /// Several lines.
    Text,
    Email,
    Bool,
    /// One choice: `options` or `source`.
    Enum,
    /// Several choices from `source`; an item with `sections = true` (or `sub = true`) also gets
    /// sub-choices from `sub_source`. Each value renders as `value` or `value:sub1,sub2`.
    Multi,
    /// Secret: generated by Skipper (`generate`) or typed; only in `stdin` and the message.
    Password,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    #[serde(default = "default_len")]
    pub length: usize,
    #[serde(default, skip_serializing_if = "is_false")]
    pub symbols: bool,
}

fn default_len() -> usize {
    16
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(rename = "type", default)]
    pub kind: ParamType,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Value proposed from the other fields, e.g. `{{firstname|first|lower}}.{{lastname|lower|nospace}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggest: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    /// Fixed choices of an `enum`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// `<source id>.<path>` of a list: strings or objects with value (or code) and label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
    /// Regular expression the value must match (whole value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate: Option<Generate>,
    /// Field of a `source` item used as value (default `value`, then `code`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice_value: Option<String>,
    /// Template of a `source` item's label, on the item (`{{sezione}} · {{descrizione}}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice_label: Option<String>,
}

impl Param {
    pub fn label(&self) -> &str {
        if self.label.is_empty() {
            &self.name
        } else {
            &self.label
        }
    }
    pub fn is_secret(&self) -> bool {
        self.kind == ParamType::Password
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    /// Shell command on the server.
    #[default]
    Command,
    /// Shell script run as root (`sudo -n`, then the sudo password asked during the run).
    Sudo,
    /// `cd {app} && php artisan <command>`.
    Artisan,
    /// A pause: the user reads the note and goes on (or stops).
    Confirm,
    /// A request to the SinLog API (`method`, `path`, `body`), through the server.
    Api,
    /// Sources only: the `.env` of the app.
    Env,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Capture {
    #[default]
    None,
    /// stdout, trimmed.
    Text,
    /// The last line of stdout that is a JSON object (warnings before it don't matter).
    Json,
}

fn is_none_capture(c: &Capture) -> bool {
    *c == Capture::None
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub exit0: bool,
    /// stdout or stderr must contain it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// Paths of the captured JSON and the value they must have (compared as text).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub json: BTreeMap<String, String>,
}

impl Default for Expect {
    fn default() -> Self {
        Self { exit0: true, contains: None, json: BTreeMap::new() }
    }
}

fn is_default_expect(e: &Expect) -> bool {
    *e == Expect::default()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default)]
    pub kind: StepKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    /// Path of an `api` source (GET), after the base URL.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default, skip_serializing_if = "is_none_capture")]
    pub capture: Capture,
    /// Shown when the source fails (e.g. «aggiorna SinLog: manca il comando»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_message: Option<String>,
    #[serde(default = "default_timeout", skip_serializing_if = "is_default_timeout")]
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Precondition {
    pub title: String,
    /// Template, usually a source value: `{{options.auth_mode}}`.
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub one_of: Vec<String>,
    /// The value is a version (`v6.2.1`, `6.2`) whose major is at least this. A version that
    /// can't be read (a dev branch) passes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
    /// Shown when it fails (template).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Needed to read its output later (`{{<id>.status}}`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default)]
    pub kind: StepKind,
    /// The shell command, the sudo script or the artisan arguments.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    /// `api`: GET, PUT, POST, PATCH, DELETE.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub method: String,
    /// `api`: path after the base URL, with the query (template; use `|url` for the values).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// `api`: the JSON body (a TOML table or list; strings are templates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<serde_json::Value>,
    /// Instructions of a confirm step (template).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Written to the command's stdin (template; the place for secrets).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdin: Option<String>,
    #[serde(default, skip_serializing_if = "is_none_capture")]
    pub capture: Capture,
    #[serde(default, skip_serializing_if = "is_default_expect")]
    pub expect: Expect,
    /// Value of `status` in the captured JSON → message shown when the step fails (template).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub status_messages: BTreeMap<String, String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub stop_on_fail: bool,
    #[serde(default = "default_timeout", skip_serializing_if = "is_default_timeout")]
    pub timeout_secs: u64,
    /// It only reads: not recorded in the production log.
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,
    /// It runs even after a failed step, a cancelled confirmation or «Ferma» (cleanup).
    #[serde(default, skip_serializing_if = "is_false")]
    pub always: bool,
}

impl Step {
    pub fn label(&self) -> String {
        if !self.title.trim().is_empty() {
            self.title.trim().to_string()
        } else if self.kind == StepKind::Confirm {
            "Conferma".into()
        } else if self.kind == StepKind::Api {
            format!("{} {}", self.method.to_uppercase(), self.path)
        } else {
            self.command.lines().next().unwrap_or("").trim().to_string()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Message {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    pub body: String,
}

/// Parses and validates a procedure file.
pub fn parse(text: &str) -> Result<Procedure> {
    #[derive(Deserialize)]
    struct Header {
        format: Option<u32>,
    }
    // A newer file has fields this version doesn't know: say so before the field errors.
    if let Ok(Header { format: Some(f) }) = toml::from_str::<Header>(text)
        && f > FORMAT
    {
        bail!("formato {f} non supportato da questa versione di Skipper (al massimo {FORMAT}): aggiorna Skipper");
    }
    let p: Procedure = toml::from_str(text).map_err(|e| anyhow::anyhow!("{}", e.to_string().trim()))?;
    validate(&p)?;
    Ok(p)
}

pub fn to_toml(p: &Procedure) -> Result<String> {
    toml::to_string_pretty(p).context("procedura non convertibile in TOML")
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !id.starts_with('-')
}

fn valid_name(n: &str) -> bool {
    let mut c = n.chars();
    matches!(c.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_') && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') && n.len() <= 60
}

pub fn validate(p: &Procedure) -> Result<()> {
    if p.format == 0 || p.format > FORMAT {
        bail!("formato {} non supportato da questa versione di Skipper (al massimo {FORMAT}): aggiorna Skipper", p.format);
    }
    let uses_api = p.api.is_some() || p.sources.iter().any(|s| matches!(s.kind, StepKind::Api | StepKind::Env)) || p.steps.iter().any(|s| matches!(s.kind, StepKind::Api | StepKind::Env));
    if uses_api && p.format < FORMAT_API {
        bail!("le sorgenti e i passi api/env vogliono format = {FORMAT_API}");
    }
    if p.steps.iter().any(|s| s.always) && p.format < FORMAT_ALWAYS {
        bail!("i passi always vogliono format = {FORMAT_ALWAYS}");
    }
    if !valid_id(&p.id) {
        bail!("id «{}» non valido: solo minuscole, cifre e trattini", p.id);
    }
    if p.title.trim().is_empty() {
        bail!("manca il titolo (title)");
    }
    let mut names: HashSet<&str> = HashSet::new();
    let mut secrets: HashSet<&str> = HashSet::new();
    for x in &p.params {
        if !valid_name(&x.name) {
            bail!("parametro «{}»: nome non valido (lettere, cifre e _)", x.name);
        }
        if RESERVED.contains(&x.name.as_str()) {
            bail!("parametro «{}»: nome riservato", x.name);
        }
        if !names.insert(&x.name) {
            bail!("parametro «{}» ripetuto", x.name);
        }
        match x.kind {
            ParamType::Enum if x.options.is_empty() && x.source.is_none() => bail!("parametro «{}»: un enum vuole options o source", x.name),
            ParamType::Multi if x.source.is_none() => bail!("parametro «{}»: multi vuole source", x.name),
            ParamType::Password => {
                secrets.insert(&x.name);
                if let Some(g) = &x.generate
                    && !(12..=128).contains(&g.length)
                {
                    bail!("parametro «{}»: lunghezza della password tra 12 e 128", x.name);
                }
            }
            _ => {}
        }
        if x.generate.is_some() && x.kind != ParamType::Password {
            bail!("parametro «{}»: generate vale solo per le password", x.name);
        }
        if let Some(re) = &x.pattern {
            regex::Regex::new(re).with_context(|| format!("parametro «{}»: pattern non valido", x.name))?;
        }
    }
    let env_ids: HashSet<&str> = p.sources.iter().filter(|s| s.kind == StepKind::Env).map(|s| s.id.as_str()).collect();
    let sec = Secrets { params: &secrets, env: &env_ids };
    let mut ids: HashSet<&str> = HashSet::new();
    for s in &p.sources {
        if !valid_name(&s.id) || RESERVED.contains(&s.id.as_str()) {
            bail!("sorgente «{}»: id non valido", s.id);
        }
        if names.contains(s.id.as_str()) || !ids.insert(&s.id) {
            bail!("sorgente «{}»: id già usato", s.id);
        }
        match s.kind {
            StepKind::Command | StepKind::Artisan => {
                if s.command.trim().is_empty() {
                    bail!("sorgente «{}»: manca il comando", s.id);
                }
                if !s.path.is_empty() {
                    bail!("sorgente «{}»: path vale solo per le sorgenti api", s.id);
                }
            }
            StepKind::Api => {
                if !s.path.trim().starts_with('/') {
                    bail!("sorgente «{}»: il path di una sorgente api comincia con /", s.id);
                }
                if !s.command.is_empty() || !matches!(s.capture, Capture::Json | Capture::None) {
                    bail!("sorgente «{}»: una sorgente api ha solo path (la risposta è JSON)", s.id);
                }
            }
            StepKind::Env => {
                if !s.command.is_empty() || !s.path.is_empty() {
                    bail!("sorgente «{}»: una sorgente env non ha comando né path", s.id);
                }
                if !p.requires_app {
                    bail!("sorgente «{}»: il .env vuole requires_app = true", s.id);
                }
            }
            _ => bail!("sorgente «{}»: solo command, artisan, api o env (le sorgenti leggono soltanto)", s.id),
        }
        check_refs(&s.command, &sec, &format!("sorgente «{}»", s.id))?;
        check_refs(&s.path, &sec, &format!("sorgente «{}»", s.id))?;
        check_timeout(s.timeout_secs, &format!("sorgente «{}»", s.id))?;
    }
    for (i, x) in p.params.iter().enumerate() {
        for src in [&x.source, &x.sub_source].into_iter().flatten() {
            let root = src.split('.').next().unwrap_or("");
            if !p.sources.iter().any(|s| s.id == root) {
                bail!("parametro «{}»: la sorgente «{root}» non esiste", p.params[i].name);
            }
        }
    }
    for c in &p.preconditions {
        if c.equals.is_none() && c.one_of.is_empty() && c.min_version.is_none() {
            bail!("precondizione «{}»: serve equals, one_of o min_version", c.title);
        }
        check_refs(&c.value, &sec, &format!("precondizione «{}»", c.title))?;
        check_refs(&c.message, &sec, &format!("precondizione «{}»", c.title))?;
    }
    if p.steps.is_empty() {
        bail!("la procedura non ha passi");
    }
    for (i, s) in p.steps.iter().enumerate() {
        let what = format!("passo {} «{}»", i + 1, s.label());
        if !s.id.is_empty() {
            if !valid_name(&s.id) || RESERVED.contains(&s.id.as_str()) {
                bail!("{what}: id non valido");
            }
            if names.contains(s.id.as_str()) || !ids.insert(&s.id) {
                bail!("{what}: id già usato");
            }
        }
        let api_fields = !s.method.is_empty() || !s.path.is_empty() || s.body.is_some();
        match s.kind {
            StepKind::Confirm => {
                if !s.command.trim().is_empty() || s.stdin.is_some() || api_fields {
                    bail!("{what}: un passo di conferma non ha comando");
                }
                if s.always {
                    bail!("{what}: always non vale per i passi di conferma");
                }
            }
            StepKind::Env => bail!("{what}: env vale solo per le sorgenti"),
            StepKind::Api => {
                if !["GET", "PUT", "POST", "PATCH", "DELETE"].contains(&s.method.to_uppercase().as_str()) {
                    bail!("{what}: method tra GET, PUT, POST, PATCH e DELETE");
                }
                if !s.path.trim().starts_with('/') {
                    bail!("{what}: il path comincia con /");
                }
                if !s.command.is_empty() || s.stdin.is_some() {
                    bail!("{what}: un passo api non ha comando né stdin (i dati vanno in body)");
                }
                if let Some(b) = &s.body {
                    check_body(b, &what)?;
                }
                check_refs(&s.path, &sec, &what)?;
            }
            _ if api_fields => bail!("{what}: method, path e body valgono solo per i passi api"),
            _ if s.command.trim().is_empty() => bail!("{what}: manca il comando"),
            StepKind::Sudo if s.stdin.is_some() => bail!("{what}: stdin non è disponibile nei passi sudo (lo usa la password di sudo)"),
            _ => {}
        }
        if s.capture != Capture::Json && !s.expect.json.is_empty() {
            bail!("{what}: expect.json vuole capture = \"json\"");
        }
        if s.capture != Capture::None && s.id.is_empty() {
            bail!("{what}: per catturare l'output serve un id");
        }
        check_refs(&s.command, &sec, &what)?;
        check_refs(&s.title, &sec, &what)?;
        check_refs(&s.note, &sec, &what)?;
        for v in s.status_messages.values() {
            check_refs(v, &sec, &what)?;
        }
        check_timeout(s.timeout_secs, &what)?;
    }
    let artisan = p.steps.iter().any(|s| s.kind == StepKind::Artisan) || p.sources.iter().any(|s| s.kind == StepKind::Artisan);
    if artisan && !p.requires_app {
        bail!("i passi artisan vogliono requires_app = true");
    }
    let api = p.steps.iter().any(|s| s.kind == StepKind::Api) || p.sources.iter().any(|s| s.kind == StepKind::Api);
    if api {
        let a = p.api_config();
        check_refs(&a.base, &sec, "api.base")?;
        template::refs(&a.token).map_err(|e| anyhow::anyhow!("api.token: {e}"))?;
    }
    if let Some(m) = &p.message {
        for t in [&m.title, &m.to, &m.subject, &m.body] {
            template::refs(t).map_err(|e| anyhow::anyhow!("messaggio: {e}"))?;
        }
    }
    Ok(())
}

/// Every string of a body is a valid template (secrets are allowed: the body is never shown).
fn check_body(v: &serde_json::Value, what: &str) -> Result<()> {
    match v {
        serde_json::Value::String(s) => {
            template::refs(s).map_err(|e| anyhow::anyhow!("{what}: body: {e}"))?;
        }
        serde_json::Value::Array(a) => a.iter().try_for_each(|x| check_body(x, what))?,
        serde_json::Value::Object(m) => m.values().try_for_each(|x| check_body(x, what))?,
        _ => {}
    }
    Ok(())
}

/// What counts as a secret in a template: `password` params and sensitive `.env` values.
struct Secrets<'a> {
    params: &'a HashSet<&'a str>,
    env: &'a HashSet<&'a str>,
}

impl Secrets<'_> {
    fn secret(&self, path: &str) -> Option<String> {
        let mut it = path.split('.');
        let root = it.next().unwrap_or("");
        if self.params.contains(root) {
            return Some(root.to_string());
        }
        if self.env.contains(root) {
            // `env` alone (|json) would show them all.
            return match it.next() {
                Some(k) if !sensitive_key(k) => None,
                _ => Some(path.to_string()),
            };
        }
        None
    }
}

fn check_timeout(t: u64, what: &str) -> Result<()> {
    if !(5..=3600).contains(&t) {
        bail!("{what}: timeout_secs tra 5 e 3600");
    }
    Ok(())
}

/// A secret in a template where it would end up on a command line, in a URL or in a log.
fn check_refs(tpl: &str, secrets: &Secrets<'_>, what: &str) -> Result<()> {
    let refs = template::refs(tpl).map_err(|e| anyhow::anyhow!("{what}: {e}"))?;
    for r in refs {
        if let Some(name) = secrets.secret(&r) {
            bail!("{what}: il segreto «{name}» può stare solo in stdin, nel body di un passo api o nel messaggio, mai nel comando");
        }
    }
    Ok(())
}

/// Whether the procedure can run on several servers in one go (no per-server data to ask).
pub fn multi_server(p: &Procedure) -> bool {
    p.sources.is_empty() && p.api.is_none() && p.message.is_none() && !p.params.iter().any(|x| x.is_secret() || x.kind == ParamType::Multi || x.source.is_some())
}

/// The pilot procedure (also in the repository), for the tests.
#[cfg(test)]
pub fn tests_pilot() -> &'static str {
    include_str!("pilot.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pilot() {
        let p = parse(tests_pilot()).unwrap();
        assert_eq!(p.id, "app-utente-nuovo");
        assert!(p.params.iter().any(|x| x.is_secret()));
        assert!(!multi_server(&p));
        // Round trip through the serializer.
        let again = parse(&to_toml(&p).unwrap()).unwrap();
        assert_eq!(again, p);
    }

    fn base(steps: &str) -> String {
        format!("format = 1\nid = \"x\"\ntitle = \"X\"\n[[params]]\nname = \"pw\"\ntype = \"password\"\n{steps}")
    }

    #[test]
    fn secret_only_in_stdin() {
        assert!(parse(&base("[[steps]]\ncommand = \"echo ok\"\nstdin = \"{{pw}}\"\n")).is_ok());
        let e = parse(&base("[[steps]]\ncommand = \"echo {{pw}}\"\n")).unwrap_err().to_string();
        assert!(e.contains("solo in stdin"), "{e}");
        let e = parse(&base("[[steps]]\ncommand = \"echo {{ pw | lower }}\"\n")).unwrap_err().to_string();
        assert!(e.contains("solo in stdin"), "{e}");
    }

    #[test]
    fn rejects_bad_files() {
        let e = parse("format = 4\nid = \"x\"\ntitle = \"X\"\nnuovo = 1\n[[steps]]\ncommand = \"ls\"\n").unwrap_err().to_string();
        assert!(e.contains("formato 4") && e.contains("aggiorna Skipper"), "{e}");
        assert!(parse("format = 1\nid = \"X Y\"\ntitle = \"X\"\n[[steps]]\ncommand = \"ls\"\n").is_err());
        assert!(parse("format = 1\nid = \"x\"\ntitle = \"X\"\n[[params]]\nname = \"app\"\n[[steps]]\ncommand = \"ls\"\n").unwrap_err().to_string().contains("riservato"));
        assert!(parse("format = 1\nid = \"x\"\ntitle = \"X\"\n[[steps]]\nkind = \"artisan\"\ncommand = \"about\"\n").unwrap_err().to_string().contains("requires_app"));
        assert!(parse("format = 1\nid = \"x\"\ntitle = \"X\"\n[[steps]]\nkind = \"sudo\"\ncommand = \"ls\"\nstdin = \"x\"\n").is_err());
        assert!(parse("format = 1\nid = \"x\"\ntitle = \"X\"\nboh = 1\n[[steps]]\ncommand = \"ls\"\n").is_err());
        assert!(parse("format = 1\nid = \"x\"\ntitle = \"X\"\n[[steps]]\ncommand = \"ls\"\ncapture = \"json\"\n").unwrap_err().to_string().contains("serve un id"));
    }

    fn api(body: &str) -> String {
        format!("format = 2\nid = \"x\"\ntitle = \"X\"\nrequires_app = true\n[[params]]\nname = \"pw\"\ntype = \"password\"\n[[sources]]\nid = \"env\"\nkind = \"env\"\n{body}")
    }

    #[test]
    fn api_steps_and_secrets() {
        let ok = api("[[steps]]\nkind = \"api\"\nmethod = \"PUT\"\npath = \"/u/{{env.APP_NAME|url}}\"\nbody = { p = \"{{pw}}\", t = \"{{env.DB_PASSWORD}}\" }\n");
        let p = parse(&ok).unwrap();
        assert_eq!(p.steps[0].label(), "PUT /u/{{env.APP_NAME|url}}");
        assert_eq!(parse(&to_toml(&p).unwrap()).unwrap(), p);
        let e = parse(&api("[[steps]]\nkind = \"api\"\nmethod = \"GET\"\npath = \"/u/{{pw}}\"\n")).unwrap_err().to_string();
        assert!(e.contains("segreto «pw»"), "{e}");
        let e = parse(&api("[[steps]]\ncommand = \"echo {{env.AUTH_INTERNAL_API_TOKEN}}\"\n")).unwrap_err().to_string();
        assert!(e.contains("env.AUTH_INTERNAL_API_TOKEN"), "{e}");
        let e = parse(&api("[[steps]]\ncommand = \"echo {{env.APP_URL|or:env.AUTH_INTERNAL_API_TOKEN}}\"\n")).unwrap_err().to_string();
        assert!(e.contains("env.AUTH_INTERNAL_API_TOKEN"), "{e}");
        assert!(parse(&api("[[steps]]\ncommand = \"echo {{env.APP_URL}}\"\n")).is_ok());
        assert!(parse(&api("[[steps]]\ncommand = \"echo {{env|json}}\"\n")).is_err());
        assert!(parse(&api("[[steps]]\nkind = \"api\"\nmethod = \"BOH\"\npath = \"/x\"\n")).unwrap_err().to_string().contains("method"));
        assert!(parse(&api("[[steps]]\ncommand = \"ls\"\npath = \"/x\"\n")).unwrap_err().to_string().contains("solo per i passi api"));
        assert!(parse(&ok.replace("format = 2", "format = 1")).unwrap_err().to_string().contains("format = 2"));
        assert!(sensitive_key("AUTH_INTERNAL_API_TOKEN") && sensitive_key("app_key") && !sensitive_key("APP_URL"));
    }

    #[test]
    fn always_steps() {
        let ok = "format = 3\nid = \"x\"\ntitle = \"X\"\n[[steps]]\ncommand = \"ls\"\n[[steps]]\ncommand = \"echo pulizia\"\nalways = true\nstop_on_fail = false\n";
        let p = parse(ok).unwrap();
        assert!(!p.steps[0].always && p.steps[1].always);
        assert_eq!(parse(&to_toml(&p).unwrap()).unwrap(), p);
        let e = parse(&ok.replace("format = 3", "format = 2")).unwrap_err().to_string();
        assert!(e.contains("format = 3"), "{e}");
        let e = parse("format = 3\nid = \"x\"\ntitle = \"X\"\n[[steps]]\nkind = \"confirm\"\nnote = \"Vai?\"\nalways = true\n").unwrap_err().to_string();
        assert!(e.contains("conferma"), "{e}");
    }

    #[test]
    fn parses_machine() {
        let p = parse(include_str!("macchina.toml")).unwrap();
        assert_eq!(p.id, "app-macchina-nuova");
        assert!(!multi_server(&p));
    }
}
