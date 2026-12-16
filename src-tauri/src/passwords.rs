//! «Password»: the logins the user keeps in Skipper, for the Pagine web and for anything else
//! (control panels, VPNs, customer portals). The list (name, site, user) is in the database; the
//! password and the notes are in the «cassaforte» (`secrets`, accounts `<id>:pw` and `<id>:note`).
//! Showing, copying or filling a password needs Touch ID (or the Mac's password); after that the
//! passwords stay open for a few minutes, and close again when the Mac's screen locks.
//!
//! Never shared: not in the team archive, not offered to the Assistente or to MCP clients.
//!
//! Pagine web: the page's script reports a login form and the logins it sends (see `webpages.rs`).
//! A captured password waits here, in Rust, until the user says «Salva»: the interface only learns
//! the site and the user. Filling checks the page's real address (`w.url()`), never what the page says.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, Url};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use crate::store::Store;

const PW: &str = "pw";
const NOTE: &str = "note";
/// Settings key (JSON `PwSettings`).
const SETTINGS: &str = "passwords";
/// Event to the interface: the passwords were opened or closed again.
pub const STATE_EVENT: &str = "pw:state";

static APP: OnceLock<AppHandle> = OnceLock::new();
/// Until when the passwords are open (Touch ID already given).
static UNLOCKED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// One Touch ID request at a time: two fills at once must not ask twice.
static GATE: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);
/// Logins sent by a page and not saved yet, by page id.
static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);
/// Last fill of each page: the second step of a login in two steps gets the password too.
static LAST_FILL: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(Default::default);
/// Last login form reported by each page: Some(false) = only the user (first step of two).
static LAST_FORM: LazyLock<Mutex<HashMap<String, Option<bool>>>> = LazyLock::new(Default::default);
/// Logins sent by each page lately: at most 5 every 10 seconds.
static RECENT: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> = LazyLock::new(Default::default);

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Login {
    pub id: String,
    pub name: String,
    /// The address as written by the user (or the page's), "" for logins that are not a site.
    pub url: String,
    /// `scheme://host[:port]` of `url`, "" when it is not a web address.
    pub origin: String,
    pub username: String,
    pub has_note: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PwSettings {
    /// «Salvare la password?» in the Pagine web.
    pub offer: bool,
    /// Minutes the passwords stay open after Touch ID (0 = ask every time).
    pub unlock_minutes: u64,
    /// Sites (as `site()`) never offered for saving.
    pub never: Vec<String>,
}

impl Default for PwSettings {
    fn default() -> Self {
        Self { offer: true, unlock_minutes: 5, never: Vec::new() }
    }
}

pub async fn settings(store: &Store) -> PwSettings {
    store.get_setting::<PwSettings>(SETTINGS).await.ok().flatten().unwrap_or_default()
}

// ---------- Addresses ----------

/// `https://host[:port]` of an address; a bare host (`portale.cliente.it/login`) counts as https.
pub fn origin_of(url: &str) -> Option<String> {
    let t = url.trim();
    if t.is_empty() {
        return None;
    }
    let u = Url::parse(t).ok().filter(|u| u.has_host()).or_else(|| if t.contains("://") { None } else { Url::parse(&format!("https://{t}")).ok() })?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none_or(|h| h.is_empty() || !(h.contains('.') || h == "localhost" || h.starts_with('['))) {
        return None;
    }
    Some(u.origin().ascii_serialization())
}

fn site_of(origin: &str) -> Option<String> {
    Url::parse(origin).ok().map(|u| crate::webpages::site(&u))
}

/// The logins for a page at `page`: same origin first, then the same site; the last used first.
pub fn matching(logins: &[Login], page: &Url) -> Vec<Login> {
    let origin = page.origin().ascii_serialization();
    let site = crate::webpages::site(page);
    let mut out: Vec<(u8, Login)> = logins
        .iter()
        .filter(|l| !l.origin.is_empty())
        // An https login is never given to the http address of the same site.
        .filter(|l| !(page.scheme() == "http" && l.origin.starts_with("https://")))
        .filter_map(|l| {
            if l.origin == origin {
                Some((0, l.clone()))
            } else if site_of(&l.origin).as_deref() == Some(site.as_str()) {
                Some((1, l.clone()))
            } else {
                None
            }
        })
        .collect();
    out.sort_by(|(ra, a), (rb, b)| ra.cmp(rb).then(b.last_used_at.unwrap_or(0).cmp(&a.last_used_at.unwrap_or(0))).then(a.username.cmp(&b.username)));
    out.into_iter().map(|(_, l)| l).collect()
}

// ---------- Lock ----------

pub fn is_unlocked() -> bool {
    UNLOCKED_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t)
}

