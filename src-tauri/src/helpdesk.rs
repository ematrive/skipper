//! «Richieste di assistenza»: the mails to helpdesk@ (a Google group that sends a copy to every
//! colleague) recognised by Claude as customer support requests, with their server.
//!
//! Every Mac with Google and «Richieste da helpdesk» on looks at its own copy every two minutes
//! (`deliveredto:` search). The copies of one mail have different Gmail ids but the same
//! Message-ID: the request id is a name-based UUID (sha256) of the conversation's first Message-ID, so the first
//! Mac that sees a mail classifies it (`claude -p`, a cheap model) and writes it to the team
//! archive (`req/<id>.json`, compare-and-swap: the first wins); the others find it there and
//! don't ask Claude again. Taking a request («La prendo io») is a compare-and-swap too: who
//! comes second is told who took it. Without a team everything stays on this Mac.
//! The text kept is the new part of the first mail, with personal data masked.
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::error::CmdResult;
use crate::google::{self, MailMeta};
use crate::manager::AppState;
use crate::model::ServerConfig;
use crate::team::crypto::{self, TeamKey};
use crate::team::repo::{CasResult, Envelope, Expect, Repo};

const SETTINGS_KEY: &str = "helpdesk";
const CACHE_KEY: &str = "helpdesk.requests";
const SEEN_KEY: &str = "helpdesk.seen";
/// Seconds between two looks at Gmail and the archive.
const EVERY: i64 = 120;
/// Requests older than this leave the look every 2 minutes for the history (`reqold/`, `ARCHIVE_KEY`).
const KEEP_DAYS: i64 = 30;
/// The history keeps them this long.
const ARCHIVE_DAYS: i64 = 365;
const ARCHIVE_KEY: &str = "helpdesk.archive";
const SEEN_MAX: usize = 3000;
const TEXT_MAX: usize = 6000;
const FORMAT: u32 = 1;
pub const EVENT: &str = "helpdesk:changed";

pub const PENDING: &str = "attesa";
pub const TAKEN: &str = "presa";
pub const DISMISSED: &str = "scartata";
pub const RESOLVED: &str = "risolta";
/// Joined to another request (`merged_into`): its mails count there.
pub const MERGED: &str = "unita";
/// A mail that would start a request is the sequel of one of these days (same subject and sender, or Outlook's conversation).
const SEQUEL_DAYS: i64 = 7;

static WAKE: LazyLock<tokio::sync::Notify> = LazyLock::new(tokio::sync::Notify::new);
/// The local copy is read and written by one task at a time.
static LOCK: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HelpdeskSettings {
    pub enabled: bool,
    /// The group's address (`deliveredto:` search).
    pub address: String,
    /// Model of the classification: "haiku", "sonnet", "opus" or "" (Claude Code's own).
    pub model: String,
}

