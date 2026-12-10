//! The personal API collection («Questo Mac → API») used by the personal dashboards' boxes and by
//! the Assistente's chat (`my_api_*`). Recipes and requests are written by Claude and run again
//! with nobody watching, so here a request is held to stricter rules than in the API tool:
//! - only GET and HEAD, no body, straight from this computer, TLS checked;
//! - every secret variable of the environment is bound to a host the user confirmed
//!   (`vars[i].host`): a request carrying its value anywhere (URL, header, auth) must go to that
//!   host, so changing `base_url` or a header cannot send a token elsewhere;
//! - redirects only within the same site (`ApiRequest::same_origin`);
//! - the response comes back with the secret values replaced by `••••`.
use std::collections::HashMap;
use std::net::IpAddr;

use anyhow::{anyhow, bail, Result};
use chrono::Datelike;
use serde_json::{json, Map, Value};
use tauri::State;

use super::{env_vars, full_url, get_item, list_items, resolve, save_items, secret_kind, send, ApiItem, ApiRequest, ApiResponse, Auth, Body, Via};
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::secrets;

/// The server id of the personal collection («Questo Mac»).
pub const COLLECTION: &str = "local";
/// What stands for a secret value in what comes back.
pub const HIDDEN: &str = "••••";

/// The personal collection; requests excluded from agents («agents»: false) are left out.
pub async fn items(state: &AppState) -> Result<Vec<ApiItem>> {
    Ok(list_items(&state.store, COLLECTION).await?.into_iter().filter(|i| !(i.kind == "request" && i.data["agents"].as_bool() == Some(false))).collect())
}

/// `{{oggi}}`, `{{ieri}}`, `{{lunedi}}`, `{{inizio_mese}}` as dates YYYY-MM-DD (as `recipe.ts` `resolveDates`).
pub fn resolve_dates(v: &Value, today: chrono::NaiveDate) -> Value {
    match v {
        Value::String(s) => {
            let f = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
            let monday = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
            let first = today.with_day(1).unwrap_or(today);
            static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\{\{\s*(oggi|ieri|lunedi|inizio_mese)\s*\}\}").unwrap());
            let out = RE.replace_all(s, |c: &regex::Captures| {
                f(match &c[1] {
                    "oggi" => today,
                    "ieri" => today - chrono::Duration::days(1),
                    "lunedi" => monday,
                    _ => first,
                })
            });
            Value::String(out.into_owned())
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve_dates(x, today)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), resolve_dates(x, today))).collect()),
        other => other.clone(),
    }
}

/// The host a secret is bound to, as the user wrote it (a URL is accepted too).
pub fn bound_host(raw: &str) -> String {
    let raw = raw.trim();
    let host = if raw.contains("://") { url::Url::parse(raw).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default() } else { raw.split(['/', ':']).next().unwrap_or("").to_string() };
    host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase()
}

/// The secret variables of an environment: name → (value, bound host).
async fn secrets_of(env: Option<&ApiItem>, vars: &HashMap<String, String>) -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    let Some(env) = env else { return out };
    for v in env.data["vars"].as_array().into_iter().flatten() {
        let key = v["key"].as_str().unwrap_or("").trim().to_string();
        if key.is_empty() || v["secret"].as_bool() != Some(true) || v["enabled"].as_bool() == Some(false) {
            continue;
        }
        let value = vars.get(&key).cloned().unwrap_or_default();
        out.insert(key, (value, bound_host(v["host"].as_str().unwrap_or(""))));
    }
    // The OAuth token: bound to the API host the user confirmed when logging in.
    if let Some(cfg) = crate::oauth::EnvOauth::of(&env.data) {
        out.insert(crate::oauth::VAR.into(), (vars.get(crate::oauth::VAR).cloned().unwrap_or_default(), bound_host(&cfg.host)));
    }
    out
}

