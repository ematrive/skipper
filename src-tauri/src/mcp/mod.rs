//! Agents on a server (OpenCode, Codex…) reading its resources through Skipper.
//!
//! Skipper serves MCP (streamable HTTP, JSON replies) on 127.0.0.1 of this Mac and opens a port
//! on the server's 127.0.0.1 that reaches it through the server's SSH session (ssh -R). Each agent
//! session has its own bearer token, bound to one server and to its resources the user offered.
//! Tools only read; credentials never leave the Mac.
//!
//! Brave mode (`local` sessions): Claude Code runs on this Mac, reaches the endpoint directly
//! and runs commands on the server with `shell_exec` (see `shell`); passwordless sudo may be
//! switched on for a limited time (see `brave`).
pub mod api;
pub mod assistant;
pub mod board_alerts;
pub mod board_run;
pub mod boards;
pub mod box_versions;
pub mod brave;
pub mod client;
pub mod dashboard;
pub mod external;
pub mod external_tools;
pub mod files;
pub mod fleet;
pub mod history;
pub mod hosttools;
pub mod investigate;
pub mod launch;
pub mod manual;
pub mod mask;
pub mod nodered;
pub mod personal_api;
pub mod plugin;
pub mod prodguard;
pub mod propose;
pub mod readonly;
pub mod serial_tools;
pub mod report;
pub mod secrets;
pub mod servers;
pub mod setup;
pub mod shell;
pub mod tools;
pub mod uiquery;

/// Who acted, in the production log: «Agente opencode», or «Assistente (chat)» for Skipper's own chat (not an agent).
pub fn log_actor(agent: &str) -> String {
    if agent == assistant::AGENT { agent.to_string() } else { format!("Agente {agent}") }
}

/// A production log entry written by an agent or by the Assistente (Timeline «Agenti», brave report).
pub fn is_ai_action(action: &str) -> bool {
    action.starts_with("Agente") || action.starts_with(assistant::AGENT)
}

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Request, Response, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};

use crate::manager::AppState;
use crate::ssh::SshSession;

/// What the MCP server needs from the app: the state, and a way to tell the UI.
pub trait Host: Send + Sync + 'static {
    fn state(&self) -> &AppState;
    fn emit(&self, _event: &AgentEvent) {}
    /// Tells the team (shared servers) that passwordless sudo is on (`Some`) or off; in the background.
    fn team_brave(&self, _server_id: &str, _grant: Option<brave::Grant>) {}
    /// Publishes an alert on the ntfy topics of the server (when this Mac publishes); in the background.
    fn alert(&self, _alert: crate::notify::Alert) {}
    /// Touch ID (or the Mac's password) from the person at the Mac; nothing to ask in tests.
    fn authenticate(&self, _reason: &str) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }
    /// The app, for Tauri events and jobs of their own (None in the tests).
    fn app_handle(&self) -> Option<tauri::AppHandle> {
        None
    }
}

impl Host for Arc<AppState> {
    fn state(&self) -> &AppState {
        self
    }
}