fn emit_state() {
    if let Some(app) = APP.get() {
        let _ = app.emit(STATE_EVENT, state());
    }
}

/// Touch ID (or the Mac's password) unless the passwords are open already.
pub async fn unlock(store: &Store, reason: String) -> Result<()> {
    let _g = GATE.lock().await;
    if is_unlocked() {
        return Ok(());
    }
    crate::auth::confirm(reason).await?;
    let mins = settings(store).await.unlock_minutes.min(240);
    *UNLOCKED_UNTIL.lock().unwrap() = (mins > 0).then(|| Instant::now() + Duration::from_secs(mins * 60));
    emit_state();
    Ok(())
}

/// Closes the passwords again (the Mac's screen locked, «Blocca»).
pub fn relock() {
    let was = UNLOCKED_UNTIL.lock().unwrap().take().is_some();
    LAST_FILL.lock().unwrap().clear();
    if was {
        emit_state();
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PwState {
    pub unlocked: bool,
    /// Seconds left before they close again.
    pub seconds_left: u64,
}

pub fn state() -> PwState {
    let left = UNLOCKED_UNTIL.lock().unwrap().and_then(|t| t.checked_duration_since(Instant::now())).map(|d| d.as_secs()).unwrap_or(0);
    PwState { unlocked: left > 0, seconds_left: left }
}

// ---------- Storage ----------

async fn list(store: &Store) -> Result<Vec<Login>> {
    Ok(store.list_logins().await?.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

async fn find(store: &Store, id: &str) -> Result<Login> {
    list(store).await?.into_iter().find(|l| l.id == id).ok_or_else(|| AppError::other("password non trovata: forse è stata eliminata").into())
}

async fn put(store: &Store, l: &Login) -> Result<()> {
    store.save_login(&l.id, &serde_json::to_value(l)?).await
}

fn site_name(origin: &str) -> String {
    Url::parse(origin).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_default()
}

/// A new login (no id) or a change; `password` / `note`: None = keep, "" = delete, else set.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LoginInput {
    pub id: Option<String>,
    pub name: String,
    pub url: String,
    pub username: String,
    pub password: Option<String>,
    pub note: Option<String>,
}

pub async fn save(store: &Store, input: LoginInput) -> Result<Login> {
    let url = input.url.trim().to_string();
    let origin = origin_of(&url).unwrap_or_default();
    let mut name = input.name.trim().to_string();
    if name.is_empty() {
        name = site_name(&origin);
    }
    if name.is_empty() {
        return Err(AppError::other("serve un nome o un indirizzo").into());
    }
    let now = now_ms();
    let mut l = match input.id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => find(store, id).await?,
        None => Login { id: uuid::Uuid::new_v4().to_string(), created_at: now, ..Default::default() },
    };
    l.name = name;
    l.url = url;
    l.origin = origin;
    l.username = input.username.trim().to_string();
    l.updated_at = now;
    crate::secrets::apply(&l.id, PW, &input.password).await?;
    crate::secrets::apply(&l.id, NOTE, &input.note).await?;
    if let Some(n) = &input.note {
        l.has_note = !n.is_empty();
    }
    put(store, &l).await?;
    Ok(l)
}

pub async fn delete(store: &Store, id: &str) -> Result<()> {
    crate::secrets::delete(id, PW).await?;
    crate::secrets::delete(id, NOTE).await?;
    store.delete_login(id).await
}

// ---------- Pagine web: captured logins ----------

#[derive(Debug, Clone)]
struct Pending {
    origin: String,
    username: String,
    password: String,
    /// The login this one replaces (same site and user, another password).
    update: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedEvent {
    pub id: String,
    pub origin: String,
    pub site: String,
    pub username: String,
    pub update: bool,
}

/// What to do with a login sent by a page, given the saved logins of the same origin and user
/// with their passwords.
#[derive(Debug, PartialEq)]
pub enum Decision {
    /// Saved already, same password.
    Known(String),
    /// Saved with another password: «Aggiornare?».
    Update(String),
    New,
}

/// Only an exact origin counts: `admin` on two hosts of the same site (two customers, two
/// panels on different ports) are two logins, never one overwriting the other.
pub fn decide(same: &[(String, Option<String>)], password: &str, may_update: bool) -> Decision {
    if let Some((id, _)) = same.iter().find(|(_, pw)| pw.as_deref() == Some(password)) {
        return Decision::Known(id.clone());
    }
    match same.first() {
        Some((id, _)) if may_update => Decision::Update(id.clone()),
        _ => Decision::New,
    }
}

/// Page `id` is gone (closed, deleted): its waiting login and its state are forgotten.
pub fn forget_page(id: &str) {
    PENDING.lock().unwrap().remove(id);
    LAST_FILL.lock().unwrap().remove(id);
    LAST_FORM.lock().unwrap().remove(id);
}

/// A login sent by page `page_id` (its address already checked by the caller). Asks the
/// interface «Salvare?» when it is new or its password changed. `here`: the page is really on
/// that site now (else it was accepted for the site of its saved address: never an update).
pub async fn captured(app: &AppHandle, page_id: &str, origin: String, username: String, password: String, here: bool) -> Result<()> {
    {
        let mut recent = RECENT.lock().unwrap();
        let list = recent.entry(page_id.to_string()).or_default();
        list.retain(|t| t.elapsed() < Duration::from_secs(10));
        if list.len() >= 5 {
            return Ok(());
        }
        list.push(Instant::now());
    }
    let state = app.state::<AppState>();
    let set = settings(&state.store).await;
    let site = site_of(&origin).unwrap_or_default();
    if !set.offer || site.is_empty() || set.never.iter().any(|s| s.eq_ignore_ascii_case(&site)) {
        return Ok(());
    }
    if PENDING.lock().unwrap().get(page_id).is_some_and(|p| p.origin == origin && p.username == username && p.password == password) {
        return Ok(());
    }
    let logins = list(&state.store).await?;
    let mut same = Vec::new();
    for l in logins.iter().filter(|l| l.origin == origin && l.username == username) {
        same.push((l.id.clone(), crate::secrets::get(&l.id, PW).await?));
    }
    let update = match decide(&same, &password, here) {
        Decision::Known(id) => {
            // Known already: only «last used».
            if let Some(mut l) = logins.into_iter().find(|l| l.id == id) {
                l.last_used_at = Some(now_ms());
                put(&state.store, &l).await?;
            }
            PENDING.lock().unwrap().remove(page_id);
            return Ok(());
        }
        Decision::Update(id) => Some(id),
        Decision::New => None,
    };
    let ev = CapturedEvent { id: page_id.to_string(), origin: origin.clone(), site, username: username.clone(), update: update.is_some() };
    PENDING.lock().unwrap().insert(page_id.to_string(), Pending { origin, username, password, update });
    let _ = app.emit("web:login-captured", ev);
    Ok(())
}

pub async fn save_pending(store: &Store, page_id: &str) -> Result<Login> {
    let p = PENDING.lock().unwrap().remove(page_id).ok_or_else(|| AppError::other("non c'è più nessuna password da salvare per questa pagina"))?;
    let input = match &p.update {
        Some(id) => {
            let l = find(store, id).await?;
            LoginInput { id: Some(l.id), name: l.name, url: l.url, username: l.username, password: Some(p.password), note: None }
        }
        None => LoginInput { id: None, name: site_name(&p.origin), url: p.origin.clone(), username: p.username, password: Some(p.password), note: None },
    };
    let mut l = save(store, input).await?;
    l.last_used_at = Some(now_ms());
    put(store, &l).await?;
    Ok(l)
}

pub async fn dismiss_pending(store: &Store, page_id: &str, never: bool) -> Result<()> {
    let p = PENDING.lock().unwrap().remove(page_id);
    if let (true, Some(p)) = (never, p) {
        let mut set = settings(store).await;
        if let Some(site) = site_of(&p.origin).filter(|s| !set.never.contains(s)) {
            set.never.push(site);
            set.never.sort();
            store.set_setting(SETTINGS, Some(&set)).await?;
        }
    }
    Ok(())
}

// ---------- Pagine web: filling ----------

/// Script that fills the login form of the page: the visible password field and the user field
/// before it (or, without a password field, the user field: logins in two steps). Values go
/// through the inputs' native setter and `input`/`change` events, so React and friends see them.
/// `auto`: the second step of a login in two steps, filled without a click: only a current-password
/// field (never one for a new password).
pub fn fill_script(username: &str, password: Option<&str>, auto: bool) -> String {
    let u = serde_json::to_string(username).unwrap_or_else(|_| "\"\"".into());
    let p = password.map(|p| serde_json::to_string(p).unwrap_or_else(|_| "null".into())).unwrap_or_else(|| "null".into());
    format!(
        r#"(() => {{
  const U = {u}, P = {p}, AUTO = {auto};
  const vis = (e) => !!e && !e.disabled && !e.readOnly && !!(e.offsetWidth || e.offsetHeight || e.getClientRects().length);
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const put = (el, v) => {{
    el.focus();
    setter.call(el, v);
    el.dispatchEvent(new Event("input", {{ bubbles: true }}));
    el.dispatchEvent(new Event("change", {{ bubbles: true }}));
  }};
  const isUser = (e) => /^(text|email|tel|)$/i.test(e.getAttribute("type") || "") && vis(e);
  const userFor = (pw) => {{
    const all = [...(pw && pw.form ? pw.form : document).querySelectorAll("input")].filter(isUser);
    const named = all.find((e) => /username|email/i.test(e.autocomplete || ""));
    if (named) return named;
    if (!pw) return all.find((e) => /user|mail|login|account|utente/i.test((e.name || "") + " " + (e.id || "") + " " + (e.type || ""))) || all[0];
    return all.filter((e) => e.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING).pop();
  }};
  const pws = [...document.querySelectorAll("input[type=password]")].filter(vis);
  const pw = pws.find((e) => !/new-password/i.test(e.autocomplete || "")) || (AUTO ? undefined : pws[0]);
  const user = userFor(pw);
  if (user && U && user.value !== U) put(user, U);
  if (pw && P !== null) put(pw, P);
}})();"#
    )
}

