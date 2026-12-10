//! Alerts leaving Skipper: macOS notifications and, when this Mac publishes, the ntfy topics of the
//! server; NetBird peers tell a server that is down from a network that is down.
pub mod gchat;
pub mod netbird;
pub mod ntfy;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::manager::AppState;

/// Keychain entries of the app-level tokens (not tied to a connection).
pub const SECRETS_ID: &str = "monitor";
pub const NTFY_TOKEN: &str = "ntfy";
pub const NETBIRD_TOKEN: &str = "netbird";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind {
    Bad,
    Warn,
    Recovered,
    Disk,
    /// Our side (network, NetBird): never published, ntfy would not be reachable anyway.
    Network,
    Brave,
    BraveOff,
    Maintenance,
    /// End of a runbook (published when asked from the runbook).
    Runbook,
    /// An alert of a box of a personal dashboard (`mcp::board_alerts`).
    Board,
    Test,
}

#[derive(Debug, Clone)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// Server whose ntfy topics receive the alert.
    pub server_id: Option<String>,
    pub kind: AlertKind,
    /// Priority and tags of another kind (a runbook that failed looks like a warning).
    pub style: Option<AlertKind>,
    /// The personal dashboard of the box it is about (no server: ntfy uses its own topic).
    pub board: Option<String>,
}

impl Alert {
    pub fn new(kind: AlertKind, server_id: Option<String>, title: impl Into<String>, body: impl Into<String>) -> Self {
        Alert { title: title.into(), body: body.into(), server_id, kind, style: None, board: None }
    }

    pub fn with_board(mut self, board: &str) -> Self {
        self.board = Some(board.to_string());
        self
    }

    pub fn with_style(mut self, style: AlertKind) -> Self {
        self.style = Some(style);
        self
    }
}

/// Which events this Mac publishes on ntfy.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NtfySettings {
    /// «Questo Mac pubblica su ntfy»: off by default, so colleagues watching the same servers don't send twice.
    pub enabled: bool,
    pub url: String,
    pub problems: bool,
    pub recovered: bool,
    pub disk: bool,
    pub brave: bool,
    pub maintenance: bool,
    /// The topic of the personal dashboards' alerts (empty: not on ntfy).
    pub boards_topic: String,
}

impl Default for NtfySettings {
    fn default() -> Self {
        NtfySettings { enabled: false, url: String::new(), problems: true, recovered: true, disk: true, brave: true, maintenance: false, boards_topic: String::new() }
    }
}

impl NtfySettings {
    pub fn wants(&self, kind: AlertKind) -> bool {
        match kind {
            AlertKind::Bad | AlertKind::Warn | AlertKind::Board => self.problems,
            AlertKind::Recovered => self.recovered,
            AlertKind::Disk => self.disk,
            AlertKind::Brave | AlertKind::BraveOff => self.brave,
            AlertKind::Maintenance => self.maintenance,
            AlertKind::Runbook | AlertKind::Test => true,
            AlertKind::Network => false,
        }
    }
}

/// Which events this Mac publishes in the Google Chat spaces of the workspaces.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GchatSettings {
    /// «Questo Mac pubblica su Google Chat»: off by default, like ntfy (one Mac of the team).
    pub enabled: bool,
    pub problems: bool,
    pub recovered: bool,
    pub disk: bool,
    pub brave: bool,
    pub maintenance: bool,
}

impl Default for GchatSettings {
    fn default() -> Self {
        GchatSettings { enabled: false, problems: true, recovered: true, disk: true, brave: true, maintenance: true }
    }
}

