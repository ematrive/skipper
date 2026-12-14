//! «Nuova indagine»: a customer's report (the e-mail and its screenshots) turned into a brief for
//! an agent on the server. The brief and the screenshots go to a folder of the session on the
//! server (only the user can read it, removed when the session ends); the investigation stays
//! in Skipper with what happened: launches, approved changes, the outcome. On a server shared
//! with the team it goes to the team archive too (see `team::investigations`), without the
//! original text and the Gmail thread.
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};

use super::launch::sh_quote;
use super::{AgentSession, Host};
use crate::manager::AppState;

const MAX_IMAGES: usize = 12;
const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Investigation {
    pub id: String,
    pub server_id: String,
    pub server_name: String,
    /// The Laravel app it is about (folder of one of the server's apps; empty = the default one; «*» = all of them).
    #[serde(default)]
    pub app: String,
    pub created: String,
    pub title: String,
    /// The report as pasted.
    pub text: String,
    /// Personal data masked in what the agent gets.
    pub mask: bool,
    /// What the agent gets (masked, possibly corrected by the user).
    pub sent_text: String,
    /// Instructions for the agent (how to investigate).
    pub guide: String,
    /// `aperta` | `chiusa`.
    pub status: String,
    pub outcome: String,
    /// Draft reply to the customer (by the agent at the closing, or regenerated in the dialog).
    #[serde(default)]
    pub reply: String,
    /// How formal the reply is: `lei` | `tu` | `voi` (empty = not chosen: `lei`).
    #[serde(default)]
    pub tone: String,
    #[serde(default)]
    pub images: Vec<ImageInfo>,
    #[serde(default)]
    pub events: Vec<Event>,
    /// The Gmail thread it came from («Da Gmail…»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gmail_thread: Option<String>,
    /// Who opened it: the name in the team (empty without a team).
    #[serde(default)]
    pub by: String,
    /// Last change of title, report, guide, status or outcome: between two copies (here and in
    /// the team archive) the newer one wins for these; the history is merged.
    #[serde(default)]
    pub updated_at: String,
    /// Changed here and not yet in the team archive (only meaningful on a shared server).
    #[serde(default)]
    pub team_dirty: bool,
    /// Screenshots changed here and not yet in the team archive.
    #[serde(default)]
    pub images_dirty: bool,
    /// Written to the team archive at least once: if it disappears from there, a colleague deleted it.
    #[serde(default)]
    pub published: bool,
    /// Opened by a colleague: the original text is not on this Mac.
    #[serde(default)]
    pub remote: bool,
    /// The helpdesk request it started from (see `helpdesk`): solved when this is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub name: String,
    pub mime: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub at: String,
    pub text: String,
}

