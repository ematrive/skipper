//! Google account of the user (Gmail, read only), for «Nuova indagine → Da Gmail…».
//!
//! OAuth for installed apps: PKCE, redirect to a one-shot listener on 127.0.0.1, the consent page
//! in the browser. The refresh token stays in the vault of this Mac (`secrets.rs`), never in the
//! team archive; the access token only in memory. The OAuth client (a «Desktop app» client of the
//! organization's Google Cloud project, e.g. with the consent screen «Internal») is built in when the build sets
//! `CONNECTOR_GOOGLE_CLIENT_ID`/`_SECRET`, or entered in Impostazioni → Google. For a desktop app the
//! secret is not confidential: Google's own words.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::error::CmdResult;
use crate::oauth::{form, pkce, random, wait_code};
#[cfg(test)]
use crate::oauth::{b64url, callback_params};
use crate::secrets;

const BUILTIN_ID: &str = match option_env!("CONNECTOR_GOOGLE_CLIENT_ID") {
    Some(v) => v,
    None => "",
};
const BUILTIN_SECRET: &str = match option_env!("CONNECTOR_GOOGLE_CLIENT_SECRET") {
    Some(v) => v,
    None => "",
};
const SCOPE_GMAIL: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// Events of the chosen calendars (maintenance windows, interventions, the Home) and the list of calendars.
const SCOPE_EVENTS: &str = "https://www.googleapis.com/auth/calendar.events";
const SCOPE_CALENDARS: &str = "https://www.googleapis.com/auth/calendar.calendarlist.readonly";
const CALENDAR: &str = "https://www.googleapis.com/calendar/v3";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GMAIL: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
/// Vault entries: `google:client` (own client, JSON) and `google:token` (refresh token + address).
const ACCOUNT: &str = "google";
/// Same limits as the screenshots of an investigation (`mcp/investigate.rs`).
const MAX_IMAGES: usize = 12;
const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;
/// Smaller images are icons, logos of signatures, tracking pixels.
const MIN_IMAGE_BYTES: usize = 4 * 1024;

static ACCESS: Mutex<Option<(String, Instant)>> = Mutex::new(None);

#[derive(Clone, Serialize, Deserialize)]
struct Client {
    id: String,
    secret: String,
}

#[derive(Serialize, Deserialize)]
struct Token {
    refresh: String,
    email: String,
    /// Scopes granted (space separated); empty for accounts connected before the calendar.
    #[serde(default)]
    scopes: String,
}

async fn client() -> Result<Option<Client>> {
    if let Some(c) = secrets::get(ACCOUNT, "client").await?.and_then(|s| serde_json::from_str::<Client>(&s).ok()).filter(|c| !c.id.is_empty()) {
        return Ok(Some(c));
    }
    Ok((!BUILTIN_ID.is_empty()).then(|| Client { id: BUILTIN_ID.into(), secret: BUILTIN_SECRET.into() }))
}

async fn token() -> Result<Option<Token>> {
    Ok(secrets::get(ACCOUNT, "token").await?.and_then(|s| serde_json::from_str(&s).ok()))
}

/// Requests to Google: 30 seconds at most.
fn http(method: reqwest::Method, url: impl reqwest::IntoUrl) -> reqwest::RequestBuilder {
    crate::http::client().request(method, url).timeout(Duration::from_secs(30))
}

/// Google's error as a sentence: `{"error": "...", "error_description": "..."}` or `{"error": {"message": ...}}`.
fn google_error(status: reqwest::StatusCode, body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let msg = v["error_description"].as_str().or(v["error"]["message"].as_str()).or(v["error"].as_str()).unwrap_or("").to_string();
    if msg.is_empty() {
        format!("Google ha risposto {status}")
    } else {
        format!("Google ha risposto {status}: {msg}")
    }
}

async fn post_token(pairs: &[(&str, &str)]) -> Result<Value> {
    let r = http(reqwest::Method::POST, TOKEN_URL).header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(form(pairs)).send().await.context("Google non raggiungibile")?;
    let status = r.status();
    let body = r.bytes().await?;
    if !status.is_success() {
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if v["error"].as_str() == Some("invalid_grant") {
            bail!("invalid_grant");
        }
        bail!(google_error(status, &body));
    }
    Ok(serde_json::from_slice(&body)?)
}

fn keep_access(v: &Value) -> Option<String> {
    let t = v["access_token"].as_str()?.to_string();
    let secs = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
    *ACCESS.lock().unwrap() = Some((t.clone(), Instant::now() + Duration::from_secs(secs)));
    Some(t)
}

/// A valid access token: the one in memory, or a new one from the refresh token.
async fn access() -> Result<String> {
    if let Some((t, until)) = ACCESS.lock().unwrap().clone()
        && Instant::now() < until
    {
        return Ok(t);
    }
    let tok = token().await?.ok_or_else(|| anyhow!("Account Google non collegato: collegalo in Impostazioni → Google"))?;
    let c = client().await?.ok_or_else(|| anyhow!("Client Google non configurato: Impostazioni → Google"))?;
    match post_token(&[("client_id", &c.id), ("client_secret", &c.secret), ("refresh_token", &tok.refresh), ("grant_type", "refresh_token")]).await {
        Ok(v) => keep_access(&v).ok_or_else(|| anyhow!("Google non ha dato un token")),
        Err(e) if e.to_string() == "invalid_grant" => {
            let _ = secrets::delete(ACCOUNT, "token").await;
            bail!("L'accesso a Google è scaduto o è stato revocato: collega di nuovo l'account in Impostazioni → Google")
        }
        Err(e) => Err(e),
    }
}