impl Default for HelpdeskSettings {
    fn default() -> Self {
        HelpdeskSettings { enabled: false, address: String::new(), model: "haiku".into() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HelpRequest {
    pub id: String,
    /// Message-ID of the mail that created it (to find the thread in one's own mailbox).
    pub message_id: String,
    pub received: String,
    /// The sender's name and domain (the address is not kept).
    pub from: String,
    pub from_domain: String,
    pub subject: String,
    /// Claude's: a short title and one line on what the customer asks.
    pub title: String,
    pub summary: String,
    /// The new part of the mail, personal data masked.
    pub text: String,
    /// A customer support request (false: newsletter, invoice, notice…).
    pub support: bool,
    pub server_id: Option<String>,
    pub server_name: String,
    /// "alta" | "media" | "bassa".
    pub confidence: String,
    pub alternatives: Vec<String>,
    pub urgent: bool,
    /// Mails of the conversation that reached helpdesk (1 + the customer's replies), and the last.
    pub messages: u32,
    /// Message-IDs of the customer's replies (the same on every Mac: counted once).
    pub followups: Vec<String>,
    pub last_at: String,
    /// `attesa` | `presa` | `scartata` | `risolta`.
    pub status: String,
    pub classified_by: String,
    pub taken_by: String,
    pub taken_at: String,
    pub investigation: Option<String>,
    pub dismissed_by: String,
    /// The sender, recognised without keeping the address: sha256 of it (16 hex).
    pub from_key: String,
    /// Outlook's conversations of its mails (`google::thread_key`).
    pub thread_keys: Vec<String>,
    /// First Message-IDs of other conversations that are the same request (a mail written
    /// again with another subject, joined by hand): their replies come here.
    pub roots: Vec<String>,
    /// `unita`: the request it was joined to.
    pub merged_into: String,
    /// Solved, and the customer replied only to thank or confirm (Claude's one line on it): it stays solved.
    pub closing_reply: String,
    pub updated_at: String,
    /// This Mac only: the archive revision it matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    /// This Mac only: changed here and not yet in the archive.
    pub dirty: bool,
}

/// Sent with `helpdesk:changed`: what to tell the user.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Support requests just arrived.
    pub new: Vec<HelpRequest>,
    /// Taken by a colleague since the last look.
    pub taken: Vec<HelpRequest>,
}

fn stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn domain(address: &str) -> String {
    address.rsplit_once('@').map(|(_, d)| d.trim().to_lowercase()).unwrap_or_default()
}

/// The request id: the same on every Mac for the whole conversation.
pub fn request_id(root_message_id: &str) -> String {
    use sha2::Digest;
    let h = sha2::Sha256::digest(format!("helpdesk:{}", root_message_id.trim()).as_bytes());
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    uuid::Builder::from_sha1_bytes(b).into_uuid().to_string()
}

/// The sender of a mail as a request keeps it (`from_key`).
pub fn sender_key(address: &str) -> String {
    use sha2::Digest;
    let a = address.trim().to_lowercase();
    if a.is_empty() {
        return String::new();
    }
    sha2::Sha256::digest(format!("helpdesk-from:{a}").as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// A subject without «R:», «I:»… and punctuation, in lower case, for `same_subject`.
fn subject_words(s: &str) -> String {
    let mut s = google::clean_subject(s);
    loop {
        let lower = s.to_lowercase();
        let Some(p) = ["aw:", "wg:", "tr:", "rif.:", "sv:"].iter().find(|p| lower.starts_with(**p)) else { break };
        s = google::clean_subject(&s[p.len()..]);
    }
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two subjects are the same request: equal, or one is the other with more words after
/// («Problema job -» and «R: Problema job - Scusami, l'allegato»). The shorter needs two words
/// and ten letters: «Errore» would join everything.
pub fn same_subject(a: &str, b: &str) -> bool {
    let (a, b) = (subject_words(a), subject_words(b));
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    if short.is_empty() {
        return false;
    }
    if short == long {
        return true;
    }
    short.len() >= 10 && short.split(' ').count() >= 2 && long.starts_with(short.as_str()) && long[short.len()..].starts_with(' ')
}

/// The request a mail belongs to: its conversation's (followed when joined to another), one
/// that took in its conversation, else (a mail that would start a request) the one it is the
/// sequel of: same Outlook conversation, or same sender and subject in the last days.
pub fn find_request(list: &[HelpRequest], m: &MailMeta) -> Option<String> {
    let follow = |mut id: String| {
        for _ in 0..5 {
            match list.iter().find(|r| r.id == id) {
                Some(r) if r.status == MERGED && !r.merged_into.is_empty() => id = r.merged_into.clone(),
                _ => break,
            }
        }
        id
    };
    let own = request_id(&m.root_id);
    if list.iter().any(|r| r.id == own) {
        return Some(follow(own));
    }
    if let Some(r) = list.iter().find(|r| r.status != MERGED && r.roots.iter().any(|x| x == &m.root_id)) {
        return Some(r.id.clone());
    }
    let recent = |r: &&HelpRequest| chrono::DateTime::parse_from_rfc3339(&r.last_at).is_ok_and(|d| chrono::Utc::now() - d.with_timezone(&chrono::Utc) < chrono::Duration::days(SEQUEL_DAYS));
    let key = sender_key(&m.address);
    let dom = domain(&m.address);
    let same_sender = |r: &HelpRequest| if r.from_key.is_empty() { !m.name.trim().is_empty() && r.from.eq_ignore_ascii_case(m.name.trim()) && r.from_domain == dom } else { r.from_key == key };
    // Only of a support request: a mail after a dismissed one, or one Claude did not take for
    // support, is classified anew (else a fixed subject would swallow every later request).
    let mut c: Vec<&HelpRequest> = list.iter().filter(|r| r.status != MERGED && r.status != DISMISSED && r.support).filter(recent).filter(|r| m.thread_key.as_ref().is_some_and(|k| r.thread_keys.contains(k)) || (same_sender(r) && same_subject(&r.subject, &m.subject))).collect();
    // The most recent one, if more than one.
    c.sort_by(|a, b| b.last_at.cmp(&a.last_at));
    c.first().map(|r| r.id.clone())
}

// ---------------------------------------------------------------- local copy

pub async fn settings(state: &AppState) -> HelpdeskSettings {
    state.store.get_setting(SETTINGS_KEY).await.ok().flatten().unwrap_or_default()
}

async fn load(state: &AppState) -> Vec<HelpRequest> {
    state.store.get_setting(CACHE_KEY).await.ok().flatten().unwrap_or_default()
}

async fn save(state: &AppState, list: &[HelpRequest]) -> Result<()> {
    state.store.set_setting(CACHE_KEY, Some(&list)).await
}

fn upsert(list: &mut Vec<HelpRequest>, r: HelpRequest) {
    match list.iter_mut().find(|x| x.id == r.id) {
        Some(x) => *x = r,
        None => list.push(r),
    }
}

// ---------------------------------------------------------------- team archive

pub struct Team {
    pub repo: Repo,
    pub key: TeamKey,
    /// The name written as «presa da».
    pub me: String,
}

/// The archive, when the team is configured, joined and reachable.
async fn team(state: &AppState) -> Option<Team> {
    match crate::team::open(state).await {
        Ok((repo, key, s)) => Some(Team { repo, key, me: s.display_name }),
        Err(e) => {
            log::debug!("helpdesk senza archivio del team: {e:#}");
            None
        }
    }
}

/// The name written as «presa da»: the one in the team, else the user of this Mac.
pub async fn me(state: &AppState) -> String {
    crate::team::settings(state)
        .await
        .ok()
        .flatten()
        .map(|s| s.display_name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| std::env::var("USER").unwrap_or_default())
}

fn aad(id: &str) -> Vec<u8> {
    format!("req:{id}").into_bytes()
}

/// What goes to the archive: without the marks of this Mac.
pub fn shared(r: &HelpRequest) -> HelpRequest {
    HelpRequest { rev: None, dirty: false, ..r.clone() }
}

pub fn seal(key: &TeamKey, by: &str, r: &HelpRequest) -> Result<Envelope> {
    Ok(Envelope { v: FORMAT, id: r.id.clone(), updated_by: by.to_string(), updated_at: stamp(), payload: crypto::seal(key, &aad(&r.id), &serde_json::to_vec(&shared(r))?)? })
}

pub fn open(key: &TeamKey, env: &Envelope) -> Result<HelpRequest> {
    if env.v != FORMAT {
        bail!("formato {} non supportato da questa versione", env.v);
    }
    let r: HelpRequest = serde_json::from_slice(&crypto::open(key, &aad(&env.id), &env.payload)?).context("richiesta non valida")?;
    if r.id != env.id {
        bail!("richiesta con un id diverso dal file");
    }
    Ok(r)
}

fn older_than(r: &HelpRequest, days: i64) -> bool {
    chrono::DateTime::parse_from_rfc3339(&r.received).is_ok_and(|d| chrono::Utc::now() - d.with_timezone(&chrono::Utc) > chrono::Duration::days(days))
}

fn too_old(r: &HelpRequest) -> bool {
    older_than(r, KEEP_DAYS)
}

/// The archive into the local copy: newer or not changed here wins; gone from the archive
/// (expired) goes; too old moves to the history (`reqold/`), here too (`ingest`).
pub async fn pull(repo: &Repo, key: &TeamKey, list: &mut Vec<HelpRequest>) -> Result<()> {
    let Some(entries) = repo.pull_req(None).await? else { return Ok(()) };
    let mut seen = HashSet::new();
    for e in entries {
        let r = match open(key, &e.envelope) {
            Ok(r) => r,
            Err(err) => {
                log::warn!("richiesta del team {} non leggibile: {err:#}", e.envelope.id);
                continue;
            }
        };
        if too_old(&r)
            && let Err(err) = repo.archive_req(&r.id).await
        {
            log::warn!("richiesta {} non spostata nello storico del team: {err:#}", r.id);
        }
        seen.insert(r.id.clone());
        match list.iter_mut().find(|l| l.id == r.id) {
            Some(l) if l.dirty && l.updated_at > r.updated_at => l.rev = Some(e.rev),
            Some(l) => *l = HelpRequest { rev: Some(e.rev), dirty: false, ..r },
            None => list.push(HelpRequest { rev: Some(e.rev), dirty: false, ..r }),
        }
    }
    list.retain(|l| l.rev.is_none() || l.dirty || seen.contains(&l.id));
    Ok(())
}

/// What changed here goes to the archive; on a conflict the archive's wins.
pub async fn push(repo: &Repo, key: &TeamKey, me: &str, list: &mut Vec<HelpRequest>) -> Result<()> {
    let mut gone = vec![];
    for l in list.iter_mut().filter(|l| l.dirty) {
        let env = seal(key, me, l)?;
        let expect = match &l.rev {
            Some(r) => Expect::Rev(r),
            None => Expect::Absent,
        };
        match repo.write_req(&l.id, Some(&env), expect).await? {
            CasResult::Done { rev } => {
                l.rev = rev;
                l.dirty = false;
            }
            CasResult::Conflict(Some(cur)) => {
                if let Ok(r) = open(key, &cur) {
                    *l = HelpRequest { rev: None, dirty: false, ..r };
                }
            }
            CasResult::Conflict(None) => gone.push(l.id.clone()),
        }
    }
    list.retain(|l| !gone.contains(&l.id));
    Ok(())
}

// ---------------------------------------------------------------- history

async fn load_history(state: &AppState) -> Vec<HelpRequest> {
    state.store.get_setting(ARCHIVE_KEY).await.ok().flatten().unwrap_or_default()
}

/// Requests older than a month into the history of this Mac (its copy of `reqold/`).
async fn to_history(state: &AppState, old: Vec<HelpRequest>) -> Result<()> {
    let mut h = load_history(state).await;
    for r in old {
        upsert(&mut h, HelpRequest { rev: None, dirty: false, ..r });
    }
    h.retain(|r| !older_than(r, ARCHIVE_DAYS));
    state.store.set_setting(ARCHIVE_KEY, Some(&h)).await
}

/// The history (older than a month, up to a year), read from `reqold/` of the team only for the
/// files changed since the last time; the expired ones go, there and here.
pub async fn history(state: &AppState, team: Option<&Team>) -> Result<Vec<HelpRequest>> {
    let _g = HISTORY_LOCK.lock().await;
    let mut h = load_history(state).await;
    if let Some(t) = team {
        match t.repo.list_reqold().await? {
            Some(remote) => {
                let ids: HashSet<&str> = remote.iter().map(|(id, _)| id.as_str()).collect();
                let want: Vec<String> = remote.iter().filter(|(id, sha)| !h.iter().any(|r| r.id == *id && r.rev.as_deref() == Some(sha.as_str()))).map(|(id, _)| id.clone()).collect();
                for e in t.repo.pull_reqold(&want).await? {
                    match open(&t.key, &e.envelope) {
                        Ok(r) => upsert(&mut h, HelpRequest { rev: Some(e.rev), dirty: false, ..r }),
                        Err(err) => log::warn!("richiesta dello storico {} non leggibile: {err:#}", e.envelope.id),
                    }
                }
                // Gone from the team's history (expired, deleted): here too; the ones moved here
                // and not yet there (rev None) stay.
                h.retain(|r| r.rev.is_none() || ids.contains(r.id.as_str()));
            }
            None => h.retain(|r| r.rev.is_none()),
        }
        for r in h.iter().filter(|r| older_than(r, ARCHIVE_DAYS) && r.rev.is_some()) {
            if let Err(e) = t.repo.delete_reqold(&r.id).await {
                log::warn!("richiesta {} non tolta dallo storico del team: {e:#}", r.id);
            }
        }
    }
    h.retain(|r| !older_than(r, ARCHIVE_DAYS));
    state.store.set_setting(ARCHIVE_KEY, Some(&h)).await?;
    Ok(h)
}

/// Only one read of the history at a time.
static HISTORY_LOCK: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// The requests of this Mac and, with `old`, the history: newest first.
pub async fn all_requests(state: &AppState, old: bool) -> Vec<HelpRequest> {
    let mut l = load(state).await;
    if old {
        let t = team(state).await;
        let h = match history(state, t.as_ref()).await {
            Ok(h) => h,
            Err(e) => {
                log::warn!("storico delle richieste non letto dal team: {e:#}");
                load_history(state).await
            }
        };
        for r in h {
            if !l.iter().any(|x| x.id == r.id) {
                l.push(r);
            }
        }
    }
    l.sort_by(|a, b| b.received.cmp(&a.received));
    l
}

// ---------------------------------------------------------------- classification

/// Claude's answer.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Triage {
    pub assistenza: bool,
    pub server: String,
    pub alternative: Vec<String>,
    pub sicurezza: String,
    pub titolo: String,
    pub riassunto: String,
    pub urgente: bool,
}

pub fn parse_triage(answer: &str) -> Result<Triage> {
    let start = answer.find('{').ok_or_else(|| anyhow!("risposta senza JSON: {answer}"))?;
    let end = answer.rfind('}').ok_or_else(|| anyhow!("risposta senza JSON: {answer}"))?;
    serde_json::from_str(&answer[start..=end]).with_context(|| format!("risposta non valida: {answer}"))
}

fn one_line(s: &str, max: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// What Claude reads: the mail and the servers (with their customer, tags, domains, notes).
/// `solved`: the title of the solved request the mail replies to.
pub fn triage_context(m: &MailMeta, text: &str, servers: &[ServerConfig], solved: Option<&str>) -> String {
    let dom = domain(&m.address);
    let mut s = format!("Mittente: {} (dominio {dom})\nOggetto: {}\n\nTesto:\n{}\n\n", m.name, m.subject, crate::ai::cap(text, TEXT_MAX).0);
    if let Some(t) = solved {
        s.push_str(&format!(
            "Questa mail risponde a una richiesta di assistenza già risolta: «{t}». È assistenza solo se il cliente dice che il problema c'è ancora, ne segnala un altro o chiede qualcosa; ringraziamenti e conferme che è tutto a posto non lo sono. Nel riassunto scrivi in una riga cosa risponde il cliente.\n\n"
        ));
    }
    s.push_str("Server in Skipper:\n");
    for v in servers {
        s.push_str(&format!(
            "- {} | workspace: {} | tag: {} | domini: {} | {}note: {}\n",
            v.name,
            v.group,
            v.tags.join(", "),
            v.mail_domains.join(", "),
            if v.production { "produzione | " } else { "" },
            one_line(&v.notes, 200)
        ));
    }
    let known: Vec<&str> = servers.iter().filter(|v| !dom.is_empty() && v.mail_domains.iter().any(|d| d.eq_ignore_ascii_case(&dom))).map(|v| v.name.as_str()).collect();
    if !known.is_empty() {
        s.push_str(&format!("\nIl dominio {dom} è registrato per: {}.\n", known.join(", ")));
    }
    s
}

/// A new request from a mail: Claude decides whether it is a support request and for which server.
pub fn request_from(m: &MailMeta, text: &str, t: Triage, servers: &[ServerConfig], by: &str) -> HelpRequest {
    let dom = domain(&m.address);
    let by_domain: Vec<&ServerConfig> = servers.iter().filter(|v| !dom.is_empty() && v.mail_domains.iter().any(|d| d.eq_ignore_ascii_case(&dom))).collect();
    let named = servers.iter().find(|v| !t.server.trim().is_empty() && v.name.eq_ignore_ascii_case(t.server.trim()));
    // The domain narrows the choice: Claude picks among its servers (prod and test, two plants)
    // or another of the same customer; one server only and nothing better from Claude: that one.
    let server = match (by_domain.as_slice(), named) {
        ([], n) => n,
        (_, Some(n)) if by_domain.iter().any(|v| v.id == n.id || (!v.group.is_empty() && v.group == n.group)) => Some(n),
        ([one], _) => Some(*one),
        _ => None,
    };
    let sure = server.is_some_and(|v| by_domain.len() == 1 && by_domain[0].id == v.id);
    let received = m.date.map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_else(stamp);
    let masked = crate::mcp::mask::free_text(&crate::ai::cap(text, TEXT_MAX).0);
    HelpRequest {
        id: request_id(&m.root_id),
        message_id: m.message_id.clone(),
        received: received.clone(),
        from: m.name.clone(),
        from_domain: dom,
        subject: m.subject.clone(),
        title: if t.titolo.trim().is_empty() { m.subject.clone() } else { one_line(&t.titolo, 90) },
        summary: one_line(&t.riassunto, 240),
        text: masked,
        support: t.assistenza,
        server_id: server.map(|v| v.id.clone()),
        server_name: server.map(|v| v.name.clone()).unwrap_or_default(),
        confidence: if sure { "alta".into() } else { t.sicurezza.clone() },
        alternatives: t.alternative.into_iter().filter(|a| server.is_none_or(|v| !v.name.eq_ignore_ascii_case(a))).take(4).collect(),
        urgent: t.urgente,
        from_key: sender_key(&m.address),
        thread_keys: m.thread_key.iter().cloned().collect(),
        messages: 1,
        last_at: received,
        status: PENDING.into(),
        classified_by: by.to_string(),
        updated_at: stamp(),
        dirty: true,
        ..Default::default()
    }
}

// ---------------------------------------------------------------- the background look

/// Gives the new text of a mail and Claude's answer, from the servers of this Mac (`ingest`
/// takes it so that it can be tried without Gmail and Claude). The third argument: the title of
/// the solved request the mail replies to (a thank-you leaves it solved).
pub type Classifier<'a> = &'a (dyn Fn(MailMeta, Vec<ServerConfig>, Option<String>) -> futures::future::BoxFuture<'static, Result<(String, Triage)>> + Send + Sync);

/// Classifications failed per Gmail message: after 3 the message is left alone until restart.
static FAILS: LazyLock<std::sync::Mutex<std::collections::HashMap<String, u32>>> = LazyLock::new(Default::default);
const MAX_FAILS: u32 = 3;
/// New mails given to Claude in one look (the others at the next).
const PER_LOOK: usize = 10;

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut last = 0i64;
        loop {
            let now = chrono::Utc::now().timestamp();
            if now - last >= EVERY {
                last = now;
                if let Err(e) = tick(&app).await {
                    log::warn!("richieste da helpdesk: {e:#}");
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(20)) => {}
                _ = WAKE.notified() => last = 0,
            }
        }
    });
}

fn changes(before: &[HelpRequest], after: &[HelpRequest], me: &str) -> Changes {
    let mut c = Changes::default();
    for r in after.iter().filter(|r| r.support) {
        match before.iter().find(|b| b.id == r.id) {
            None if r.status == PENDING => c.new.push(r.clone()),
            // A reply of the customer on a solved one.
            Some(b) if b.status == RESOLVED && r.status == PENDING => c.new.push(r.clone()),
            Some(b) if b.status != TAKEN && r.status == TAKEN && r.taken_by != me => c.taken.push(r.clone()),
            _ => {}
        }
    }
    c
}

async fn tick(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let s = settings(&state).await;
    let group = s.address.trim().to_lowercase();
    if !s.enabled || group.is_empty() {
        return Ok(());
    }
    let Some(own) = google::connected_email().await else { return Ok(()) };
    let configured = crate::team::settings(&state).await.ok().flatten().is_some();
    let team = team(&state).await;
    // Archive out of reach (VPN off): new mails are classified here anyway and wait to be
    // written there (the archive's copy wins if a colleague was first).
    let offline = configured && team.is_none();
    let seen: HashSet<String> = state.store.get_setting::<Vec<String>>(SEEN_KEY).await.ok().flatten().unwrap_or_default().into_iter().collect();
    let failed: HashSet<String> = FAILS.lock().map(|f| f.iter().filter(|(_, n)| **n >= MAX_FAILS).map(|(k, _)| k.clone()).collect()).unwrap_or_default();
    let skip: HashSet<String> = seen.union(&failed).cloned().collect();
    // The group can be in To, Cc or only in Delivered-To of each copy.
    let query = format!("{{deliveredto:{group} list:{group} to:{group} cc:{group}}} newer_than:2d");
    let metas = google::search_messages(&query, 40, &skip, &group).await?;
    let model = s.model.clone();
    let classify = move |m: MailMeta, servers: Vec<ServerConfig>, solved: Option<String>| -> futures::future::BoxFuture<'static, Result<(String, Triage)>> {
        let model = model.clone();
        Box::pin(async move {
            let text = google::message_text(&m.id).await.unwrap_or_default();
            let answer = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::MailTriage, context: triage_context(&m, &text, &servers, solved.as_deref()), question: None, model, mask: true, truncated: false }).await?;
            Ok((text, parse_triage(&answer)?))
        })
    };
    let me = match &team {
        Some(t) => t.me.clone(),
        None => me(&state).await,
    };
    let (c, changed) = ingest(&state, team.as_ref(), offline, &me, &domain(&own), metas, &classify).await?;
    if !c.new.is_empty() {
        let (title, body) = match c.new.as_slice() {
            [r] => (
                format!("Richiesta di assistenza{}", if r.server_name.is_empty() { String::new() } else { format!(": {}", r.server_name) }),
                format!("{} — {}", r.from, r.title),
            ),
            many => (format!("{} richieste di assistenza", many.len()), many.iter().map(|r| r.title.as_str()).collect::<Vec<_>>().join(" · ")),
        };
        crate::monitor::notify(app, &title, &body);
    }
    if changed {
        let _ = app.emit(EVENT, &c);
    }
    Ok(())
}