/// From the dialog: `images` None keeps the screenshots already saved.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvestigationInput {
    #[serde(default)]
    pub id: Option<String>,
    pub server_id: String,
    pub title: String,
    pub text: String,
    pub mask: bool,
    pub sent_text: String,
    pub guide: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub images: Option<Vec<ImageInput>>,
    /// None keeps the thread already linked.
    #[serde(default)]
    pub gmail_thread: Option<String>,
    /// The helpdesk request it starts from (None keeps the one linked).
    #[serde(default)]
    pub request: Option<String>,
    /// The Laravel app (None keeps the one chosen, "" = the default one).
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInput {
    pub name: String,
    pub mime: String,
    /// Base64 (a data URL is accepted too).
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageData {
    pub name: String,
    pub mime: String,
    pub data_url: String,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// `updated_at`: with milliseconds, so two changes in the same second are told apart.
fn stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// How to investigate a report on a SinLog (Laravel) server: the default instructions.
pub const DEFAULT_GUIDE: &str = "1. Capisci la segnalazione: cosa vede il cliente, quando (data e ora), su quale pagina, ordine o macchina. Guarda gli screenshot: messaggi d'errore, codici, ID, URL, orari.
2. Log dell'app: in storage/logs/ (laravel.log o laravel-AAAA-MM-GG.log) cerca intorno all'orario indicato e per i codici citati (grep, tail). Per i servizi: journalctl -u <servizio> --since \"…\".
3. Dati, con gli strumenti di Skipper: db_search per i codici e gli ID citati, db_schema e db_query per le tabelle coinvolte, laravel_failed_jobs e laravel_queues per job falliti o code ferme, redis_scan per lock rimasti appesi (es. *lock*), mqtt_retained e mqtt_listen per lo stato delle macchine, influx_query per i dati di produzione del periodo.
4. Codice: risali dal punto dell'errore (stack trace, route, controller, job, componente Vue) alla causa. git log per i cambiamenti recenti.
5. Prima di correggere, riassumi all'utente cosa hai trovato e cosa proponi.
6. Le correzioni si propongono: dati con propose_sql o propose_redis, codice con propose_file, sempre con il motivo. Nessun'altra modifica.
7. Alla fine chiudi l'indagine con investigation_close: in outcome causa, prove (log, query, righe), cosa è stato corretto o cosa resta da fare; in reply una bozza di risposta al cliente in italiano, semplice e senza dettagli tecnici, con la formalità indicata sotto.";

/// Saves (creates or updates) an investigation; the screenshots when given.
pub async fn save(state: &AppState, input: InvestigationInput) -> Result<Investigation> {
    let server = state.store.get_server(&input.server_id).await?;
    let mut inv = match input.id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => get(state, id).await?,
        None => {
            let by = crate::team::settings(state).await.ok().flatten().map(|t| t.display_name).unwrap_or_default();
            Investigation { id: uuid::Uuid::new_v4().to_string(), created: now(), status: "aperta".into(), by, ..Default::default() }
        }
    };
    let fields = |i: &Investigation| (i.title.clone(), i.sent_text.clone(), i.guide.clone(), i.status.clone(), i.outcome.clone(), i.mask, i.reply.clone(), i.tone.clone());
    let before = fields(&inv);
    inv.team_dirty = true;
    inv.server_id = server.id.clone();
    inv.server_name = server.name.clone();
    inv.title = input.title.trim().to_string();
    if inv.title.is_empty() {
        // From what the agent gets: masked when the text is.
        inv.title = input.sent_text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Indagine").chars().take(80).collect();
    }
    // A colleague's investigation has no original text here: what the agent got stands for it.
    inv.text = if inv.remote && input.text.trim().is_empty() { input.sent_text.clone() } else { input.text };
    inv.mask = input.mask;
    inv.sent_text = input.sent_text;
    inv.guide = input.guide;
    if let Some(s) = input.status {
        inv.status = s;
    }
    if let Some(o) = input.outcome {
        inv.outcome = o;
    }
    if let Some(r) = input.reply {
        inv.reply = r;
    }
    if let Some(t) = input.tone {
        inv.tone = tone(&t).to_string();
    }
    if let Some(t) = input.gmail_thread.filter(|t| !t.is_empty()) {
        inv.gmail_thread = Some(t);
    }
    if let Some(r) = input.request.filter(|r| !r.is_empty()) {
        inv.request = Some(r);
    }
    let app_before = inv.app.clone();
    if let Some(a) = input.app {
        let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
        inv.app = if a.trim().is_empty() {
            String::new()
        } else if super::all_apps(Some(&a)) {
            super::ALL_APPS.to_string()
        } else {
            server.resolve_app(&resources, Some(&a))?.unwrap_or_default()
        };
    }
    // Only a real change wins over a colleague's (or an agent's) newer one.
    if inv.updated_at.is_empty() || app_before != inv.app || before != fields(&inv) {
        inv.updated_at = stamp();
    }
    if let Some(images) = input.images {
        if images.len() > MAX_IMAGES {
            bail!("troppi screenshot: al massimo {MAX_IMAGES}");
        }
        let mut stored = vec![];
        for im in images {
            let b64 = im.data.split_once("base64,").map(|(_, d)| d).unwrap_or(&im.data);
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).context("immagine non valida")?;
            if bytes.len() > MAX_IMAGE_BYTES {
                bail!("{} è troppo grande (al massimo 15 MB)", im.name);
            }
            stored.push((im.name, im.mime, bytes));
        }
        inv.images = stored.iter().map(|(n, m, b)| ImageInfo { name: n.clone(), mime: m.clone(), size: b.len() }).collect();
        state.store.set_investigation_images(&inv.id, &stored).await?;
        inv.images_dirty = true;
    }
    put(state, &inv).await?;
    // Closed from the dialog: its helpdesk request is solved.
    if before.3 != "chiusa" && inv.status == "chiusa" && let Some(req) = &inv.request {
        crate::helpdesk::resolved(state, req).await;
    }
    Ok(inv)
}