impl Host for tauri::AppHandle {
    fn state(&self) -> &AppState {
        tauri::Manager::state::<AppState>(self).inner()
    }
    fn app_handle(&self) -> Option<tauri::AppHandle> {
        Some(self.clone())
    }
    fn alert(&self, alert: crate::notify::Alert) {
        crate::notify::dispatch(self, vec![alert], false);
    }
    fn emit(&self, event: &AgentEvent) {
        let _ = tauri::Emitter::emit(self, "agent-event", event);
        if matches!(event, AgentEvent::Brave { .. }) {
            let app = self.clone();
            tauri::async_runtime::spawn(async move { crate::monitor::refresh_tray(&app).await });
        }
        // Claude Code hands something over: the main window comes to the front (also from the menu bar).
        if matches!(event, AgentEvent::External { .. }) {
            crate::monitor::show_main(self);
        }
    }
    fn authenticate(&self, reason: &str) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(crate::auth::confirm(reason.to_string()))
    }
    fn team_brave(&self, server_id: &str, grant: Option<brave::Grant>) {
        let (app, id) = (self.clone(), server_id.to_string());
        tauri::async_runtime::spawn(async move {
            let state = tauri::Manager::state::<AppState>(&app);
            if let Err(e) = crate::team::brave::publish(&state, &id, grant.as_ref()).await {
                log::warn!("avviso brave per il team non pubblicato: {e:#}");
            }
        });
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCall {
    /// ISO 8601 UTC.
    pub at: String,
    pub tool: String,
    pub resource: Option<String>,
    /// SQL, key, topic, Flux… (short).
    pub detail: String,
    pub rows: Option<usize>,
    pub ms: u128,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AgentEvent {
    #[serde(rename_all = "camelCase")]
    Call { session: String, call: AgentCall },
    #[serde(rename_all = "camelCase")]
    Ended { session: String, reason: String },
    /// A change waiting for the user's approval.
    #[serde(rename_all = "camelCase")]
    Proposal { proposal: propose::Proposal },
    /// Decided, expired or dropped: the dialog closes.
    #[serde(rename_all = "camelCase")]
    ProposalClosed { id: String },
    /// An approved change could not be applied (the dialog is already closed): the user is told.
    #[serde(rename_all = "camelCase")]
    ApplyFailed { session: String, agent: String, what: String, message: String },
    /// A change applied without asking (a «Node-RED di prova»): the user is told.
    #[serde(rename_all = "camelCase")]
    AppliedFree { session: String, agent: String, resource: String, what: String },
    /// The agent reached Skipper (MCP initialize): proof that its configuration works.
    #[serde(rename_all = "camelCase")]
    Connected { session: String, client: String },
    /// Brave mode of a server changed (switched on, revoked, expired).
    #[serde(rename_all = "camelCase")]
    Brave { status: brave::BraveStatus },
    /// Shell commands of a brave session run without asking for a while.
    #[serde(rename_all = "camelCase")]
    AutoApprove { session: String, minutes: u32 },
    /// The Assistente's chat acts on the interface (open a view, type a command…) or its access changed.
    #[serde(rename_all = "camelCase")]
    Assistant { chat: String, action: Value },
    /// «Accesso da Claude Code» acts on the interface (same actions as the chat's): the main window takes them.
    #[serde(rename_all = "camelCase")]
    External { action: Value },
    /// A question to the main window (what is open, a terminal's lines…): it answers with `ui_answer`.
    #[serde(rename_all = "camelCase")]
    UiQuery { id: String, kind: String, args: Value },
    /// An agent wrote in an investigation (note, closing, resumed): the lists and the dialog reload.
    #[serde(rename_all = "camelCase")]
    Investigation { id: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub server_id: String,
    pub agent: String,
    pub started: String,
    pub remote_port: u32,
    pub calls: Vec<AgentCall>,
    /// Name and version of the MCP client once it connected.
    pub client: Option<String>,
    /// The app folder (canonical) and what it is, when configured on the server.
    pub app: Option<String>,
    pub project: Option<String>,
    pub git: bool,
    /// Files written by Skipper after an approval in this session.
    pub applied: usize,
    /// Brave mode: Claude Code on this Mac, with shell commands on the server.
    pub local: bool,
    /// Shell commands approved automatically until then (ISO 8601 UTC).
    pub auto_until: Option<String>,
}

pub struct AgentSession {
    pub id: String,
    pub token: String,
    pub server_id: String,
    pub server_name: String,
    pub production: bool,
    pub agent: String,
    pub started: String,
    pub remote_port: u32,
    calls: StdMutex<Vec<AgentCall>>,
    client: StdMutex<Option<String>>,
    ssh: Arc<SshSession>,
    /// The app folder when the session started (None: not configured or unreachable).
    pub(crate) work: Option<files::Workspace>,
    /// The server's other apps, for an investigation on all of them (`app` = «*»): their files may be proposed too.
    pub(crate) others: Vec<files::Workspace>,
    pub(crate) applied: StdMutex<Vec<files::Applied>>,
    /// The investigation this session works on («Nuova indagine»).
    pub(crate) investigation: StdMutex<Option<String>>,
    /// The dedicated Unix user the agent runs as on the server (files and command go through sudo -u).
    pub(crate) run_as: Option<String>,
    /// At most a few calls at a time: each SQL call has its own connection to production.
    slots: tokio::sync::Semaphore,
    /// Brave mode: the agent runs on this Mac (no port on the server) and has `shell_exec`.
    pub local: bool,
    /// A server opened by the Assistente's chat (see `assistant`): `shell_exec` without brave mode's extras.
    pub chat: bool,
    /// Its configuration folder on this Mac (removed at the end).
    local_dir: StdMutex<Option<std::path::PathBuf>>,
    /// Shell commands run without asking until then (dangerous ones excepted).
    pub(crate) auto_until: StdMutex<Option<std::time::Instant>>,
}

impl AgentSession {
    /// The app folder a path belongs to: an absolute path inside one of the apps, otherwise
    /// (relative paths) the one the agent started in.
    pub(crate) fn workspace_for(&self, path: &str) -> Option<&files::Workspace> {
        let p = path.trim();
        if p.starts_with('/') {
            for w in self.others.iter() {
                if files::contains(w, p) {
                    return Some(w);
                }
            }
        }
        self.work.as_ref()
    }

    fn info(&self) -> AgentInfo {
        AgentInfo {
            id: self.id.clone(),
            server_id: self.server_id.clone(),
            agent: self.agent.clone(),
            started: self.started.clone(),
            remote_port: self.remote_port,
            calls: self.calls.lock().unwrap().clone(),
            client: self.client.lock().unwrap().clone(),
            app: self.work.as_ref().map(|w| w.root.clone()),
            project: self.work.as_ref().map(|w| w.project.label()).filter(|l| !l.is_empty()),
            git: self.work.as_ref().is_some_and(|w| w.git.is_some()),
            applied: self.applied.lock().unwrap().len(),
            local: self.local,
            auto_until: self.auto_until.lock().unwrap().filter(|t| *t > std::time::Instant::now()).map(|t| {
                let left = t - std::time::Instant::now();
                (chrono::Utc::now() + chrono::Duration::from_std(left).unwrap_or_default()).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            }),
        }
    }
}

/// Agent sessions, and the local MCP endpoint (started with the first session).
#[derive(Default)]
pub struct Agents {
    port: tokio::sync::Mutex<Option<u16>>,
    sessions: StdMutex<HashMap<String, Arc<AgentSession>>>,
    /// Proposals waiting for the user, with the way to answer the waiting tool call.
    pending: StdMutex<HashMap<String, (propose::Proposal, tokio::sync::oneshot::Sender<propose::Decision>)>>,
    /// Passwordless sudo switched on from this Mac, by server.
    brave: StdMutex<HashMap<String, brave::Grant>>,
    /// «Agente su tutti i server»: read-only sessions of Claude Code on this Mac.
    fleet: StdMutex<HashMap<String, Arc<fleet::FleetSession>>>,
    /// The Assistente's chats (Claude Code on this Mac, started by `ai::chat_start`).
    assistant: StdMutex<HashMap<String, Arc<assistant::AssistantSession>>>,
    /// «Usa Claude Code del Mac» on a procedure: sessions with the procedure tools only.
    procs: StdMutex<HashMap<String, Arc<crate::procedures::agent::ProcSession>>>,
    /// «Accesso da Claude Code»: the endpoint on a fixed port, when on.
    external: tokio::sync::Mutex<Option<external::External>>,
    /// Why the endpoint of «Accesso da Claude Code» did not start (port taken…).
    external_error: StdMutex<Option<String>>,
}

/// An agent ready to start: the command to type in a terminal of the server.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLaunch {
    pub id: String,
    pub command: String,
    pub remote_port: u32,
    /// To type in the agent once it is running (an investigation's brief).
    pub first_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStart {
    pub id: String,
    pub token: String,
    pub remote_port: u32,
    pub url: String,
}

impl Agents {
    pub(crate) fn add_pending(&self, p: propose::Proposal) -> tokio::sync::oneshot::Receiver<propose::Decision> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending.lock().unwrap().insert(p.id.clone(), (p, tx));
        rx
    }

    pub(crate) fn remove_pending(&self, id: &str) {
        self.pending.lock().unwrap().remove(id);
    }

    /// Proposals waiting for a decision (e.g. after reopening the window).
    pub fn pending(&self) -> Vec<propose::Proposal> {
        let mut v: Vec<propose::Proposal> = self.pending.lock().unwrap().values().map(|(p, _)| p.clone()).collect();
        v.sort_by(|a, b| a.created.cmp(&b.created));
        v
    }

    /// The user's decision on a proposal.
    pub fn decide(&self, id: &str, d: propose::Decision) -> Result<()> {
        // Edited SQL is checked here, so the user (not the agent) sees what is wrong.
        if d.approve
            && let Some(sql) = d.sql.as_deref().filter(|s| !s.trim().is_empty())
        {
            propose::checked_sql(sql)?;
        }
        let Some((_, tx)) = self.pending.lock().unwrap().remove(id) else {
            bail!("la proposta non è più in attesa (scaduta o accesso interrotto)");
        };
        tx.send(d).map_err(|_| anyhow::anyhow!("l'agente non attende più la risposta"))
    }

    fn assistant_by_token(&self, token: &str) -> Option<Arc<assistant::AssistantSession>> {
        if token.is_empty() {
            return None;
        }
        self.assistant.lock().unwrap().values().find(|s| constant_eq(&s.token, token)).cloned()
    }

    /// A chat of the Assistente: its MCP session; returns (session, url of the endpoint).
    pub async fn assistant_start<H: Host + Clone>(&self, host: H) -> Result<(Arc<assistant::AssistantSession>, String)> {
        let port = self.ensure_server(host).await?;
        let a = Arc::new(assistant::AssistantSession::new(uuid::Uuid::new_v4().to_string(), random_token()?));
        self.assistant.lock().unwrap().insert(a.id.clone(), a.clone());
        Ok((a, format!("http://127.0.0.1:{port}/mcp")))
    }

    pub fn assistant(&self, id: &str) -> Option<Arc<assistant::AssistantSession>> {
        self.assistant.lock().unwrap().get(id).cloned()
    }

    /// Ends a chat: its token stops working, the servers opened for it close, its folder goes.
    /// Returns its procedure sessions, for `procedures::agent::end_sessions` (it needs a host).
    pub fn assistant_end(&self, id: &str) -> Vec<Arc<crate::procedures::agent::ProcSession>> {
        let mut procs = vec![];
        if let Some(a) = self.assistant.lock().unwrap().remove(id) {
            procs = a.take_procedures();
            if let Some(dir) = a.local_dir.lock().unwrap().take() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        // Its proposals still waiting fail at once.
        let prefix = format!("{}{}", assistant::CHILD_PREFIX, id);
        self.pending.lock().unwrap().retain(|_, (p, _)| !(p.session == prefix || p.session.starts_with(&format!("{}{}-", assistant::CHILD_PREFIX, &id[..8.min(id.len())]))));
        procs
    }

    fn fleet_by_token(&self, token: &str) -> Option<Arc<fleet::FleetSession>> {
        if token.is_empty() {
            return None;
        }
        self.fleet.lock().unwrap().values().find(|s| constant_eq(&s.token, token)).cloned()
    }

    /// «Agente su tutti i server»: a read-only session for Claude Code on this Mac; the command for the Mac's terminal.
    pub async fn fleet_launch<H: Host + Clone>(&self, host: H) -> Result<AgentLaunch> {
        let servers = fleet::eligible(host.state()).await?;
        if servers.is_empty() {
            bail!("nessun server con l'accesso degli agenti attivo: attivalo nelle impostazioni dei server da interrogare");
        }
        let port = self.ensure_server(host.clone()).await?;
        let f = Arc::new(fleet::FleetSession::new(uuid::Uuid::new_v4().to_string(), random_token()?));
        let (dir, command) = launch::prepare_fleet(&f.id, &f.token, &format!("http://127.0.0.1:{port}/mcp"), &servers)?;
        *f.local_dir.lock().unwrap() = Some(dir);
        self.fleet.lock().unwrap().insert(f.id.clone(), f.clone());
        Ok(AgentLaunch { id: f.id.clone(), command, remote_port: 0, first_message: None })
    }

    /// Claude Code on this Mac for the procedures of a server; the command for the Mac's terminal.
    pub async fn procedure_launch<H: Host + Clone>(&self, host: H, server_id: &str, procedure: &crate::procedures::format::Procedure, request: &str, files: &[String]) -> Result<AgentLaunch> {
        let state = host.state();
        let server = state.store.get_server(server_id).await?;
        if server.ssh.is_none() {
            bail!("«{}» non ha SSH: le procedure si eseguono via SSH", server.name);
        }
        let port = self.ensure_server(host.clone()).await?;
        let s = Arc::new(crate::procedures::agent::ProcSession::new(uuid::Uuid::new_v4().to_string(), random_token()?, server.id.clone(), server.name.clone(), server.production, procedure.id.clone()));
        let (dir, command) = crate::procedures::agent::prepare(&s, &format!("http://127.0.0.1:{port}/mcp"), procedure, request, files)?;
        *s.local_dir.lock().unwrap() = Some(dir);
        self.procs.lock().unwrap().insert(s.id.clone(), s.clone());
        Ok(AgentLaunch { id: s.id.clone(), command, remote_port: 0, first_message: None })
    }

    fn proc_by_token(&self, token: &str) -> Option<Arc<crate::procedures::agent::ProcSession>> {
        if token.is_empty() {
            return None;
        }
        self.procs.lock().unwrap().values().find(|s| constant_eq(&s.token, token)).cloned()
    }

    /// Ends a procedure session: token, folder and the batches still waiting go.
    pub fn procedure_end(&self, id: &str) {
        if let Some(s) = self.procs.lock().unwrap().remove(id) {
            s.end();
        }
    }

    pub async fn fleet_list(&self) -> Vec<fleet::FleetInfo> {
        let all: Vec<Arc<fleet::FleetSession>> = self.fleet.lock().unwrap().values().cloned().collect();
        let mut v = vec![];
        for f in all {
            v.push(f.info().await);
        }
        v.sort_by(|a, b| a.started.cmp(&b.started));
        v
    }

    /// Ends a fleet session: its token stops working and its folder on this Mac goes.
    pub fn fleet_end(&self, id: &str) {
        if let Some(f) = self.fleet.lock().unwrap().remove(id)
            && let Some(dir) = f.local_dir.lock().unwrap().take()
        {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn by_token(&self, token: &str) -> Option<Arc<AgentSession>> {
        if token.is_empty() {
            return None;
        }
        self.sessions.lock().unwrap().values().find(|s| constant_eq(&s.token, token)).cloned()
    }

    pub fn list(&self, server_id: Option<&str>) -> Vec<AgentInfo> {
        let mut v: Vec<AgentInfo> = self.sessions.lock().unwrap().values().filter(|s| server_id.is_none_or(|x| s.server_id == x)).map(|s| s.info()).collect();
        v.sort_by(|a, b| a.started.cmp(&b.started));
        v
    }

    /// Starts an agent session on a server: local endpoint, port on the server (not for an
    /// agent on this Mac, `on_mac`), token.
    /// `app`: the Laravel app it works on (name or folder of one of the server's), default the first.
    pub async fn start<H: Host + Clone>(&self, host: H, server_id: &str, agent: &str, on_mac: bool, app: Option<&str>) -> Result<AgentStart> {
        let state = host.state();
        let server = state.store.get_server(server_id).await?;
        let app_dir = app_dir(state, &server, app).await?;
        if !server.agents {
            bail!("l'accesso degli agenti è spento per «{}»: attivalo nelle impostazioni del server", server.name);
        }
        // With passwordless sudo on, an agent on the server would be root, and its shell does not go through Skipper.
        if !on_mac && self.brave_active(server_id) {
            bail!("su «{}» è attivo sudo senza password (modalità brave): gli agenti sul server sarebbero root senza approvazioni. Revoca prima la modalità brave", server.name);
        }
        let local = self.ensure_server(host.clone()).await?;
        let (_, target) = state.ssh_target(server_id).await?;
        let ssh = state.ssh.get(&target).await?;
        // The rule may come from another Mac, or from before a restart of Skipper: the server decides.
        if !on_mac && brave::present(&ssh).await.unwrap_or(false) && self.brave_status(&host, server_id).await.map(|st| st.active).unwrap_or(true) {
            bail!("su «{}» c'è la regola di sudo senza password di Skipper (modalità brave, forse accesa da un collega): gli agenti sul server sarebbero root senza approvazioni. Va revocata prima", server.name);
        }
        let remote_port = if on_mac { 0 } else { ssh.forward_remote(local).await? };
        // Before the agent starts: what the app folder is, and which files git already sees changed.
        let work = match app_dir.as_deref() {
            Some(p) => match files::inspect(&ssh, p).await {
                Ok(w) => Some(w),
                Err(e) => {
                    log::warn!("agent: app folder {p}: {e:#}");
                    None
                }
            },
            None => None,
        };
        // «Tutte le app»: the others too, so that their files may be proposed.
        let mut others = vec![];
        if all_apps(app) {
            let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
            for a in server.laravel_apps(&resources).into_iter().filter(|a| Some(&a.path) != app_dir.as_ref()) {
                match files::inspect(&ssh, &a.path).await {
                    Ok(w) => others.push(w),
                    Err(e) => log::warn!("agent: app folder {}: {e:#}", a.path),
                }
            }
        }
        let session = Arc::new(AgentSession {
            id: uuid::Uuid::new_v4().to_string(),
            token: random_token()?,
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            production: server.production,
            agent: agent.to_string(),
            started: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            remote_port,
            calls: Default::default(),
            client: Default::default(),
            ssh: ssh.clone(),
            work,
            others,
            applied: Default::default(),
            investigation: Default::default(),
            run_as: server.agent_user.clone().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
            slots: tokio::sync::Semaphore::new(3),
            local: on_mac,
            chat: false,
            local_dir: Default::default(),
            auto_until: Default::default(),
        });
        self.sessions.lock().unwrap().insert(session.id.clone(), session.clone());
        if on_mac {
            let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("{agent} sul Mac collegato al server (comandi tramite Skipper)"), None).await;
        } else if server.production {
            let _ = state.store.add_prod_log(&server.id, &server.name, "Agente", &format!("accesso in sola lettura per {agent} (porta {remote_port} sul server)"), None).await;
        }
        // The SSH session may drop (network, sleep): the port goes with it, so the session ends.
        let (id, h) = (session.id.clone(), host.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let st = h.state();
                let Some(s) = st.agents.sessions.lock().unwrap().get(&id).cloned() else { return };
                if s.ssh.is_closed() {
                    st.agents.end(&h, &id, "connessione SSH chiusa").await;
                    return;
                }
            }
        });
        let port = if on_mac { local as u32 } else { remote_port };
        Ok(AgentStart { id: session.id.clone(), token: session.token.clone(), remote_port, url: format!("http://127.0.0.1:{port}/mcp") })
    }

    /// Brave mode: a session for Claude Code on this Mac; returns the command for the Mac's terminal.
    pub async fn launch_local<H: Host + Clone>(&self, host: H, server_id: &str, app: Option<&str>) -> Result<AgentLaunch> {
        let start = self.start(host.clone(), server_id, "claude", true, app).await?;
        let session = self.session(&start.id)?;
        let server = host.state().store.get_server(server_id).await?;
        match launch::prepare_local(&session.id, &session.token, &start.url, &server.name, self.brave_active(server_id)) {
            Ok((dir, command)) => {
                *session.local_dir.lock().unwrap() = Some(dir);
                Ok(AgentLaunch { id: start.id, command, remote_port: 0, first_message: None })
            }
            Err(e) => {
                self.end(&host, &start.id, "avvio non riuscito").await;
                Err(e)
            }
        }
    }

    /// Whether passwordless sudo switched on from this Mac is still running on the server.
    pub fn brave_active(&self, server_id: &str) -> bool {
        self.brave_until(server_id).is_some()
    }

    /// When the passwordless sudo of this server ends, while it is on.
    pub fn brave_until(&self, server_id: &str) -> Option<chrono::DateTime<chrono::Utc>> {
        self.brave.lock().unwrap().get(server_id).map(|g| g.until).filter(|u| *u > chrono::Utc::now())
    }

    /// The grants switched on from this Mac and still running.
    pub fn brave_list(&self) -> Vec<brave::BraveStatus> {
        let mut g = self.brave.lock().unwrap();
        g.retain(|_, x| x.until > chrono::Utc::now());
        g.iter().map(|(id, x)| x.status(id)).collect()
    }

    /// Brave mode as the server says it is now (an expired rule left behind is removed).
    pub async fn brave_status<H: Host + Clone>(&self, host: &H, server_id: &str) -> Result<brave::BraveStatus> {
        let state = host.state();
        let (_, target) = state.ssh_target(server_id).await?;
        let ssh = state.ssh.get(&target).await?;
        let mut st = brave::status(&ssh, server_id).await?;
        let known = self.brave.lock().unwrap().get(server_id).cloned();
        if !st.active && known.is_some() {
            self.brave.lock().unwrap().remove(server_id);
            host.emit(&AgentEvent::Brave { status: st.clone() });
        }
        // A live rule this Skipper did not switch on (restart, a colleague): taken over, so the
        // red bar, the revocations and the refusal of agents on the server apply to it too.
        if st.active && known.is_none()
            && let Some(until) = st.until.as_deref().and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok()).map(|d| d.with_timezone(&chrono::Utc))
        {
            let server = state.store.get_server(server_id).await?;
            let since = st.since.as_deref().and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok()).map(|d| d.with_timezone(&chrono::Utc)).unwrap_or_else(chrono::Utc::now);
            let grant = brave::Grant { server_name: server.name.clone(), since, until, reason: st.reason.clone().unwrap_or_default(), by: st.by.clone().unwrap_or_default(), timer: "?".into(), scope: st.scope, commands: st.paths.clone(), own: false };
            st.server_name = Some(server.name.clone());
            self.brave.lock().unwrap().insert(server_id.to_string(), grant);
            self.watch_expiry(host, server_id, until);
            host.emit(&AgentEvent::Brave { status: st.clone() });
        }
        if st.note.is_some() {
            let server = state.store.get_server(server_id).await?;
            let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", st.note.as_deref().unwrap_or(""), None).await;
        }
        Ok(st)
    }

    /// Switches passwordless sudo on: agents on the server are ended first.
    /// `password`: typed now; None = the one remembered for the server (Touch ID always asked then).
    pub async fn brave_enable<H: Host + Clone>(&self, host: H, server_id: &str, password: Option<&str>, minutes: u32, reason: &str, scope: brave::Scope) -> Result<brave::BraveStatus> {
        let state = host.state();
        let server = state.store.get_server(server_id).await?;
        if !server.brave {
            bail!("la modalità brave è spenta per «{}»: attivala nelle impostazioni del server", server.name);
        }
        let ssh_cfg = server.ssh.as_ref().context("il server non ha SSH")?;
        let stored = match password {
            Some(_) => None,
            None => Some(crate::secrets::get(server_id, crate::sinlog::units::SUDO_SECRET).await?.context("serve la password sudo (nessuna salvata per questo server)")?),
        };
        let password = password.map(str::to_string).or(stored.clone()).unwrap_or_default();
        // Touch ID first: cancelling it must leave everything as it was. Always with a remembered password.
        let settings = brave::BraveSettings::load(&state.store).await;
        if (settings.touch_id || stored.is_some())
            && let Err(e) = host.authenticate(&format!("attivare sudo senza password su «{}»", server.name)).await
        {
            let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("attivazione di sudo senza password per {minutes} min: {reason}"), Some(&format!("{e:#}"))).await;
            return Err(e);
        }
        let ids: Vec<String> = self.sessions.lock().unwrap().values().filter(|s| s.server_id == server_id && !s.local).map(|s| s.id.clone()).collect();
        for id in ids {
            self.end(&host, &id, "modalità brave attivata").await;
        }
        // An «approve automatically» window opened without sudo must not carry over to root.
        for s in self.sessions.lock().unwrap().values().filter(|s| s.server_id == server_id && s.local) {
            *s.auto_until.lock().unwrap() = None;
        }
        let (_, target) = state.ssh_target(server_id).await?;
        let ssh = state.ssh.get(&target).await?;
        let r = brave::enable(&ssh, &ssh_cfg.user, &password, minutes.min(settings.max_total_minutes), reason, scope, &settings.services).await;
        let (mut grant, note) = match r {
            Ok(x) => x,
            Err(e) => {
                if stored.is_some() && format!("{e:#}").contains("password sudo errata") {
                    let _ = crate::secrets::delete(server_id, crate::sinlog::units::SUDO_SECRET).await;
                }
                let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("attivazione di sudo senza password per {} min: {reason}", minutes), Some(&format!("{e:#}"))).await;
                return Err(e);
            }
        };
        grant.server_name = server.name.clone();
        let mut st = grant.status(server_id);
        st.note = note;
        let until = grant.until;
        let _ = state
            .store
            .add_prod_log(&server.id, &server.name, "Brave", &format!("sudo senza password ATTIVATO per {}{} fino alle {} (timer: {})\nMotivo: {}{}", ssh_cfg.user, scope_label(&grant), until.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), grant.timer, grant.reason, st.note.as_deref().map(|n| format!("\nNota: {n}")).unwrap_or_default()), None)
            .await;
        host.team_brave(server_id, Some(grant.clone()));
        host.alert(crate::notify::Alert::new(
            crate::notify::AlertKind::Brave,
            Some(server.id.clone()),
            format!("🔥 {}: sudo senza password attivo", server.name),
            format!("Fino alle {}{}. Motivo: {}", until.with_timezone(&chrono::Local).format("%H:%M"), scope_label(&grant), grant.reason),
        ));
        self.brave.lock().unwrap().insert(server_id.to_string(), grant);
        host.emit(&AgentEvent::Brave { status: st.clone() });
        self.watch_expiry(&host, server_id, until);
        Ok(st)
    }

    /// Moves the expiry of a running grant of this Mac (within the total of the settings).
    pub async fn brave_extend<H: Host + Clone>(&self, host: H, server_id: &str, minutes: u32, password: Option<&str>) -> Result<brave::BraveStatus> {
        let state = host.state();
        let server = state.store.get_server(server_id).await?;
        let ssh_cfg = server.ssh.as_ref().context("il server non ha SSH")?;
        let grant = self.brave.lock().unwrap().get(server_id).filter(|g| g.until > chrono::Utc::now()).cloned().context("sudo senza password non è attivo su questo server")?;
        // Only «solo servizi» needs the password to extend: then the remembered one, after Touch ID.
        let stored = match password {
            None if grant.scope == brave::Scope::Services => crate::secrets::get(server_id, crate::sinlog::units::SUDO_SECRET).await.ok().flatten(),
            _ => None,
        };
        let password = password.map(str::to_string).or(stored.clone());
        let password = password.as_deref();
        let settings = brave::BraveSettings::load(&state.store).await;
        if (settings.touch_id || stored.is_some())
            && let Err(e) = host.authenticate(&format!("prolungare sudo senza password su «{}»", server.name)).await
        {
            let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("prolunga di sudo senza password di {minutes} min"), Some(&format!("{e:#}"))).await;
            return Err(e);
        }
        let (_, target) = state.ssh_target(server_id).await?;
        let ssh = state.ssh.get(&target).await?;
        let r = brave::extend(&ssh, &ssh_cfg.user, &grant, minutes, settings.max_total_minutes, password).await;
        let (mut g, note) = match r {
            Ok(x) => x,
            Err(e) => {
                let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("prolunga di sudo senza password di {minutes} min"), Some(&format!("{e:#}"))).await;
                return Err(e);
            }
        };
        g.server_name = server.name.clone();
        let mut st = g.status(server_id);
        st.note = note;
        let until = g.until;
        let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("sudo senza password PROLUNGATO fino alle {} (timer: {})", until.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), g.timer), None).await;
        if g.own {
            host.team_brave(server_id, Some(g.clone()));
        }
        host.alert(crate::notify::Alert::new(
            crate::notify::AlertKind::Brave,
            Some(server.id.clone()),
            format!("🔥 {}: sudo senza password prolungato", server.name),
            format!("Ora fino alle {}.", until.with_timezone(&chrono::Local).format("%H:%M")),
        ));
        self.brave.lock().unwrap().insert(server_id.to_string(), g);
        host.emit(&AgentEvent::Brave { status: st.clone() });
        self.watch_expiry(&host, server_id, until);
        Ok(st)
    }

    /// The grant of this Mac on a server, while it runs.
    pub fn brave_grant(&self, server_id: &str) -> Option<brave::Grant> {
        self.brave.lock().unwrap().get(server_id).filter(|g| g.until > chrono::Utc::now()).cloned()
    }

    /// At the expiry the server removes the rule by itself: the grant goes and the UI is told.
    fn watch_expiry<H: Host + Clone>(&self, host: &H, server_id: &str, until: chrono::DateTime<chrono::Utc>) {
        let (h, sid) = (host.clone(), server_id.to_string());
        tokio::spawn(async move {
            let wait = (until - chrono::Utc::now()).to_std().unwrap_or_default();
            tokio::time::sleep(wait + Duration::from_secs(2)).await;
            let st = h.state();
            let (expired, own) = {
                let mut g = st.agents.brave.lock().unwrap();
                let own = g.get(&sid).is_some_and(|x| x.own);
                let same = g.get(&sid).is_some_and(|x| x.until == until);
                if same {
                    g.remove(&sid);
                }
                (same, own)
            };
            if expired {
                if let Ok(server) = st.store.get_server(&sid).await {
                    let _ = st.store.add_prod_log(&server.id, &server.name, "Brave", "sudo senza password scaduto", None).await;
                    if own {
                        h.alert(crate::notify::Alert::new(crate::notify::AlertKind::BraveOff, Some(server.id.clone()), format!("{}: sudo senza password scaduto", server.name), "La regola è stata tolta alla scadenza."));
                    }
                }
                if own {
                    h.team_brave(&sid, None);
                }
                h.emit(&AgentEvent::Brave { status: brave::BraveStatus { server_id: sid.clone(), ..Default::default() } });
            }
        });
    }

    /// Revokes passwordless sudo now.
    pub async fn brave_disable<H: Host>(&self, host: &H, server_id: &str, why: &str) -> Result<brave::BraveStatus> {
        let state = host.state();
        let server = state.store.get_server(server_id).await?;
        let (_, target) = state.ssh_target(server_id).await?;
        let ssh = state.ssh.get(&target).await?;
        let r = brave::disable(&ssh).await;
        let _ = state.store.add_prod_log(&server.id, &server.name, "Brave", &format!("sudo senza password revocato ({why}){}", if matches!(r, Ok(false)) { ": era già scaduto" } else { "" }), r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
        r?;
        host.alert(crate::notify::Alert::new(crate::notify::AlertKind::BraveOff, Some(server.id.clone()), format!("{}: sudo senza password revocato", server.name), why.to_string()));
        host.team_brave(server_id, None);
        self.brave.lock().unwrap().remove(server_id);
        let st = brave::BraveStatus { server_id: server_id.to_string(), ..Default::default() };
        host.emit(&AgentEvent::Brave { status: st.clone() });
        Ok(st)
    }

    /// At quit: every grant of this Mac is revoked (the timers on the servers stay as a fallback).
    /// The grants switched on from this Mac (not those taken over: a colleague may be at work).
    pub async fn brave_revoke_all<H: Host>(&self, host: &H, why: &str) {
        let ids: Vec<String> = self.brave.lock().unwrap().iter().filter(|(_, g)| g.own).map(|(id, _)| id.clone()).collect();
        for id in ids {
            let _ = tokio::time::timeout(Duration::from_secs(5), self.brave_disable(host, &id, why)).await;
        }
    }

    /// Starts a session and prepares the agent's launch on the server (token file, config).
    pub async fn launch<H: Host + Clone>(&self, host: H, server_id: &str, agent: &str, app: Option<&str>) -> Result<AgentLaunch> {
        if !launch::AGENTS.iter().any(|(a, _)| *a == agent) {
            bail!("agente sconosciuto: {agent}");
        }
        let start = self.start(host.clone(), server_id, agent, false, app).await?;
        let session = self.sessions.lock().unwrap().get(&start.id).cloned();
        let Some(session) = session else { bail!("sessione chiusa") };
        let server = host.state().store.get_server(server_id).await?;
        let dir = app_dir(host.state(), &server, app).await?;
        let prepared = async {
            let found = launch::detect(&session.ssh, session.run_as.as_deref()).await.unwrap_or_default();
            let version = found.iter().find(|d| d.agent == agent).and_then(|d| d.version.clone());
            let project = session.work.as_ref().map(|w| w.project.clone()).unwrap_or_default();
            launch::prepare(&session.ssh, &session.id, &session.token, session.remote_port, agent, version.as_deref(), dir.as_deref(), &project, session.run_as.as_deref()).await
        }
        .await;
        match prepared {
            Ok(command) => Ok(AgentLaunch { id: start.id, command, remote_port: start.remote_port, first_message: None }),
            Err(e) => {
                self.end(&host, &start.id, "avvio non riuscito").await;
                Err(e)
            }
        }
    }

    /// Starts an agent on an investigation: the session, then the brief and the screenshots on
    /// the server; the first message tells the agent to read them.
    pub async fn launch_investigation<H: Host + Clone>(&self, host: H, id: &str, agent: &str) -> Result<AgentLaunch> {
        let state = host.state();
        let inv = investigate::get(state, id).await?;
        let mut l = self.launch(host.clone(), &inv.server_id, agent, Some(&inv.app)).await?;
        let session = self.session(&l.id)?;
        *session.investigation.lock().unwrap() = Some(inv.id.clone());
        match investigate::upload(&host, &session, &inv).await {
            Ok(m) => l.first_message = Some(m),
            Err(e) => {
                self.end(&host, &l.id, "indagine non caricata").await;
                return Err(e);
            }
        }
        let name = launch::AGENTS.iter().find(|(a, _)| *a == agent).map(|(_, n)| *n).unwrap_or(agent);
        investigate::note(state, &inv.id, &format!("{name} avviato su «{}»", inv.server_name)).await;
        if session.production {
            let _ = state.store.add_prod_log(&session.server_id, &session.server_name, &log_actor(agent), &format!("indagine «{}»: brief e {} screenshot caricati sul server", inv.title, inv.images.len()), None).await;
        }
        Ok(l)
    }

    /// An investigation with Claude Code on this Mac: the brief and the screenshots stay in
    /// Skipper and reach the agent through `investigation_brief` (nothing is written anywhere).
    pub async fn launch_investigation_local<H: Host + Clone>(&self, host: H, id: &str) -> Result<AgentLaunch> {
        let state = host.state();
        let inv = investigate::get(state, id).await?;
        let mut l = self.launch_local(host.clone(), &inv.server_id, Some(&inv.app)).await?;
        let session = self.session(&l.id)?;
        *session.investigation.lock().unwrap() = Some(inv.id.clone());
        l.first_message = Some(format!(
            "Chiama lo strumento investigation_brief di Skipper e segui le istruzioni: è la segnalazione di un cliente da indagare{}.",
            if inv.images.is_empty() { String::new() } else { format!(", con {} screenshot da guardare", inv.images.len()) }
        ));
        investigate::note(state, &inv.id, &format!("Claude Code del Mac avviato su «{}»", inv.server_name)).await;
        Ok(l)
    }

    /// Ends a session: the token stops working and the port on the server closes.
    pub async fn end<H: Host>(&self, host: &H, id: &str, reason: &str) {
        // A fleet or procedure session (its terminal tab closed): token and folder go.
        self.fleet_end(id);
        self.procedure_end(id);
        let s = self.sessions.lock().unwrap().remove(id);
        if let Some(s) = s {
            // Its proposals are dropped: the waiting calls answer «accesso interrotto».
            let dropped: Vec<String> = {
                let mut p = self.pending.lock().unwrap();
                let ids: Vec<String> = p.values().filter(|(x, _)| x.session == s.id).map(|(x, _)| x.id.clone()).collect();
                ids.iter().for_each(|i| {
                    p.remove(i);
                });
                ids
            };
            for i in dropped {
                host.emit(&AgentEvent::ProposalClosed { id: i });
            }
            if s.local {
                if let Some(dir) = s.local_dir.lock().unwrap().take() {
                    let _ = std::fs::remove_dir_all(dir);
                }
                // The last Claude Code of the server is gone: passwordless sudo goes too.
                let others = self.sessions.lock().unwrap().values().any(|x| x.server_id == s.server_id && x.local);
                if !others
                    && self.brave_grant(&s.server_id).is_some_and(|g| g.own)
                    && !s.ssh.is_closed()
                    && let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(10), self.brave_disable(host, &s.server_id, &format!("fine della sessione: {reason}"))).await
                {
                    log::warn!("brave: revoke at session end: {e:#}");
                }
            } else {
                s.ssh.cancel_forward(s.remote_port).await;
                if !s.ssh.is_closed() {
                    launch::cleanup(&s.ssh, &s.id, s.run_as.as_deref()).await;
                }
            }
            investigate::note_session(host.state(), &s, &format!("accesso dell'agente terminato ({reason})")).await;
            if s.production || s.local {
                let n = s.calls.lock().unwrap().len();
                let _ = host.state().store.add_prod_log(&s.server_id, &s.server_name, "Agente", &format!("fine accesso di {} ({reason}, {n} chiamate)", s.agent), None).await;
            }
            host.emit(&AgentEvent::Ended { session: s.id.clone(), reason: reason.to_string() });
        }
    }

    pub async fn end_server<H: Host>(&self, host: &H, server_id: &str) {
        let ids: Vec<String> = self.sessions.lock().unwrap().values().filter(|s| s.server_id == server_id).map(|s| s.id.clone()).collect();
        for id in ids {
            self.end(host, &id, "server disconnesso").await;
        }
    }

    /// Ties a running session to an investigation (its notes go there); used by «Nuova indagine» and tests.
    pub fn set_investigation(&self, session_id: &str, investigation: Option<String>) -> Result<()> {
        *self.session(session_id)?.investigation.lock().unwrap() = investigation;
        Ok(())
    }

    fn session(&self, id: &str) -> Result<Arc<AgentSession>> {
        self.sessions.lock().unwrap().get(id).cloned().context("sessione dell'agente terminata")
    }

    /// Files changed since the session started.
    pub async fn changes<H: Host>(&self, host: &H, id: &str) -> Result<Vec<files::FileChange>> {
        let s = self.session(id)?;
        let Some(ws) = &s.work else { return Ok(vec![]) };
        let fs = files::sftp(host.state(), &s.server_id).await?;
        let applied = s.applied.lock().unwrap().clone();
        // Each app with the files approved in it (those of the other apps are theirs).
        let in_other = |a: &files::Applied| s.others.iter().any(|w| files::contains(w, &a.abs));
        let mine: Vec<files::Applied> = applied.iter().filter(|a| !in_other(a)).cloned().collect();
        let mut out = files::changes(&s.ssh, &fs, ws, &mine).await?;
        for w in &s.others {
            let theirs: Vec<files::Applied> = applied.iter().filter(|a| files::contains(w, &a.abs)).cloned().collect();
            out.extend(files::changes(&s.ssh, &fs, w, &theirs).await?);
        }
        Ok(out)
    }

    /// Puts a file back as it was when the session started.
    pub async fn revert<H: Host>(&self, host: &H, id: &str, path: &str) -> Result<String> {
        let s = self.session(id)?;
        let ws = s.workspace_for(path).context("cartella dell'app non impostata nel server")?;
        let fs = files::sftp(host.state(), &s.server_id).await?;
        let applied = s.applied.lock().unwrap().clone();
        let r = files::revert(&s.ssh, &fs, ws, &applied, path).await;
        if s.production {
            let _ = host.state().store.add_prod_log(&s.server_id, &s.server_name, &log_actor(&s.agent), &format!("file annullato da Skipper: {path}"), r.as_ref().err().map(|e| format!("{e:#}")).as_deref()).await;
        }
        let msg = r?;
        s.applied.lock().unwrap().retain(|a| a.abs != path);
        Ok(msg)
    }

    /// Port of the local endpoint on this Mac, once started.
    pub async fn local_port(&self) -> Option<u16> {
        *self.port.lock().await
    }

    /// The local endpoint's port (started on first use).
    async fn ensure_server<H: Host + Clone>(&self, host: H) -> Result<u16> {
        let mut port = self.port.lock().await;
        if let Some(p) = *port {
            return Ok(p);
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.context("avvio del server MCP")?;
        let p = listener.local_addr()?.port();
        tokio::spawn(serve(listener, host, false));
        *port = Some(p);
        Ok(p)
    }
}