async fn get_json(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    let mut u = url::Url::parse(url)?;
    if !query.is_empty() {
        let mut q = u.query_pairs_mut();
        for (k, v) in query {
            q.append_pair(k, v);
        }
    }
    let r = http(reqwest::Method::GET, u).bearer_auth(access().await?).send().await.context("Gmail non raggiungibile")?;
    let status = r.status();
    let body = r.bytes().await?;
    if status == reqwest::StatusCode::UNAUTHORIZED {
        *ACCESS.lock().unwrap() = None;
    }
    if !status.is_success() {
        bail!(google_error(status, &body));
    }
    Ok(serde_json::from_slice(&body)?)
}

// ---------------------------------------------------------------- account

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleStatus {
    /// An OAuth client is available (built in or entered).
    pub configured: bool,
    /// The client was entered in Impostazioni (not built in).
    pub own_client: bool,
    pub builtin: bool,
    /// Address of the connected account.
    pub email: Option<String>,
    /// The account also gave access to the calendars.
    pub calendar: bool,
}

#[tauri::command]
pub async fn google_status() -> CmdResult<GoogleStatus> {
    let own = secrets::get(ACCOUNT, "client").await?.is_some();
    let tok = token().await?;
    Ok(GoogleStatus { configured: client().await?.is_some(), own_client: own, builtin: !BUILTIN_ID.is_empty(), calendar: tok.as_ref().is_some_and(|t| t.scopes.contains(SCOPE_EVENTS)), email: tok.map(|t| t.email) })
}

/// Enters (or with an empty id removes) the OAuth client of this Mac.
#[tauri::command]
pub async fn google_set_client(id: String, secret: String) -> CmdResult<GoogleStatus> {
    let (id, secret) = (id.trim().to_string(), secret.trim().to_string());
    if id.is_empty() {
        secrets::delete(ACCOUNT, "client").await?;
    } else {
        if !id.ends_with(".apps.googleusercontent.com") {
            return Err(anyhow!("L'ID client di Google finisce con .apps.googleusercontent.com").into());
        }
        secrets::set(ACCOUNT, "client", &serde_json::to_string(&Client { id, secret }).map_err(anyhow::Error::from)?).await?;
    }
    // Tokens belong to a client.
    secrets::delete(ACCOUNT, "token").await?;
    *ACCESS.lock().unwrap() = None;
    google_status().await
}

#[tauri::command]
pub async fn google_disconnect() -> CmdResult<GoogleStatus> {
    if let Some(t) = token().await? {
        // Best effort: the token stops working at Google too.
        let _ = http(reqwest::Method::POST, "https://oauth2.googleapis.com/revoke").header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(form(&[("token", &t.refresh)])).send().await;
    }
    secrets::delete(ACCOUNT, "token").await?;
    *ACCESS.lock().unwrap() = None;
    google_status().await
}

/// Opens Google's consent page in the browser and waits (at most 5 minutes) for the answer.
#[tauri::command]
pub async fn google_connect(app: AppHandle) -> CmdResult<GoogleStatus> {
    let c = client().await?.ok_or_else(|| anyhow!("Client Google non configurato: inserisci ID e segreto qui sotto"))?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.context("porta locale per il ritorno da Google")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(anyhow::Error::from)?.port());
    let (verifier, challenge) = pkce()?;
    let state = random(16)?;
    let mut auth = url::Url::parse(AUTH_URL).unwrap();
    auth.query_pairs_mut()
        .append_pair("client_id", &c.id)
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", &[SCOPE_GMAIL, SCOPE_EVENTS, SCOPE_CALENDARS].join(" "))
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    app.opener().open_url(auth.as_str(), None::<&str>).map_err(|e| anyhow!("apertura del browser: {e}"))?;

    let code = tokio::time::timeout(Duration::from_secs(300), wait_code(&listener, &state, "Google")).await.map_err(|_| anyhow!("nessuna risposta da Google entro 5 minuti"))??;
    if let Some(w) = app.get_window("main") {
        let _ = w.set_focus();
    }

    let v = post_token(&[("client_id", &c.id), ("client_secret", &c.secret), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", &redirect), ("grant_type", "authorization_code")])
        .await
        .map_err(|e| if e.to_string() == "invalid_grant" { anyhow!("codice di Google scaduto: riprova") } else { e })?;
    let refresh = v["refresh_token"].as_str().ok_or_else(|| anyhow!("Google non ha dato l'accesso permanente (refresh token): riprova"))?.to_string();
    keep_access(&v);
    let scopes = v["scope"].as_str().unwrap_or("").to_string();
    let email = get_json(&format!("{GMAIL}/profile"), &[]).await.ok().and_then(|p| p["emailAddress"].as_str().map(str::to_string)).unwrap_or_default();
    secrets::set(ACCOUNT, "token", &serde_json::to_string(&Token { refresh, email, scopes }).map_err(anyhow::Error::from)?).await?;
    google_status().await
}

// ---------------------------------------------------------------- Gmail

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: String,
    pub subject: String,
    pub from: String,
    /// Of the last message, RFC 3339.
    pub date: String,
    pub snippet: String,
    pub messages: usize,
}

fn header(msg: &Value, name: &str) -> String {
    msg["payload"]["headers"].as_array().and_then(|hs| hs.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))).and_then(|h| h["value"].as_str()).unwrap_or("").to_string()
}

fn msg_date(msg: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    let ms: i64 = msg["internalDate"].as_str()?.parse().ok()?;
    chrono::DateTime::from_timestamp_millis(ms)
}

/// «Mario Rossi <mario@cliente.it>» → «Mario Rossi».
fn display_name(from: &str) -> String {
    match from.split_once('<') {
        Some((n, _)) if !n.trim().is_empty() => n.trim().trim_matches('"').to_string(),
        _ => from.trim().trim_matches(['<', '>']).to_string(),
    }
}