pub async fn get(state: &AppState, id: &str) -> Result<Investigation> {
    Ok(serde_json::from_value(state.store.get_investigation(id).await?)?)
}

pub(crate) async fn put(state: &AppState, inv: &Investigation) -> Result<()> {
    state.store.put_investigation(&inv.id, &inv.server_id, &serde_json::to_value(inv)?).await
}

pub async fn list(state: &AppState, server_id: Option<&str>) -> Result<Vec<Investigation>> {
    Ok(state.store.list_investigations(server_id).await?.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// A colleague's screenshots come from the team archive the first time.
async fn ensure_images(state: &AppState, inv: &Investigation) {
    if let Err(e) = crate::team::investigations::fetch_images(state, inv).await {
        log::warn!("screenshot dell'indagine {} non scaricati: {e:#}", inv.id);
    }
}

pub async fn images(state: &AppState, id: &str) -> Result<Vec<ImageData>> {
    ensure_images(state, &get(state, id).await?).await;
    Ok(state
        .store
        .investigation_images(id)
        .await?
        .into_iter()
        .map(|(name, mime, b)| ImageData { data_url: format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&b)), name, mime })
        .collect())
}

/// Adds a line to an investigation's history (in the team archive at the next publication).
pub async fn note(state: &AppState, id: &str, text: &str) {
    if let Ok(mut inv) = get(state, id).await {
        inv.events.push(Event { at: now(), text: text.to_string() });
        inv.team_dirty = true;
        let _ = put(state, &inv).await;
    }
}

/// How an agent is named in the history.
pub fn agent_name(session: &AgentSession) -> String {
    if session.local {
        return "Claude Code del Mac".into();
    }
    if session.agent == super::assistant::AGENT {
        return session.agent.clone();
    }
    super::launch::AGENTS.iter().find(|(a, _)| *a == session.agent).map(|(_, n)| n.to_string()).unwrap_or_else(|| session.agent.clone())
}

/// Closes an investigation with its outcome (from an agent, or Claude Code through Skipper).
pub async fn close(state: &AppState, id: &str, outcome: &str, reply: Option<&str>, who: &str) -> Result<Investigation> {
    let mut inv = get(state, id).await?;
    let outcome = outcome.trim();
    if outcome.is_empty() {
        bail!("manca l'esito: causa, prove, cosa è stato corretto o cosa resta da fare");
    }
    let was_closed = inv.status == "chiusa";
    inv.status = "chiusa".into();
    inv.outcome = outcome.to_string();
    if let Some(r) = reply.map(str::trim).filter(|r| !r.is_empty()) {
        inv.reply = r.to_string();
    }
    inv.updated_at = stamp();
    inv.team_dirty = true;
    inv.events.push(Event { at: now(), text: if was_closed { format!("Esito aggiornato da {who}") } else { format!("Chiusa da {who}") } });
    put(state, &inv).await?;
    if !was_closed && let Some(req) = &inv.request {
        crate::helpdesk::resolved(state, req).await;
    }
    Ok(inv)
}

/// Ties a session to an investigation already in Skipper (reopened if closed).
pub async fn resume(state: &AppState, session: &AgentSession, id: &str) -> Result<Investigation> {
    let mut inv = get(state, id).await.context("indagine inesistente: cercala con investigation_list")?;
    if inv.server_id != session.server_id {
        bail!("l'indagine «{}» è di un altro server ({})", inv.title, inv.server_name);
    }
    {
        let mut cur = session.investigation.lock().unwrap();
        match cur.as_deref() {
            Some(c) if c == inv.id => {}
            Some(_) => bail!("questa sessione lavora già su un'altra indagine"),
            None => *cur = Some(inv.id.clone()),
        }
    }
    let who = agent_name(session);
    let text = if inv.status == "chiusa" {
        inv.status = "aperta".into();
        inv.updated_at = stamp();
        format!("Riaperta e ripresa da {who}")
    } else {
        format!("Ripresa da {who}")
    };
    inv.events.push(Event { at: now(), text });
    inv.team_dirty = true;
    put(state, &inv).await?;
    Ok(inv)
}

