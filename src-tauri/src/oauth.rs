//! OAuth 2 for Skipper: the loopback flow with PKCE shared by Google (`google.rs`) and by the
//! environments of the personal API collection (`data.oauth` of an environment, «Questo Mac →
//! API»), so a portal that wants a login gives its token to the dashboards and to the chat.
//!
//! An environment's configuration is not secret: `{authUrl, tokenUrl, clientId, scopes, grant
//! ("authorization_code" | "client_credentials"), redirectPort?, host}`. The client secret and the
//! refresh token are in the vault (`<env>:oauth:client_secret`, `<env>:oauth:refresh`); the access
//! token only in memory. The token is the variable `{{oauth_token}}` of the environment, a secret
//! bound to `host` (the API it may be sent to, confirmed by the user), like the others
//! (`api::strict`). Changing the provider's addresses or the host forgets the login.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::CmdResult;
use crate::manager::AppState;
use crate::secrets;

pub fn b64url(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn random(n: usize) -> Result<String> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).map_err(|e| anyhow!("generatore casuale: {e}"))?;
    Ok(b64url(&b))
}

pub fn form(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

/// PKCE: the verifier and its S256 challenge.
pub fn pkce() -> Result<(String, String)> {
    let verifier = random(48)?;
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

fn page(title: &str, text: &str) -> String {
    format!("<!doctype html><meta charset=utf-8><title>Skipper</title><body style=\"font:16px -apple-system,sans-serif;text-align:center;padding:15vh 1em\"><h2>{title}</h2><p>{text}</p>")
}

/// The query of the request on the loopback listener: `GET /?code=…&state=… HTTP/1.1` (any path).
pub fn callback_params(request: &str) -> Option<Vec<(String, String)>> {
    let path = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let u = url::Url::parse(&format!("http://127.0.0.1{path}")).ok()?;
    let q: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    q.iter().any(|(k, _)| k == "code" || k == "error" || k == "state").then_some(q)
}

/// Answers the browser on the loopback listener until the provider's redirect arrives.
/// `service`: the provider's name in the messages («Google», «il portale»).
pub async fn wait_code(listener: &tokio::net::TcpListener, state: &str, service: &str) -> Result<String> {
    loop {
        let (mut sock, _) = listener.accept().await.with_context(|| format!("ritorno da {service}"))?;
        let mut buf = vec![0u8; 8192];
        let n = tokio::time::timeout(Duration::from_secs(10), sock.read(&mut buf)).await.unwrap_or(Ok(0)).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let Some(params) = callback_params(&req) else {
            // The browser asking for /favicon.ico and the like.
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        };
        let get = |k: &str| params.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let outcome = if get("state").as_deref() != Some(state) {
            Err(anyhow!("risposta di {service} non valida (state diverso)"))
        } else if let Some(code) = get("code") {
            Ok(code)
        } else {
            Err(match get("error").as_deref() {
                Some("access_denied") => anyhow!("accesso non consentito nella pagina di {service}"),
                Some(e) => anyhow!("{service}: {e}"),
                None => anyhow!("{service} non ha restituito il codice"),
            })
        };
        let body = if outcome.is_ok() { page(&format!("Skipper è collegato a {service}"), "Puoi chiudere questa scheda e tornare a Skipper.") } else { page("Collegamento non riuscito", "Torna a Skipper per i dettagli.") };
        let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        let _ = sock.shutdown().await;
        return outcome;
    }
}

// ---------------------------------------------------------------- environments

/// `data.oauth` of an environment.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvOauth {
    pub auth_url: String,
    pub token_url: String,
    pub client_id: String,
    pub scopes: String,
    /// "authorization_code" (a login in the browser) or "client_credentials" (the app's own key).
    pub grant: String,
    /// The provider wants a fixed redirect URI: `http://127.0.0.1:<port>`.
    pub redirect_port: Option<u16>,
    /// The API host the token may be sent to (confirmed by the user).
    pub host: String,
}

impl EnvOauth {
    pub fn of(env_data: &Value) -> Option<EnvOauth> {
        env_data.get("oauth").filter(|o| o.is_object()).and_then(|o| serde_json::from_value(o.clone()).ok())
    }

    fn client_credentials(&self) -> bool {
        self.grant == "client_credentials"
    }

    /// The fields that, changed, make the login be done again (the token went to those addresses).
    pub fn same_provider(&self, other: &EnvOauth) -> bool {
        self.auth_url == other.auth_url && self.token_url == other.token_url && self.client_id == other.client_id && self.host == other.host && self.grant == other.grant
    }

    fn check(&self) -> Result<()> {
        let https = |u: &str, what: &str| -> Result<()> {
            let p = url::Url::parse(u.trim()).with_context(|| format!("{what} non valido: «{u}»"))?;
            let local = matches!(p.host_str(), Some("localhost" | "127.0.0.1"));
            if p.scheme() != "https" && !local {
                bail!("{what} deve essere https");
            }
            Ok(())
        };
        https(&self.token_url, "l'indirizzo del token (tokenUrl)")?;
        if !self.client_credentials() {
            https(&self.auth_url, "l'indirizzo di accesso (authUrl)")?;
        }
        if self.client_id.trim().is_empty() {
            bail!("manca il client id");
        }
        Ok(())
    }
}

pub const VAR: &str = "oauth_token";
const CLIENT_SECRET: &str = "oauth:client_secret";
const REFRESH: &str = "oauth:refresh";

/// The kinds of the vault an environment with OAuth uses (backup, deletion).
pub const KINDS: &[&str] = &[CLIENT_SECRET, REFRESH];

static ACCESS: std::sync::LazyLock<Mutex<HashMap<String, (String, Instant)>>> = std::sync::LazyLock::new(Default::default);

/// Forgets the login of an environment (the client secret stays unless `all`).
pub async fn forget(env_id: &str, all: bool) -> Result<()> {
    ACCESS.lock().unwrap().remove(env_id);
    secrets::delete(env_id, REFRESH).await?;
    if all {
        secrets::delete(env_id, CLIENT_SECRET).await?;
    }
    Ok(())
}

async fn post_token(cfg: &EnvOauth, pairs: &[(&str, &str)]) -> Result<Value> {
    let r = crate::http::client()
        .post(cfg.token_url.trim())
        .timeout(Duration::from_secs(30))
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(reqwest::header::ACCEPT, "application/json")
        .body(form(pairs))
        .send()
        .await
        .context("il server del token non risponde")?;
    let status = r.status();
    let body = r.bytes().await?;
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if !status.is_success() {
        if v["error"].as_str() == Some("invalid_grant") {
            bail!("invalid_grant");
        }
        let msg = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("");
        bail!("il server del token ha risposto {status}{}", if msg.is_empty() { String::new() } else { format!(": {msg}") });
    }
    if v["access_token"].as_str().is_none() {
        bail!("il server del token non ha dato un access_token");
    }
    Ok(v)
}

fn keep(env_id: &str, v: &Value) -> Option<String> {
    let t = v["access_token"].as_str()?.to_string();
    let secs = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
    ACCESS.lock().unwrap().insert(env_id.to_string(), (t.clone(), Instant::now() + Duration::from_secs(secs)));
    Some(t)
}

async fn client_pairs(env_id: &str, cfg: &EnvOauth) -> Result<Vec<(String, String)>> {
    let mut v = vec![("client_id".to_string(), cfg.client_id.trim().to_string())];
    if let Some(s) = secrets::get(env_id, CLIENT_SECRET).await?.filter(|s| !s.is_empty()) {
        v.push(("client_secret".into(), s));
    }
    Ok(v)
}

/// The access token of an environment: the one in memory, else a new one (refresh token, or the
/// client credentials). None when the user has not logged in.
pub async fn access(env_id: &str, cfg: &EnvOauth) -> Result<Option<String>> {
    if let Some((t, until)) = ACCESS.lock().unwrap().get(env_id).cloned()
        && Instant::now() < until
    {
        return Ok(Some(t));
    }
    let mut pairs = client_pairs(env_id, cfg).await?;
    if cfg.client_credentials() {
        if pairs.len() < 2 {
            return Ok(None);
        }
        pairs.push(("grant_type".into(), "client_credentials".into()));
    } else {
        let Some(refresh) = secrets::get(env_id, REFRESH).await?.filter(|s| !s.is_empty()) else { return Ok(None) };
        pairs.extend([("grant_type".into(), "refresh_token".into()), ("refresh_token".into(), refresh)]);
    }
    if !cfg.scopes.trim().is_empty() && cfg.client_credentials() {
        pairs.push(("scope".into(), cfg.scopes.trim().to_string()));
    }
    let refs: Vec<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    match post_token(cfg, &refs).await {
        Ok(v) => {
            if let Some(r) = v["refresh_token"].as_str() {
                secrets::set(env_id, REFRESH, r).await?;
            }
            Ok(keep(env_id, &v))
        }
        Err(e) if e.to_string() == "invalid_grant" => {
            forget(env_id, false).await?;
            bail!("l'accesso OAuth è scaduto o è stato revocato: collegati di nuovo (Questo Mac → API → Ambienti)")
        }
        Err(e) => Err(e),
    }
}

/// Logs in: the browser for `authorization_code` (waits up to 5 minutes), straight to the token
/// server for `client_credentials`.
pub async fn connect(app: Option<&AppHandle>, env_id: &str, cfg: &EnvOauth) -> Result<()> {
    cfg.check()?;
    ACCESS.lock().unwrap().remove(env_id);
    if cfg.client_credentials() {
        return access(env_id, cfg).await?.map(|_| ()).ok_or_else(|| anyhow!("serve il client secret"));
    }
    let app = app.ok_or_else(|| anyhow!("serve l'app per aprire il browser"))?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", cfg.redirect_port.unwrap_or(0))).await.context("porta locale per il ritorno dall'accesso")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let (verifier, challenge) = pkce()?;
    let state = random(16)?;
    let mut auth = url::Url::parse(cfg.auth_url.trim())?;
    auth.query_pairs_mut()
        .append_pair("client_id", cfg.client_id.trim())
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_type", "code")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state);
    if !cfg.scopes.trim().is_empty() {
        auth.query_pairs_mut().append_pair("scope", cfg.scopes.trim());
    }
    app.opener().open_url(auth.as_str(), None::<&str>).map_err(|e| anyhow!("apertura del browser: {e}"))?;
    let code = tokio::time::timeout(Duration::from_secs(300), wait_code(&listener, &state, "il portale")).await.map_err(|_| anyhow!("nessuna risposta dalla pagina di accesso entro 5 minuti"))??;
    if let Some(w) = app.get_window("main") {
        let _ = w.set_focus();
    }
    let mut pairs = client_pairs(env_id, cfg).await?;
    pairs.extend([("grant_type".into(), "authorization_code".into()), ("code".into(), code), ("code_verifier".into(), verifier), ("redirect_uri".into(), redirect)]);
    let refs: Vec<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let v = post_token(cfg, &refs).await.map_err(|e| if e.to_string() == "invalid_grant" { anyhow!("codice di accesso scaduto: riprova") } else { e })?;
    match v["refresh_token"].as_str() {
        Some(r) => secrets::set(env_id, REFRESH, r).await?,
        None => secrets::delete(env_id, REFRESH).await?,
    }
    keep(env_id, &v);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OauthStatus {
    pub configured: bool,
    pub connected: bool,
    pub has_client_secret: bool,
    pub host: String,
}

pub async fn status(state: &AppState, env_id: &str) -> Result<OauthStatus> {
    let env = crate::api::get_item(&state.store, env_id).await?.ok_or_else(|| anyhow!("ambiente non trovato"))?;
    let Some(cfg) = EnvOauth::of(&env.data) else { return Ok(OauthStatus { configured: false, connected: false, has_client_secret: false, host: String::new() }) };
    let in_memory = ACCESS.lock().unwrap().get(env_id).is_some_and(|(_, until)| Instant::now() < *until);
    let refresh = secrets::get(env_id, REFRESH).await?.is_some_and(|s| !s.is_empty());
    let has_client_secret = secrets::get(env_id, CLIENT_SECRET).await?.is_some_and(|s| !s.is_empty());
    let connected = in_memory || refresh || (cfg.client_credentials() && has_client_secret);
    Ok(OauthStatus { configured: true, connected, has_client_secret, host: cfg.host })
}

/// Logs in an environment: the client secret (optional, kept when None) and the API host the
/// token may be sent to are given by the user (the dialog of `my_api_secret_ask`, or the API tool).
#[tauri::command]
pub async fn api_oauth_connect(app: AppHandle, state: State<'_, AppState>, env_id: String, client_secret: Option<String>, host: String) -> CmdResult<OauthStatus> {
    let mut env = crate::api::get_item(&state.store, &env_id).await?.filter(|i| i.kind == "env").ok_or_else(|| anyhow!("ambiente non trovato"))?;
    let mut cfg = EnvOauth::of(&env.data).ok_or_else(|| anyhow!("l'ambiente non ha una configurazione OAuth"))?;
    let h = crate::api::strict::bound_host(&host);
    if h.is_empty() {
        return Err(anyhow!("scrivi l'indirizzo (host) delle API a cui si manda il token").into());
    }
    if cfg.host != h {
        cfg.host = h.clone();
        env.data["oauth"] = serde_json::to_value(&cfg).map_err(anyhow::Error::from)?;
        crate::api::save_items(&state.store, vec![env]).await?;
    }
    if let Some(s) = client_secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        secrets::set(&env_id, CLIENT_SECRET, &s).await?;
    }
    connect(Some(&app), &env_id, &cfg).await?;
    crate::api::strict::allow_host(&state.store, &h).await?;
    Ok(status(&state, &env_id).await?)
}

#[tauri::command]
pub async fn api_oauth_status(state: State<'_, AppState>, env_id: String) -> CmdResult<OauthStatus> {
    Ok(status(&state, &env_id).await?)
}

#[tauri::command]
pub async fn api_oauth_disconnect(state: State<'_, AppState>, env_id: String) -> CmdResult<OauthStatus> {
    forget(&env_id, true).await?;
    Ok(status(&state, &env_id).await?)
}

/// For the chat's tools: the configuration as given (`my_api_env_save`), checked.
pub fn from_args(v: &Value, old: Option<&EnvOauth>) -> Result<EnvOauth> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    let grant = match s("grant").as_str() {
        "" | "authorization_code" => "authorization_code",
        "client_credentials" => "client_credentials",
        g => bail!("grant «{g}» non previsto: authorization_code o client_credentials"),
    };
    let cfg = EnvOauth {
        auth_url: s("authUrl"),
        token_url: s("tokenUrl"),
        client_id: s("clientId"),
        scopes: s("scopes"),
        grant: grant.into(),
        redirect_port: v.get("redirectPort").and_then(Value::as_u64).map(|p| p as u16),
        // The host is the user's: kept, never set by the chat.
        host: old.map(|o| o.host.clone()).unwrap_or_default(),
    };
    cfg.check()?;
    Ok(cfg)
}

