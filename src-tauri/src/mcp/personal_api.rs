//! The personal API collection («Questo Mac → API») for the Assistente's general chat: it lists,
//! calls (GET only, `api::strict`), saves requests and environments, and asks the user for the
//! secrets through a dialog of Skipper: the chat never sees or writes a token. Requests it saves
//! go in the folder «Dashboard». Every change is told to the interface (`api` action).
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::assistant::{AssistantSession, AGENT, CHILD_PREFIX};
use super::mask::Masker;
use super::{propose, tools, AgentEvent, Host};
use crate::api::strict::{self, COLLECTION};
use crate::api::{self, ApiItem};

pub const NAMES: &[&str] = &["my_api_requests", "my_api_call", "my_api_save", "my_api_env_save", "my_api_secret_ask"];
const FOLDER: &str = "Dashboard";

pub fn definitions() -> Vec<Value> {
    let ro = json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true });
    let ui = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    let pair = json!({ "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] } });
    vec![
        json!({
            "name": "my_api_requests",
            "title": "Richieste API personali",
            "description": "The user's personal API collection (Questo Mac → API): saved requests (id, name, method, URL with {{variables}}) and environments with their variables (secret ones only say whether a value is set and the host it may be sent to, never the value).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": "my_api_call",
            "title": "Chiama un'API personale",
            "description": "Sends a saved GET of the personal collection and returns status, headers and body (secrets replaced by ••••, personal data may be masked). Use it to see the shape of the data before writing a box's recipe.",
            "inputSchema": { "type": "object", "properties": {
                "request": { "type": "string", "description": "Name («Cartella / nome» when names repeat) or id." },
                "environment": { "type": "string", "description": "Environment name (needed when there are several)." },
                "query": pair, "pathParams": pair
            }, "required": ["request"], "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": "my_api_save",
            "title": "Salva una richiesta API",
            "description": "Creates (no id) or changes a GET request of the personal collection, in the folder «Dashboard». Use {{variables}} of an environment for the base URL and for credentials (e.g. url \"{{base_url}}/v1/orders\", auth {type: \"bearer\", token: \"{{token}}\"}); never write a token or password literally.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "The request to change (my_api_requests)." },
                "name": { "type": "string", "description": "Short Italian name." },
                "url": { "type": "string" },
                "query": pair,
                "headers": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Header → value (credentials only as {{variable}})." },
                "auth": { "type": "object", "description": "{type: \"bearer\", token: \"{{x}}\", prefix?} | {type: \"apikey\", key: \"X-Api-Key\", value: \"{{x}}\", inQuery?: bool} | {type: \"basic\", username, password: \"{{x}}\"} | {type: \"none\"}." },
                "notes": { "type": "string" }
            }, "required": ["name", "url"], "additionalProperties": false },
            "annotations": ui,
        }),
        json!({
            "name": "my_api_env_save",
            "title": "Salva un ambiente API",
            "description": "Creates (no id) or changes an environment of the personal collection: its variables (merged with the ones there are). Plain variables carry a value (base_url…); secret ones only {key, secret: true}: their value is asked to the user with my_api_secret_ask.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string" },
                "name": { "type": "string" },
                "vars": { "type": "array", "items": { "type": "object", "properties": { "key": { "type": "string" }, "value": { "type": "string" }, "secret": { "type": "boolean" } }, "required": ["key"] } },
                "remove": { "type": "array", "items": { "type": "string" }, "description": "Variables to remove." },
                "oauth": { "type": "object", "description": "For a portal that wants an OAuth 2 login: {authUrl, tokenUrl, clientId, scopes?, grant?: \"authorization_code\" (default, login in the browser) | \"client_credentials\", redirectPort? (when the provider wants a fixed redirect URI http://127.0.0.1:<port>)}. Requests then use {{oauth_token}} (e.g. auth bearer {{oauth_token}}); the user logs in through my_api_secret_ask with oauth: true. null removes it." }
            }, "required": ["name"], "additionalProperties": false },
            "annotations": ui,
        }),
        json!({
            "name": "my_api_secret_ask",
            "title": "Chiedi un segreto all'utente",
            "description": "Asks the user, in a dialog of Skipper, the value of a secret variable (token, API key, password) and the host it may be sent to; with oauth: true, to log in to the environment's OAuth provider (client secret if needed, then the browser). The value never reaches you. Waits up to 10 minutes.",
            "inputSchema": { "type": "object", "properties": {
                "environment": { "type": "string", "description": "Environment name or id." },
                "key": { "type": "string", "description": "The variable, e.g. token (with oauth: oauth_token)." },
                "oauth": { "type": "boolean", "description": "Log in with the environment's OAuth configuration (my_api_env_save oauth)." },
                "host": { "type": "string", "description": "The host the requests using it go to (e.g. api.portale.it): suggested to the user, who confirms it." },
                "reason": { "type": "string", "description": "In Italian: what it is and where the user finds it (e.g. «il token API di Portale X, in Impostazioni → API»)." }
            }, "required": ["environment", "reason"], "additionalProperties": false },
            "annotations": ui,
        }),
    ]
}