/// The session's investigation, if any, gets `text` in its history.
pub async fn note_session(state: &AppState, session: &AgentSession, text: &str) {
    let id = session.investigation.lock().unwrap().clone();
    if let Some(id) = id {
        note(state, &id, text).await;
    }
}

/// The tone of a reply: `lei` (also for anything unknown), `tu` or `voi`.
pub fn tone(t: &str) -> &'static str {
    match t.trim() {
        "tu" => "tu",
        "voi" => "voi",
        _ => "lei",
    }
}

fn tone_words(t: &str) -> &'static str {
    match tone(t) {
        "tu" => "dai del tu al cliente: «Ciao <nome>,»",
        "voi" => "dai del voi: scrivi a un ufficio o a più persone, «Buongiorno a tutti,»",
        _ => "dai del lei al cliente: «Gentile <nome>,»",
    }
}

/// A new draft reply to the customer, in the tone given, from the report and the outcome (and
/// the current draft, rewritten). Not saved: the dialog saves it with the rest.
/// `outcome`: the one in the dialog, maybe not saved yet (None: the saved one).
pub async fn draft_reply(state: &AppState, id: &str, tone_wanted: &str, outcome: Option<&str>, current: &str) -> Result<String> {
    let inv = get(state, id).await?;
    let outcome = super::mask::free_text(outcome.unwrap_or(&inv.outcome));
    if outcome.trim().is_empty() && current.trim().is_empty() {
        bail!("manca l'esito: scrivi la causa trovata e cosa è stato fatto, poi genera la bozza");
    }
    let mut context = format!("Formalità: {}\n\n## Segnalazione del cliente\n\n{}\n\n## Esito dell'indagine\n\n{}\n", tone(tone_wanted), inv.sent_text.trim(), outcome.trim());
    if !current.trim().is_empty() {
        context.push_str(&format!("\n## Bozza attuale\n\n{}\n", current.trim()));
    }
    let answer = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::CustomerReply, context, question: None, model: String::new(), mask: true, truncated: false }).await?;
    Ok(answer.trim().to_string())
}

/// File name of a screenshot on the server.
fn file_name(n: usize, im: &ImageInfo) -> String {
    let ext = match im.mime.as_str() {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "application/pdf" => "pdf",
        _ => "png",
    };
    format!("screenshot-{}.{ext}", n + 1)
}

/// The brief the agent reads first.
/// The server's other Laravel apps («nome (cartella)»), besides the one the session works on.
async fn other_apps(state: &AppState, session: &AgentSession) -> Vec<String> {
    let Ok(server) = state.store.get_server(&session.server_id).await else { return vec![] };
    let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
    let mine = session.work.as_ref().map(|w| w.configured.clone()).unwrap_or_default();
    server.laravel_apps(&resources).into_iter().filter(|a| a.path != mine).map(|a| format!("{} ({})", a.name, a.path)).collect()
}

