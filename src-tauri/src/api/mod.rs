//! API: the HTTP client of a server (like Insomnia). Folders, requests and environments live
//! in `api_items` (local only); requests leave from this computer, directly or through the
//! server's SSH tunnel, to reach `localhost:8080` or hosts only the server sees.
//!
//! `{{name}}` in URL, parameters, headers, body and auth comes from the chosen environment
//! (secret values in the keychain, `{env id}:var:{name}`), or is a dynamic value (`$uuid`…).

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tauri::State;

use crate::error::CmdResult;
use crate::manager::AppState;
use crate::secrets;
use crate::ssh::{SshTarget, Tunnel};
use crate::store::Store;

pub mod health;
pub mod share;
pub mod strict;

/// Responses kept per saved request, and how much of each body.
pub const HISTORY_KEEP: i64 = 20;
const HISTORY_BODY_MAX: usize = 1024 * 1024;
/// Largest body shown: the rest is not downloaded.
const BODY_MAX: usize = 20 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;
const DEFAULT_TIMEOUT_MS: u64 = 60_000;

// ---------------------------------------------------------------- model

/// Folder, request or environment of a server; `data` is the frontend's JSON.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApiItem {
    #[serde(default)]
    pub id: String,
    pub server_id: String,
    pub kind: String,
    pub data: serde_json::Value,
    #[serde(default)]
    pub updated_at: String,
}