/// «Mario Rossi <mario@cliente.it>» → «mario@cliente.it».
fn address(from: &str) -> String {
    from.rsplit_once('<').map(|(_, a)| a.trim_end_matches('>').trim()).unwrap_or(from.trim()).to_lowercase()
}

/// «Re: R: Fwd: Ordine bloccato» → «Ordine bloccato».
pub fn clean_subject(s: &str) -> String {
    let mut s = s.trim();
    loop {
        let lower = s.to_lowercase();
        let Some(p) = ["re:", "r:", "fwd:", "fw:", "i:", "inoltra:", "rif:"].iter().find(|p| lower.starts_with(**p)) else { break };
        s = s[p.len()..].trim_start();
    }
    s.to_string()
}

fn unescape(s: &str) -> String {
    let re = regex::Regex::new(r"&(#x?[0-9a-fA-F]+|[a-zA-Z]+);").unwrap();
    re.replace_all(s, |c: &regex::Captures| {
        let e = &c[1];
        let ch = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
        } else if let Some(d) = e.strip_prefix('#') {
            d.parse().ok().and_then(char::from_u32)
        } else {
            match e {
                "nbsp" => Some(' '),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "egrave" => Some('è'),
                "eacute" => Some('é'),
                "agrave" => Some('à'),
                "ograve" => Some('ò'),
                "ugrave" => Some('ù'),
                "igrave" => Some('ì'),
                _ => None,
            }
        };
        ch.map(String::from).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// An HTML mail body as plain text; the quoted part of Gmail and Outlook is dropped.
pub fn html_to_text(html: &str) -> String {
    let mut s = html.to_string();
    for re in [r"(?is)<head\b.*?</head\s*>", r"(?is)<style\b.*?</style\s*>", r"(?is)<script\b.*?</script\s*>", r"(?is)<div[^>]*class=.?gmail_quote.*", r"(?is)<div[^>]*id=.?(divRplyFwdMsg|appendonsend).*", r"(?is)<blockquote\b.*?</blockquote\s*>"] {
        s = regex::Regex::new(re).unwrap().replace_all(&s, "").into_owned();
    }
    s = regex::Regex::new(r"(?i)<br\s*/?>").unwrap().replace_all(&s, "\n").into_owned();
    s = regex::Regex::new(r"(?i)</(p|div|tr|h[1-6]|li|table)\s*>").unwrap().replace_all(&s, "\n").into_owned();
    s = regex::Regex::new(r"(?i)<li\b[^>]*>").unwrap().replace_all(&s, "- ").into_owned();
    s = regex::Regex::new(r"(?i)</t[dh]\s*>").unwrap().replace_all(&s, "\t").into_owned();
    s = regex::Regex::new(r"(?s)<[^>]*>").unwrap().replace_all(&s, "").into_owned();
    let s = unescape(&s);
    let lines: Vec<String> = s.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    squeeze(&lines.join("\n"))
}

/// At most one empty line in a row, none at the ends.
fn squeeze(s: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for l in s.lines() {
        if l.trim().is_empty() && out.last().is_none_or(|p| p.trim().is_empty()) {
            continue;
        }
        out.push(l.trim_end());
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// The new part of a reply: up to the quoted message («Il giorno … ha scritto:», «On … wrote:»,
/// Outlook's «Da: … Inviato: …», «-----Messaggio originale-----»), without `>` lines.
pub fn strip_quoted(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let intro = regex::Regex::new(r"(?i)^\s*(il giorno\b.*|in data\b.*|on\b.*|le\b.*a écrit\s*:?)$").unwrap();
    let wrote = regex::Regex::new(r"(?i)(scritto|wrote|écrit)\s*:\s*$").unwrap();
    let mut end = lines.len();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let next = lines.get(i + 1).map(|n| n.trim()).unwrap_or("");
        let original = t.starts_with("-----") && (t.to_lowercase().contains("original") || t.to_lowercase().contains("messaggio"));
        let outlook = (t.starts_with("Da:") || t.starts_with("From:")) && lines[i + 1..lines.len().min(i + 5)].iter().any(|n| n.trim().starts_with("Inviato:") || n.trim().starts_with("Sent:") || n.trim().starts_with("Data:") || n.trim().starts_with("Date:"));
        let quoted_intro = intro.is_match(t) && (wrote.is_match(t) || wrote.is_match(next));
        let rule = t.len() >= 20 && t.chars().all(|c| c == '_');
        if original || outlook || quoted_intro || rule {
            end = i;
            break;
        }
    }
    let kept: Vec<&str> = lines[..end].iter().copied().filter(|l| !l.trim_start().starts_with('>')).collect();
    squeeze(&kept.join("\n"))
}

#[tauri::command]
pub async fn gmail_threads(query: String) -> CmdResult<Vec<ThreadSummary>> {
    let list = get_json(&format!("{GMAIL}/threads"), &[("q", query.trim()), ("maxResults", "30")]).await?;
    let ids: Vec<String> = list["threads"].as_array().map(|a| a.iter().filter_map(|t| t["id"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    let fetch = ids.iter().map(|id| async move {
        let t = get_json(&format!("{GMAIL}/threads/{id}"), &[("format", "metadata"), ("metadataHeaders", "Subject"), ("metadataHeaders", "From")]).await.ok()?;
        let msgs = t["messages"].as_array()?;
        let (first, last) = (msgs.first()?, msgs.last()?);
        Some(ThreadSummary {
            id: id.clone(),
            subject: header(first, "Subject"),
            from: display_name(&header(first, "From")),
            date: msg_date(last).map(|d| d.to_rfc3339()).unwrap_or_default(),
            snippet: unescape(last["snippet"].as_str().unwrap_or("")),
            messages: msgs.len(),
        })
    });
    Ok(futures::future::join_all(fetch).await.into_iter().flatten().collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailImage {
    pub name: String,
    pub mime: String,
    pub data_url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The message of the thread it comes from (0 = the first).
    pub message: usize,
    /// In the body of the mail (Content-ID), not attached.
    pub inline: bool,
    /// The same image in a later message too: the signature, or a screenshot quoted back
    /// (a hint for Claude).
    pub repeated: bool,
    /// Left out by the rules (logo, icon, the same image in every message): why. Shown greyed
    /// in the dialog, where it can be put back.
    pub discarded: Option<String>,
}

/// One message of a thread, for the cleaning by Claude (`mailclean`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessage {
    pub from: String,
    pub when: String,
    pub body: String,
}

/// Width and height from the header of a PNG, GIF, JPEG or WebP.
pub fn image_size(b: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as u32);
    let le16 = |i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]) as u32);
    let be32 = |i: usize| Some(u32::from_be_bytes([*b.get(i)?, *b.get(i + 1)?, *b.get(i + 2)?, *b.get(i + 3)?]));
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return match b.get(12..16)? {
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let v = u32::from_le_bytes([*b.get(21)?, *b.get(22)?, *b.get(23)?, *b.get(24)?]);
                Some(((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1))
            }
            b"VP8X" => {
                let w = u32::from_le_bytes([*b.get(24)?, *b.get(25)?, *b.get(26)?, 0]) + 1;
                let h = u32::from_le_bytes([*b.get(27)?, *b.get(28)?, *b.get(29)?, 0]) + 1;
                Some((w, h))
            }
            _ => None,
        };
    }
    if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = b[i + 1];
            // Start of frame (not DHT, JPG, DAC): height then width.
            if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                i += 2;
                continue;
            }
            i += 2 + be16(i + 2)? as usize;
        }
    }
    None
}