/// One look: the archive into the local copy, the new mails (`metas`, of this Mac's Gmail) into
/// requests (classified by `classify` unless already in the archive), the customer's replies
/// counted. `offline`: a team is configured but out of reach. Returns what to tell the user and
/// whether anything changed.
pub async fn ingest(state: &AppState, team: Option<&Team>, offline: bool, me: &str, own_domain: &str, metas: Vec<MailMeta>, classify: Classifier<'_>) -> Result<(Changes, bool)> {
    // 1. The archive (and what is still to write there).
    let before = {
        let _g = LOCK.lock().await;
        let mut list = load(state).await;
        let before = list.clone();
        if let Some(t) = team {
            if let Err(e) = pull(&t.repo, &t.key, &mut list).await {
                log::warn!("richieste del team non lette: {e:#}");
            }
            if let Err(e) = push(&t.repo, &t.key, &t.me, &mut list).await {
                log::warn!("richieste non scritte nell'archivio del team: {e:#}");
            }
        }
        let (old, recent): (Vec<_>, Vec<_>) = list.into_iter().partition(too_old);
        list = recent;
        if !old.is_empty() {
            to_history(state, old).await?;
        }
        save(state, &list).await?;
        before
    };
    // 2. The mails not seen yet, oldest first (Claude without holding the lock).
    let mut seen: Vec<String> = state.store.get_setting(SEEN_KEY).await.ok().flatten().unwrap_or_default();
    let servers = state.store.list_servers().await?;
    let mut asked = 0;
    for m in metas.into_iter().rev() {
        if seen.contains(&m.id) {
            continue;
        }
        let ours = !own_domain.is_empty() && domain(&m.address) == own_domain;
        let list = load(state).await;
        // Its conversation's request, or the one it is the sequel of (not for our own mails).
        let found = find_request(&list, &m).filter(|id| !ours || *id == request_id(&m.root_id) || list.iter().any(|r| r.id == *id && r.roots.contains(&m.root_id)));
        let id = found.clone().unwrap_or_else(|| request_id(&m.root_id));
        let local = list.into_iter().find(|r| r.id == id);
        // A reply to a request already in the archive waits for it: written here only, it
        // would be lost to a colleague's newer copy.
        if offline && local.as_ref().is_some_and(|r| r.rev.is_some()) && !ours {
            continue;
        }
        if local.is_none() {
            // Our own mails and automatic ones never start a request.
            if ours || m.automatic {
                seen.push(m.id);
                continue;
            }
            // A colleague's Mac may have classified it in the meantime.
            let shared = match team {
                Some(t) => t.repo.pull_req(Some(&id)).await?.unwrap_or_default().into_iter().next().and_then(|e| open(&t.key, &e.envelope).ok().map(|r| HelpRequest { rev: Some(e.rev), dirty: false, ..r })),
                None => None,
            };
            let r = match shared {
                Some(r) => r,
                None => {
                    if asked >= PER_LOOK {
                        continue;
                    }
                    asked += 1;
                    // A mail in the Gmail conversation of an investigation of this Mac (taken «Da
                    // Gmail», without a request): the request is born tied to it.
                    let inv = investigation_of_thread(state, &m.thread_id).await;
                    let solved = inv.as_ref().filter(|i| i.status == "chiusa").map(|i| i.title.clone());
                    match classify(m.clone(), servers.clone(), solved).await {
                        Ok((text, t)) => {
                            let mut r = request_from(&m, &text, t.clone(), &servers, me);
                            if let Some(i) = &inv {
                                tie(&mut r, i, &t, me);
                            }
                            let r = create(team, r).await?;
                            if let Some(i) = inv {
                                tied(state, i, &r).await;
                            }
                            r
                        }
                        Err(e) => {
                            // Not marked as seen: tried again at the next look (3 times).
                            log::warn!("classificazione della mail «{}» non riuscita: {e:#}", m.subject);
                            if let Ok(mut f) = FAILS.lock() {
                                *f.entry(m.id.clone()).or_default() += 1;
                            }
                            continue;
                        }
                    }
                }
            };
            let _g = LOCK.lock().await;
            let mut list = load(state).await;
            if !list.iter().any(|x| x.id == r.id) {
                list.push(r);
            }
            save(state, &list).await?;
        }
        // A reply of the customer in a conversation already known (or a later mail of it).
        if !ours {
            // On a solved request: Claude reads it, and a thank-you leaves it solved (not seen
            // yet by any Mac: the first one decides). Not read: it waits again, as before.
            let mut thanks: Option<String> = None;
            if let Some(l) = local.as_ref().filter(|r| r.status == RESOLVED && r.message_id != m.message_id && !r.followups.contains(&m.message_id)) {
                if asked >= PER_LOOK {
                    continue;
                }
                asked += 1;
                match classify(m.clone(), servers.clone(), Some(l.title.clone())).await {
                    Ok((_, t)) if !t.assistenza => thanks = Some(one_line(&t.riassunto, 200)).filter(|s| !s.is_empty()).or_else(|| Some("ringrazia".into())),
                    Ok(_) => {}
                    Err(e) => log::warn!("risposta del cliente a «{}» non classificata, rimessa in attesa: {e:#}", l.title),
                }
            }
            let added = std::sync::atomic::AtomicBool::new(false);
            let at = m.date.map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_else(stamp);
            let msg = m.message_id.clone();
            let root = m.root_id.clone();
            let key = m.thread_key.clone();
            let (thanks2, added2) = (thanks.clone(), &added);
            let r = change(state, team, &id, move |r, _| {
                added2.store(false, std::sync::atomic::Ordering::SeqCst);
                // A sequel in another conversation: its replies come here too.
                if request_id(&root) != r.id && !r.roots.contains(&root) {
                    r.roots.push(root.clone());
                }
                if let Some(k) = key.as_ref().filter(|k| !r.thread_keys.contains(k)) {
                    r.thread_keys.push(k.clone());
                }
                if r.message_id == msg || r.followups.contains(&msg) {
                    return Ok(());
                }
                r.followups.push(msg.clone());
                added2.store(true, std::sync::atomic::Ordering::SeqCst);
                r.messages = 1 + r.followups.len() as u32;
                if at > r.last_at {
                    r.last_at = at.clone();
                }
                // The customer writes again on a solved one: it waits again, unless only to thank.
                if r.status == RESOLVED {
                    if let Some(t) = &thanks2 {
                        r.closing_reply = t.clone();
                    } else {
                        r.status = PENDING.into();
                        r.taken_by.clear();
                        r.taken_at.clear();
                        r.closing_reply.clear();
                    }
                }
                Ok(())
            })
            .await?;
            // In the history of its investigation too (only by the Mac that counted the reply).
            if let (Some(t), Some(inv)) = (&thanks, &r.investigation)
                && added.load(std::sync::atomic::Ordering::SeqCst)
                && r.status == RESOLVED
            {
                crate::mcp::investigate::note(state, inv, &format!("Risposta del cliente: {t}")).await;
            }
        }
        seen.push(m.id);
    }
    if seen.len() > SEEN_MAX {
        let cut = seen.len() - SEEN_MAX;
        seen.drain(..cut);
    }
    state.store.set_setting(SEEN_KEY, Some(&seen)).await?;
    let after = load(state).await;
    let mut c = changes(&before, &after, me);
    // A Mac just switched on gets the month of the archive: news only of the last day.
    c.new.retain(|r| chrono::DateTime::parse_from_rfc3339(&r.last_at).is_ok_and(|d| chrono::Utc::now() - d.with_timezone(&chrono::Utc) < chrono::Duration::days(1)));
    Ok((c, before != after))
}