/// Every text of a request that is sent: URL, parameters, headers, auth and body.
fn texts(r: &ApiRequest) -> Vec<String> {
    let mut v = vec![r.url.clone()];
    for p in r.params.iter().chain(r.headers.iter()) {
        v.push(p.key.clone());
        v.push(p.value.clone());
    }
    match &r.auth {
        Auth::Basic { username, password } => v.extend([username.clone(), password.clone()]),
        Auth::Bearer { token, prefix } => v.extend([token.clone(), prefix.clone()]),
        Auth::Apikey { key, value, .. } => v.extend([key.clone(), value.clone()]),
        Auth::None | Auth::Inherit => {}
    }
    match &r.body {
        Body::None => {}
        Body::Json { text } | Body::Text { text, .. } => v.push(text.clone()),
        Body::Form { fields } | Body::Multipart { fields } => fields.iter().for_each(|f| v.extend([f.key.clone(), f.value.clone()])),
        Body::File { path, .. } => v.push(path.clone()),
    }
    v
}

/// This computer: plain http is accepted there (a service on localhost).
fn is_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// The secrets whose value the request carries (URL, parameters, headers, auth, body).
fn carried<'a>(resolved: &ApiRequest, secrets: &'a HashMap<String, (String, String)>) -> Vec<&'a String> {
    let mut all = texts(resolved);
    if let Ok(u) = full_url(resolved) {
        all.push(u.to_string());
    }
    let mut keys: Vec<&String> = secrets.keys().filter(|k| !secrets[*k].0.is_empty() && all.iter().any(|t| t.contains(secrets[*k].0.as_str()))).collect();
    keys.sort();
    keys
}

/// The first of `resolved` that is the address of a peer of this Mac's NetBird client.
fn pick_peer_ip(resolved: &[IpAddr], peers: &[crate::notify::netbird::LocalPeer]) -> Option<IpAddr> {
    resolved.iter().copied().find(|ip| peers.iter().any(|p| p.ip.parse::<IpAddr>().ok() == Some(*ip)))
}

/// Plain http with a secret, to a host that is not this computer: the NetBird peer the host
/// resolves to now, if the NetBird client of this Mac is up (the traffic then goes in its
/// WireGuard tunnel). The request is then pinned to that address. 100.64.0.0/10 alone is not
/// enough: it is also the providers' CGNAT, out on the Internet when NetBird is off.
async fn netbird_ip(state: &AppState, resolved: &ApiRequest, secrets: &HashMap<String, (String, String)>) -> Option<IpAddr> {
    let url = full_url(resolved).ok()?;
    let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if url.scheme() != "http" || is_local(&host) || carried(resolved, secrets).is_empty() {
        return None;
    }
    let local = state.monitor.netbird_local(false).await;
    if !local.found || local.problem().is_some() {
        return None;
    }
    let ips: Vec<IpAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => tokio::net::lookup_host((host.as_str(), url.port_or_known_default()?)).await.ok()?.map(|a| a.ip()).collect(),
    };
    pick_peer_ip(&ips, &local.peers)
}

/// Checks a resolved request against the bound hosts: every secret whose value it carries must
/// be bound to the host it goes to, over https (http only to this computer, or to a NetBird peer:
/// `netbird` is true when `netbird_ip` found the host among them).
pub fn check_hosts(resolved: &ApiRequest, secrets: &HashMap<String, (String, String)>, netbird: bool) -> Result<()> {
    let url = full_url(resolved)?;
    let host = url.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    for k in carried(resolved, secrets) {
        let (_, bound) = &secrets[k];
        if bound.is_empty() {
            bail!("il segreto {{{{{k}}}}} non è legato a un indirizzo: l'utente lo lega in Questo Mac → API → Ambienti («Solo per»), oppure reinserendolo quando la chat lo chiede");
        }
        if *bound != host {
            bail!("il segreto {{{{{k}}}}} si può mandare solo a {bound}, ma la richiesta va a {host}: non viene inviata");
        }
        if url.scheme() != "https" && !is_local(&host) && !netbird {
            bail!("il segreto {{{{{k}}}}} viaggerebbe in chiaro (http://{host}): usa https, oppure un peer NetBird (con NetBird connesso su questo Mac, il traffico è cifrato)");
        }
    }
    Ok(())
}