/// Why an image looks like an icon or a logo (not a screenshot of the problem).
/// Only the tiny ones: a wide and low one may be a snipped error line, Claude decides.
pub fn small_image(w: u32, h: u32) -> Option<&'static str> {
    (w.max(h) <= 160).then_some("icona o logo piccolo")
}

/// The text of a message without what is never part of the customer's report: legal and
/// privacy notices, «Inviato da iPhone», «mail esterna» banners, image placeholders; long links
/// shortened. Whole paragraphs only, recognised by their words.
pub fn clean_mail_text(text: &str) -> String {
    // A notice needs two marks (or one that only notices have): a customer who writes «prima di
    // stampare l'etichetta» or «il consenso GDPR non si salva» keeps the sentence.
    static STRONG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)d\.?\s?lgs\.?\s*(n\.?\s*)?196|\b2016/679\b|intended (solely |only )?for the (use of the )?(addressee|recipient|person)|intended recipient|think before (you )?print|consider the environment before printing|prima di stampare (questa|la presente) e-?mail|stampa(re)? (questa|la) e-?mail solo se|(questo|il presente) messaggio( di posta elettronica)?( e (gli|i) (eventuali )?allegati)? (è|sono|contiene|contengono) (riservat|confidenzial|destinat)").unwrap()
    });
    static WEAK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bgdpr\b|\bprivileged\b|\bconfidential|confidenzial|riservat|destinatari[oa]?\b|addressee|(cancellar|eliminar|distrugger)(lo|e il messaggio|e la mail)|notify the sender|avvisare (immediatamente )?il mittente|informativa|\bprivacy\b|divulgazione|copia(re)? o distribui").unwrap()
    });
    static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\s*(inviato da (il mio )?(iphone|ipad|outlook|samsung|android|libero|gmail|smartphone|dispositivo)\b.*|sent from (my )?(iphone|ipad|outlook|samsung|android|mobile)\b.*|get outlook for (ios|android).*|scarica outlook per.*|\[?(external|esterno|esterna)\]?\s*:?\s*$|attenzione\s*:?\s*(questa|la) (e-?mail|mail|messaggio) (proviene|è stata inviata) da(ll')?\s*(un mittente )?esterno.*|caution\s*:?\s*this (e-?mail|message) (originated|came) from outside.*)$").unwrap()
    });
    static PLACEHOLDER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\[(cid:[^\]]*|image:[^\]]*|immagine:[^\]]*|inline image[^\]]*)\]|<cid:[^>]*>").unwrap());
    static URL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"https?://([^/\s<>()]+)[^\s<>()]*").unwrap());
    // Only the links of trackers and safe-link wrappers: a link to the failing page stays whole.
    static TRACKER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)safelinks\.protection|urldefense|/ls/click|/track(ing)?/|click\.|links?\.[^/]*/(u|c|e)/|mandrillapp|sendgrid|mailchimp|list-manage|utm_[a-z]+=|[?&](mc_eid|_hsenc|fbclid|gclid)=").unwrap());
    static BANNER_TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^\s*\[(external|esterno|esterna|ext)\]\s*").unwrap());
    let mut paragraphs: Vec<String> = vec![];
    let mut cur: Vec<String> = vec![];
    let flush = |cur: &mut Vec<String>, out: &mut Vec<String>| {
        if !cur.is_empty() {
            let p = cur.join("\n");
            // A notice is a paragraph of its own; a long paragraph that only mentions privacy is kept.
            let words = p.split_whitespace().count();
            let weak: std::collections::HashSet<String> = WEAK.find_iter(&p).map(|m| m.as_str().to_lowercase().chars().take(6).collect()).collect();
            let notice = STRONG.is_match(&p) || weak.len() >= 2;
            if !(notice && words <= 160) {
                out.push(p);
            }
            cur.clear();
        }
    };
    for line in text.lines() {
        let l = PLACEHOLDER.replace_all(line, "");
        let l = BANNER_TAG.replace(&l, "");
        let l = URL.replace_all(&l, |c: &regex::Captures| if c[0].len() > 300 || (c[0].len() > 80 && TRACKER.is_match(&c[0])) { format!("https://{}/…", &c[1]) } else { c[0].to_string() });
        if LINE.is_match(&l) {
            continue;
        }
        if l.trim().is_empty() {
            flush(&mut cur, &mut paragraphs);
        } else {
            cur.push(l.trim_end().to_string());
        }
    }
    flush(&mut cur, &mut paragraphs);
    paragraphs.join("\n\n")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailThread {
    pub id: String,
    pub subject: String,
    /// The messages, oldest first, each with sender and date, without the quoted parts.
    pub text: String,
    /// Addresses of the senders, oldest first (to recognize the customer).
    pub senders: Vec<String>,
    pub images: Vec<MailImage>,
    /// Attachments left out (not images, too many or too big).
    pub skipped: Vec<String>,
    pub link: String,
    /// The same messages one by one (for `mail_clean`).
    pub messages: Vec<MailMessage>,
    /// `text` before the rules of `clean_mail_text` («Ripristina la mail originale»).
    pub original: String,
    /// Message-ID of each message (without `<>`): to find its helpdesk request.
    pub message_ids: Vec<String>,
}