/// Page `id`'s current address.
fn page_url(app: &AppHandle, id: &str) -> Result<Url> {
    let w = crate::webpages::login_webview(app, id).context("la pagina non è aperta")?;
    w.url().context("indirizzo della pagina non leggibile")
}

pub async fn fill(app: &AppHandle, store: &Store, page_id: &str, login_id: &str) -> Result<()> {
    fill_as(app, store, page_id, login_id, false).await
}

async fn fill_as(app: &AppHandle, store: &Store, page_id: &str, login_id: &str, auto: bool) -> Result<()> {
    let l = find(store, login_id).await?;
    let site = site_of(&l.origin).context("questa password non è legata a un sito")?;
    let check = || -> Result<tauri::Webview> {
        let cur = page_url(app, page_id)?;
        if crate::webpages::site(&cur) != site || (cur.scheme() == "http" && l.origin.starts_with("https://")) {
            return Err(AppError::other(format!("la pagina ora è su {}, non su {site}: non compilo", cur.host_str().unwrap_or("?"))).into());
        }
        crate::webpages::login_webview(app, page_id).context("la pagina non è aperta")
    };
    check()?;
    unlock(store, format!("compilare l'accesso a {site}")).await?;
    // Again after Touch ID: the page may have moved meanwhile.
    let w = check()?;
    let pw = crate::secrets::get(&l.id, PW).await?;
    w.eval(fill_script(&l.username, pw.as_deref(), auto)).map_err(anyhow::Error::from)?;
    // Chosen from the key of the page: the sign-in popup comes back in front.
    if crate::webpages::is_auth_popup(w.label()) {
        let _ = w.window().set_focus();
    }
    // Filled on the first step of a login in two steps (only the user): the password follows
    // by itself on the next screen. Any other fill arms nothing.
    if !auto && LAST_FORM.lock().unwrap().get(page_id) == Some(&Some(false)) {
        LAST_FILL.lock().unwrap().insert(page_id.to_string(), (l.id.clone(), Instant::now()));
    } else {
        LAST_FILL.lock().unwrap().remove(page_id);
    }
    let mut l = l;
    l.last_used_at = Some(now_ms());
    put(store, &l).await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableEvent {
    pub id: String,
    pub logins: Vec<Login>,
}

/// The page shows a login form (`Some(true)`: with a password field) or no longer (`None`): tells
/// the interface which logins fit, and completes the second step of a login in two steps filled
/// a moment ago.
pub async fn form_seen(app: &AppHandle, page_id: &str, form: Option<bool>) -> Result<()> {
    LAST_FORM.lock().unwrap().insert(page_id.to_string(), form);
    let Some(pw) = form else {
        let _ = app.emit("web:login-available", AvailableEvent { id: page_id.to_string(), logins: Vec::new() });
        return Ok(());
    };
    let state = app.state::<AppState>();
    let cur = page_url(app, page_id)?;
    let logins = matching(&list(&state.store).await?, &cur);
    if pw && is_unlocked() {
        let recent = LAST_FILL.lock().unwrap().get(page_id).filter(|(_, t)| t.elapsed() < Duration::from_secs(120)).map(|(id, _)| id.clone());
        if let Some(id) = recent.filter(|id| logins.iter().any(|l| &l.id == id)) {
            LAST_FILL.lock().unwrap().remove(page_id);
            fill_as(app, &state.store, page_id, &id, true).await?;
        }
    }
    let _ = app.emit("web:login-available", AvailableEvent { id: page_id.to_string(), logins });
    Ok(())
}

// ---------- Import ----------

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CsvRow {
    pub name: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub note: String,
}

/// Rows of a passwords CSV: Chrome (name,url,username,password,note), Safari (Title,URL,Username,
/// Password,Notes,…) and Firefox (url,username,password,…). Rows without a password are left out.
pub fn parse_csv(data: &[u8]) -> Result<Vec<CsvRow>> {
    let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(data);
    let headers: Vec<String> = rd.headers().context("intestazione del CSV non leggibile")?.iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase()).collect();
    let col = |names: &[&str]| headers.iter().position(|h| names.contains(&h.as_str()));
    let (name, url, user, pass, note) = (col(&["name", "title"]), col(&["url", "website", "login_uri"]), col(&["username", "login", "login_username", "user"]), col(&["password", "login_password"]), col(&["note", "notes", "extra"]));
    let Some(pass) = pass else {
        return Err(AppError::other("il file non ha una colonna «password»: è un'esportazione di Chrome, Safari o Firefox?").into());
    };
    let mut out = Vec::new();
    for rec in rd.records() {
        let rec = rec.context("riga del CSV non leggibile")?;
        let get = |i: Option<usize>| i.and_then(|i| rec.get(i)).unwrap_or("").to_string();
        let row = CsvRow { name: get(name).trim().to_string(), url: get(url).trim().to_string(), username: get(user).trim().to_string(), password: get(Some(pass)), note: get(note) };
        if !row.password.is_empty() {
            out.push(row);
        }
    }
    Ok(out)
}