/// A new request into the archive: the first Mac wins, the others take its copy.
async fn create(team: Option<&Team>, mut r: HelpRequest) -> Result<HelpRequest> {
    let Some(t) = team else { return Ok(r) };
    match t.repo.write_req(&r.id, Some(&seal(&t.key, &t.me, &r)?), Expect::Absent).await? {
        CasResult::Done { rev } => {
            r.rev = rev;
            r.dirty = false;
        }
        CasResult::Conflict(Some(cur)) => {
            let pulled = t.repo.pull_req(Some(&r.id)).await?.unwrap_or_default().into_iter().next();
            let x = open(&t.key, &cur)?;
            r = HelpRequest { rev: pulled.map(|e| e.rev), dirty: false, ..x };
        }
        CasResult::Conflict(None) => {}
    }
    Ok(r)
}

/// The investigation of this Mac whose Gmail conversation is `thread` and that has no request yet.
async fn investigation_of_thread(state: &AppState, thread: &str) -> Option<crate::mcp::investigate::Investigation> {
    if thread.is_empty() {
        return None;
    }
    crate::mcp::investigate::list(state, None).await.ok()?.into_iter().find(|i| i.gmail_thread.as_deref() == Some(thread) && i.request.is_none())
}

/// A new request tied to the investigation of its conversation: taken by whoever has it open;
/// on a closed one a thank-you stays solved, anything else waits again.
fn tie(r: &mut HelpRequest, inv: &crate::mcp::investigate::Investigation, t: &Triage, me: &str) {
    r.support = true;
    r.investigation = Some(inv.id.clone());
    r.server_id = Some(inv.server_id.clone());
    r.server_name = inv.server_name.clone();
    if inv.status == "chiusa" {
        if t.assistenza {
            r.status = PENDING.into();
        } else {
            r.status = RESOLVED.into();
            r.closing_reply = Some(one_line(&t.riassunto, 200)).filter(|s| !s.is_empty()).unwrap_or_else(|| "ringrazia".into());
        }
    } else {
        r.status = TAKEN.into();
        r.taken_by = me.to_string();
        r.taken_at = stamp();
    }
}