/// (name, mime, size, attachment id or inline data, in the body with a Content-ID).
type Attachment = (String, String, usize, Result<String, Vec<u8>>, bool);

#[derive(Default)]
struct Parts {
    plain: Option<String>,
    html: Option<String>,
    files: Vec<Attachment>,
}

fn decode(data: &str) -> Vec<u8> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).unwrap_or_default()
}

fn header_of(part: &Value, name: &str) -> String {
    part["headers"].as_array().and_then(|hs| hs.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))).and_then(|h| h["value"].as_str()).unwrap_or("").to_string()
}

fn walk(part: &Value, out: &mut Parts) {
    let mime = part["mimeType"].as_str().unwrap_or("").to_lowercase();
    let name = part["filename"].as_str().unwrap_or("").to_string();
    let body = &part["body"];
    if let Some(children) = part["parts"].as_array() {
        for c in children {
            walk(c, out);
        }
        return;
    }
    let size = body["size"].as_u64().unwrap_or(0) as usize;
    let inline_img = mime.starts_with("image/");
    if !name.is_empty() || (inline_img && size > 0) {
        let src = match (body["attachmentId"].as_str(), body["data"].as_str()) {
            (Some(id), _) => Ok(id.to_string()),
            (None, Some(d)) => Err(decode(d)),
            _ => return,
        };
        let name = if name.is_empty() { format!("immagine-{}.{}", out.files.len() + 1, mime.trim_start_matches("image/")) } else { name };
        let cid = !header_of(part, "Content-ID").is_empty() || header_of(part, "Content-Disposition").to_lowercase().starts_with("inline");
        out.files.push((name, mime, size, src, cid));
        return;
    }
    let text = || body["data"].as_str().map(|d| String::from_utf8_lossy(&decode(d)).into_owned());
    match mime.as_str() {
        "text/plain" if out.plain.is_none() => out.plain = text(),
        "text/html" if out.html.is_none() => out.html = text(),
        _ => {}
    }
}

/// A conversation of Gmail as one mail for an investigation. `more`: other conversations of the
/// same request (a customer who wrote again with another subject: Gmail keeps them apart), whose
/// messages go in by date.
#[tauri::command]
pub async fn gmail_thread(id: String, more: Option<Vec<String>>) -> CmdResult<MailThread> {
    let mut msgs = vec![];
    let more = more.unwrap_or_default();
    for t in std::iter::once(&id).chain(more.iter().filter(|m| **m != id)).take(10) {
        let t = get_json(&format!("{GMAIL}/threads/{t}"), &[("format", "full")]).await?;
        msgs.extend(t["messages"].as_array().cloned().unwrap_or_default());
    }
    if !more.is_empty() {
        let at = |m: &Value| m["internalDate"].as_str().and_then(|d| d.parse::<i64>().ok()).unwrap_or(0);
        msgs.sort_by_key(at);
    }
    let mut text = vec![];
    let mut senders = vec![];
    let mut images: Vec<MailImage> = vec![];
    let mut skipped = vec![];
    let mut messages = vec![];
    let mut original = vec![];
    let mut message_ids = vec![];
    // sha256 of each image → where it is: the same image in two messages is the signature.
    let mut seen: std::collections::HashMap<Vec<u8>, usize> = std::collections::HashMap::new();
    for (n, m) in msgs.iter().enumerate() {
        let from = header(m, "From");
        senders.push(address(&from));
        message_ids.extend(first_id(&header(m, "Message-ID")));
        let mut parts = Parts::default();
        walk(&m["payload"], &mut parts);
        let body = match (&parts.plain, &parts.html) {
            (Some(p), _) if !p.trim().is_empty() => strip_quoted(&p.replace("\r\n", "\n")),
            (_, Some(h)) => strip_quoted(&html_to_text(h)),
            _ => String::new(),
        };
        let raw = body;
        let body = clean_mail_text(&raw);
        let when = msg_date(m).map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
        original.push(format!("Da: {from} · {when}\n\n{raw}"));
        text.push(format!("Da: {from} · {when}\n\n{body}"));
        messages.push(MailMessage { from: from.clone(), when, body });
        let mut left_out = vec![];
        for (name, mime, size, src, inline) in parts.files {
            let is_image = mime.starts_with("image/") && !mime.contains("svg");
            if is_image && size < MIN_IMAGE_BYTES {
                continue;
            }
            let kept = images.iter().filter(|i| i.discarded.is_none()).count();
            if !is_image || size > MAX_IMAGE_BYTES || kept >= MAX_IMAGES || images.len() >= MAX_IMAGES * 3 {
                left_out.push(name);
                continue;
            }
            let bytes = match src {
                Err(b) => b,
                Ok(aid) => {
                    let a = get_json(&format!("{GMAIL}/messages/{}/attachments/{aid}", m["id"].as_str().unwrap_or("")), &[]).await?;
                    decode(a["data"].as_str().unwrap_or(""))
                }
            };
            if bytes.is_empty() {
                left_out.push(name);
                continue;
            }
            use sha2::Digest;
            let hash = sha2::Sha256::digest(&bytes).to_vec();
            if let Some(&first) = seen.get(&hash) {
                // Again in a later message: the signature, or the screenshot quoted back.
                if images[first].message != n {
                    images[first].repeated = true;
                }
                continue;
            }
            let size_px = image_size(&bytes);
            let discarded = size_px.and_then(|(w, h)| small_image(w, h)).map(str::to_string);
            seen.insert(hash, images.len());
            images.push(MailImage {
                data_url: format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)),
                name,
                mime,
                width: size_px.map(|p| p.0),
                height: size_px.map(|p| p.1),
                message: n,
                inline,
                repeated: false,
                discarded,
            });
        }
        if !left_out.is_empty() {
            text.push(format!("(Allegati non inclusi: {})", left_out.join(", ")));
            original.push(format!("(Allegati non inclusi: {})", left_out.join(", ")));
        }
        skipped.extend(left_out);
    }
    let subject = msgs.first().map(|m| clean_subject(&header(m, "Subject"))).unwrap_or_default();
    Ok(MailThread { link: format!("https://mail.google.com/mail/u/0/#all/{id}"), id, subject, text: text.join("\n\n---\n\n"), senders, images, skipped, messages, original: original.join("\n\n---\n\n"), message_ids })
}

