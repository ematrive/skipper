//! The saved API requests of the server for agents: listed and called by name. GET, HEAD and
//! OPTIONS run directly; the other methods go through `propose_api` (the user approves).
//! Skipper resolves the variables (tokens stay in the keychain) and sends the request; the
//! agent sees the request as written (`{{token}}`) and the response, masked.
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::mask::Masker;
use super::tools::Output;
use super::AgentSession;
use crate::api::{self, ApiItem, ApiRequest, ApiResponse, Body, Pair};
use crate::manager::AppState;

/// Response text sent to the agent.
const MAX_BODY: usize = 40_000;

pub fn definitions() -> Vec<Value> {
    let req = json!({ "type": "string", "description": "Saved request: name (or «Folder / name» when names repeat) or id, as listed by `api_requests`." });
    let custom = json!({
        "environment": { "type": "string", "description": "Environment name for the {{variables}} (needed when the server has more than one)." },
        "pathParams": { "type": "object", "additionalProperties": { "type": ["string", "number"] }, "description": "Values for {name} placeholders in the URL (Laravel route parameters), e.g. {\"ordine\": 1001}." },
        "query": { "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] }, "description": "Query parameters to set (they replace saved ones with the same name)." }
    });
    let mut call_props = custom.clone();
    call_props["request"] = req.clone();
    vec![
        json!({
            "name": "api_requests",
            "title": "Richieste API salvate",
            "description": "Lists the HTTP requests saved in Skipper for this server (the user's API collection: folder, name, method, URL with {{variables}}, environments). Use them to check what the application answers (endpoints, health checks) instead of curl.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true },
        }),
        json!({
            "name": "api_call",
            "title": "Chiama un'API (lettura)",
            "description": "Sends a saved GET, HEAD or OPTIONS request and returns status, headers and body (personal data may be masked). Skipper fills the variables and credentials. For POST, PUT, PATCH and DELETE use `propose_api`: the user must approve.",
            "inputSchema": { "type": "object", "properties": call_props, "required": ["request"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true },
        }),
    ]
}

pub fn propose_definition() -> Value {
    let mut props = json!({
        "request": { "type": "string", "description": "Saved request (name or id, see `api_requests`)." },
        "environment": { "type": "string" },
        "pathParams": { "type": "object", "additionalProperties": { "type": ["string", "number"] } },
        "query": { "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] } },
        "body": { "description": "Body to send instead of the saved one: a JSON value, or text." },
        "reason": { "type": "string", "description": "Why this call fixes the problem, in the user's language: the user reads it before approving." }
    });
    props["environment"]["description"] = json!("Environment name for the {{variables}}.");
    json!({
        "name": "propose_api",
        "title": "Proponi una chiamata API",
        "description": "Proposes to send a saved POST, PUT, PATCH or DELETE request (with optional path parameters, query and body). Nothing is sent now: Skipper shows the user the method, URL, body and your reason; the user approves or rejects. The call waits for that decision (up to 10 minutes) and returns the response.",
        "inputSchema": { "type": "object", "properties": props, "required": ["request", "reason"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true },
    })
}

/// The server's API items; requests excluded from agents are left out.
async fn items(state: &AppState, session: &AgentSession) -> Result<Vec<ApiItem>> {
    Ok(api::list_items(&state.store, &session.server_id).await?.into_iter().filter(|i| !(i.kind == "request" && i.data["agents"].as_bool() == Some(false))).collect())
}

fn folder_path(items: &[ApiItem], it: &ApiItem) -> String {
    let mut parts = Vec::new();
    let mut p = it.data["parentId"].as_str().map(str::to_string);
    while let Some(id) = p {
        let Some(f) = items.iter().find(|i| i.kind == "folder" && i.id == id).filter(|_| parts.len() < 20) else { break };
        parts.insert(0, f.data["name"].as_str().unwrap_or("").to_string());
        p = f.data["parentId"].as_str().map(str::to_string);
    }
    parts.join(" / ")
}

pub fn label(items: &[ApiItem], it: &ApiItem) -> String {
    let name = it.data["name"].as_str().unwrap_or("");
    match folder_path(items, it) {
        f if f.is_empty() => name.to_string(),
        f => format!("{f} / {name}"),
    }
}

pub async fn list(state: &AppState, session: &AgentSession) -> Result<Output> {
    let items = items(state, session).await?;
    let reqs: Vec<Value> = items
        .iter()
        .filter(|i| i.kind == "request")
        .map(|r| json!({ "id": r.id, "name": label(&items, r), "method": r.data["method"], "url": r.data["url"], "notes": r.data["notes"] }))
        .collect();
    let envs: Vec<Value> = items
        .iter()
        .filter(|i| i.kind == "env")
        .map(|e| json!({ "name": e.data["name"], "variables": e.data["vars"].as_array().map(|v| v.iter().filter_map(|x| x["key"].as_str()).collect::<Vec<_>>()) }))
        .collect();
    let n = reqs.len();
    let note = if n == 0 { "No saved requests for this server: the user can add them in Skipper (API)." } else { "Call GET/HEAD/OPTIONS ones with api_call, the others with propose_api." };
    Ok(Output { text: json!({ "requests": reqs, "environments": envs, "note": note }).to_string(), rows: Some(n) })
}

/// The saved request named by the agent, as it would be sent (folders applied, agent's
/// changes in), with the environment to use.
pub struct Prepared {
    pub item: ApiItem,
    pub label: String,
    pub request: ApiRequest,
    pub env_id: Option<String>,
    pub env_name: Option<String>,
}

pub async fn prepare(state: &AppState, session: &AgentSession, args: &Value) -> Result<Prepared> {
    prepare_in(&items(state, session).await?, args)
}

/// A saved request by id, «Cartella / nome» or name (the error lists the ones there are).
pub fn find_request<'a>(items: &'a [ApiItem], name: &str) -> Result<&'a ApiItem> {
    let reqs: Vec<&ApiItem> = items.iter().filter(|i| i.kind == "request").collect();
    let found: Vec<&&ApiItem> = reqs.iter().filter(|r| r.id == name || label(items, r).eq_ignore_ascii_case(name)).collect();
    let found = if found.is_empty() { reqs.iter().filter(|r| r.data["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).collect() } else { found };
    match found.as_slice() {
        [one] => Ok(**one),
        [] => bail!("richiesta «{name}» non trovata. Disponibili: {}", reqs.iter().map(|r| label(items, r)).collect::<Vec<_>>().join(", ")),
        more => bail!("più richieste si chiamano «{name}»: usa il percorso con la cartella o l'id ({})", more.iter().map(|r| format!("{} [{}]", label(items, r), r.id)).collect::<Vec<_>>().join(", ")),
    }
}

/// The environment named (id or name), or the only one there is; None when none is needed.
pub fn find_env<'a>(items: &'a [ApiItem], wanted: Option<&str>, request: &ApiRequest) -> Result<Option<&'a ApiItem>> {
    let envs: Vec<&ApiItem> = items.iter().filter(|i| i.kind == "env").collect();
    Ok(match wanted.map(str::trim).filter(|s| !s.is_empty()) {
        Some(e) => Some(*envs.iter().find(|x| x.id == e || x.data["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(e))).ok_or_else(|| anyhow!("ambiente «{e}» inesistente. Disponibili: {}", env_names(&envs)))?),
        None if envs.len() == 1 => Some(envs[0]),
        None if envs.is_empty() || !request_uses_vars(request) => None,
        None => bail!("ci sono più ambienti: indica «environment» ({})", env_names(&envs)),
    })
}

/// `prepare` on a list of items (the server's, or the personal collection's).
pub fn prepare_in(items: &[ApiItem], args: &Value) -> Result<Prepared> {
    let name = args.get("request").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «request»: il nome di una richiesta salvata"))?;
    let item = find_request(items, name)?.clone();
    let mut request = api::effective(items, &item)?;
    customize(&mut request, args)?;
    let env = find_env(items, args.get("environment").and_then(|v| v.as_str()), &request)?;
    Ok(Prepared { label: label(items, &item), item, request, env_id: env.map(|e| e.id.clone()), env_name: env.and_then(|e| e.data["name"].as_str().map(str::to_string)) })
}

impl Prepared {
    /// The URL with its parameters, variables not resolved (what the agent may see).
    pub fn shown_url(&self) -> String {
        let r = &self.request;
        let mut q: Vec<String> = r.params.iter().filter(|p| p.enabled && !p.key.is_empty()).map(|p| format!("{}={}", p.key, p.value)).collect();
        if let api::Auth::Apikey { key, value, in_query: true } = &r.auth {
            q.push(format!("{key}={value}"));
        }
        let url = r.url.trim().to_string();
        if q.is_empty() {
            url
        } else {
            format!("{url}{}{}", if url.contains('?') { '&' } else { '?' }, q.join("&"))
        }
    }
}

fn env_names(envs: &[&ApiItem]) -> String {
    envs.iter().filter_map(|e| e.data["name"].as_str()).collect::<Vec<_>>().join(", ")
}

fn request_uses_vars(r: &ApiRequest) -> bool {
    serde_json::to_string(r).is_ok_and(|s| s.contains("{{"))
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Path parameters, query and body chosen by the agent.
pub fn customize(r: &mut ApiRequest, args: &Value) -> Result<()> {
    if let Some(p) = args.get("pathParams").and_then(|v| v.as_object()) {
        for (k, v) in p {
            let val = urlencoding(&scalar(v));
            r.url = r.url.replace(&format!("{{{k}}}"), &val).replace(&format!("{{{k}?}}"), &val);
        }
    }
    if let Some(q) = args.get("query").and_then(|v| v.as_object()) {
        for (k, v) in q {
            r.params.retain(|p| p.key != *k);
            r.params.push(Pair { key: k.clone(), value: scalar(v), enabled: true, file: false });
        }
    }
    match args.get("body") {
        None | Some(Value::Null) => {}
        Some(Value::String(t)) => {
            r.body = match &r.body {
                Body::Text { content_type, .. } => Body::Text { text: t.clone(), content_type: content_type.clone() },
                _ if serde_json::from_str::<Value>(t).is_ok() => Body::Json { text: t.clone() },
                _ => Body::Text { text: t.clone(), content_type: "text/plain".into() },
            }
        }
        Some(v) => r.body = Body::Json { text: serde_json::to_string_pretty(v)? },
    }
    // `{name}` left in the path: the agent must give it.
    // (Optional parameters end with «?}», not a query string.)
    let path = r.url.replace("?}", "\u{1}");
    let path = path.split('?').next().unwrap_or("");
    let left: Vec<String> = path.split('/').filter(|s| s.starts_with('{') && !s.starts_with("{{") && (s.ends_with('}') || s.ends_with('\u{1}'))).map(|s| s.replace('\u{1}', "?}")).collect();
    if !left.is_empty() {
        bail!("mancano i parametri del percorso {}: passali in «pathParams»", left.join(", "));
    }
    Ok(())
}

fn urlencoding(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

/// The response for the agent: status, useful headers, body masked and cut.
/// `url` is the request as written (with `{{variables}}`): the resolved one may carry keys.
pub fn response_text(resp: &ApiResponse, url: &str, masker: &Masker) -> String {
    const HIDDEN: &[&str] = &["set-cookie", "authorization", "proxy-authorization", "www-authenticate"];
    let headers: serde_json::Map<String, Value> = resp.headers.iter().filter(|(k, _)| !HIDDEN.contains(&k.to_ascii_lowercase().as_str())).map(|(k, v)| (k.clone(), json!(v))).collect();
    let cut = |t: String| -> String {
        if t.len() <= MAX_BODY {
            return t;
        }
        let mut n = MAX_BODY;
        while !t.is_char_boundary(n) {
            n -= 1;
        }
        format!("{}… [risposta tagliata: {} byte in tutto]", &t[..n], resp.size)
    };
    let body = if resp.body_base64 {
        json!(format!("(contenuto binario, {} byte)", resp.size))
    } else {
        match serde_json::from_str::<Value>(&resp.body) {
            Ok(mut v) => {
                masker.json(&mut v);
                let t = v.to_string();
                if t.len() > MAX_BODY { json!(cut(t)) } else { v }
            }
            Err(_) => json!(cut(masker.text(&resp.body))),
        }
    };
    json!({ "status": resp.status, "statusText": resp.status_text, "elapsedMs": resp.elapsed_ms, "url": url, "redirects": resp.redirects.len(), "headers": headers, "body": body, "truncated": resp.truncated }).to_string()
}

pub async fn call(state: &AppState, session: &AgentSession, args: &Value) -> Result<Output> {
    let p = prepare(state, session, args).await?;
    if !api::is_safe(&p.request.method) {
        bail!("{} cambia i dati: usa «propose_api» con un motivo, l'utente deve approvarla", p.request.method.to_ascii_uppercase());
    }
    let resp = api::run(state, &session.server_id, p.env_id.as_deref(), &p.request, Some(&p.item.id), Some(&format!("agente {}", session.agent))).await?;
    Ok(Output { text: response_text(&resp, &p.shown_url(), &Masker::new(None)), rows: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn customize_request() {
        let mut r = ApiRequest { method: "PUT".into(), url: "{{base_url}}/api/ordini/{ordine}/righe/{riga?}".into(), body: Body::Json { text: "{}".into() }, ..Default::default() };
        let err = customize(&mut r.clone(), &json!({ "pathParams": { "ordine": 5 } })).unwrap_err().to_string();
        assert!(err.contains("{riga?}"), "{err}");
        customize(&mut r, &json!({ "pathParams": { "ordine": 1001, "riga": "a b" }, "query": { "force": true }, "body": { "stato": "chiuso" } })).unwrap();
        assert_eq!(r.url, "{{base_url}}/api/ordini/1001/righe/a%20b");
        assert_eq!(r.params[0].key, "force");
        assert_eq!(r.params[0].value, "true");
        assert!(matches!(&r.body, Body::Json { text } if text.contains("\"chiuso\"")));
    }

    #[test]
    fn response_is_masked_and_cookies_hidden() {
        let resp = ApiResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: String::new(),
            headers: vec![("set-cookie".into(), "laravel_session=abc".into()), ("content-type".into(), "application/json".into())],
            body: r#"{"email":"mario.rossi@example.com","password":"x"}"#.into(),
            body_base64: false,
            size: 50,
            truncated: false,
            elapsed_ms: 3,
            ttfb_ms: 3,
            url: "http://h/".into(),
            redirects: vec![],
            via: "direct".into(),
            at: String::new(),
        };
        let t = response_text(&resp, "{{base_url}}/x?key={{api_key}}", &Masker::new(None));
        assert!(!t.contains("laravel_session") && !t.contains("mario.rossi@example.com"), "{t}");
        assert!(t.contains("content-type"));
    }
}