pub fn brief(inv: &Investigation, session: &AgentSession, resources: &[String], others: &[String], shots: &[String], similar: &[String]) -> String {
    let title = if inv.mask { super::mask::free_text(&inv.title) } else { inv.title.clone() };
    let mut b = format!("# Indagine: {title}\n\n");
    b.push_str(&format!(
        "Server «{}»{}. Ora sul server: controlla con `date`. Segnalazione ricevuta il {}.\n",
        session.server_name,
        if session.production { " (PRODUZIONE)" } else { "" },
        chrono::DateTime::parse_from_rfc3339(&inv.created).map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y alle %H:%M").to_string()).unwrap_or_default()
    ));
    if let Some(w) = &session.work {
        b.push_str(&format!("Cartella dell'app: {}{}.\n", w.root, if w.project.label().is_empty() { String::new() } else { format!(" ({})", w.project.label()) }));
    }
    if !others.is_empty() && !session.others.is_empty() {
        b.push_str(&format!(
            "La segnalazione riguarda TUTTE le app Laravel del server: non sai ancora quale. Oltre a questa: {}. Guarda i log di ognuna (logs_tail, logs_search e laravel_errors accettano «app»); per proporre file di un'altra app usa percorsi assoluti nella sua cartella, una proposta per app.\n",
            others.join(", ")
        ));
    } else if !others.is_empty() {
        b.push_str(&format!("Altre app Laravel sullo stesso server: {}. Se la segnalazione riguarda una di queste, guarda lì (logs_tail, logs_search e laravel_errors accettano «app»).\n", others.join(", ")));
    }
    if !resources.is_empty() {
        b.push_str(&format!("Risorse leggibili con gli strumenti di Skipper (MCP): {}.\n", resources.join(", ")));
    }
    b.push_str("\n## Segnalazione del cliente\n\n");
    for l in inv.sent_text.lines() {
        b.push_str(&format!("> {l}\n"));
    }
    if inv.mask {
        b.push_str("\n(Email, telefoni, codici fiscali e IBAN sono mascherati con •••: non servono all'indagine.)\n");
    }
    if !shots.is_empty() {
        b.push_str(if session.local {
            "\n## Screenshot\n\nGuardali per primi: chiama `investigation_brief` con `screenshot` = il numero.\n\n"
        } else {
            "\n## Screenshot\n\nGuardali per primi, con il tuo strumento per aprire i file o le immagini:\n\n"
        });
        for s in shots {
            b.push_str(&format!("- {s}\n"));
        }
    }
    if !similar.is_empty() {
        b.push_str("\n## Casi simili già chiusi\n\nIndagini chiuse con parole in comune (anche di altri server e clienti, mascherate): leggi con `investigation_read` quelle che sembrano lo stesso problema, prima di indagare. Non citarle al cliente. Altre con `investigation_search`.\n\n");
        for s in similar {
            b.push_str(&format!("- {s}\n"));
        }
    }
    b.push_str("\n## Come procedere\n\n");
    b.push_str(if inv.guide.trim().is_empty() { DEFAULT_GUIDE } else { inv.guide.trim() });
    b.push_str(&format!("\n\nNella bozza di risposta al cliente (`reply` di investigation_close) {}.", tone_words(&inv.tone)));
    b.push_str("\n\n## Regole\n\n- È un server di produzione dei clienti: query selettive (WHERE, LIMIT, intervalli di tempo), niente comandi pesanti.\n- Non leggere file con password o token e non cercare credenziali: Skipper le ha già.\n- Nessuna modifica fuori da propose_sql, propose_redis e propose_file.\n- Le scoperte vanno nella storia con investigation_note; a indagine finita (o quando l'utente lo chiede) chiudila con investigation_close, l'esito in `outcome` e la bozza di risposta al cliente in `reply`. Casi simili già visti: investigation_list (questo server), investigation_search e investigation_read (tutti i server), helpdesk_requests (le mail dei clienti).\n");
    if session.local {
        b.push_str("- Lavori dal Mac dell'utente: sul server arrivi solo con gli strumenti di Skipper; i comandi con `shell_exec` (quelli che non sono semplici letture li approva l'utente). Niente sudo se non serve davvero.\n");
    }
    b
}

/// The tool that gives Claude Code on the Mac the brief and, one at a time, the screenshots
/// (it has no tool to read files: nothing is written on the Mac).
pub const BRIEF_TOOL: &str = "investigation_brief";