// ---------------------------------------------------------------- helpdesk (in the background)

/// The address of the connected account (None: not connected).
pub async fn connected_email() -> Option<String> {
    token().await.ok().flatten().map(|t| t.email.to_lowercase())
}

/// One message found by a search, with the headers that tie together the copies of the same
/// mail in different mailboxes (a group sends one copy to each colleague: same Message-ID,
/// different Gmail ids).
#[derive(Debug, Clone, Default)]
pub struct MailMeta {
    pub id: String,
    /// Gmail's conversation in this mailbox (an investigation «Da Gmail» remembers it).
    pub thread_id: String,
    pub message_id: String,
    /// The first message of the conversation (References, else In-Reply-To, else itself).
    pub root_id: String,
    /// «Mario Rossi <mario@cliente.it>».
    pub from: String,
    /// «Mario Rossi».
    pub name: String,
    pub address: String,
    pub subject: String,
    pub date: Option<chrono::DateTime<chrono::Utc>>,
    /// Automatic: auto-replies, mailing lists, bulk.
    pub automatic: bool,
    /// Outlook's conversation (`thread_key`): Outlook may reply without References.
    pub thread_key: Option<String>,
}

/// The conversation in Outlook's Thread-Index: its first 22 bytes (date and GUID) are the same in
/// every mail of the conversation, the rest grows with each reply.
pub fn thread_key(thread_index: &str) -> Option<String> {
    let b = base64::engine::general_purpose::STANDARD.decode(thread_index.trim()).ok()?;
    (b.len() >= 22).then(|| base64::engine::general_purpose::STANDARD.encode(&b[..22]))
}

fn first_id(s: &str) -> Option<String> {
    let start = s.find('<')?;
    let end = s[start..].find('>')? + start;
    Some(s[start + 1..end].trim().to_string()).filter(|x| !x.is_empty())
}