pub async fn import_rows(store: &Store, rows: Vec<CsvRow>) -> Result<ImportReport> {
    let mut logins = list(store).await?;
    let mut rep = ImportReport::default();
    for r in rows {
        let origin = origin_of(&r.url).unwrap_or_default();
        let existing = logins
            .iter()
            .find(|l| l.username == r.username && if origin.is_empty() { l.origin.is_empty() && l.name.eq_ignore_ascii_case(&r.name) } else { l.origin == origin })
            .cloned();
        match existing {
            Some(l) => {
                let same = crate::secrets::get(&l.id, PW).await?.as_deref() == Some(r.password.as_str());
                if same {
                    rep.skipped += 1;
                    continue;
                }
                let note = (!r.note.is_empty()).then(|| r.note.clone());
                let saved = save(store, LoginInput { id: Some(l.id.clone()), name: l.name.clone(), url: l.url.clone(), username: l.username.clone(), password: Some(r.password), note }).await?;
                logins.retain(|x| x.id != saved.id);
                logins.push(saved);
                rep.updated += 1;
            }
            None => {
                let note = (!r.note.is_empty()).then(|| r.note.clone());
                let saved = save(store, LoginInput { id: None, name: r.name.clone(), url: r.url.clone(), username: r.username.clone(), password: Some(r.password), note }).await;
                match saved {
                    Ok(l) => {
                        logins.push(l);
                        rep.added += 1;
                    }
                    // No name and no address: nothing to call it.
                    Err(_) => rep.skipped += 1,
                }
            }
        }
    }
    Ok(rep)
}