pub fn brief_definition() -> serde_json::Value {
    serde_json::json!({
        "name": BRIEF_TOOL,
        "title": "Brief dell'indagine",
        "description": "The investigation you are working on: the customer's report (personal data masked), the guide to follow and the list of screenshots. Call it first. With `screenshot` = n it returns screenshot n as an image.",
        "inputSchema": { "type": "object", "properties": { "screenshot": { "type": "integer", "minimum": 1, "description": "Number of the screenshot to look at (1 = the first)." } }, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
    })
}

/// `investigation_brief`: the text, plus the image content blocks of a screenshot.
pub async fn brief_tool(state: &AppState, session: &AgentSession, args: &serde_json::Value) -> Result<(super::tools::Output, Vec<serde_json::Value>)> {
    let id = session
        .investigation
        .lock()
        .unwrap()
        .clone()
        .context("nessuna indagine collegata a questa sessione: trovala con investigation_list e collegala con investigation_resume")?;
    let inv = get(state, &id).await?;
    ensure_images(state, &inv).await;
    let images = state.store.investigation_images(&inv.id).await?;
    if let Some(n) = args.get("screenshot").and_then(|v| v.as_u64()) {
        let Some(((_, mime, bytes), info)) = (n as usize).checked_sub(1).and_then(|i| images.get(i).zip(inv.images.get(i))) else {
            bail!("screenshot {n} inesistente: l'indagine ne ha {}", images.len());
        };
        if !mime.starts_with("image/") {
            bail!("lo screenshot {n} è un {mime}, non un'immagine: chiedi all'utente cosa contiene");
        }
        let text = format!("Screenshot {n} di {} ({}).", images.len(), file_name(n as usize - 1, info));
        let block = serde_json::json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(bytes), "mimeType": mime });
        return Ok((super::tools::Output { text, rows: None }, vec![block]));
    }
    let shots: Vec<String> = inv.images.iter().enumerate().map(|(n, im)| format!("screenshot {} ({})", n + 1, file_name(n, im))).collect();
    let resources: Vec<String> = super::tools::resources(state, session).await.unwrap_or_default().iter().map(|c| format!("«{}» ({})", c.name, c.kind.label())).collect();
    let others = other_apps(state, session).await;
    let similar = super::history::similar_lines(state, &inv).await;
    Ok((super::tools::Output { text: brief(&inv, session, &resources, &others, &shots, &similar), rows: None }, vec![]))
}

/// Uploads the brief and the screenshots of `inv` to the session's folder on the server; returns
/// the first message to give the agent.
pub async fn upload<H: Host>(host: &H, session: &Arc<AgentSession>, inv: &Investigation) -> Result<String> {
    let state = host.state();
    let u = session.run_as.as_deref();
    let home = session.ssh.exec(&super::launch::as_user("printf %s \"$HOME\"", u)).await?.stdout.trim().to_string();
    if home.is_empty() {
        bail!("cartella home sul server non trovata");
    }
    let dir = format!("{home}/{}-indagine", super::launch::base(&session.id));
    let mk = session.ssh.exec(&super::launch::as_user(&format!("umask 077 && mkdir -p {}", sh_quote(&dir)), u)).await?;
    if mk.exit_code != Some(0) {
        bail!("impossibile creare la cartella dell'indagine sul server: {}", mk.stderr.trim());
    }
    ensure_images(state, inv).await;
    let mut shots = vec![];
    for (n, ((_, _, bytes), info)) in state.store.investigation_images(&inv.id).await?.iter().zip(&inv.images).enumerate() {
        let path = format!("{dir}/{}", file_name(n, info));
        let w = session.ssh.exec_input(&super::launch::as_user(&format!("umask 077 && cat > {}", sh_quote(&path)), u), Some(bytes)).await?;
        if w.exit_code != Some(0) {
            bail!("caricamento di {} non riuscito: {}", info.name, w.stderr.trim());
        }
        shots.push(path);
    }
    let resources: Vec<String> = super::tools::resources(state, session).await.unwrap_or_default().iter().map(|c| format!("«{}» ({})", c.name, c.kind.label())).collect();
    let others = other_apps(state, session).await;
    let similar = super::history::similar_lines(state, inv).await;
    let text = brief(inv, session, &resources, &others, &shots, &similar);
    let path = format!("{dir}/BRIEF.md");
    let w = session.ssh.exec_input(&super::launch::as_user(&format!("umask 077 && cat > {}", sh_quote(&path)), u), Some(text.as_bytes())).await?;
    if w.exit_code != Some(0) {
        bail!("caricamento del brief non riuscito: {}", w.stderr.trim());
    }
    Ok(format!(
        "Leggi {path} e segui le istruzioni: è la segnalazione di un cliente da indagare{}.",
        if shots.is_empty() { String::new() } else { format!(", con {} screenshot da guardare", shots.len()) }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let im = |m: &str| ImageInfo { name: "x".into(), mime: m.into(), size: 1 };
        assert_eq!(file_name(0, &im("image/png")), "screenshot-1.png");
        assert_eq!(file_name(2, &im("image/jpeg")), "screenshot-3.jpg");
    }
}