fn random_token() -> Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("generatore casuale: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `external`: the endpoint of «Accesso da Claude Code» (its own token, no browsers).
async fn serve<H: Host + Clone>(listener: tokio::net::TcpListener, host: H, external: bool) {
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                log::warn!("mcp accept: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let h = host.clone();
        tokio::spawn(async move {
            let svc = hyper::service::service_fn(move |req| {
                let h = h.clone();
                async move { Ok::<_, Infallible>(handle(h, req, external).await) }
            });
            if let Err(e) = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), svc).await {
                log::debug!("mcp connection: {e}");
            }
        });
    }
}

fn reply(status: StatusCode, body: Option<Value>) -> Response<Full<Bytes>> {
    let mut r = Response::builder().status(status);
    if body.is_some() {
        r = r.header("content-type", "application/json");
    }
    r.body(Full::new(Bytes::from(body.map(|b| b.to_string()).unwrap_or_default()))).unwrap()
}

pub(crate) const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

async fn handle<H: Host + Clone>(host: H, req: Request<hyper::body::Incoming>, external: bool) -> Response<Full<Bytes>> {
    let path = req.uri().path().trim_end_matches('/').to_string();
    if external && path == "/hook" {
        return hook(&host, req).await;
    }
    if path != "/mcp" {
        return reply(StatusCode::NOT_FOUND, None);
    }
    let token = req.headers().get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer "))).unwrap_or("").trim().to_string();
    if external {
        let header = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok());
        if !external::local_request(header("origin"), header("host")) {
            return reply(StatusCode::FORBIDDEN, Some(json!({"error": "richiesta non ammessa: solo Claude Code su questo Mac"})));
        }
        return match host.state().agents.external_by_token(&token).await {
            Some(f) => serve_fleet(&host, &f, req).await,
            None => reply(StatusCode::UNAUTHORIZED, Some(json!({"error": "token non valido: registra di nuovo Skipper in Claude Code (Impostazioni → Accesso da Claude Code)"}))),
        };
    }
    let Some(session) = host.state().agents.by_token(&token) else {
        if let Some(f) = host.state().agents.fleet_by_token(&token) {
            return serve_fleet(&host, &f, req).await;
        }
        if let Some(a) = host.state().agents.assistant_by_token(&token) {
            return serve_assistant(&host, &a, req).await;
        }
        if let Some(p) = host.state().agents.proc_by_token(&token) {
            return serve_procedures(&host, &p, req).await;
        }
        return reply(StatusCode::UNAUTHORIZED, Some(json!({"error": "token non valido o accesso interrotto da Skipper"})));
    };
    match *req.method() {
        hyper::Method::POST => {}
        // No server-initiated stream: every reply comes with its request.
        hyper::Method::GET => return reply(StatusCode::METHOD_NOT_ALLOWED, None),
        hyper::Method::DELETE => return reply(StatusCode::OK, None),
        _ => return reply(StatusCode::METHOD_NOT_ALLOWED, None),
    }
    let body = match req.into_body().collect().await {
        Ok(b) => b.to_bytes(),
        Err(_) => return reply(StatusCode::BAD_REQUEST, None),
    };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON non valido"}})));
    };
    let out = match msg {
        Value::Array(items) => {
            let mut res = vec![];
            for m in items {
                if let Some(r) = rpc(&host, &session, m).await {
                    res.push(r);
                }
            }
            if res.is_empty() {
                None
            } else {
                Some(Value::Array(res))
            }
        }
        m => rpc(&host, &session, m).await,
    };
    match out {
        Some(v) => reply(StatusCode::OK, Some(v)),
        // Notifications and responses: accepted, nothing to say.
        None => reply(StatusCode::ACCEPTED, None),
    }
}