/// Query parameter, header or form field. `file`: `value` is a path on this computer (multipart).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub file: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Body {
    #[default]
    None,
    Json { text: String },
    Text { text: String, #[serde(default)] content_type: String },
    Form { fields: Vec<Pair> },
    Multipart { fields: Vec<Pair> },
    File { path: String, #[serde(default)] content_type: String },
}

/// `inherit` (from the folders) is resolved by the frontend: here it means none.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Auth {
    #[default]
    None,
    Inherit,
    Basic { #[serde(default)] username: String, #[serde(default)] password: String },
    Bearer { #[serde(default)] token: String, #[serde(default)] prefix: String },
    Apikey { #[serde(default)] key: String, #[serde(default)] value: String, #[serde(default)] in_query: bool },
}

/// Through the server's SSH tunnel, or straight from this computer. `auto`: the tunnel when
/// the server has SSH.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    #[default]
    Auto,
    Server,
    Direct,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequest {
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub params: Vec<Pair>,
    #[serde(default)]
    pub headers: Vec<Pair>,
    #[serde(default)]
    pub body: Body,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub via: Via,
    /// 0 = no limit.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default = "yes")]
    pub follow_redirects: bool,
    #[serde(default)]
    pub tls_insecure: bool,
    /// Through the tunnel: the host the server connects to, in place of the URL's (e.g.
    /// `127.0.0.1` to reach the server's own web server; TLS still checks the URL's name).
    #[serde(skip)]
    pub dial_host: Option<String>,
    /// Redirects only within the same site (dashboards and chat, `strict`): a credential
    /// written in any header never follows the request elsewhere.
    #[serde(skip)]
    pub same_origin: bool,
    /// Straight from this computer: connect to this address, not to what the name resolves to now
    /// (dashboards and chat, `strict`: the NetBird peer checked before sending a secret in http).
    #[serde(skip)]
    pub pin_ip: Option<IpAddr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Redirect {
    pub status: u16,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse {
    pub status: u16,
    pub status_text: String,
    pub http_version: String,
    pub headers: Vec<(String, String)>,
    /// UTF-8 text, or base64 when `body_base64`.
    pub body: String,
    pub body_base64: bool,
    /// Bytes received (the declared length when the body was cut).
    pub size: u64,
    pub truncated: bool,
    pub elapsed_ms: u64,
    pub ttfb_ms: u64,
    /// Last URL (after redirects), as written by the user (not the tunnel's).
    pub url: String,
    pub redirects: Vec<Redirect>,
    /// `server` (SSH tunnel) or `direct`.
    pub via: String,
    pub at: String,
}

// ---------------------------------------------------------------- variables

/// Values of an environment. With `mask`, secret values are left out and their `{{name}}`
/// stays as written.
pub(crate) async fn env_vars(store: &Store, env_id: Option<&str>, mask: bool) -> Result<(HashMap<String, String>, HashSet<String>)> {
    let mut vars = HashMap::new();
    let mut keep = HashSet::new();
    let Some(env_id) = env_id.filter(|e| !e.is_empty()) else {
        return Ok((vars, keep));
    };
    let Some(item) = get_item(store, env_id).await? else {
        return Ok((vars, keep));
    };
    for v in item.data["vars"].as_array().into_iter().flatten() {
        let key = v["key"].as_str().unwrap_or("").trim().to_string();
        if key.is_empty() || v["enabled"].as_bool() == Some(false) {
            continue;
        }
        if v["secret"].as_bool() == Some(true) {
            if mask {
                keep.insert(key);
            } else {
                vars.insert(key.clone(), secrets::get(env_id, &secret_kind(&key)).await?.unwrap_or_default());
            }
        } else {
            vars.insert(key, v["value"].as_str().unwrap_or("").to_string());
        }
    }
    // OAuth (`crate::oauth`): the access token is the secret `{{oauth_token}}`.
    if let Some(cfg) = crate::oauth::EnvOauth::of(&item.data) {
        if mask {
            keep.insert(crate::oauth::VAR.into());
        } else if let Some(t) = crate::oauth::access(env_id, &cfg).await? {
            vars.insert(crate::oauth::VAR.into(), t);
        }
    }
    // A value can use other variables ({{host}}/api): a few rounds are enough.
    for _ in 0..5 {
        let snapshot = vars.clone();
        let mut changed = false;
        for v in vars.values_mut() {
            if v.contains("{{") {
                let mut miss = Vec::new();
                let next = substitute(v, &snapshot, &keep, &mut miss);
                changed |= next != *v;
                *v = next;
            }
        }
        if !changed {
            break;
        }
    }
    Ok((vars, keep))
}

pub(crate) fn secret_kind(key: &str) -> String {
    format!("var:{key}")
}

/// Replaces `{{name}}`; unknown names go to `missing` (and stay), `keep` ones stay silently.
pub fn substitute(s: &str, vars: &HashMap<String, String>, keep: &HashSet<String>, missing: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else {
            out.push_str(&rest[i..]);
            return out;
        };
        let name = after[..j].trim();
        let raw = &rest[i..i + 2 + j + 2];
        match dynamic(name).or_else(|| vars.get(name).cloned()) {
            Some(v) => out.push_str(&v),
            None => {
                if !keep.contains(name) && !missing.iter().any(|m| m == name) {
                    missing.push(name.to_string());
                }
                out.push_str(raw);
            }
        }
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    out
}

/// `$uuid`, `$timestamp` (seconds), `$timestampMs`, `$isoTimestamp`, `$randomInt` (0–1000).
fn dynamic(name: &str) -> Option<String> {
    let now = chrono::Utc::now();
    Some(match name {
        "$uuid" => uuid::Uuid::new_v4().to_string(),
        "$timestamp" => now.timestamp().to_string(),
        "$timestampMs" => now.timestamp_millis().to_string(),
        "$isoTimestamp" => now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "$randomInt" => (uuid::Uuid::new_v4().as_u128() % 1001).to_string(),
        _ => return None,
    })
}

/// The request with every `{{name}}` replaced; unknown names are an error.
pub fn resolve(req: &ApiRequest, vars: &HashMap<String, String>, keep: &HashSet<String>) -> Result<ApiRequest> {
    let mut miss = Vec::new();
    let mut sub = |s: &str| substitute(s, vars, keep, &mut miss);
    fn pairs(ps: &[Pair], sub: &mut dyn FnMut(&str) -> String) -> Vec<Pair> {
        ps.iter().map(|p| Pair { key: sub(&p.key), value: sub(&p.value), ..p.clone() }).collect()
    }
    let mut r = req.clone();
    r.url = sub(&req.url);
    r.params = pairs(&req.params, &mut sub);
    r.headers = pairs(&req.headers, &mut sub);
    r.body = match &req.body {
        Body::None => Body::None,
        Body::Json { text } => Body::Json { text: sub(text) },
        Body::Text { text, content_type } => Body::Text { text: sub(text), content_type: sub(content_type) },
        Body::Form { fields } => Body::Form { fields: pairs(fields, &mut sub) },
        Body::Multipart { fields } => Body::Multipart { fields: pairs(fields, &mut sub) },
        Body::File { path, content_type } => Body::File { path: sub(path), content_type: sub(content_type) },
    };
    r.auth = match &req.auth {
        Auth::None | Auth::Inherit => Auth::None,
        Auth::Basic { username, password } => Auth::Basic { username: sub(username), password: sub(password) },
        Auth::Bearer { token, prefix } => Auth::Bearer { token: sub(token), prefix: sub(prefix) },
        Auth::Apikey { key, value, in_query } => Auth::Apikey { key: sub(key), value: sub(value), in_query: *in_query },
    };
    if !miss.is_empty() {
        let names = miss.iter().map(|m| format!("{{{{{m}}}}}")).collect::<Vec<_>>().join(", ");
        bail!("variabili non definite nell'ambiente scelto: {names}");
    }
    Ok(r)
}

/// GET, HEAD and OPTIONS do not change data (production confirmation, agents without approval).
pub fn is_safe(method: &str) -> bool {
    matches!(method.trim().to_ascii_uppercase().as_str(), "GET" | "HEAD" | "OPTIONS" | "")
}

/// A saved request as it is sent: headers of the enclosing folders first (the request's
/// own win), auth «dalla cartella» from the nearest folder that sets one. Same rules as
/// `effective` in the frontend.
pub fn effective(items: &[ApiItem], req: &ApiItem) -> Result<ApiRequest> {
    let mut r: ApiRequest = serde_json::from_value(req.data.clone()).context("richiesta salvata non valida")?;
    let folder = |id: &str| items.iter().find(|i| i.kind == "folder" && i.id == id);
    let mut chain = Vec::new();
    let mut p = req.data["parentId"].as_str().map(str::to_string);
    while let Some(id) = p {
        let Some(f) = folder(&id).filter(|_| chain.len() < 50) else { break };
        chain.insert(0, f);
        p = f.data["parentId"].as_str().map(str::to_string);
    }
    let own: HashSet<String> = r.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()).map(|h| h.key.trim().to_lowercase()).collect();
    let mut headers: Vec<Pair> = Vec::new();
    for f in &chain {
        let hs: Vec<Pair> = serde_json::from_value(f.data["headers"].clone()).unwrap_or_default();
        headers.extend(hs.into_iter().filter(|h| h.enabled && !h.key.trim().is_empty() && !own.contains(&h.key.trim().to_lowercase())));
    }
    headers.append(&mut r.headers);
    r.headers = headers;
    if matches!(r.auth, Auth::Inherit) {
        r.auth = chain
            .iter()
            .rev()
            .filter_map(|f| serde_json::from_value::<Auth>(f.data["auth"].clone()).ok())
            .find(|a| !matches!(a, Auth::Inherit))
            .unwrap_or(Auth::None);
    }
    Ok(r)
}

/// Every API item of every server (monitoring, agents).
pub async fn all_items(store: &Store) -> Result<Vec<ApiItem>> {
    let rows = sqlx::query("SELECT id, server_id, kind, data, updated_at FROM api_items ORDER BY rowid").fetch_all(&store.pool).await?;
    rows.into_iter().map(item_of).collect()
}

/// Resolves the variables of `env_id` and sends, then writes the production log for calls
/// that may change data (the URL as written: variables, so no secrets) and the history.
pub async fn run(state: &AppState, server_id: &str, env_id: Option<&str>, request: &ApiRequest, request_id: Option<&str>, who: Option<&str>) -> Result<ApiResponse> {
    let (vars, keep) = env_vars(&state.store, env_id, false).await?;
    let resolved = resolve(request, &vars, &keep)?;
    let r = send(state, server_id, &resolved).await;
    if !is_safe(&request.method) && who.is_none()
        && let Some(server) = state.store.find_server(server_id).await.ok().flatten().filter(|s| s.production)
    {
        let detail = format!("{} {}", request.method.trim().to_ascii_uppercase(), request.url.trim());
        let error = match &r {
            Ok(resp) if resp.status >= 400 => Some(format!("{} {}", resp.status, resp.status_text)),
            Ok(_) => None,
            Err(e) => Some(format!("{e:#}")),
        };
        let _ = state.store.add_prod_log(server_id, &server.name, "API", &detail, error.as_deref()).await;
    }
    let resp = r?;
    if let Some(rid) = request_id.filter(|r| !r.is_empty()) {
        let env_name = match env_id {
            Some(e) if !e.is_empty() => get_item(&state.store, e).await?.and_then(|i| i.data["name"].as_str().map(str::to_string)),
            _ => None,
        };
        let env_name = match who {
            Some(w) => Some(format!("{}{w}", env_name.map(|e| format!("{e} · ")).unwrap_or_default())),
            None => env_name,
        };
        add_history(&state.store, server_id, rid, HistoryEntry { id: 0, request: request.clone(), env_name, response: resp.clone() }).await?;
    }
    Ok(resp)
}

// ---------------------------------------------------------------- preparing

struct Prepared {
    method: reqwest::Method,
    url: url::Url,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// URL with scheme (http:// when missing) and the enabled parameters.
pub fn full_url(req: &ApiRequest) -> Result<url::Url> {
    let raw = req.url.trim();
    if raw.is_empty() {
        bail!("scrivi l'indirizzo della richiesta");
    }
    let raw = if raw.contains("://") { raw.to_string() } else { format!("http://{raw}") };
    let mut url = url::Url::parse(&raw).with_context(|| format!("indirizzo non valido: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("solo indirizzi http:// e https://");
    }
    let params: Vec<&Pair> = req.params.iter().filter(|p| p.enabled && !p.key.is_empty()).collect();
    let api_key = match &req.auth {
        Auth::Apikey { key, value, in_query: true } if !key.is_empty() => Some((key.as_str(), value.as_str())),
        _ => None,
    };
    if !params.is_empty() || api_key.is_some() {
        let mut q = url.query_pairs_mut();
        for p in params {
            q.append_pair(&p.key, &p.value);
        }
        if let Some((k, v)) = api_key {
            q.append_pair(k, v);
        }
    }
    Ok(url)
}

fn has_header(h: &[(String, String)], name: &str) -> bool {
    h.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

async fn read_local(path: &str) -> Result<Vec<u8>> {
    let p = crate::ssh::expand_tilde(path.trim());
    tokio::fs::read(&p).await.with_context(|| format!("lettura di {}", p.display()))
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path.trim()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into())
}

async fn prepare(req: &ApiRequest) -> Result<Prepared> {
    let method = req.method.trim().to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(if method.is_empty() { b"GET" } else { method.as_bytes() }).map_err(|_| anyhow!("metodo non valido: {}", req.method))?;
    let url = full_url(req)?;
    // Accept-Encoding is left out: responses are not decompressed here, so a compressed
    // body would show as binary (Firefox's «Copy as cURL» sends `gzip, deflate, br, zstd`).
    let mut headers: Vec<(String, String)> = req.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty() && !h.key.trim().eq_ignore_ascii_case("accept-encoding")).map(|h| (h.key.trim().to_string(), h.value.clone())).collect();
    match &req.auth {
        Auth::Basic { username, password } => {
            let token = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
            headers.push(("Authorization".into(), format!("Basic {token}")));
        }
        Auth::Bearer { token, prefix } => {
            let prefix = if prefix.trim().is_empty() { "Bearer" } else { prefix.trim() };
            headers.push(("Authorization".into(), format!("{prefix} {}", token.trim())));
        }
        Auth::Apikey { key, value, in_query: false } if !key.trim().is_empty() => headers.push((key.trim().to_string(), value.clone())),
        _ => {}
    }
    let (body, ctype) = match &req.body {
        Body::None => (Vec::new(), None),
        Body::Json { text } => (text.clone().into_bytes(), Some("application/json".to_string())),
        Body::Text { text, content_type } => (text.clone().into_bytes(), Some(if content_type.trim().is_empty() { "text/plain".into() } else { content_type.trim().to_string() })),
        Body::Form { fields } => {
            let mut s = url::form_urlencoded::Serializer::new(String::new());
            for f in fields.iter().filter(|f| f.enabled && !f.key.is_empty()) {
                s.append_pair(&f.key, &f.value);
            }
            (s.finish().into_bytes(), Some("application/x-www-form-urlencoded".into()))
        }
        Body::Multipart { fields } => {
            let boundary = format!("----SkipperBoundary{}", uuid::Uuid::new_v4().simple());
            let mut b = Vec::new();
            for f in fields.iter().filter(|f| f.enabled && !f.key.is_empty()) {
                b.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                let name = f.key.replace('"', "%22");
                if f.file {
                    let data = read_local(&f.value).await?;
                    b.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n", file_name(&f.value).replace('"', "%22")).as_bytes());
                    b.extend_from_slice(&data);
                } else {
                    b.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes());
                    b.extend_from_slice(f.value.as_bytes());
                }
                b.extend_from_slice(b"\r\n");
            }
            b.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
            (b, Some(format!("multipart/form-data; boundary={boundary}")))
        }
        Body::File { path, content_type } => {
            if path.trim().is_empty() {
                bail!("scegli il file da inviare come body");
            }
            (read_local(path).await?, Some(if content_type.trim().is_empty() { "application/octet-stream".into() } else { content_type.trim().to_string() }))
        }
    };
    if let Some(ct) = ctype {
        // A Content-Type written in the headers wins (except multipart, which needs the boundary).
        let multipart = ct.starts_with("multipart/");
        if multipart {
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
        }
        if !has_header(&headers, "content-type") {
            headers.push(("Content-Type".into(), ct));
        }
    }
    for (k, v) in &headers {
        reqwest::header::HeaderName::from_bytes(k.as_bytes()).map_err(|_| anyhow!("nome di header non valido: «{k}»"))?;
        reqwest::header::HeaderValue::from_str(v).map_err(|_| anyhow!("valore non valido per l'header «{k}»"))?;
    }
    Ok(Prepared { method, url, headers, body })
}

// ---------------------------------------------------------------- sending

/// One HTTP exchange (no redirects followed). The tunnel, if any, must outlive the body.
async fn hop(state: &AppState, target: Option<&SshTarget>, req: &ApiRequest, p: &Prepared) -> Result<(reqwest::Response, Option<Tunnel>)> {
    let mut b = reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none());
    if req.tls_insecure {
        b = b.tls_danger_accept_invalid_certs(true);
    }
    let mut dial = p.url.clone();
    let mut tunnel = None;
    let mut host_header = None;
    if let Some(t) = target {
        let host = p.url.host_str().context("indirizzo senza host")?.to_string();
        let bare = host.trim_start_matches('[').trim_end_matches(']').to_string();
        let port = p.url.port_or_known_default().context("porta sconosciuta")?;
        let to = req.dial_host.clone().filter(|_| p.url.host_str() == url::Url::parse(&req.url).ok().as_ref().and_then(|u| u.host_str())).unwrap_or_else(|| bare.clone());
        let tn = Tunnel::open(state.ssh.clone(), t.clone(), to, port).await?;
        let local = tn.local_port;
        dial.set_port(Some(local)).map_err(|_| anyhow!("porta non impostabile"))?;
        if bare.parse::<IpAddr>().is_ok() {
            dial.set_host(Some("127.0.0.1"))?;
            if p.url.scheme() == "https" {
                // The certificate cannot match 127.0.0.1, and rustls with the system roots
                // cannot skip only the name check: HTTPS to an IP through the tunnel is not
                // verified (the SSH channel is). A host name keeps the full check.
                b = b.tls_danger_accept_invalid_certs(true);
            }
        } else {
            // The real name resolves to the tunnel: TLS checks (and SNI sends) the real name.
            b = b.resolve(&bare, SocketAddr::from(([127, 0, 0, 1], local)));
        }
        host_header = Some(match p.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        });
        tunnel = Some(tn);
    } else if let Some(ip) = req.pin_ip
        && let Some(host) = p.url.host_str()
    {
        let port = p.url.port_or_known_default().context("porta sconosciuta")?;
        b = b.resolve(host.trim_start_matches('[').trim_end_matches(']'), SocketAddr::new(ip, port));
    }
    let client = b.build()?;
    let mut rb = client.request(p.method.clone(), dial);
    let ms = req.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
    if ms > 0 {
        rb = rb.timeout(Duration::from_millis(ms));
    }
    for (k, v) in &p.headers {
        rb = rb.header(k.as_str(), v.as_str());
    }
    if let Some(h) = host_header.filter(|_| !has_header(&p.headers, "host")) {
        rb = rb.header(reqwest::header::HOST, h);
    }
    if !p.body.is_empty() {
        rb = rb.body(p.body.clone());
    }
    let what = if target.is_some() { "tramite il server" } else { "da questo computer" };
    let resp = rb.send().await.map_err(|e| {
        let msg = format!("{e:#}");
        if e.is_timeout() {
            anyhow!("nessuna risposta entro il tempo massimo ({what})")
        } else if e.is_connect() {
            anyhow!("{} non raggiungibile {what} ({msg})", p.url.host_str().unwrap_or("?"))
        } else {
            anyhow!("{msg}")
        }
    })?;
    Ok((resp, tunnel))
}

/// Sends an already resolved request, following redirects when asked.
pub async fn send(state: &AppState, server_id: &str, req: &ApiRequest) -> Result<ApiResponse> {
    let has_ssh = state.store.get(server_id).await.ok().is_some_and(|c| c.ssh.is_some());
    let target = match req.via {
        Via::Direct => None,
        Via::Server if !has_ssh => bail!("il server non usa SSH: scegli «Diretta» per chiamare da questo computer"),
        _ if !has_ssh => None,
        _ => Some(state.ssh_target(server_id).await?.1),
    };
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let start = Instant::now();
    let mut p = prepare(req).await?;
    let mut redirects = Vec::new();
    loop {
        let (resp, tunnel) = hop(state, target.as_ref(), req, &p).await?;
        let ttfb_ms = start.elapsed().as_millis() as u64;
        let status = resp.status();
        let location = resp.headers().get(reqwest::header::LOCATION).and_then(|l| l.to_str().ok()).map(str::to_string);
        if req.follow_redirects && status.is_redirection() && redirects.len() < MAX_REDIRECTS
            && let Some(next) = location.and_then(|l| p.url.join(&l).ok())
        {
            redirects.push(Redirect { status: status.as_u16(), url: next.to_string() });
            let s = status.as_u16();
            if (s == 303 && p.method != reqwest::Method::HEAD) || ((s == 301 || s == 302) && p.method == reqwest::Method::POST) {
                p.method = reqwest::Method::GET;
                p.body.clear();
                p.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type") && !k.eq_ignore_ascii_case("content-length"));
            }
            if next.origin() != p.url.origin() {
                if req.same_origin {
                    bail!("la risposta rimanda a un altro indirizzo ({}): qui i rimandi verso altri siti non si seguono, usa direttamente l'indirizzo finale", next.host_str().unwrap_or("?"));
                }
                // Credentials never follow to another site.
                p.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization") && !k.eq_ignore_ascii_case("cookie"));
            }
            p.url = next;
            continue;
        }
        let http_version = format!("{:?}", resp.version());
        let headers: Vec<(String, String)> = resp.headers().iter().map(|(k, v)| (k.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let declared = resp.content_length();
        let mut stream = resp.bytes_stream();
        let mut buf = Vec::new();
        let mut truncated = false;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow!("lettura della risposta: {e:#}"))?;
            if buf.len() + chunk.len() > BODY_MAX {
                buf.extend_from_slice(&chunk[..BODY_MAX - buf.len()]);
                truncated = true;
                break;
            }
            buf.extend_from_slice(&chunk);
        }
        drop(tunnel);
        let size = if truncated { declared.unwrap_or(buf.len() as u64) } else { buf.len() as u64 };
        let (body, body_base64) = match String::from_utf8(buf) {
            Ok(s) => (s, false),
            // Cut in the middle of a character: keep the valid part as text.
            Err(e) if truncated && e.utf8_error().error_len().is_none() => {
                let n = e.utf8_error().valid_up_to();
                let mut b = e.into_bytes();
                b.truncate(n);
                (String::from_utf8(b).unwrap_or_default(), false)
            }
            Err(e) => (base64::engine::general_purpose::STANDARD.encode(e.as_bytes()), true),
        };
        return Ok(ApiResponse {
            status: status.as_u16(),
            status_text: status.canonical_reason().unwrap_or("").to_string(),
            http_version,
            headers,
            body,
            body_base64,
            size,
            truncated,
            elapsed_ms: start.elapsed().as_millis() as u64,
            ttfb_ms,
            url: p.url.to_string(),
            redirects,
            via: if target.is_some() { "server" } else { "direct" }.into(),
            at,
        });
    }
}

/// Requests being sent, by run id (for «Annulla»).
static RUNNING: LazyLock<Mutex<HashMap<String, futures::future::AbortHandle>>> = LazyLock::new(Default::default);

// ---------------------------------------------------------------- storage

pub async fn get_item(store: &Store, id: &str) -> Result<Option<ApiItem>> {
    let row = sqlx::query("SELECT id, server_id, kind, data, updated_at FROM api_items WHERE id = ?").bind(id).fetch_optional(&store.pool).await?;
    row.map(item_of).transpose()
}

pub(crate) fn item_of(r: sqlx::sqlite::SqliteRow) -> Result<ApiItem> {
    let data: String = r.try_get(3)?;
    Ok(ApiItem { id: r.try_get(0)?, server_id: r.try_get(1)?, kind: r.try_get(2)?, data: serde_json::from_str(&data).unwrap_or_default(), updated_at: r.try_get(4)? })
}

pub async fn list_items(store: &Store, server_id: &str) -> Result<Vec<ApiItem>> {
    let rows = sqlx::query("SELECT id, server_id, kind, data, updated_at FROM api_items WHERE server_id = ? ORDER BY rowid").bind(server_id).fetch_all(&store.pool).await?;
    rows.into_iter().map(item_of).collect()
}

pub async fn save_items(store: &Store, items: Vec<ApiItem>) -> Result<Vec<ApiItem>> {
    let mut tx = store.pool.begin().await?;
    let mut out = Vec::with_capacity(items.len());
    for mut it in items {
        if it.id.is_empty() {
            it.id = uuid::Uuid::new_v4().to_string();
        }
        if !matches!(it.kind.as_str(), "folder" | "request" | "env") {
            bail!("elemento API di tipo sconosciuto: {}", it.kind);
        }
        sqlx::query(
            "INSERT INTO api_items (id, server_id, kind, data) VALUES (?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET server_id = excluded.server_id, data = excluded.data, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&it.id)
        .bind(&it.server_id)
        .bind(&it.kind)
        .bind(it.data.to_string())
        .execute(&mut *tx)
        .await?;
        out.push(it);
    }
    tx.commit().await?;
    Ok(out)
}

/// Secret variables of an environment stored in the keychain.
pub(crate) fn secret_keys(item: &ApiItem) -> Vec<String> {
    item.data["vars"].as_array().into_iter().flatten().filter(|v| v["secret"].as_bool() == Some(true)).filter_map(|v| v["key"].as_str().map(|k| k.trim().to_string())).filter(|k| !k.is_empty()).collect()
}

/// Removes items (the frontend passes a folder with everything inside), their history and
/// the secret values of environments.
pub async fn delete_items(store: &Store, ids: &[String]) -> Result<()> {
    for id in ids {
        if let Some(item) = get_item(store, id).await? {
            for k in secret_keys(&item) {
                secrets::delete(id, &secret_kind(&k)).await?;
            }
            if crate::oauth::EnvOauth::of(&item.data).is_some() {
                crate::oauth::forget(id, true).await?;
            }
        }
        sqlx::query("DELETE FROM api_items WHERE id = ?").bind(id).execute(&store.pool).await?;
        sqlx::query("DELETE FROM api_history WHERE request_id = ?").bind(id).execute(&store.pool).await?;
    }
    Ok(())
}

/// A server removed: its collection goes too.
pub async fn forget_server(store: &Store, server_id: &str) -> Result<()> {
    let ids: Vec<String> = list_items(store, server_id).await?.into_iter().map(|i| i.id).collect();
    delete_items(store, &ids).await?;
    sqlx::query("DELETE FROM api_history WHERE server_id = ?").bind(server_id).execute(&store.pool).await?;
    Ok(())
}

/// A sent request in the history: the request as written (variables not resolved, so no
/// secrets) and the response, its body cut to `HISTORY_BODY_MAX`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    #[serde(default)]
    pub id: i64,
    pub request: ApiRequest,
    #[serde(default)]
    pub env_name: Option<String>,
    pub response: ApiResponse,
}

pub async fn add_history(store: &Store, server_id: &str, request_id: &str, mut e: HistoryEntry) -> Result<()> {
    if e.response.body.len() > HISTORY_BODY_MAX {
        let mut n = HISTORY_BODY_MAX;
        while !e.response.body.is_char_boundary(n) {
            n -= 1;
        }
        e.response.body.truncate(n);
        if e.response.body_base64 {
            e.response.body.truncate(n / 4 * 4);
        }
        e.response.truncated = true;
    }
    sqlx::query("INSERT INTO api_history (request_id, server_id, data) VALUES (?, ?, ?)").bind(request_id).bind(server_id).bind(serde_json::to_string(&e)?).execute(&store.pool).await?;
    sqlx::query("DELETE FROM api_history WHERE request_id = ?1 AND id NOT IN (SELECT id FROM api_history WHERE request_id = ?1 ORDER BY id DESC LIMIT ?2)")
        .bind(request_id)
        .bind(HISTORY_KEEP)
        .execute(&store.pool)
        .await?;
    Ok(())
}

pub async fn history(store: &Store, request_id: &str) -> Result<Vec<HistoryEntry>> {
    let rows = sqlx::query("SELECT id, data FROM api_history WHERE request_id = ? ORDER BY id DESC").bind(request_id).fetch_all(&store.pool).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let id: i64 = r.try_get(0).ok()?;
            let data: String = r.try_get(1).ok()?;
            let mut e: HistoryEntry = serde_json::from_str(&data).ok()?;
            e.id = id;
            Some(e)
        })
        .collect())
}