/// Messages matching a Gmail search, newest first (at most `max`), without the ones in `skip`.
/// `group`: the group's address: a sender rewritten by Google Groups («Nome via helpdesk
/// <helpdesk@…>», strict DMARC) is taken from X-Original-From or Reply-To.
pub async fn search_messages(query: &str, max: usize, skip: &std::collections::HashSet<String>, group: &str) -> Result<Vec<MailMeta>> {
    let max = max.to_string();
    let list = get_json(&format!("{GMAIL}/messages"), &[("q", query), ("maxResults", max.as_str())]).await?;
    let ids: Vec<String> = list["messages"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    let mut out = vec![];
    for id in ids.into_iter().filter(|i| !skip.contains(i)) {
        let m = get_json(
            &format!("{GMAIL}/messages/{id}"),
            &[
                ("format", "metadata"),
                ("metadataHeaders", "Message-ID"),
                ("metadataHeaders", "References"),
                ("metadataHeaders", "In-Reply-To"),
                ("metadataHeaders", "Thread-Index"),
                ("metadataHeaders", "From"),
                ("metadataHeaders", "X-Original-From"),
                ("metadataHeaders", "Reply-To"),
                ("metadataHeaders", "Subject"),
                ("metadataHeaders", "Auto-Submitted"),
                ("metadataHeaders", "Precedence"),
                ("metadataHeaders", "X-Autoreply"),
                ("metadataHeaders", "X-Autorespond"),
            ],
        )
        .await?;
        out.push(meta_from(&id, &m, group));
    }
    Ok(out)
}

/// The fields of a message (metadata format) that the helpdesk needs.
pub fn meta_from(id: &str, m: &Value, group: &str) -> MailMeta {
    let message_id = first_id(&header(m, "Message-ID")).unwrap_or_else(|| format!("gmail-{id}"));
    let root_id = first_id(&header(m, "References")).or_else(|| first_id(&header(m, "In-Reply-To"))).unwrap_or_else(|| message_id.clone());
    let mut from = header(m, "From");
    if !group.is_empty() && address(&from).eq_ignore_ascii_case(group) {
        if let Some(f) = [header(m, "X-Original-From"), header(m, "Reply-To")].into_iter().find(|f| !f.trim().is_empty()) {
            from = f;
        }
    }
    let auto = header(m, "Auto-Submitted").to_lowercase();
    let precedence = header(m, "Precedence").to_lowercase();
    // Not «Precedence: list» nor List-*: Google Groups puts them on every mail of the group.
    MailMeta {
        name: display_name(&from),
        address: address(&from),
        subject: clean_subject(&header(m, "Subject")),
        date: msg_date(m),
        automatic: (!auto.is_empty() && auto != "no") || matches!(precedence.as_str(), "bulk" | "junk" | "auto_reply") || !header(m, "X-Autoreply").is_empty() || !header(m, "X-Autorespond").is_empty(),
        id: id.to_string(),
        thread_id: m["threadId"].as_str().unwrap_or("").to_string(),
        message_id,
        root_id,
        from,
        thread_key: thread_key(&header(m, "Thread-Index")),
    }
}

/// The new text of one message (without the quoted part), for the classification.
pub async fn message_text(id: &str) -> Result<String> {
    let m = get_json(&format!("{GMAIL}/messages/{id}"), &[("format", "full")]).await?;
    let mut parts = Parts::default();
    walk(&m["payload"], &mut parts);
    let body = match (&parts.plain, &parts.html) {
        (Some(p), _) if !p.trim().is_empty() => strip_quoted(&p.replace("\r\n", "\n")),
        (_, Some(h)) => strip_quoted(&html_to_text(h)),
        _ => String::new(),
    };
    let body = clean_mail_text(&body);
    let images = parts.files.iter().filter(|(_, mime, size, _, _)| mime.starts_with("image/") && *size >= MIN_IMAGE_BYTES).count();
    Ok(if images > 0 { format!("{body}\n\n({images} immagini allegate)") } else { body })
}

// ---------------------------------------------------------------- Calendar

/// Whether the connected account gave access to the calendars.
pub async fn has_calendar() -> bool {
    token().await.ok().flatten().is_some_and(|t| t.scopes.contains(SCOPE_EVENTS))
}

async fn send_json(method: reqwest::Method, url: url::Url, body: Option<&Value>) -> Result<Value> {
    let mut req = http(method, url).bearer_auth(access().await?);
    if let Some(b) = body {
        req = req.header(reqwest::header::CONTENT_TYPE, "application/json").body(b.to_string());
    }
    let r = req.send().await.context("Google Calendar non raggiungibile")?;
    let status = r.status();
    let bytes = r.bytes().await?;
    if status == reqwest::StatusCode::UNAUTHORIZED {
        *ACCESS.lock().unwrap() = None;
    }
    if !status.is_success() {
        bail!(google_error(status, &bytes));
    }
    Ok(if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes)? })
}

/// `…/calendars/<id>/events[/<event>]`, with the ids escaped as path segments.
fn events_url(cal: &str, event: Option<&str>) -> url::Url {
    let mut u = url::Url::parse(CALENDAR).unwrap();
    {
        let mut p = u.path_segments_mut().unwrap();
        p.push("calendars").push(cal).push("events");
        if let Some(e) = event {
            p.push(e);
        }
    }
    u
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
    /// Events can be added (owner or writer).
    pub writable: bool,
}