/// The investigation knows its request (closing it solves the request), and the history says so.
async fn tied(state: &AppState, mut inv: crate::mcp::investigate::Investigation, r: &HelpRequest) {
    if r.investigation.as_deref() != Some(inv.id.as_str()) {
        return;
    }
    inv.request = Some(r.id.clone());
    inv.team_dirty = true;
    let text = if r.closing_reply.is_empty() { format!("Collegata la richiesta di assistenza «{}»", r.title) } else { format!("Risposta del cliente: {}", r.closing_reply) };
    inv.events.push(crate::mcp::investigate::Event { at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), text });
    if let Err(e) = crate::mcp::investigate::put(state, &inv).await {
        log::warn!("indagine {} non collegata alla richiesta {}: {e:#}", inv.id, r.id);
    }
}

/// «Unisci a…» an investigation without a request (taken «Da Gmail» or written by hand): the
/// request is tied to it, and solved if the investigation is closed.
pub async fn attach(state: &AppState, team: Option<&Team>, id: &str, investigation: &str) -> Result<HelpRequest> {
    let inv = crate::mcp::investigate::get(state, investigation).await.context("indagine inesistente")?;
    if inv.request.as_deref().is_some_and(|x| x != id) {
        bail!("l'indagine «{}» ha già la sua richiesta di assistenza: unisci questa a quella", inv.title);
    }
    let (iid, sid, sname, closed) = (inv.id.clone(), inv.server_id.clone(), inv.server_name.clone(), inv.status == "chiusa");
    let r = change(state, team, id, move |r, me| {
        if r.investigation.as_deref().is_some_and(|x| x != iid) {
            bail!("questa richiesta ha già un'altra indagine");
        }
        if r.status == MERGED {
            bail!("la richiesta è già unita a un'altra");
        }
        if closed {
            r.status = RESOLVED.into();
        } else {
            take(r, me)?;
        }
        r.support = true;
        r.investigation = Some(iid.clone());
        r.server_id = Some(sid.clone());
        r.server_name = sname.clone();
        Ok(())
    })
    .await?;
    tied(state, inv, &r).await;
    crate::team::investigations::publish(state, investigation).await;
    Ok(r)
}