impl GchatSettings {
    pub fn wants(&self, kind: AlertKind) -> bool {
        match kind {
            AlertKind::Bad | AlertKind::Warn | AlertKind::Board => self.problems,
            AlertKind::Recovered => self.recovered,
            AlertKind::Disk => self.disk,
            AlertKind::Brave | AlertKind::BraveOff => self.brave,
            AlertKind::Maintenance => self.maintenance,
            AlertKind::Runbook | AlertKind::Test => true,
            AlertKind::Network => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NetbirdSettings {
    pub enabled: bool,
    /// Management API (cloud or self-hosted).
    pub url: String,
}

impl Default for NetbirdSettings {
    fn default() -> Self {
        NetbirdSettings { enabled: false, url: "https://api.netbird.io".into() }
    }
}

/// Shows the macOS notifications (when `system`) and publishes on ntfy in the background.
pub fn dispatch(app: &AppHandle, alerts: Vec<Alert>, system: bool) {
    if alerts.is_empty() {
        return;
    }
    if system {
        for a in &alerts {
            if a.kind != AlertKind::Test {
                crate::monitor::notify(app, &a.title, &a.body);
            }
        }
    }
    // Passwordless sudo off on a server of this Mac: the intervention goes into the calendar.
    for a in &alerts {
        if let (AlertKind::BraveOff, Some(sid)) = (a.kind, &a.server_id) {
            crate::gcal::intervention_ended(app, sid);
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = publish_all(&app, &alerts).await {
            log::warn!("ntfy: {e:#}");
        }
        if let Err(e) = publish_gchat(&app, &alerts).await {
            log::warn!("Google Chat: {e:#}");
        }
    });
}

/// Publishes the alerts on the ntfy topics of their servers (errors returned, for «Invia prova»).
pub async fn publish_all(app: &AppHandle, alerts: &[Alert]) -> anyhow::Result<usize> {
    let state = app.state::<AppState>();
    let settings = state.monitor.settings().ntfy;
    if !settings.enabled && !alerts.iter().all(|a| a.kind == AlertKind::Test) {
        return Ok(0);
    }
    let alerts: Vec<&Alert> = alerts.iter().filter(|a| settings.wants(a.kind)).collect();
    if alerts.is_empty() {
        return Ok(0);
    }
    let token = crate::secrets::get(SECRETS_ID, NTFY_TOKEN).await?;
    let servers = state.store.list_servers().await?;
    let mut sent = 0;
    let mut errors = vec![];
    for a in alerts {
        let topics: Vec<&str> = if a.board.is_some() {
            vec![settings.boards_topic.trim()]
        } else {
            let Some(server) = a.server_id.as_ref().and_then(|id| servers.iter().find(|s| &s.id == id)) else { continue };
            server.ntfy_topics.iter().map(|t| t.trim()).collect()
        };
        for topic in topics.into_iter().filter(|t| !t.is_empty()) {
            match ntfy::publish(&settings.url, token.as_deref(), topic, a).await {
                Ok(()) => sent += 1,
                Err(e) => errors.push(format!("{topic}: {e:#}")),
            }
        }
    }
    if !errors.is_empty() {
        anyhow::bail!("{}", errors.join("; "));
    }
    Ok(sent)
}

/// Publishes the alerts in the Google Chat space of their server's workspace (or the default one).
pub async fn publish_gchat(app: &AppHandle, alerts: &[Alert]) -> anyhow::Result<usize> {
    let state = app.state::<AppState>();
    let settings = state.monitor.settings().gchat;
    if !settings.enabled {
        return Ok(0);
    }
    let alerts: Vec<&Alert> = alerts.iter().filter(|a| a.kind != AlertKind::Test && settings.wants(a.kind)).collect();
    if alerts.is_empty() {
        return Ok(0);
    }
    let hooks = gchat::webhooks().await?;
    if hooks.is_empty() {
        return Ok(0);
    }
    let servers = state.store.list_servers().await?;
    let mut sent = 0;
    let mut errors = vec![];
    for a in alerts {
        let group = a.server_id.as_ref().and_then(|id| servers.iter().find(|s| &s.id == id)).map(|s| s.group.clone()).unwrap_or_default();
        let Some(url) = gchat::webhook_for(&hooks, &group) else { continue };
        match gchat::publish(url, a).await {
            Ok(()) => sent += 1,
            Err(e) => errors.push(format!("{}: {e:#}", if group.is_empty() { "predefinito" } else { group.as_str() })),
        }
    }
    if !errors.is_empty() {
        anyhow::bail!("{}", errors.join("; "));
    }
    Ok(sent)
}