/// An event of the Claude Code hooks of the plugin (see `crate::claude_sessions`): same checks
/// and token as the MCP endpoint of «Accesso da Claude Code»; the answer is the hook's output.
async fn hook<H: Host + Clone>(host: &H, req: Request<hyper::body::Incoming>) -> Response<Full<Bytes>> {
    if req.method() != hyper::Method::POST {
        return reply(StatusCode::METHOD_NOT_ALLOWED, None);
    }
    let header = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
    if !external::local_request(header("origin").as_deref(), header("host").as_deref()) {
        return reply(StatusCode::FORBIDDEN, None);
    }
    let token = header("authorization").as_deref().and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer "))).unwrap_or("").trim().to_string();
    if host.state().agents.external_by_token(&token).await.is_none() {
        log::debug!("hook di Claude Code senza token valido");
        return reply(StatusCode::UNAUTHORIZED, None);
    }
    let pid = header("x-skipper-pid").and_then(|p| p.trim().parse::<u32>().ok());
    let tmux = header("x-skipper-tmux");
    let nonce = header("x-skipper-nonce").filter(|n| (16..=128).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric()));
    let Ok(body) = req.into_body().collect().await.map(|b| b.to_bytes()) else { return reply(StatusCode::BAD_REQUEST, None) };
    let Ok(ev) = serde_json::from_slice::<Value>(&body) else { return reply(StatusCode::BAD_REQUEST, None) };
    // The list the hook uses when Skipper does not answer follows the servers.
    if ev.get("hook_event_name").and_then(Value::as_str) == Some("PreToolUse")
        && let Some(dir) = host.app_handle().and_then(|h| tauri::Manager::path(&h).app_data_dir().ok())
        && let Err(e) = prodguard::write_hosts(&host.state().store, &plugin::dir(&dir)).await
    {
        log::debug!("elenco dei server di produzione per l'hook: {e:#}");
    }
    let out = crate::claude_sessions::hook(host, ev, pid, tmux).await.to_string();
    let mut r = Response::builder().status(StatusCode::OK).header("content-type", "application/json");
    // Signed with the key the hook has: an answer from someone else in Skipper's place is dropped.
    if let Some(n) = nonce
        && let Ok(key) = external::hook_key().await
    {
        r = r.header("x-skipper-proof", external::hook_proof(&key, &n, out.as_bytes()));
    }
    r.body(Full::new(Bytes::from(out))).unwrap()
}