// ---------------------------------------------------------------- Laravel routes

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaravelRoute {
    /// HEAD left out (it comes with every GET).
    pub methods: Vec<String>,
    pub uri: String,
    pub name: Option<String>,
    pub action: String,
    pub middleware: Vec<String>,
    pub domain: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaravelRoutes {
    pub routes: Vec<LaravelRoute>,
    /// `APP_URL` of the `.env`, when readable.
    pub app_url: Option<String>,
}

/// The output of `php artisan route:list --json` (warnings before the JSON are skipped).
pub fn parse_routes(out: &str) -> Result<Vec<LaravelRoute>> {
    let start = out.find("[{").or_else(|| out.find('[')).ok_or_else(|| anyhow!("risposta di route:list non valida: {}", out.trim().chars().take(300).collect::<String>()))?;
    let v: serde_json::Value = serde_json::from_str(out[start..].trim()).map_err(|e| anyhow!("risposta di route:list non valida: {e}"))?;
    let s = |x: &serde_json::Value| x.as_str().map(str::to_string).filter(|s| !s.is_empty());
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let uri = r["uri"].as_str()?.trim_start_matches('/').to_string();
            let methods: Vec<String> = r["method"].as_str().unwrap_or("GET").split('|').map(str::trim).filter(|m| !m.is_empty() && *m != "HEAD").map(str::to_string).collect();
            let middleware = match &r["middleware"] {
                serde_json::Value::Array(a) => a.iter().filter_map(|m| m.as_str().map(str::to_string)).collect(),
                serde_json::Value::String(t) => t.split(['\n', ',']).map(str::trim).filter(|m| !m.is_empty()).map(str::to_string).collect(),
                _ => Vec::new(),
            };
            Some(LaravelRoute { methods: if methods.is_empty() { vec!["GET".into()] } else { methods }, uri, name: s(&r["name"]), action: s(&r["action"]).unwrap_or_default(), middleware, domain: s(&r["domain"]) })
        })
        .collect())
}