// ---------- Commands ----------

#[tauri::command]
pub async fn pw_list(state: State<'_, AppState>) -> CmdResult<Vec<Login>> {
    let mut v = list(&state.store).await?;
    v.sort_by_key(|l| (l.name.to_lowercase(), l.username.to_lowercase()));
    Ok(v)
}

#[tauri::command]
pub async fn pw_save(state: State<'_, AppState>, input: LoginInput) -> CmdResult<Login> {
    Ok(save(&state.store, input).await?)
}

#[tauri::command]
pub async fn pw_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(delete(&state.store, &id).await?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Revealed {
    pub password: String,
    pub note: String,
}

#[tauri::command]
pub async fn pw_reveal(state: State<'_, AppState>, id: String) -> CmdResult<Revealed> {
    let l = find(&state.store, &id).await?;
    unlock(&state.store, format!("mostrare la password di {}", l.name)).await?;
    Ok(Revealed { password: crate::secrets::get(&id, PW).await?.unwrap_or_default(), note: crate::secrets::get(&id, NOTE).await?.unwrap_or_default() })
}

/// Copies the password; the clipboard is emptied after 30 s if it still holds it.
#[tauri::command]
pub async fn pw_copy(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let mut l = find(&state.store, &id).await?;
    unlock(&state.store, format!("copiare la password di {}", l.name)).await?;
    let pw = crate::secrets::get(&id, PW).await?.ok_or_else(|| AppError::other("questa voce non ha una password"))?;
    app.clipboard().write_text(pw.clone()).map_err(anyhow::Error::from)?;
    l.last_used_at = Some(now_ms());
    put(&state.store, &l).await?;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        if app.clipboard().read_text().is_ok_and(|t| t == pw) {
            let _ = app.clipboard().write_text(String::new());
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn pw_import_csv(state: State<'_, AppState>, path: String) -> CmdResult<ImportReport> {
    let data = tokio::fs::read(&path).await.with_context(|| format!("lettura di {path}"))?;
    let rows = parse_csv(&data)?;
    Ok(import_rows(&state.store, rows).await?)
}

#[tauri::command]
pub async fn pw_state() -> CmdResult<PwState> {
    Ok(state())
}

#[tauri::command]
pub async fn pw_lock() -> CmdResult<PwState> {
    relock();
    Ok(state())
}

#[tauri::command]
pub async fn pw_unlock(state: State<'_, AppState>) -> CmdResult<PwState> {
    unlock(&state.store, "aprire le password".into()).await?;
    Ok(self::state())
}

#[tauri::command]
pub async fn pw_settings_get(state: State<'_, AppState>) -> CmdResult<PwSettings> {
    Ok(settings(&state.store).await)
}

#[tauri::command]
pub async fn pw_settings_set(state: State<'_, AppState>, value: PwSettings) -> CmdResult<PwSettings> {
    state.store.set_setting(SETTINGS, Some(&value)).await?;
    Ok(value)
}

#[tauri::command]
pub async fn pw_save_pending(state: State<'_, AppState>, page_id: String) -> CmdResult<Login> {
    Ok(save_pending(&state.store, &page_id).await?)
}

#[tauri::command]
pub async fn pw_dismiss_pending(state: State<'_, AppState>, page_id: String, never: bool) -> CmdResult<()> {
    Ok(dismiss_pending(&state.store, &page_id, never).await?)
}

/// The logins that fit the address page `id` is on now.
#[tauri::command]
pub async fn web_logins(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<Vec<Login>> {
    let Ok(cur) = page_url(&app, &id) else { return Ok(Vec::new()) };
    Ok(matching(&list(&state.store).await?, &cur))
}

#[tauri::command]
pub async fn web_fill(app: AppHandle, state: State<'_, AppState>, id: String, login_id: String) -> CmdResult<()> {
    Ok(fill(&app, &state.store, &id, &login_id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(id: &str, origin: &str, user: &str, used: i64) -> Login {
        Login { id: id.into(), name: id.into(), url: origin.into(), origin: origin.into(), username: user.into(), last_used_at: Some(used), ..Default::default() }
    }

    #[test]
    fn origins() {
        assert_eq!(origin_of("https://mail.google.com/mail/u/0/").as_deref(), Some("https://mail.google.com"));
        assert_eq!(origin_of("portale.cliente.it/login").as_deref(), Some("https://portale.cliente.it"));
        assert_eq!(origin_of("http://10.0.0.5:9000/#!/auth").as_deref(), Some("http://10.0.0.5:9000"));
        assert_eq!(origin_of("VPN ufficio"), None);
        assert_eq!(origin_of(""), None);
        assert_eq!(origin_of("ftp://x.it"), None);
    }

    #[test]
    fn decisions() {
        let same = vec![("a".to_string(), Some("uno".to_string())), ("b".to_string(), Some("due".to_string()))];
        assert_eq!(decide(&same, "due", true), Decision::Known("b".into()));
        assert_eq!(decide(&same, "tre", true), Decision::Update("a".into()));
        assert_eq!(decide(&same, "tre", false), Decision::New);
        assert_eq!(decide(&[], "tre", true), Decision::New);
    }

    #[test]
    fn no_https_login_on_http() {
        let ls = vec![login("s", "https://portale.it", "x", 1), login("p", "http://portale.it", "y", 1)];
        let ids: Vec<_> = matching(&ls, &Url::parse("http://portale.it/login").unwrap()).into_iter().map(|l| l.id).collect();
        assert_eq!(ids, ["p"]);
        assert_eq!(matching(&ls, &Url::parse("https://portale.it/").unwrap()).len(), 2);
    }

    #[test]
    fn matching_order() {
        let ls = vec![login("a", "https://accounts.google.com", "x", 1), login("b", "https://mail.google.com", "y", 5), login("c", "https://other.it", "z", 9), login("d", "", "w", 9), login("e", "https://mail.google.com", "k", 7)];
        let u = Url::parse("https://mail.google.com/mail").unwrap();
        let ids: Vec<_> = matching(&ls, &u).into_iter().map(|l| l.id).collect();
        assert_eq!(ids, ["e", "b", "a"]);
    }

    #[test]
    fn fill_script_escapes() {
        let s = fill_script("a\"b\\c", Some("</script>'\"\n\u{2028}"), false);
        assert!(s.contains(r#"const U = "a\"b\\c""#));
        assert!(s.contains(r#"P = "</script>'\"\n"#));
        assert!(fill_script("u", None, false).contains("P = null, AUTO = false"));
        assert!(fill_script("u", Some("p"), true).contains("AUTO = true"));
    }

    #[test]
    fn csv_chrome_safari_firefox() {
        let chrome = "name,url,username,password,note\nportale,https://portale.it/login,mario,\"pa,ss\"\"1\",\"riga 1\nriga 2\"\nvuota,https://x.it,u,,\n";
        let rows = parse_csv(chrome.as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], CsvRow { name: "portale".into(), url: "https://portale.it/login".into(), username: "mario".into(), password: "pa,ss\"1".into(), note: "riga 1\nriga 2".into() });
        let safari = "\u{feff}Title,URL,Username,Password,Notes,OTPAuth\nA,https://a.it,u,p,,\n";
        assert_eq!(parse_csv(safari.as_bytes()).unwrap()[0].name, "A");
        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\"\n\"https://f.it\",\"u\",\"p\",\n";
        assert_eq!(parse_csv(firefox.as_bytes()).unwrap()[0].url, "https://f.it");
        assert!(parse_csv(b"a,b\n1,2\n").is_err());
    }

    #[tokio::test]
    async fn import_and_save() {
        let dir = std::env::temp_dir().join(format!("connector-pw-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("t.db")).await.unwrap();
        let csv = "name,url,username,password,note\nP,https://p.it/login,mario,uno,nota\nVPN,,ufficio,due,\n,,,tre,\n";
        let rep = import_rows(&store, parse_csv(csv.as_bytes()).unwrap()).await.unwrap();
        assert_eq!(rep, ImportReport { added: 2, updated: 0, skipped: 1 });
        // Again: nothing new; a changed password updates the same login.
        let csv2 = "name,url,username,password,note\nP,https://p.it/altro,mario,uno,\nVPN,,ufficio,DUE,\n";
        let rep = import_rows(&store, parse_csv(csv2.as_bytes()).unwrap()).await.unwrap();
        assert_eq!(rep, ImportReport { added: 0, updated: 1, skipped: 1 });
        let all = list(&store).await.unwrap();
        assert_eq!(all.len(), 2);
        let p = all.iter().find(|l| l.name == "P").unwrap();
        assert_eq!(p.origin, "https://p.it");
        assert!(p.has_note);
        assert_eq!(crate::secrets::get(&p.id, NOTE).await.unwrap().as_deref(), Some("nota"));
        let vpn = all.iter().find(|l| l.name == "VPN").unwrap();
        assert_eq!(crate::secrets::get(&vpn.id, PW).await.unwrap().as_deref(), Some("DUE"));
        // Save keeps the password when it is not given, and delete removes the secrets.
        let l = save(&store, LoginInput { id: Some(vpn.id.clone()), name: "VPN 2".into(), password: None, ..Default::default() }).await.unwrap();
        assert_eq!(l.name, "VPN 2");
        assert_eq!(crate::secrets::get(&vpn.id, PW).await.unwrap().as_deref(), Some("DUE"));
        delete(&store, &vpn.id).await.unwrap();
        assert_eq!(crate::secrets::get(&vpn.id, PW).await.unwrap(), None);
        assert_eq!(list(&store).await.unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_window() {
        relock();
        assert!(!is_unlocked());
        *UNLOCKED_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
        assert!(is_unlocked());
        assert!(state().seconds_left > 0);
        relock();
        assert!(!is_unlocked());
    }
}