/// A request of the Assistente's chat (same transport as the others).
async fn serve_assistant<H: Host + Clone>(host: &H, a: &Arc<assistant::AssistantSession>, req: hyper::Request<hyper::body::Incoming>) -> hyper::Response<http_body_util::Full<hyper::body::Bytes>> {
    match *req.method() {
        hyper::Method::POST => {}
        hyper::Method::DELETE => return reply(StatusCode::OK, None),
        _ => return reply(StatusCode::METHOD_NOT_ALLOWED, None),
    }
    let Ok(body) = req.into_body().collect().await.map(|b| b.to_bytes()) else { return reply(StatusCode::BAD_REQUEST, None) };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON non valido"}})));
    };
    let out = match msg {
        Value::Array(items) => {
            let mut res = vec![];
            for m in items {
                if let Some(r) = assistant::rpc(host, a, m).await {
                    res.push(r);
                }
            }
            (!res.is_empty()).then_some(Value::Array(res))
        }
        m => assistant::rpc(host, a, m).await,
    };
    match out {
        Some(v) => reply(StatusCode::OK, Some(v)),
        None => reply(StatusCode::ACCEPTED, None),
    }
}

/// A request of a procedure session (same transport as the others).
async fn serve_procedures<H: Host + Clone>(host: &H, p: &Arc<crate::procedures::agent::ProcSession>, req: hyper::Request<hyper::body::Incoming>) -> hyper::Response<http_body_util::Full<hyper::body::Bytes>> {
    match *req.method() {
        hyper::Method::POST => {}
        hyper::Method::DELETE => return reply(StatusCode::OK, None),
        _ => return reply(StatusCode::METHOD_NOT_ALLOWED, None),
    }
    let Ok(body) = req.into_body().collect().await.map(|b| b.to_bytes()) else { return reply(StatusCode::BAD_REQUEST, None) };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON non valido"}})));
    };
    let out = match msg {
        Value::Array(items) => {
            let mut res = vec![];
            for m in items {
                if let Some(r) = crate::procedures::agent::rpc(host, p, m).await {
                    res.push(r);
                }
            }
            (!res.is_empty()).then_some(Value::Array(res))
        }
        m => crate::procedures::agent::rpc(host, p, m).await,
    };
    match out {
        Some(v) => reply(StatusCode::OK, Some(v)),
        None => reply(StatusCode::ACCEPTED, None),
    }
}