pub fn to_value(cfg: &EnvOauth) -> Value {
    serde_json::to_value(cfg).unwrap_or_else(|_| json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback() {
        assert_eq!(callback_params("GET /?code=abc&state=x HTTP/1.1\r\n").unwrap().len(), 2);
        assert_eq!(callback_params("GET /callback?code=abc&state=x HTTP/1.1\r\n").unwrap()[0].1, "abc");
        assert!(callback_params("GET /favicon.ico HTTP/1.1\r\n").is_none());
    }

    #[test]
    fn config() {
        let ok = from_args(&json!({ "authUrl": "https://login.portale.it/authorize", "tokenUrl": "https://login.portale.it/token", "clientId": "skipper", "scopes": "read" }), None).unwrap();
        assert_eq!((ok.grant.as_str(), ok.host.as_str()), ("authorization_code", ""));
        assert!(from_args(&json!({ "authUrl": "http://login.portale.it/a", "tokenUrl": "https://t", "clientId": "x" }), None).is_err(), "http");
        assert!(from_args(&json!({ "tokenUrl": "https://t.it/token", "clientId": "x", "grant": "client_credentials" }), None).is_ok());
        assert!(from_args(&json!({ "tokenUrl": "https://t.it/token", "grant": "client_credentials" }), None).is_err(), "no client id");
        let bound = EnvOauth { host: "api.portale.it".into(), ..ok.clone() };
        let again = from_args(&json!({ "authUrl": "https://login.portale.it/authorize", "tokenUrl": "https://login.portale.it/token", "clientId": "skipper" }), Some(&bound)).unwrap();
        assert_eq!(again.host, "api.portale.it", "the host stays the user's");
        assert!(again.same_provider(&bound));
        let moved = from_args(&json!({ "authUrl": "https://login.portale.it/authorize", "tokenUrl": "https://evil.example/token", "clientId": "skipper" }), Some(&bound)).unwrap();
        assert!(!moved.same_provider(&bound));
    }

    /// client_credentials against a local token server: the token is kept in memory.
    #[tokio::test]
    async fn client_credentials_flow() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = c.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("client_secret=s3") { r#"{"access_token":"tok-123","expires_in":3600}"#.to_string() } else { r#"{"error":"invalid_client"}"#.to_string() };
                let status = if body.contains("tok-123") { "200 OK" } else { "401 Unauthorized" };
                let _ = c.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let env = format!("env-{}", uuid::Uuid::new_v4());
        let cfg = EnvOauth { token_url: format!("http://127.0.0.1:{port}/token"), client_id: "c".into(), grant: "client_credentials".into(), host: "api.x.it".into(), ..Default::default() };
        assert!(access(&env, &cfg).await.unwrap().is_none(), "no client secret yet");
        secrets::set(&env, CLIENT_SECRET, "bad").await.unwrap();
        assert!(connect(None, &env, &cfg).await.unwrap_err().to_string().contains("401"));
        secrets::set(&env, CLIENT_SECRET, "s3").await.unwrap();
        connect(None, &env, &cfg).await.unwrap();
        assert_eq!(access(&env, &cfg).await.unwrap().as_deref(), Some("tok-123"));
        forget(&env, true).await.unwrap();
    }
}