// ---------------------------------------------------------------- changes

/// Changes one request: in the archive (compare-and-swap on what it holds now) with a team,
/// else here. Nothing is written when `f` changes nothing.
pub async fn change(state: &AppState, team: Option<&Team>, id: &str, f: impl Fn(&mut HelpRequest, &str) -> Result<()>) -> Result<HelpRequest> {
    let _g = LOCK.lock().await;
    let mut list = load(state).await;
    if let Some(t) = team {
        for _ in 0..4 {
            let cur = t.repo.pull_req(Some(id)).await?.unwrap_or_default().into_iter().next();
            let mut r = match &cur {
                Some(e) => HelpRequest { rev: Some(e.rev.clone()), dirty: false, ..open(&t.key, &e.envelope)? },
                None => list.iter().find(|r| r.id == id).cloned().ok_or_else(|| anyhow!("richiesta inesistente"))?,
            };
            let orig = r.clone();
            f(&mut r, &t.me)?;
            if r == orig {
                upsert(&mut list, r.clone());
                save(state, &list).await?;
                return Ok(r);
            }
            r.updated_at = stamp();
            let expect = match &cur {
                Some(e) => Expect::Rev(&e.rev),
                None => Expect::Absent,
            };
            if let CasResult::Done { rev } = t.repo.write_req(id, Some(&seal(&t.key, &t.me, &r)?), expect).await? {
                r.rev = rev;
                r.dirty = false;
                upsert(&mut list, r.clone());
                save(state, &list).await?;
                return Ok(r);
            }
        }
        bail!("la richiesta cambia di continuo nell'archivio del team: riprova");
    }
    let me = me(state).await;
    let r = list.iter_mut().find(|r| r.id == id).ok_or_else(|| anyhow!("richiesta inesistente"))?;
    let orig = r.clone();
    f(r, &me)?;
    if *r != orig {
        r.updated_at = stamp();
        r.dirty = true;
    }
    let out = r.clone();
    save(state, &list).await?;
    Ok(out)
}