/// A request of a fleet session (same transport as the others).
async fn serve_fleet<H: Host + Clone>(host: &H, f: &Arc<fleet::FleetSession>, req: hyper::Request<hyper::body::Incoming>) -> hyper::Response<http_body_util::Full<hyper::body::Bytes>> {
    match *req.method() {
        hyper::Method::POST => {}
        hyper::Method::DELETE => return reply(StatusCode::OK, None),
        _ => return reply(StatusCode::METHOD_NOT_ALLOWED, None),
    }
    let Ok(body) = req.into_body().collect().await.map(|b| b.to_bytes()) else { return reply(StatusCode::BAD_REQUEST, None) };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON non valido"}})));
    };
    let out = match msg {
        Value::Array(items) => {
            let mut res = vec![];
            for m in items {
                if let Some(r) = fleet::rpc(host, f, m).await {
                    res.push(r);
                }
            }
            (!res.is_empty()).then_some(Value::Array(res))
        }
        m => fleet::rpc(host, f, m).await,
    };
    match out {
        Some(v) => reply(StatusCode::OK, Some(v)),
        None => reply(StatusCode::ACCEPTED, None),
    }
}

/// One JSON-RPC message: a reply for requests, None for notifications.
async fn rpc<H: Host>(host: &H, session: &Arc<AgentSession>, m: Value) -> Option<Value> {
    let id = m.get("id").cloned();
    let method = m.get("method").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let id = id?;
    let params = m.get("params").cloned().unwrap_or(Value::Null);
    let result: std::result::Result<Value, (i64, String)> = match method.as_str() {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("");
            let version = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[0] };
            let instructions = tools::instructions(host.state(), session).await;
            let info = params.get("clientInfo");
            let client = [info.and_then(|i| i.get("name")), info.and_then(|i| i.get("version"))].iter().flatten().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" ");
            let client = if client.is_empty() { "client MCP".to_string() } else { client };
            let first = session.client.lock().unwrap().replace(client.clone()).is_none();
            if first {
                host.emit(&AgentEvent::Connected { session: session.id.clone(), client });
            }
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false }, "resources": { "listChanged": false } },
                "serverInfo": { "name": "connector", "title": "Skipper", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => {
            let mut shell = if session.local { shell::definitions(&session.server_name) } else { vec![] };
            // Always on this Mac: `investigation_resume` can tie the session to one later.
            if session.local {
                shell.push(investigate::brief_definition());
            }
            Ok(json!({ "tools": tools::definitions().into_iter().chain(hosttools::definitions()).chain(history::definitions()).chain(propose::definitions()).chain(shell).collect::<Vec<_>>() }))
        }
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let start = std::time::Instant::now();
            let mut extra: Vec<Value> = vec![];
            let out = if name == investigate::BRIEF_TOOL {
                investigate::brief_tool(host.state(), session, &args).await.map(|(o, blocks)| {
                    extra = blocks;
                    o
                })
            } else if name == shell::TOOL {
                // May wait for the user too; refused outside brave sessions.
                shell::run(host, session, &args).await
            } else if name == shell::SUMMARY {
                shell::summary(host, session, &args).await
            } else if propose::is_propose(&name) {
                // Waits for the user: it does not hold one of the reading slots.
                propose::run(host, session, &name, &args).await
            } else if history::NAMES.contains(&name.as_str()) {
                history::call(host.state(), &name, &args).await.map(|text| tools::Output { text, rows: None })
            } else if hosttools::NAMES.contains(&name.as_str()) {
                let _slot = session.slots.acquire().await;
                let out = hosttools::call(host.state(), session, &name, &args).await;
                if out.is_ok() && hosttools::SESSION_ONLY.contains(&name.as_str()) {
                    let id = session.investigation.lock().unwrap().clone().unwrap_or_default();
                    host.emit(&AgentEvent::Investigation { id });
                }
                out
            } else {
                let _slot = session.slots.acquire().await;
                tools::call(host.state(), session, &name, &args).await
            };
            let call = AgentCall {
                at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                tool: name.clone(),
                resource: args.get("resource").and_then(|v| v.as_str()).map(String::from),
                detail: tools::detail(&args),
                rows: out.as_ref().ok().and_then(|o| o.rows),
                ms: start.elapsed().as_millis(),
                error: out.as_ref().err().map(|e| format!("{e:#}")),
            };
            session.calls.lock().unwrap().push(call.clone());
            // Shell commands have their own, fuller entry (approval, exit code).
            if (session.production || session.local) && name != shell::TOOL && name != shell::SUMMARY {
                let what = format!("{}{}: {}", call.tool, call.resource.as_ref().map(|r| format!(" su «{r}»")).unwrap_or_default(), call.detail);
                let _ = host.state().store.add_prod_log(&session.server_id, &session.server_name, &log_actor(&session.agent), &what, call.error.as_deref()).await;
            }
            host.emit(&AgentEvent::Call { session: session.id.clone(), call });
            Ok(match out {
                Ok(o) => json!({ "content": std::iter::once(json!({ "type": "text", "text": o.text })).chain(extra).collect::<Vec<_>>(), "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": format!("Errore: {e:#}") }], "isError": true }),
            })
        }
        // The list of resources is also an MCP resource (some agents look there first).
        "resources/list" => Ok(json!({ "resources": [{ "uri": tools::RESOURCES_URI, "name": "resources", "title": "Risorse del server", "description": "The databases, Redis, MQTT brokers and InfluxDB of this server readable through Skipper's tools.", "mimeType": "application/json" }] })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            if uri == tools::RESOURCES_URI {
                match tools::call(host.state(), session, "resources", &json!({})).await {
                    Ok(o) => Ok(json!({ "contents": [{ "uri": uri, "mimeType": "application/json", "text": o.text }] })),
                    Err(e) => Err((-32603, format!("{e:#}"))),
                }
            } else {
                Err((-32002, format!("risorsa sconosciuta: {uri}")))
            }
        }
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => Err((-32601, format!("metodo sconosciuto: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

/// « (solo servizi: systemctl, …)» for the log.
fn scope_label(g: &brave::Grant) -> String {
    match g.scope {
        brave::Scope::All => String::new(),
        brave::Scope::Services => format!(" (solo servizi: {})", brave::command_names(&g.commands).join(", ")),
    }
}

/// The folder of the Laravel app an agent works on: the one asked for (name or path of one of the
/// server's apps), otherwise the default one; None when the server has no app.
pub(crate) async fn app_dir(state: &AppState, server: &crate::model::ServerConfig, app: Option<&str>) -> Result<Option<String>> {
    let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
    // «Tutte le app»: it starts in the default one.
    server.resolve_app(&resources, if all_apps(app) { None } else { app })
}

/// «*»: all the server's Laravel apps (an investigation on all of them).
pub fn all_apps(app: Option<&str>) -> bool {
    app.map(str::trim) == Some(ALL_APPS)
}

pub const ALL_APPS: &str = "*";