#[tauri::command]
pub async fn google_calendars() -> CmdResult<Vec<CalendarInfo>> {
    let v = get_json(&format!("{CALENDAR}/users/me/calendarList"), &[("maxResults", "250")]).await?;
    let mut out: Vec<CalendarInfo> = v["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    Some(CalendarInfo {
                        id: c["id"].as_str()?.to_string(),
                        name: c["summaryOverride"].as_str().or(c["summary"].as_str()).unwrap_or("").to_string(),
                        primary: c["primary"].as_bool().unwrap_or(false),
                        writable: matches!(c["accessRole"].as_str(), Some("owner" | "writer")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.primary.cmp(&a.primary).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(out)
}

/// Events of a calendar overlapping `from..to` (recurring ones expanded), by start.
pub async fn events(cal: &str, from: chrono::DateTime<chrono::Utc>, to: chrono::DateTime<chrono::Utc>) -> Result<Vec<Value>> {
    let mut u = events_url(cal, None);
    u.query_pairs_mut()
        .append_pair("timeMin", &from.to_rfc3339())
        .append_pair("timeMax", &to.to_rfc3339())
        .append_pair("singleEvents", "true")
        .append_pair("orderBy", "startTime")
        .append_pair("maxResults", "250");
    let v = send_json(reqwest::Method::GET, u, None).await?;
    Ok(v["items"].as_array().cloned().unwrap_or_default())
}

/// Adds an event; its id.
pub async fn insert_event(cal: &str, event: &Value) -> Result<String> {
    let v = send_json(reqwest::Method::POST, events_url(cal, None), Some(event)).await?;
    v["id"].as_str().map(str::to_string).ok_or_else(|| anyhow!("Google Calendar non ha restituito l'evento"))
}

pub async fn patch_event(cal: &str, id: &str, patch: &Value) -> Result<()> {
    send_json(reqwest::Method::PATCH, events_url(cal, Some(id)), Some(patch)).await.map(|_| ())
}

/// Start or end of an event as unix seconds (all-day events: local midnight).
pub fn event_time(t: &Value) -> Option<i64> {
    if let Some(dt) = t["dateTime"].as_str() {
        return chrono::DateTime::parse_from_rfc3339(dt).ok().map(|d| d.timestamp());
    }
    let d = chrono::NaiveDate::parse_from_str(t["date"].as_str()?, "%Y-%m-%d").ok()?;
    d.and_hms_opt(0, 0, 0)?.and_local_timezone(chrono::Local).earliest().map(|d| d.timestamp())
}

/// `{ "dateTime": … }` of a unix time.
pub fn time_json(ts: i64) -> Value {
    serde_json::json!({ "dateTime": chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default().to_rfc3339() })
}

/// The servers named between brackets in a title: «[Initech] aggiornamento PHP» → Initech. Case and
/// repeated spaces don't matter; unknown names are ignored.
pub fn servers_in_title<'a>(title: &str, servers: &'a [(String, String)]) -> Vec<&'a str> {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut out = vec![];
    let mut rest = title;
    while let Some(i) = rest.find('[') {
        let Some(j) = rest[i..].find(']') else { break };
        let name = norm(&rest[i + 1..i + j]);
        if let Some((id, _)) = servers.iter().find(|(_, n)| norm(n) == name)
            && !out.contains(&id.as_str())
        {
            out.push(id.as_str());
        }
        rest = &rest[i + j + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subjects() {
        assert_eq!(clean_subject("Re: R: Fwd: Ordine bloccato"), "Ordine bloccato");
        assert_eq!(clean_subject("Ricambi in arrivo"), "Ricambi in arrivo");
        assert_eq!(clean_subject("I: Rif: errore"), "errore");
    }

    #[test]
    fn senders() {
        assert_eq!(address("Mario Rossi <Mario@Cliente.it>"), "mario@cliente.it");
        assert_eq!(address("mario@cliente.it"), "mario@cliente.it");
        assert_eq!(display_name("\"Mario Rossi\" <mario@cliente.it>"), "Mario Rossi");
        assert_eq!(display_name("<mario@cliente.it>"), "mario@cliente.it");
    }

    #[test]
    fn quoted_parts_go() {
        let t = "La macchina 3 è ferma.\nGrazie\n\nIl giorno lun 3 nov 2026 alle 10:00 Mario <m@x.it> ha\nscritto:\n> vecchio testo";
        assert_eq!(strip_quoted(t), "La macchina 3 è ferma.\nGrazie");
        let t = "Ok ricevuto\n\nOn Mon, Nov 3, 2026 at 10:00 AM Mario <m@x.it> wrote:\n> old";
        assert_eq!(strip_quoted(t), "Ok ricevuto");
        let t = "Vedi sotto\n\nDa: Mario Rossi <m@x.it>\nInviato: lunedì 3 novembre 2026 10:00\nA: noi\nOggetto: errore";
        assert_eq!(strip_quoted(t), "Vedi sotto");
        let t = "Prima riga\n> citata\nSeconda riga";
        assert_eq!(strip_quoted(t), "Prima riga\nSeconda riga");
        // «In data» without «ha scritto» is plain text.
        assert_eq!(strip_quoted("In data odierna il sistema è fermo"), "In data odierna il sistema è fermo");
    }

    #[test]
    fn html_bodies() {
        let h = "<html><head><style>p{color:red}</style></head><body><p>Buongiorno,</p><p>l&#39;ordine <b>1234</b> non parte&nbsp;più.</p><br><div class=\"gmail_quote\"><blockquote>vecchio</blockquote></div></body></html>";
        assert_eq!(html_to_text(h), "Buongiorno,\nl'ordine 1234 non parte più.");
        let h = "<ul><li>uno</li><li>due</li></ul>";
        assert_eq!(html_to_text(h), "- uno\n- due");
    }

    #[test]
    fn parts_of_a_message() {
        let m: Value = serde_json::json!({
            "mimeType": "multipart/mixed",
            "parts": [
                { "mimeType": "multipart/alternative", "parts": [
                    { "mimeType": "text/plain", "body": { "size": 5, "data": b64url("ciao!".as_bytes()) } },
                    { "mimeType": "text/html", "body": { "size": 12, "data": b64url("<p>ciao!</p>".as_bytes()) } }
                ]},
                { "mimeType": "image/png", "filename": "errore.png", "body": { "size": 90000, "attachmentId": "A1" } },
                { "mimeType": "image/png", "filename": "", "body": { "size": 3, "data": b64url(&[1, 2, 3]) } },
                { "mimeType": "application/pdf", "filename": "fattura.pdf", "body": { "size": 1000, "attachmentId": "A2" } }
            ]
        });
        let mut p = Parts::default();
        walk(&m, &mut p);
        assert_eq!(p.plain.as_deref(), Some("ciao!"));
        assert_eq!(p.html.as_deref(), Some("<p>ciao!</p>"));
        assert_eq!(p.files.len(), 3);
        assert_eq!(p.files[0].0, "errore.png");
        assert!(matches!(&p.files[0].3, Ok(id) if id == "A1"));
        assert_eq!(p.files[1].0, "immagine-2.png");
        assert!(matches!(&p.files[1].3, Err(b) if b == &vec![1, 2, 3]));
        assert_eq!(p.files[2].1, "application/pdf");
    }

    #[test]
    fn servers_between_brackets() {
        let servers = vec![("1".to_string(), "Initech".to_string()), ("2".to_string(), "Initech  UAT".to_string()), ("3".to_string(), "Acme prod".to_string())];
        assert_eq!(servers_in_title("[Initech] aggiornamento PHP", &servers), vec!["1"]);
        assert_eq!(servers_in_title("🔧 [initech uat] e [Acme Prod]: riavvio", &servers), vec!["2", "3"]);
        assert!(servers_in_title("Riunione su Initech", &servers).is_empty());
        assert!(servers_in_title("[Altro] [Initech", &servers).is_empty());
        assert_eq!(event_time(&serde_json::json!({"dateTime": "2026-11-20T22:00:00+01:00"})), Some(1_795_208_400));
        assert_eq!(events_url("abc@group.calendar.google.com", Some("e1")).as_str(), "https://www.googleapis.com/calendar/v3/calendars/abc@group.calendar.google.com/events/e1");
    }

    #[test]
    fn loopback_request() {
        let p = callback_params("GET /?state=abc&code=4%2F0X HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        assert!(p.contains(&("code".into(), "4/0X".into())));
        assert!(callback_params("GET /favicon.ico HTTP/1.1\r\n").is_none());
    }
}