/// A header or parameter that carries a credential by its name.
pub fn is_secret_name(k: &str) -> bool {
    let k = k.trim().to_ascii_lowercase();
    ["authorization", "cookie", "token", "secret", "key", "auth", "password", "passwd", "pwd", "signature", "session"].iter().any(|w| k.contains(w))
}

/// A value that should be one `{{variable}}` and is not: a credential written as is.
pub fn literal_secret(v: &str) -> bool {
    let t = v.trim();
    !t.is_empty() && !(t.starts_with("{{") && t.ends_with("}}") && t.matches("{{").count() == 1)
}

/// Credentials of a request (auth, and headers or parameters named like one) must come from a
/// secret variable of the environment, the only ones bound to a host: a token written in the
/// request or in its folder would follow a `base_url` changed by the chat.
pub fn check_credentials(r: &ApiRequest, secret_keys: &[String]) -> Result<()> {
    let from_secret = |v: &str| {
        let t = v.trim();
        t.is_empty() || (!literal_secret(t) && secret_keys.iter().any(|k| t[2..t.len() - 2].trim() == k))
    };
    let creds: Vec<&str> = match &r.auth {
        Auth::Basic { password, .. } => vec![password.as_str()],
        Auth::Bearer { token, .. } => vec![token.as_str()],
        Auth::Apikey { value, .. } => vec![value.as_str()],
        Auth::None | Auth::Inherit => vec![],
    };
    let named = r.headers.iter().chain(r.params.iter()).filter(|p| p.enabled && is_secret_name(&p.key)).map(|p| p.value.as_str());
    for v in creds.into_iter().chain(named) {
        if !from_secret(v) {
            bail!("la richiesta ha una credenziale scritta per esteso (o in una variabile non segreta): mettila in una variabile segreta dell'ambiente con «Solo per», poi usala come {{{{nome}}}}");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- hosts allowed

/// Hosts the user allowed for the dashboards and the chat (the first call to a new one asks).
const HOSTS: &str = "api_hosts_allowed";

pub async fn allowed_hosts(store: &crate::store::Store) -> Vec<String> {
    store.get_setting::<Vec<String>>(HOSTS).await.ok().flatten().unwrap_or_default()
}

pub async fn allow_host(store: &crate::store::Store, host: &str) -> Result<()> {
    let h = bound_host(host);
    let mut all = allowed_hosts(store).await;
    if !h.is_empty() && !all.contains(&h) {
        all.push(h);
        store.set_setting(HOSTS, Some(&all)).await?;
    }
    Ok(())
}

/// The text with every secret value replaced by `••••` (values shorter than 4 characters are left: they would hide too much).
pub fn scrub_text(t: &str, values: &[String]) -> String {
    let mut out = t.to_string();
    for v in values.iter().filter(|v| v.len() >= 4) {
        if out.contains(v.as_str()) {
            out = out.replace(v.as_str(), HIDDEN);
        }
    }
    out
}

pub fn scrub(mut r: ApiResponse, values: &[String]) -> ApiResponse {
    if !r.body_base64 {
        r.body = scrub_text(&r.body, values);
    }
    for (_, v) in r.headers.iter_mut() {
        *v = scrub_text(v, values);
    }
    r.url = scrub_text(&r.url, values);
    for x in r.redirects.iter_mut() {
        x.url = scrub_text(&x.url, values);
    }
    r
}

/// A request of the personal collection as a box or the chat sends it.
pub struct Sent {
    pub response: ApiResponse,
    /// The request's URL as written (with `{{variables}}`): what may be shown.
    pub shown_url: String,
    pub label: String,
}

/// A request checked and resolved, not sent yet.
pub struct Ready {
    resolved: ApiRequest,
    values: Vec<String>,
    pub shown_url: String,
    pub label: String,
    /// Where it goes: the host must be allowed (`allowed_hosts`).
    pub host: String,
}

/// Checks and resolves a saved request (by id or name) of the personal collection with the strict
/// rules. `query` and `path_params` may hold dates (`{{oggi}}`…) but no other `{{…}}`.
pub async fn prepare(state: &AppState, request: &str, environment: Option<&str>, query: &Map<String, Value>, path_params: &Map<String, Value>) -> Result<Ready> {
    let items = items(state).await?;
    let item = crate::mcp::api::find_request(&items, request)?.clone();
    let label = crate::mcp::api::label(&items, &item);
    let today = chrono::Local::now().date_naive();
    let query = resolve_dates(&Value::Object(query.clone()), today);
    let path_params = resolve_dates(&Value::Object(path_params.clone()), today);
    if serde_json::to_string(&query)?.contains("{{") || serde_json::to_string(&path_params)?.contains("{{") {
        bail!("in «query» e «pathParams» niente {{{{variabili}}}}: solo valori e le date {{{{oggi}}}}, {{{{ieri}}}}, {{{{lunedi}}}}, {{{{inizio_mese}}}}");
    }
    let mut req = super::effective(&items, &item)?;
    let method = req.method.trim().to_ascii_uppercase();
    if !matches!(method.as_str(), "" | "GET" | "HEAD") {
        bail!("«{label}» è una {method}: dalle dashboard e dalla chat si mandano solo GET (letture)");
    }
    if !matches!(req.body, Body::None) {
        bail!("«{label}» ha un body: le richieste delle dashboard non ne hanno (toglilo in Questo Mac → API)");
    }
    crate::mcp::api::customize(&mut req, &json!({ "query": query, "pathParams": path_params }))?;
    let shown_url = req.url.trim().to_string();
    req.via = Via::Direct;
    req.tls_insecure = false;
    req.dial_host = None;
    req.same_origin = true;
    if matches!(req.auth, Auth::Inherit) {
        req.auth = Auth::None;
    }
    let env = crate::mcp::api::find_env(&items, environment, &req)?;
    let env_id = env.map(|e| e.id.clone());
    let (vars, keep) = env_vars(&state.store, env_id.as_deref(), false).await?;
    let secrets = secrets_of(env, &vars).await;
    let secret_keys: Vec<String> = secrets.keys().cloned().collect();
    check_credentials(&req, &secret_keys)?;
    let mut resolved = resolve(&req, &vars, &keep)?;
    let peer = netbird_ip(state, &resolved, &secrets).await;
    check_hosts(&resolved, &secrets, peer.is_some())?;
    resolved.pin_ip = peer;
    let host = full_url(&resolved)?.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    let values = secrets.values().map(|(v, _)| v.clone()).filter(|v| !v.is_empty()).collect();
    Ok(Ready { resolved, values, shown_url, label, host })
}

/// Sends a prepared request; its host must be allowed.
pub async fn send_ready(state: &AppState, r: Ready) -> Result<Sent> {
    if !allowed_hosts(&state.store).await.contains(&r.host) {
        bail!("{} non è fra gli indirizzi consentiti: la prima chiamata la fa la chat dell'Assistente, che chiede il permesso", r.host);
    }
    let response = scrub(send(state, COLLECTION, &r.resolved).await?, &r.values);
    Ok(Sent { response, shown_url: r.shown_url, label: r.label })
}

/// `prepare` and `send_ready` (boxes: the host must be allowed already).
pub async fn run(state: &AppState, request: &str, environment: Option<&str>, query: &Map<String, Value>, path_params: &Map<String, Value>) -> Result<Sent> {
    send_ready(state, prepare(state, request, environment, query, path_params).await?).await
}

/// What a box gets: the body as JSON when it is JSON, else the text; an error status is an error.
pub fn box_value(s: &Sent) -> Result<Value> {
    let r = &s.response;
    if r.status >= 400 {
        let body: String = r.body.chars().take(300).collect();
        bail!("{}: {} {}{}", s.label, r.status, r.status_text, if body.trim().is_empty() { String::new() } else { format!(" — {}", body.trim()) });
    }
    if r.body_base64 {
        bail!("{}: la risposta non è testo ({} byte)", s.label, r.size);
    }
    Ok(serde_json::from_str(&r.body).unwrap_or_else(|_| Value::String(r.body.clone())))
}

/// Binds a secret variable of an environment of the personal collection to a host and sets its
/// value (the dialog of `my_api_secret_ask`, or the API tool): the variable is made secret if it was not.
pub async fn bind_secret(state: &AppState, env_id: &str, key: &str, host: &str, value: Option<&str>) -> Result<()> {
    let key = key.trim();
    let host = bound_host(host);
    if key.is_empty() {
        bail!("manca il nome della variabile");
    }
    if host.is_empty() {
        bail!("scrivi l'indirizzo (host) a cui si può mandare il segreto, per esempio api.esempio.it");
    }
    let mut env = get_item(&state.store, env_id).await?.filter(|i| i.kind == "env").ok_or_else(|| anyhow!("ambiente non trovato"))?;
    let vars = env.data["vars"].as_array().cloned().unwrap_or_default();
    let mut found = false;
    let mut out: Vec<Value> = vars
        .into_iter()
        .map(|mut v| {
            if v["key"].as_str().map(str::trim) == Some(key) {
                found = true;
                v["secret"] = json!(true);
                v["value"] = json!("");
                v["host"] = json!(host);
                if v.get("enabled").is_none() {
                    v["enabled"] = json!(true);
                }
            }
            v
        })
        .collect();
    if !found {
        out.push(json!({ "key": key, "value": "", "enabled": true, "secret": true, "host": host }));
    }
    env.data["vars"] = Value::Array(out);
    save_items(&state.store, vec![env]).await?;
    // The user wrote the host: requests may go there.
    allow_host(&state.store, &host).await?;
    if let Some(v) = value {
        secrets::set(env_id, &secret_kind(key), v.trim()).await?;
    }
    Ok(())
}

/// The secret dialog (`my_api_secret_ask`): binds the variable to the host and saves the value.
#[tauri::command]
pub async fn api_env_secret_bind(state: State<'_, AppState>, env_id: String, key: String, host: String, value: String) -> CmdResult<()> {
    if value.trim().is_empty() {
        return Err(anyhow!("scrivi il valore").into());
    }
    bind_secret(&state, &env_id, &key, &host, Some(&value)).await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::Pair;

    fn secrets(host: &str) -> HashMap<String, (String, String)> {
        HashMap::from([("token".to_string(), ("s3gr3t0-lungo".to_string(), host.to_string()))])
    }

    fn req(url: &str) -> ApiRequest {
        ApiRequest { url: url.into(), auth: Auth::Bearer { token: "s3gr3t0-lungo".into(), prefix: String::new() }, ..Default::default() }
    }

    #[test]
    fn secrets_go_only_to_their_host() {
        assert!(check_hosts(&req("https://api.portale.it/v1/ordini"), &secrets("api.portale.it"), false).is_ok());
        let e = check_hosts(&req("https://evil.example/x"), &secrets("api.portale.it"), false).unwrap_err().to_string();
        assert!(e.contains("solo a api.portale.it"), "{e}");
        let e = check_hosts(&req("https://api.portale.it/x"), &secrets(""), false).unwrap_err().to_string();
        assert!(e.contains("non è legato"), "{e}");
        // In the query string or a header, the same.
        let q = ApiRequest { url: "https://evil.example/".into(), params: vec![Pair { key: "k".into(), value: "s3gr3t0-lungo".into(), enabled: true, file: false }], ..Default::default() };
        assert!(check_hosts(&q, &secrets("api.portale.it"), false).is_err());
        let h = ApiRequest { url: "https://evil.example/".into(), headers: vec![Pair { key: "X-Key".into(), value: "s3gr3t0-lungo".into(), enabled: true, file: false }], ..Default::default() };
        assert!(check_hosts(&h, &secrets("api.portale.it"), false).is_err());
        // A request not carrying the secret goes anywhere.
        assert!(check_hosts(&ApiRequest { url: "https://altro.it/".into(), ..Default::default() }, &secrets("api.portale.it"), false).is_ok());
        // A value JSON would escape (quotes, backslash) is found all the same.
        let odd = HashMap::from([("pw".to_string(), ("a\"b\\c-lunga".to_string(), "api.portale.it".to_string()))]);
        let basic = ApiRequest { url: "https://evil.example/".into(), auth: Auth::Basic { username: "u".into(), password: "a\"b\\c-lunga".into() }, ..Default::default() };
        assert!(check_hosts(&basic, &odd, false).is_err());
        // Over plain http only to this computer.
        assert!(check_hosts(&req("http://api.portale.it/x"), &secrets("api.portale.it"), false).unwrap_err().to_string().contains("in chiaro"));
        assert!(check_hosts(&req("http://127.0.0.1:8080/x"), &secrets("127.0.0.1"), false).is_ok());
        // Or to a NetBird peer (`netbird_ip` found it), still only to the bound host.
        assert!(check_hosts(&req("http://office-docker:3001/x"), &secrets("office-docker"), false).unwrap_err().to_string().contains("NetBird"));
        assert!(check_hosts(&req("http://office-docker:3001/x"), &secrets("office-docker"), true).is_ok());
        assert!(check_hosts(&req("http://altro-peer:3001/x"), &secrets("office-docker"), true).unwrap_err().to_string().contains("solo a office-docker"));
        assert_eq!(bound_host("https://API.Portale.it:8443/v1"), "api.portale.it");
        assert_eq!(bound_host("api.portale.it/v1"), "api.portale.it");
    }

    #[test]
    fn netbird_peer_address() {
        let peer = |ip: &str| crate::notify::netbird::LocalPeer { fqdn: "office-docker.netbird.cloud".into(), ip: ip.into(), status: "Connected".into(), since: None, connection_type: "P2P".into(), latency_ms: None };
        let peers = [peer("100.92.10.4")];
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(pick_peer_ip(&[ip("100.92.10.4")], &peers), Some(ip("100.92.10.4")));
        assert_eq!(pick_peer_ip(&[ip("203.0.113.5"), ip("100.92.10.4")], &peers), Some(ip("100.92.10.4")));
        // In 100.64.0.0/10 but not a peer (the provider's CGNAT): no.
        assert_eq!(pick_peer_ip(&[ip("100.92.10.9")], &peers), None);
        assert_eq!(pick_peer_ip(&[ip("100.92.10.4")], &[]), None);
    }

    #[test]
    fn credentials_only_from_secrets() {
        let keys = vec!["token".to_string()];
        let ok = ApiRequest { auth: Auth::Bearer { token: "{{token}}".into(), prefix: String::new() }, headers: vec![Pair { key: "Accept".into(), value: "json".into(), enabled: true, file: false }], ..Default::default() };
        assert!(check_credentials(&ok, &keys).is_ok());
        let literal = ApiRequest { headers: vec![Pair { key: "X-Api-Key".into(), value: "abc123".into(), enabled: true, file: false }], ..Default::default() };
        assert!(check_credentials(&literal, &keys).is_err());
        // A plain variable is not bound to a host either.
        let plain = ApiRequest { auth: Auth::Bearer { token: "{{base_token}}".into(), prefix: String::new() }, ..Default::default() };
        assert!(check_credentials(&plain, &keys).is_err());
        let q = ApiRequest { params: vec![Pair { key: "api_key".into(), value: "abc123".into(), enabled: true, file: false }], ..Default::default() };
        assert!(check_credentials(&q, &keys).is_err());
    }

    /// A local server: `/echo` answers with the Authorization it got, `/away` sends to another origin.
    /// GET /echo: `{got: the Authorization header}`; GET /away: a redirect elsewhere.
    pub(crate) async fn local_server() -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut c, _)) = l.accept().await else { break };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = c.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let auth = req.lines().find(|l| l.to_ascii_lowercase().starts_with("authorization:")).unwrap_or("").to_string();
                    let resp = if req.starts_with("GET /away") {
                        format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/echo\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    } else {
                        let body = json!({ "got": auth }).to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    };
                    let _ = c.write_all(resp.as_bytes()).await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn end_to_end_with_an_environment() {
        let dir = std::env::temp_dir().join(format!("connector-strict-e2e-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let state = crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask));
        let port = local_server().await;
        let item = |kind: &str, data: Value| ApiItem { id: String::new(), server_id: COLLECTION.into(), kind: kind.into(), data, updated_at: String::new() };
        let env = save_items(&state.store, vec![item("env", json!({ "name": "Locale", "vars": [{ "key": "base_url", "value": format!("http://127.0.0.1:{port}"), "enabled": true }] }))]).await.unwrap()[0].id.clone();
        save_items(
            &state.store,
            vec![
                item("request", json!({ "name": "echo", "method": "GET", "url": "{{base_url}}/echo", "auth": { "type": "bearer", "token": "{{token}}" } })),
                item("request", json!({ "name": "away", "method": "GET", "url": "{{base_url}}/away" })),
                item("request", json!({ "name": "altrove", "method": "GET", "url": format!("http://localhost:{port}/echo") })),
            ],
        )
        .await
        .unwrap();
        bind_secret(&state, &env, "token", "127.0.0.1", Some("s3gr3t0-lungo")).await.unwrap();
        let none = Map::new();
        let sent = run(&state, "echo", None, &none, &none).await.unwrap();
        assert_eq!(sent.response.status, 200);
        assert!(sent.response.body.contains(HIDDEN) && !sent.response.body.contains("s3gr3t0"), "{}", sent.response.body);
        let e = run(&state, "away", None, &none, &none).await.err().unwrap().to_string();
        assert!(e.contains("rimanda"), "{e}");
        let e = run(&state, "altrove", None, &none, &none).await.err().unwrap().to_string();
        assert!(e.contains("consentiti"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn responses_are_scrubbed() {
        let r = ApiResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: String::new(),
            headers: vec![("x-echo".into(), "Bearer s3gr3t0-lungo".into())],
            body: r#"{"token":"s3gr3t0-lungo","n":1}"#.into(),
            body_base64: false,
            size: 1,
            truncated: false,
            elapsed_ms: 1,
            ttfb_ms: 1,
            url: "https://a.it/?k=s3gr3t0-lungo".into(),
            redirects: vec![],
            via: "direct".into(),
            at: String::new(),
        };
        let r = scrub(r, &["s3gr3t0-lungo".into()]);
        assert!(!serde_json::to_string(&r).unwrap().contains("s3gr3t0"));
        assert!(r.body.contains(HIDDEN));
    }

    #[test]
    fn dates() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 11, 26).unwrap(); // a Thursday
        let v = resolve_dates(&json!({ "from": "{{lunedi}}", "to": "{{oggi}}", "m": ["{{inizio_mese}}", "{{ieri}}"] }), d);
        assert_eq!(v, json!({ "from": "2026-11-23", "to": "2026-11-26", "m": ["2026-11-01", "2026-11-25"] }));
    }

    #[tokio::test]
    async fn strict_requests() {
        let dir = std::env::temp_dir().join(format!("connector-strict-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let state = crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask));
        let mk = |name: &str, data: Value| ApiItem { id: String::new(), server_id: COLLECTION.into(), kind: "request".into(), data: { let mut d = data; d["name"] = json!(name); d }, updated_at: String::new() };
        save_items(
            &state.store,
            vec![
                mk("post", json!({ "method": "POST", "url": "https://a.it/x" })),
                mk("file", json!({ "method": "GET", "url": "https://a.it/x", "body": { "type": "file", "path": "/etc/passwd" } })),
                mk("ok", json!({ "method": "GET", "url": "https://a.it/{id}" })),
            ],
        )
        .await
        .unwrap();
        let none = Map::new();
        let e = |r: Result<Sent>| r.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e(run(&state, "post", None, &none, &none).await).contains("solo GET"));
        assert!(e(run(&state, "file", None, &none, &none).await).contains("body"));
        let q: Map<String, Value> = serde_json::from_value(json!({ "k": "{{token}}" })).unwrap();
        let p: Map<String, Value> = serde_json::from_value(json!({ "id": 1 })).unwrap();
        assert!(e(run(&state, "ok", None, &q, &p).await).contains("niente {{variabili}}"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