fn hm(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
}

pub fn take(r: &mut HelpRequest, me: &str) -> Result<()> {
    if r.status == TAKEN && r.taken_by != me {
        bail!("già presa da {} alle {}", r.taken_by, hm(&r.taken_at));
    }
    if r.status == TAKEN {
        return Ok(());
    }
    r.status = TAKEN.into();
    r.support = true;
    r.taken_by = me.to_string();
    r.taken_at = stamp();
    Ok(())
}

/// «La prendo io», «Lascia», «Non è assistenza», «È assistenza», the investigation started on it.
pub async fn apply(state: &AppState, team: Option<&Team>, id: &str, action: &str, investigation: Option<String>) -> Result<HelpRequest> {
    match action {
        "take" => change(state, team, id, take).await,
        "release" => {
            change(state, team, id, |r, me| {
                if r.status == TAKEN && r.taken_by != me {
                    bail!("è presa da {}: può lasciarla solo chi l'ha presa", r.taken_by);
                }
                if r.status == TAKEN {
                    r.status = PENDING.into();
                    r.taken_by.clear();
                    r.taken_at.clear();
                }
                Ok(())
            })
            .await
        }
        "dismiss" => {
            change(state, team, id, |r, me| {
                r.status = DISMISSED.into();
                r.dismissed_by = me.to_string();
                Ok(())
            })
            .await
        }
        "restore" => {
            change(state, team, id, |r, _| {
                r.status = PENDING.into();
                r.closing_reply.clear();
                r.support = true;
                r.dismissed_by.clear();
                r.taken_by.clear();
                r.taken_at.clear();
                Ok(())
            })
            .await
        }
        "link" => {
            let inv = investigation.filter(|i| !i.is_empty()).ok_or_else(|| anyhow!("manca l'indagine"))?;
            change(state, team, id, move |r, me| {
                take(r, me)?;
                r.investigation = Some(inv.clone());
                Ok(())
            })
            .await
        }
        "resolve" => {
            change(state, team, id, |r, _| {
                r.status = RESOLVED.into();
                Ok(())
            })
            .await
        }
        other => bail!("azione sconosciuta: {other}"),
    }
}