// ---------------------------------------------------------------- commands

#[tauri::command]
pub async fn api_items(state: State<'_, AppState>, server_id: String) -> CmdResult<Vec<ApiItem>> {
    Ok(list_items(&state.store, &server_id).await?)
}

#[tauri::command]
pub async fn api_items_save(app: tauri::AppHandle, state: State<'_, AppState>, items: Vec<ApiItem>) -> CmdResult<Vec<ApiItem>> {
    let saved = save_items(&state.store, items).await?;
    let mut by_server: HashMap<String, Vec<String>> = HashMap::new();
    for it in &saved {
        by_server.entry(it.server_id.clone()).or_default().push(it.id.clone());
    }
    for (sid, ids) in by_server {
        share::changed(&app, &state, &sid, &ids, &[]).await?;
    }
    Ok(saved)
}

#[tauri::command]
pub async fn api_items_delete(app: tauri::AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<()> {
    let mut by_server: HashMap<String, Vec<String>> = HashMap::new();
    for id in &ids {
        if let Some(it) = get_item(&state.store, id).await? {
            by_server.entry(it.server_id).or_default().push(id.clone());
        }
    }
    delete_items(&state.store, &ids).await?;
    for (sid, ids) in by_server {
        share::changed(&app, &state, &sid, &[], &ids).await?;
    }
    Ok(())
}

/// Secret values of an environment: None = keep, "" = delete, else set.
#[tauri::command]
pub async fn api_env_secrets(app: tauri::AppHandle, state: State<'_, AppState>, env_id: String, values: HashMap<String, Option<String>>) -> CmdResult<()> {
    for (k, v) in values {
        secrets::apply(&env_id, &secret_kind(k.trim()), &v).await?;
    }
    if let Some(it) = get_item(&state.store, &env_id).await? {
        share::changed(&app, &state, &it.server_id, std::slice::from_ref(&env_id), &[]).await?;
    }
    Ok(())
}

/// Sends a request (variables from `env_id`); a saved request (`request_id`) keeps the
/// response in its history. `run_id` lets `api_cancel` stop it.
#[tauri::command]
pub async fn api_send(state: State<'_, AppState>, server_id: String, env_id: Option<String>, request: ApiRequest, request_id: Option<String>, run_id: String) -> CmdResult<ApiResponse> {
    let (fut, handle) = futures::future::abortable(run(&state, &server_id, env_id.as_deref(), &request, request_id.as_deref(), None));
    RUNNING.lock().unwrap().insert(run_id.clone(), handle);
    let r = fut.await;
    RUNNING.lock().unwrap().remove(&run_id);
    Ok(r.map_err(|_| anyhow!("richiesta annullata"))??)
}

#[tauri::command]
pub fn api_cancel(run_id: String) {
    if let Some(h) = RUNNING.lock().unwrap().remove(&run_id) {
        h.abort();
    }
}

/// The request with the variables resolved (for «Copia come curl»); with `mask` the secret
/// ones stay `{{name}}`. The URL comes back with its parameters.
#[tauri::command]
pub async fn api_resolve(state: State<'_, AppState>, env_id: Option<String>, request: ApiRequest, mask: bool) -> CmdResult<ApiRequest> {
    let (vars, keep) = env_vars(&state.store, env_id.as_deref(), mask).await?;
    let mut r = resolve(&request, &vars, &keep)?;
    r.url = full_url(&r)?.to_string();
    r.params.clear();
    if let Auth::Apikey { in_query: true, .. } = r.auth {
        r.auth = Auth::None;
    }
    Ok(r)
}

/// «Salva» on a response body (text, or base64 for binary bodies).
#[tauri::command]
pub async fn api_save_body(path: String, body: String, base64: bool) -> CmdResult<()> {
    let bytes = if base64 { base64::engine::general_purpose::STANDARD.decode(body.as_bytes()).map_err(|e| anyhow!("body non valido: {e}"))? } else { body.into_bytes() };
    tokio::fs::write(&path, bytes).await.map_err(|e| anyhow!("scrittura di {path}: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn api_history(state: State<'_, AppState>, request_id: String) -> CmdResult<Vec<HistoryEntry>> {
    Ok(history(&state.store, &request_id).await?)
}

#[tauri::command]
pub async fn api_history_clear(state: State<'_, AppState>, request_id: String) -> CmdResult<()> {
    sqlx::query("DELETE FROM api_history WHERE request_id = ?").bind(&request_id).execute(&state.store.pool).await.map_err(anyhow::Error::from)?;
    Ok(())
}

/// Routes of the Laravel app on the server (`php artisan route:list --json`) and its APP_URL.
#[tauri::command]
pub async fn api_laravel_routes(state: State<'_, AppState>, server_id: String, app: Option<String>) -> CmdResult<LaravelRoutes> {
    use crate::sinlog::laravel;
    let (config, target) = state.ssh_target(&server_id).await?;
    let app = app.filter(|a| !a.trim().is_empty()).or_else(|| config.app_path.clone()).unwrap_or_default();
    if app.trim().is_empty() {
        return Err(crate::error::AppError::other("indica la cartella dell'app Laravel (percorso dell'app nel server)"));
    }
    let out = laravel::artisan(&state.ssh, &target, &app, "route:list --json").await?;
    if !out.ok {
        return Err(crate::error::AppError::other(format!("php artisan route:list: {}", out.output.trim())));
    }
    let routes = parse_routes(&out.output)?;
    let app_url = laravel::read_env(&state.ssh, &target, &app).await.ok().and_then(|v| v.get("APP_URL").cloned()).filter(|u| !u.trim().is_empty());
    Ok(LaravelRoutes { routes, app_url })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(kv: &[(&str, &str)]) -> HashMap<String, String> {
        kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn substitutes_variables() {
        let v = vars(&[("base_url", "http://localhost:8080"), ("token", "abc")]);
        let mut miss = Vec::new();
        assert_eq!(substitute("{{ base_url }}/api?t={{token}}", &v, &HashSet::new(), &mut miss), "http://localhost:8080/api?t=abc");
        assert!(miss.is_empty());
        let keep: HashSet<String> = ["secret".to_string()].into();
        assert_eq!(substitute("{{secret}} {{nope}} {{nope}} {{open", &v, &keep, &mut miss), "{{secret}} {{nope}} {{nope}} {{open");
        assert_eq!(miss, vec!["nope".to_string()]);
        assert_eq!(substitute("{{$uuid}}", &v, &keep, &mut miss).len(), 36);
    }

    #[test]
    fn resolve_reports_missing() {
        let req = ApiRequest { url: "{{base_url}}/x".into(), auth: Auth::Bearer { token: "{{token}}".into(), prefix: String::new() }, ..Default::default() };
        let err = resolve(&req, &vars(&[("base_url", "h")]), &HashSet::new()).unwrap_err().to_string();
        assert!(err.contains("{{token}}"), "{err}");
        let r = resolve(&req, &vars(&[("base_url", "h"), ("token", "t")]), &HashSet::new()).unwrap();
        assert_eq!(r.url, "h/x");
    }

    #[tokio::test]
    async fn prepares_body_auth_and_params() {
        let req = ApiRequest {
            method: "post".into(),
            url: "localhost:8080/api/items?a=1".into(),
            params: vec![Pair { key: "b".into(), value: "2 3".into(), enabled: true, file: false }, Pair { key: "off".into(), value: "x".into(), enabled: false, file: false }],
            headers: vec![Pair { key: "X-Test".into(), value: "1".into(), enabled: true, file: false }],
            body: Body::Form { fields: vec![Pair { key: "nome".into(), value: "à b".into(), enabled: true, file: false }] },
            auth: Auth::Basic { username: "u".into(), password: "p".into() },
            ..Default::default()
        };
        let p = prepare(&req).await.unwrap();
        assert_eq!(p.method, reqwest::Method::POST);
        assert_eq!(p.url.as_str(), "http://localhost:8080/api/items?a=1&b=2+3");
        assert_eq!(String::from_utf8(p.body).unwrap(), "nome=%C3%A0+b");
        assert!(p.headers.contains(&("Authorization".into(), "Basic dTpw".into())));
        assert!(p.headers.contains(&("Content-Type".into(), "application/x-www-form-urlencoded".into())));
        let bad = ApiRequest { url: "ftp://x".into(), ..Default::default() };
        assert!(prepare(&bad).await.is_err());
    }

    #[test]
    fn parses_route_list() {
        let out = r#"Warning: something
[{"domain":null,"method":"GET|HEAD","uri":"api/users/{user}","name":"users.show","action":"App\\Http\\Controllers\\UserController@show","middleware":["api","auth:sanctum"]},
 {"domain":null,"method":"PUT|PATCH","uri":"/api/users/{user}","name":null,"action":"Closure","middleware":"api\nauth"}]"#;
        let r = parse_routes(out).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].methods, vec!["GET"]);
        assert_eq!(r[0].middleware, vec!["api", "auth:sanctum"]);
        assert_eq!(r[1].methods, vec!["PUT", "PATCH"]);
        assert_eq!(r[1].uri, "api/users/{user}");
        assert_eq!(r[1].middleware, vec!["api", "auth"]);
    }
}