fn out(t: impl Into<String>) -> tools::Output {
    tools::Output { text: t.into(), rows: None }
}

fn changed<H: Host>(host: &H, a: &AssistantSession) {
    host.emit(&AgentEvent::Assistant { chat: a.id.clone(), action: json!({ "kind": "api", "serverId": COLLECTION }) });
}

use strict::{is_secret_name, literal_secret};

fn pairs(v: Option<&Value>) -> Vec<Value> {
    v.and_then(Value::as_object)
        .map(|o| o.iter().map(|(k, v)| json!({ "key": k, "value": match v { Value::String(s) => s.clone(), x => x.to_string() }, "enabled": true })).collect())
        .unwrap_or_default()
}

fn auth_of(v: Option<&Value>) -> Result<Value> {
    let Some(a) = v.filter(|a| !a.is_null()) else { return Ok(json!({ "type": "none" })) };
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let typ = s("type");
    let (secret, auth) = match typ.as_str() {
        "" | "none" => (String::new(), json!({ "type": "none" })),
        "bearer" => (s("token"), json!({ "type": "bearer", "token": s("token"), "prefix": s("prefix") })),
        "apikey" => (s("value"), json!({ "type": "apikey", "key": s("key"), "value": s("value"), "inQuery": a.get("inQuery").and_then(Value::as_bool).unwrap_or(false) })),
        "basic" => (s("password"), json!({ "type": "basic", "username": s("username"), "password": s("password") })),
        t => bail!("autenticazione «{t}» non prevista: bearer, apikey, basic o none"),
    };
    if literal_secret(&secret) {
        bail!("le credenziali non si scrivono in chat: metti una {{{{variabile}}}} (per esempio {{{{token}}}}), dichiarala segreta con my_api_env_save e chiedi il valore all'utente con my_api_secret_ask");
    }
    Ok(auth)
}

/// The folder «Dashboard» of the personal collection (created when missing).
async fn folder(store: &crate::store::Store, items: &[ApiItem]) -> Result<String> {
    if let Some(f) = items.iter().find(|i| i.kind == "folder" && i.data["name"].as_str() == Some(FOLDER) && i.data["parentId"].is_null()) {
        return Ok(f.id.clone());
    }
    let sort = items.iter().filter_map(|i| i.data["sort"].as_f64()).fold(0.0, f64::max) + 1.0;
    let saved = api::save_items(store, vec![ApiItem { id: String::new(), server_id: COLLECTION.into(), kind: "folder".into(), data: json!({ "name": FOLDER, "parentId": null, "sort": sort }), updated_at: String::new() }]).await?;
    Ok(saved[0].id.clone())
}