/// «Unisci a…»: request `id` is the same as `into` (a customer who wrote again with another
/// subject). `into` takes its mails and conversations; `id` becomes `unita` and leaves the lists.
/// First `into`, then `id`: both idempotent, so a failure halfway is mended by doing it again.
pub async fn merge(state: &AppState, team: Option<&Team>, id: &str, into: &str) -> Result<HelpRequest> {
    if id == into {
        bail!("una richiesta non si unisce a sé stessa");
    }
    // As they are now (in the archive with a team): nothing is written.
    let src = change(state, team, id, |_, _| Ok(())).await?;
    let dst = change(state, team, into, |_, _| Ok(())).await?;
    if dst.status == MERGED {
        bail!("«{}» è già unita a un'altra richiesta: scegli quella", dst.title);
    }
    if src.investigation.is_some() {
        bail!("«{}» ha già un'indagine: unisci l'altra a questa", src.title);
    }
    let me = match team {
        Some(t) => t.me.clone(),
        None => me(state).await,
    };
    if src.status == TAKEN && src.taken_by != me {
        bail!("«{}» è presa da {}: può unirla solo chi l'ha presa", src.title, src.taken_by);
    }
    let src2 = src.clone();
    let dst = change(state, team, into, move |r, _| {
        for m in std::iter::once(&src2.message_id).chain(&src2.followups) {
            if !m.is_empty() && *m != r.message_id && !r.followups.contains(m) {
                r.followups.push(m.clone());
            }
        }
        r.messages = 1 + r.followups.len() as u32;
        for x in src2.roots.iter().chain(std::iter::once(&src2.message_id)) {
            if !x.is_empty() && request_id(x) != r.id && !r.roots.contains(x) {
                r.roots.push(x.clone());
            }
        }
        for k in &src2.thread_keys {
            if !r.thread_keys.contains(k) {
                r.thread_keys.push(k.clone());
            }
        }
        if src2.last_at > r.last_at {
            r.last_at = src2.last_at.clone();
        }
        if !src2.support {
            return Ok(());
        }
        // The customer's sequel of a solved or dismissed one: it waits again.
        if r.status == RESOLVED || r.status == DISMISSED {
            r.status = PENDING.into();
            r.support = true;
            r.dismissed_by.clear();
        }
        Ok(())
    })
    .await?;
    let into = dst.id.clone();
    change(state, team, id, move |r, me| {
        if r.status == TAKEN && r.taken_by != me {
            bail!("«{}» è presa da {}: può unirla solo chi l'ha presa", r.title, r.taken_by);
        }
        r.status = MERGED.into();
        r.merged_into = into.clone();
        r.taken_by.clear();
        r.taken_at.clear();
        Ok(())
    })
    .await?;
    Ok(dst)
}

/// The team for a change by the user: with a team configured but out of reach it fails, since
/// taking a request must be seen by everyone.
async fn team_for_change(state: &AppState) -> Result<Option<Team>> {
    if crate::team::settings(state).await.ok().flatten().is_none() {
        return Ok(None);
    }
    team(state).await.map(Some).ok_or_else(|| anyhow!("archivio del team non raggiungibile (VPN attiva?): la richiesta è condivisa, riprova quando torna"))
}

/// When an investigation on a request is closed: the request is solved (here only, and written
/// to the archive at the next look, when the archive is out of reach).
pub async fn resolved(state: &AppState, id: &str) {
    let done = match team_for_change(state).await {
        Ok(team) => apply(state, team.as_ref(), id, "resolve", None).await.map(|_| ()),
        Err(e) => Err(e),
    };
    if let Err(e) = done {
        log::warn!("richiesta {id} segnata come risolta solo su questo Mac: {e:#}");
        let _g = LOCK.lock().await;
        let mut list = load(state).await;
        if let Some(r) = list.iter_mut().find(|r| r.id == id) {
            r.status = RESOLVED.into();
            r.updated_at = stamp();
            r.dirty = true;
            let _ = save(state, &list).await;
        }
    }
}

#[tauri::command]
pub async fn helpdesk_settings(state: tauri::State<'_, AppState>) -> CmdResult<HelpdeskSettings> {
    Ok(settings(&state).await)
}

#[tauri::command]
pub async fn helpdesk_save_settings(state: tauri::State<'_, AppState>, settings: HelpdeskSettings) -> CmdResult<()> {
    state.store.set_setting(SETTINGS_KEY, Some(&settings)).await?;
    WAKE.notify_one();
    Ok(())
}

/// The requests on this Mac (support or not), newest first.
#[tauri::command]
pub async fn helpdesk_list(state: tauri::State<'_, AppState>) -> CmdResult<Vec<HelpRequest>> {
    let mut l = load(&state).await;
    l.sort_by(|a, b| b.received.cmp(&a.received));
    Ok(l)
}

/// The requests and, with `old`, the history of the last year (from the team's archive).
#[tauri::command]
pub async fn helpdesk_history(state: tauri::State<'_, AppState>, old: bool) -> CmdResult<Vec<HelpRequest>> {
    Ok(all_requests(&state, old).await)
}

/// Looks at Gmail and the archive now.
#[tauri::command]
pub async fn helpdesk_check() -> CmdResult<()> {
    WAKE.notify_one();
    Ok(())
}

#[tauri::command]
pub async fn helpdesk_update(app: AppHandle, state: tauri::State<'_, AppState>, id: String, action: String, investigation: Option<String>, into: Option<String>) -> CmdResult<HelpRequest> {
    let team = team_for_change(&state).await?;
    let r = match (action.as_str(), into) {
        ("merge", Some(into)) => merge(&state, team.as_ref(), &id, &into).await?,
        ("merge", None) => return Err(anyhow!("manca la richiesta a cui unirla").into()),
        ("attach", _) => attach(&state, team.as_ref(), &id, investigation.as_deref().ok_or_else(|| anyhow!("manca l'indagine"))?).await?,
        _ => apply(&state, team.as_ref(), &id, &action, investigation).await?,
    };
    let _ = app.emit(EVENT, Changes::default());
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_conversation_same_id() {
        assert_eq!(request_id("<a@b>"), request_id("<a@b>"));
        assert_ne!(request_id("a@b"), request_id("c@d"));
    }

    #[test]
    fn triage_json() {
        let t = parse_triage("Ecco:\n{\"assistenza\": true, \"server\": \"Vega prod\", \"sicurezza\": \"media\", \"titolo\": \"M12\", \"riassunto\": \"x\", \"urgente\": false}").unwrap();
        assert!(t.assistenza && t.server == "Vega prod" && t.alternative.is_empty());
    }
}