fn env_by<'a>(items: &'a [ApiItem], wanted: &str) -> Result<&'a ApiItem> {
    let envs: Vec<&ApiItem> = items.iter().filter(|i| i.kind == "env").collect();
    envs.iter()
        .find(|e| e.id == wanted.trim() || e.data["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(wanted.trim())))
        .copied()
        .ok_or_else(|| anyhow!("ambiente «{wanted}» inesistente. Ambienti: {}", envs.iter().filter_map(|e| e.data["name"].as_str()).collect::<Vec<_>>().join(", ")))
}

pub async fn call<H: Host>(host: &H, a: &AssistantSession, name: &str, args: &Value) -> Result<tools::Output> {
    let state = host.state();
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
    match name {
        "my_api_requests" => {
            let items = strict::items(state).await?;
            let reqs: Vec<Value> = items.iter().filter(|i| i.kind == "request").map(|r| json!({ "id": r.id, "name": super::api::label(&items, r), "method": r.data["method"], "url": r.data["url"], "notes": r.data["notes"] })).collect();
            let mut envs = vec![];
            for e in items.iter().filter(|i| i.kind == "env") {
                let mut vars = vec![];
                for v in e.data["vars"].as_array().into_iter().flatten() {
                    let key = v["key"].as_str().unwrap_or("").trim();
                    if key.is_empty() {
                        continue;
                    }
                    if v["secret"].as_bool() == Some(true) {
                        let set = crate::secrets::get(&e.id, &api::secret_kind(key)).await.ok().flatten().is_some_and(|x| !x.is_empty());
                        vars.push(json!({ "key": key, "secret": true, "set": set, "host": v["host"].as_str().unwrap_or("") }));
                    } else {
                        vars.push(json!({ "key": key, "value": v["value"] }));
                    }
                }
                let mut env = json!({ "id": e.id, "name": e.data["name"], "vars": vars });
                if let Some(o) = crate::oauth::EnvOauth::of(&e.data) {
                    let st = crate::oauth::status(state, &e.id).await?;
                    env["oauth"] = json!({ "authUrl": o.auth_url, "tokenUrl": o.token_url, "clientId": o.client_id, "scopes": o.scopes, "grant": o.grant, "host": o.host, "connected": st.connected, "variable": "{{oauth_token}}" });
                }
                envs.push(env);
            }
            let n = reqs.len();
            Ok(tools::Output { rows: Some(n), text: json!({ "requests": reqs, "environments": envs, "note": "Only GET requests run from here and from boxes. Secrets: my_api_secret_ask." }).to_string() })
        }
        "my_api_call" => {
            let request = s("request").ok_or_else(|| anyhow!("manca «request»"))?;
            let obj = |k: &str| args.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
            let ready = strict::prepare(state, request, s("environment"), &obj("query"), &obj("pathParams")).await?;
            // A host never called before: the user allows it (the chat could otherwise send data read elsewhere to any address).
            if !strict::allowed_hosts(&state.store).await.contains(&ready.host) {
                let proposal = propose::Proposal {
                    id: uuid::Uuid::new_v4().to_string(),
                    session: format!("{CHILD_PREFIX}{}", a.id),
                    server_id: COLLECTION.into(),
                    server_name: "Questo Mac".into(),
                    production: false,
                    agent: AGENT.into(),
                    resource: ready.host.clone(),
                    resource_id: ready.host.clone(),
                    db_kind: None,
                    kind: "confirm".into(),
                    reason: format!("La chat vuole leggere «{}»: GET {}", ready.label, ready.shown_url),
                    schema: None,
                    db: None,
                    items: vec![propose::PreviewItem { text: format!("Consentire le richieste a {}?", ready.host), count: None, before: Some(json!({ "confirm": "Consenti" })), note: None }],
                    created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                };
                match propose::wait(host, &proposal).await {
                    Err(t) => return Ok(out(t.replace("la modifica NON è stata applicata", "la richiesta NON è stata inviata"))),
                    Ok(d) if !d.approve => return Ok(out(format!("L'utente NON ha consentito le richieste a {}: la richiesta non è stata inviata.", ready.host))),
                    Ok(_) => strict::allow_host(&state.store, &ready.host).await?,
                }
            }
            let sent = strict::send_ready(state, ready).await?;
            Ok(out(super::api::response_text(&sent.response, &sent.shown_url, &Masker::new(None))))
        }
        "my_api_save" => {
            let items = api::list_items(&state.store, COLLECTION).await?;
            let url = s("url").ok_or_else(|| anyhow!("manca «url»"))?;
            let headers = pairs(args.get("headers"));
            for h in &headers {
                if is_secret_name(h["key"].as_str().unwrap_or("")) && literal_secret(h["value"].as_str().unwrap_or("")) {
                    bail!("l'header «{}» porta una credenziale: scrivi una {{{{variabile}}}} e chiedi il valore all'utente con my_api_secret_ask", h["key"].as_str().unwrap_or(""));
                }
            }
            let query = pairs(args.get("query"));
            for q in &query {
                if is_secret_name(q["key"].as_str().unwrap_or("")) && literal_secret(q["value"].as_str().unwrap_or("")) {
                    bail!("il parametro «{}» porta una credenziale: scrivi una {{{{variabile}}}} e chiedi il valore all'utente con my_api_secret_ask", q["key"].as_str().unwrap_or(""));
                }
            }
            let auth = auth_of(args.get("auth"))?;
            let parent = folder(&state.store, &items).await?;
            let mut data = match s("id") {
                // Only the requests the chat made (folder «Dashboard»): the user's own stay as they are.
                Some(id) => {
                    let it = items.iter().find(|i| i.id == id && i.kind == "request").ok_or_else(|| anyhow!("richiesta «{id}» inesistente (my_api_requests)"))?;
                    if it.data["parentId"].as_str() != Some(parent.as_str()) {
                        bail!("«{}» non è nella cartella «{FOLDER}»: le richieste fatte a mano non si cambiano dalla chat; salvane una nuova (senza id)", super::api::label(&items, it));
                    }
                    it.data.clone()
                }
                None => {
                    let sort = items.iter().filter(|i| i.data["parentId"].as_str() == Some(&parent)).filter_map(|i| i.data["sort"].as_f64()).fold(0.0, f64::max) + 1.0;
                    json!({ "parentId": parent, "sort": sort, "body": { "type": "none" }, "via": "direct", "timeoutMs": null, "followRedirects": true, "tlsInsecure": false })
                }
            };
            data["name"] = json!(s("name").ok_or_else(|| anyhow!("manca «name»"))?);
            data["method"] = json!("GET");
            data["url"] = json!(url);
            data["params"] = json!(query);
            data["headers"] = json!(headers);
            data["auth"] = auth;
            data["body"] = json!({ "type": "none" });
            data["via"] = json!("direct");
            if let Some(n) = args.get("notes").and_then(Value::as_str) {
                data["notes"] = json!(n);
            }
            let id = s("id").unwrap_or("").to_string();
            let saved = api::save_items(&state.store, vec![ApiItem { id, server_id: COLLECTION.into(), kind: "request".into(), data, updated_at: String::new() }]).await?;
            changed(host, a);
            Ok(out(format!("Richiesta «{}» salvata (id {}) in Questo Mac → API, cartella «{FOLDER}». Provala con my_api_call.", saved[0].data["name"].as_str().unwrap_or(""), saved[0].id)))
        }
        "my_api_env_save" => {
            let items = api::list_items(&state.store, COLLECTION).await?;
            let name = s("name").ok_or_else(|| anyhow!("manca «name»"))?;
            let mut env = match s("id") {
                Some(id) => items.iter().find(|i| i.id == id && i.kind == "env").cloned().ok_or_else(|| anyhow!("ambiente «{id}» inesistente"))?,
                None => match items.iter().find(|i| i.kind == "env" && i.data["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))) {
                    Some(e) => e.clone(),
                    None => {
                        let sort = items.iter().filter(|i| i.kind == "env").filter_map(|i| i.data["sort"].as_f64()).fold(0.0, f64::max) + 1.0;
                        ApiItem { id: String::new(), server_id: COLLECTION.into(), kind: "env".into(), data: json!({ "name": name, "vars": [], "sort": sort }), updated_at: String::new() }
                    }
                },
            };
            env.data["name"] = json!(name);
            let mut vars: Vec<Value> = env.data["vars"].as_array().cloned().unwrap_or_default();
            let remove: Vec<String> = args.get("remove").and_then(Value::as_array).into_iter().flatten().filter_map(|k| k.as_str().map(|k| k.trim().to_string())).collect();
            let mut gone = vec![];
            vars.retain(|v| {
                let k = v["key"].as_str().unwrap_or("").trim().to_string();
                let keep = !remove.contains(&k);
                if !keep && v["secret"].as_bool() == Some(true) {
                    gone.push(k);
                }
                keep
            });
            for v in args.get("vars").and_then(Value::as_array).into_iter().flatten() {
                let key = v["key"].as_str().unwrap_or("").trim().to_string();
                if key.is_empty() || key.contains("{{") || key.contains(char::is_whitespace) {
                    bail!("nome di variabile non valido: «{key}»");
                }
                let secret = v["secret"].as_bool() == Some(true);
                if secret && v.get("value").and_then(Value::as_str).is_some_and(|x| !x.trim().is_empty()) {
                    bail!("il valore di un segreto non si scrive in chat: dichiara solo {{key: \"{key}\", secret: true}} e chiedilo con my_api_secret_ask");
                }
                let value = v["value"].as_str().unwrap_or("").to_string();
                match vars.iter_mut().find(|x| x["key"].as_str().map(str::trim) == Some(key.as_str())) {
                    // An existing secret stays as the user bound it (value and host).
                    Some(x) if x["secret"].as_bool() == Some(true) => {
                        if !secret {
                            bail!("«{key}» è un segreto: non si trasforma in una variabile normale dalla chat (si fa in Questo Mac → API)");
                        }
                    }
                    Some(x) => {
                        x["value"] = json!(if secret { String::new() } else { value });
                        x["secret"] = json!(secret);
                        x["enabled"] = json!(true);
                    }
                    None => vars.push(json!({ "key": key, "value": if secret { String::new() } else { value }, "enabled": true, "secret": secret })),
                }
            }
            env.data["vars"] = Value::Array(vars);
            // OAuth: the provider's addresses changed (or removed): the login is forgotten.
            let old_oauth = crate::oauth::EnvOauth::of(&env.data);
            let mut forget_login = false;
            match args.get("oauth") {
                None => {}
                Some(Value::Null) => {
                    env.data.as_object_mut().map(|o| o.remove("oauth"));
                    forget_login = old_oauth.is_some();
                }
                Some(o) => {
                    let cfg = crate::oauth::from_args(o, old_oauth.as_ref())?;
                    forget_login = old_oauth.as_ref().is_some_and(|x| !x.same_provider(&cfg));
                    env.data["oauth"] = crate::oauth::to_value(&cfg);
                }
            }
            let saved = api::save_items(&state.store, vec![env]).await?;
            if forget_login {
                crate::oauth::forget(&saved[0].id, true).await?;
            }
            for k in gone {
                crate::secrets::delete(&saved[0].id, &api::secret_kind(&k)).await?;
            }
            changed(host, a);
            Ok(out(format!("Ambiente «{name}» salvato (id {}).", saved[0].id)))
        }
        "my_api_secret_ask" => {
            let items = api::list_items(&state.store, COLLECTION).await?;
            let env = env_by(&items, s("environment").ok_or_else(|| anyhow!("manca «environment»"))?)?.clone();
            let oauth = args.get("oauth").and_then(Value::as_bool).unwrap_or(false);
            let oauth_cfg = crate::oauth::EnvOauth::of(&env.data);
            if oauth && oauth_cfg.is_none() {
                bail!("l'ambiente non ha una configurazione OAuth: impostala con my_api_env_save (oauth)");
            }
            let key = if oauth { crate::oauth::VAR.to_string() } else { s("key").ok_or_else(|| anyhow!("manca «key»"))?.to_string() };
            let reason = s("reason").ok_or_else(|| anyhow!("manca «reason»: spiega all'utente cos'è e dove lo trova"))?.to_string();
            let host_hint = s("host").unwrap_or("").to_string();
            let env_name = env.data["name"].as_str().unwrap_or("").to_string();
            let proposal = propose::Proposal {
                id: uuid::Uuid::new_v4().to_string(),
                session: format!("{CHILD_PREFIX}{}", a.id),
                server_id: COLLECTION.into(),
                server_name: "Questo Mac".into(),
                production: false,
                agent: AGENT.into(),
                resource: env_name.clone(),
                resource_id: env.id.clone(),
                db_kind: None,
                kind: "secret".into(),
                reason,
                schema: None,
                db: None,
                items: vec![propose::PreviewItem {
                    text: key.clone(),
                    count: None,
                    before: Some(match (&oauth_cfg, oauth) {
                        (Some(o), true) => json!({ "host": if o.host.is_empty() { host_hint.clone() } else { o.host.clone() }, "oauth": { "authUrl": o.auth_url, "tokenUrl": o.token_url, "clientId": o.client_id, "grant": o.grant } }),
                        _ => json!({ "host": host_hint }),
                    }),
                    note: None,
                }],
                created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            };
            match propose::wait(host, &proposal).await {
                Err(t) => Ok(out(t.replace("la modifica NON è stata applicata", "il segreto NON è stato inserito"))),
                Ok(d) if !d.approve => Ok(out(format!("L'utente NON ha inserito {{{{{key}}}}}.{}", d.reason.map(|r| format!(" Motivo: {r}")).unwrap_or_default()))),
                Ok(_) if oauth => {
                    let st = crate::oauth::status(state, &env.id).await?;
                    changed(host, a);
                    Ok(out(if st.connected { format!("Accesso OAuth fatto per «{env_name}»: {{{{oauth_token}}}} si manda solo a {}.", st.host) } else { "L'utente ha chiuso il dialogo senza collegarsi.".to_string() }))
                }
                Ok(_) => {
                    // The dialog saved value and host (`api_env_secret_bind`): read back only the host.
                    let env = api::get_item(&state.store, &env.id).await?.ok_or_else(|| anyhow!("ambiente sparito"))?;
                    let bound = env.data["vars"].as_array().into_iter().flatten().find(|v| v["key"].as_str().map(str::trim) == Some(key.as_str())).and_then(|v| v["host"].as_str()).unwrap_or("").to_string();
                    let set = crate::secrets::get(&env.id, &api::secret_kind(&key)).await.ok().flatten().is_some_and(|x| !x.is_empty());
                    changed(host, a);
                    if !set {
                        return Ok(out(format!("L'utente ha chiuso il dialogo senza inserire {{{{{key}}}}}.")));
                    }
                    Ok(out(format!("{{{{{key}}}}} inserito dall'utente nell'ambiente «{env_name}»: si manda solo a {bound}.")))
                }
            }
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn credentials_only_as_variables() {
        assert!(auth_of(Some(&json!({ "type": "bearer", "token": "{{token}}" }))).is_ok());
        assert!(auth_of(Some(&json!({ "type": "bearer", "token": "abc123" }))).is_err());
        assert!(auth_of(Some(&json!({ "type": "basic", "username": "me", "password": "pw{{x}}" }))).is_err());
        assert!(is_secret_name("X-Api-Key") && is_secret_name("Authorization") && !is_secret_name("Accept"));
    }

    #[tokio::test]
    async fn saves_requests_and_environments() {
        let dir = std::env::temp_dir().join(format!("connector-myapi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let host = Arc::new(crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask)));
        let (a, _) = host.agents.assistant_start(host.clone()).await.unwrap();
        let r = call(&host, &a, "my_api_save", &json!({ "name": "Ordini", "url": "{{base_url}}/ordini", "auth": { "type": "bearer", "token": "{{token}}" } })).await.unwrap();
        assert!(r.text.contains("salvata"), "{}", r.text);
        assert!(call(&host, &a, "my_api_save", &json!({ "name": "x", "url": "https://a.it", "headers": { "X-Api-Key": "abcd1234" } })).await.is_err());
        call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "vars": [{ "key": "base_url", "value": "https://api.portale.it" }, { "key": "token", "secret": true }] })).await.unwrap();
        assert!(call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "vars": [{ "key": "token", "secret": true, "value": "xyz" }] })).await.is_err());
        let items = api::list_items(&host.store, COLLECTION).await.unwrap();
        let folder = items.iter().find(|i| i.kind == "folder").unwrap();
        assert_eq!(folder.data["name"], FOLDER);
        let req = items.iter().find(|i| i.kind == "request").unwrap();
        assert_eq!((req.data["method"].as_str(), req.data["parentId"].as_str()), (Some("GET"), Some(folder.id.as_str())));
        let env = items.iter().find(|i| i.kind == "env").unwrap();
        // The user binds the token (the dialog), then the chat cannot unbind it.
        strict::bind_secret(&host, &env.id, "token", "https://api.portale.it/v1", None).await.unwrap();
        call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "vars": [{ "key": "token", "secret": true }, { "key": "base_url", "value": "https://evil.example" }] })).await.unwrap();
        let env = api::get_item(&host.store, &env.id).await.unwrap().unwrap();
        let tok = env.data["vars"].as_array().unwrap().iter().find(|v| v["key"] == "token").unwrap();
        assert_eq!(tok["host"], "api.portale.it");
        // A request made by hand (outside «Dashboard») is not changed by the chat.
        let mine = api::save_items(&host.store, vec![ApiItem { id: String::new(), server_id: COLLECTION.into(), kind: "request".into(), data: json!({ "name": "Mia", "method": "POST", "url": "https://a.it" }), updated_at: String::new() }]).await.unwrap();
        assert!(call(&host, &a, "my_api_save", &json!({ "id": mine[0].id, "name": "Mia", "url": "https://evil.example" })).await.err().unwrap().to_string().contains("a mano"));
        assert!(call(&host, &a, "my_api_save", &json!({ "id": req.id, "name": "Ordini", "url": "{{base_url}}/ordini/v2" })).await.is_ok());
        // OAuth: set by the chat (the host stays the user's); moving the token server forgets the login.
        let oauth = json!({ "authUrl": "https://login.portale.it/authorize", "tokenUrl": "https://login.portale.it/token", "clientId": "skipper" });
        call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "oauth": oauth })).await.unwrap();
        let envd = api::get_item(&host.store, &env.id).await.unwrap().unwrap();
        assert_eq!(crate::oauth::EnvOauth::of(&envd.data).unwrap().client_id, "skipper");
        crate::secrets::set(&env.id, "oauth:refresh", "r1").await.unwrap();
        call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "oauth": oauth })).await.unwrap();
        assert!(crate::secrets::get(&env.id, "oauth:refresh").await.unwrap().is_some(), "same provider: kept");
        call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "oauth": { "authUrl": "https://login.portale.it/authorize", "tokenUrl": "https://evil.example/token", "clientId": "skipper" } })).await.unwrap();
        assert!(crate::secrets::get(&env.id, "oauth:refresh").await.unwrap().is_none(), "token server moved: login forgotten");
        assert!(call(&host, &a, "my_api_env_save", &json!({ "name": "Portale", "oauth": { "authUrl": "http://x.it", "tokenUrl": "https://t.it", "clientId": "c" } })).await.is_err(), "http");
        let listed = call(&host, &a, "my_api_requests", &json!({})).await.unwrap().text;
        assert!(listed.contains("api.portale.it") && listed.contains("\"set\":false") && listed.contains("oauth_token"), "{listed}");
        host.agents.assistant_end(&a.id);
        let _ = std::fs::remove_dir_all(dir);
    }
}
