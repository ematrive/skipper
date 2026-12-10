//! Background health checks of the watched connections: notifications on confirmed changes, menu bar icon,
//! Dock badge and a local history for the dashboard charts.
//!
//! Runs in Rust (not in the webview, whose timers macOS throttles in hidden windows). A round reuses the
//! connections the user has open and opens a dedicated one otherwise, closed right after the check.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use anyhow::Result;
use futures::{FutureExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use crate::drivers;
use crate::manager::AppState;
use crate::model::{ConnectionConfig, SecretsInput};
use crate::notify::netbird::{self, LocalStatus, Peer, PeerInfo};
use crate::notify::{self, Alert, AlertKind, NetbirdSettings, NtfySettings};
use crate::sinlog::health::{self, ErrorKind, Level};
use crate::sinlog::multi::DashboardCheck;
use crate::store::HealthSample;

const SETTINGS_KEY: &str = "monitor.settings";
const STATES_KEY: &str = "monitor.states";
/// Set after the first judged round of a version that changes what is judged: the states confirmed
/// before are replaced silently. 1.9: the host moved from resources to servers (no «tornato a posto»
/// burst for resources). Docker: containers already unhealthy are not announced as new problems.
const BASELINE_KEY: &str = "monitor.baseline.docker";
const TRAY_ID: &str = "monitor";
const KEEP_DAYS: i64 = 30;
const CHECK_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MonitorSettings {
    /// Watched connection ids; `None` = production connections tagged «sinlog».
    pub ids: Option<Vec<String>>,
    /// Minutes between rounds; 0 = background checks off.
    pub interval_min: u32,
    /// Closing the window hides it and the app keeps running in the menu bar.
    pub keep_in_tray: bool,
    pub notify: bool,
    /// Muted connections: id → unix seconds until which notifications are muted.
    pub snooze: HashMap<String, i64>,
    /// Servers under maintenance: no judging, no notifications, until the given time.
    pub maintenance: HashMap<String, Maintenance>,
    pub ntfy: NtfySettings,
    pub netbird: NetbirdSettings,
    pub gchat: crate::notify::GchatSettings,
}

impl Default for MonitorSettings {
    fn default() -> Self {
        Self {
            ids: None,
            interval_min: 15,
            keep_in_tray: true,
            notify: true,
            snooze: HashMap::new(),
            maintenance: HashMap::new(),
            ntfy: NtfySettings::default(),
            netbird: NetbirdSettings::default(),
            gchat: crate::notify::GchatSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Maintenance {
    /// Unix seconds.
    pub until: i64,
    pub note: String,
    /// Start (unix seconds) of a maintenance planned in the calendar; None = already started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<i64>,
    /// Event of the maintenance calendar (created by Skipper or read from it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
}

impl Maintenance {
    pub fn active(&self, ts: i64) -> bool {
        self.from.is_none_or(|f| f <= ts) && self.until > ts
    }
}

impl MonitorSettings {
    /// Server id under maintenance at `ts`.
    pub fn in_maintenance(&self, server_id: &str, ts: i64) -> bool {
        self.maintenance.get(server_id).is_some_and(|m| m.active(ts))
    }
}

/// «🔧 Initech: in manutenzione» and the line of the production log.
pub fn maintenance_started(name: &str, m: &Maintenance) -> (Alert, String) {
    let at = chrono::DateTime::from_timestamp(m.until, 0).map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string()).unwrap_or_default();
    let note = if m.note.trim().is_empty() { String::new() } else { format!(": {}", m.note.trim()) };
    let cal = if m.event.is_some() && m.from.is_some() { " (dal calendario)" } else { "" };
    (Alert::new(AlertKind::Maintenance, None, format!("🔧 {name}: in manutenzione"), format!("Fino a {at}{note}{cal}")), format!("iniziata{cal}, fino a {at}{note}"))
}

/// A server whose host (disk, load, services) is checked once per round, for its monitored resources.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchedServer {
    pub id: String,
    pub name: String,
    pub group: String,
    pub production: bool,
}

/// Confirmed state of a watched connection (persisted, so a restart doesn't notify again).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ConnState {
    pub level: Level,
    /// A level seen once, waiting for a second sample to be confirmed.
    pub pending: Option<Level>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Worse { level: Level },
    Recovered,
}

/// One step of the anti-noise state machine: a change needs two consecutive samples; only worsening and
/// the return to «ok» are notified (bad → warn is not).
pub fn step(prev: &ConnState, sample: Level) -> (ConnState, Option<Notice>) {
    if sample == prev.level {
        return (ConnState { level: prev.level, pending: None }, None);
    }
    if prev.pending != Some(sample) {
        return (ConnState { level: prev.level, pending: Some(sample) }, None);
    }
    let notice = if sample > prev.level {
        Some(Notice::Worse { level: sample })
    } else if sample == Level::Ok {
        Some(Notice::Recovered)
    } else {
        None
    };
    (ConnState { level: sample, pending: None }, notice)
}

/// Most watched connections failing with network errors in the same round: our side (NetBird, Wi-Fi) is the
/// likely culprit, so one notification replaces one per customer.
pub fn network_outage(watched: usize, network_errors: usize) -> bool {
    watched >= 3 && network_errors * 2 >= watched
}

/// Seconds until the next scheduled round (0 = now); `None` when background checks are off.
/// A round run by hand moves the schedule too, since it updates `last_round`.
pub fn wait_secs(interval_min: u32, last_round: Option<i64>, now: i64, retry_soon: bool) -> Option<u64> {
    if interval_min == 0 {
        return None;
    }
    let Some(last) = last_round else { return Some(0) };
    let gap = if retry_soon { 120 } else { interval_min as i64 * 60 };
    Some((last + gap - now).max(0) as u64)
}

/// Samples closer than this don't count for the two-sample confirmation (two quick «Controlla ora»).
pub const MIN_JUDGE_GAP: i64 = 120;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub check: DashboardCheck,
    /// Unix seconds.
    pub at: i64,
    /// Confirmed level (watched connections only).
    pub confirmed: Option<Level>,
    /// Days until the fullest disk is full, from the last 7 days.
    pub disk_full_days: Option<f64>,
    /// NetBird peer of a server, when it was looked up (network errors).
    pub netbird: Option<PeerInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorStatus {
    pub settings: MonitorSettings,
    pub watched: Vec<String>,
    pub entries: HashMap<String, Entry>,
    pub running: bool,
    pub last_round: Option<i64>,
    pub network_outage: bool,
    /// Saved API requests checked as well (watched while their check is on).
    pub api_checks: Vec<crate::api::health::HealthTarget>,
    /// Hosts checked once per server (their ids are in `watched` too).
    pub servers: Vec<WatchedServer>,
    pub ntfy_token: bool,
    pub netbird_token: bool,
}

#[derive(Default)]
struct Inner {
    settings: MonitorSettings,
    states: HashMap<String, ConnState>,
    entries: HashMap<String, Entry>,
    running: bool,
    last_round: Option<i64>,
    outage: bool,
    /// Connection id → day (unix days) of the last «disk almost full» notification.
    forecast_notified: HashMap<String, i64>,
    last_prune: i64,
    /// Connection id → unix seconds of the last sample fed to `step`.
    last_judged: HashMap<String, i64>,
    /// NetBird peers, with the unix time they were read (cached for a minute).
    peers: Option<(i64, Vec<Peer>)>,
    /// The NetBird client of this Mac, with the unix time it was read (cached for 15 seconds).
    local: Option<(i64, LocalStatus)>,
}

#[derive(Default)]
pub struct Monitor {
    inner: StdMutex<Inner>,
    /// Wakes the scheduler: settings changed or «check now».
    wake: Notify,
    round: tokio::sync::Mutex<()>,
}

/// API requests with the health check on (an unreadable store means none).
async fn api_targets(state: &AppState) -> Vec<crate::api::health::HealthTarget> {
    crate::api::health::targets(&state.store).await.unwrap_or_default()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Distinct SSH servers of some resources (resources without SSH have no host to check).
fn servers_of<'a>(cs: impl Iterator<Item = &'a ConnectionConfig>) -> Vec<WatchedServer> {
    let mut out: Vec<WatchedServer> = vec![];
    for c in cs {
        if c.ssh.is_some() && !c.server_id.is_empty() && !out.iter().any(|s| s.id == c.server_id) {
            let name = if c.server_name.is_empty() { c.group.clone() } else { c.server_name.clone() };
            out.push(WatchedServer { id: c.server_id.clone(), name, group: c.group.clone(), production: c.production });
        }
    }
    out
}

fn default_watched(c: &ConnectionConfig) -> bool {
    c.production && c.tags.iter().any(|t| t.eq_ignore_ascii_case("sinlog"))
}

impl Monitor {
    pub fn settings(&self) -> MonitorSettings {
        self.inner.lock().unwrap().settings.clone()
    }

    /// The last round found the network down (the watched servers unreachable all together).
    pub fn outage(&self) -> bool {
        self.inner.lock().unwrap().outage
    }

    pub fn keep_in_tray(&self) -> bool {
        self.inner.lock().unwrap().settings.keep_in_tray
    }

    fn watched(&self, all: &[ConnectionConfig]) -> Vec<String> {
        let ids = self.inner.lock().unwrap().settings.ids.clone();
        all.iter()
            .filter(|c| !c.kind.is_files() && !c.kind.is_broker() && !c.kind.is_timeseries() && !c.kind.is_desktop())
            .filter(|c| match &ids {
                Some(ids) => ids.contains(&c.id),
                None => default_watched(c),
            })
            .map(|c| c.id.clone())
            .collect()
    }

    /// Servers of the watched resources reached over SSH: their host is checked once per round.
    pub fn watched_servers(&self, all: &[ConnectionConfig]) -> Vec<WatchedServer> {
        let watched: HashSet<String> = self.watched(all).into_iter().collect();
        servers_of(all.iter().filter(|c| watched.contains(&c.id)))
    }

    pub async fn status(&self, state: &AppState) -> Result<MonitorStatus> {
        let all = state.store.list().await?;
        let api_checks = api_targets(state).await;
        let servers = self.watched_servers(&all);
        let mut watched = self.watched(&all);
        watched.extend(servers.iter().map(|s| s.id.clone()));
        watched.extend(api_checks.iter().map(|t| t.id.clone()));
        let ntfy_token = crate::secrets::get(notify::SECRETS_ID, notify::NTFY_TOKEN).await.ok().flatten().is_some();
        let netbird_token = crate::secrets::get(notify::SECRETS_ID, notify::NETBIRD_TOKEN).await.ok().flatten().is_some();
        let i = self.inner.lock().unwrap();
        Ok(MonitorStatus {
            settings: i.settings.clone(),
            watched,
            entries: i.entries.clone(),
            running: i.running,
            last_round: i.last_round,
            network_outage: i.outage,
            api_checks,
            servers,
            ntfy_token,
            netbird_token,
        })
    }

    pub async fn set_settings(&self, app: &AppHandle, settings: MonitorSettings) -> Result<()> {
        self.apply_settings(app, settings, false).await
    }

    /// Saves the settings and tells the team about maintenance switched on or off (ntfy, Google
    /// Chat). By hand (`from_calendar` false) a new maintenance also goes into the maintenance
    /// calendar, and one ended early has its event shortened.
    pub async fn apply_settings(&self, app: &AppHandle, settings: MonitorSettings, from_calendar: bool) -> Result<()> {
        let state = app.state::<AppState>();
        state.store.set_setting(SETTINGS_KEY, Some(&settings)).await?;
        let old = std::mem::replace(&mut self.inner.lock().unwrap().settings, settings.clone());
        let ts = now();
        let mut alerts = vec![];
        let servers = state.store.list_servers().await.unwrap_or_default();
        let name = |id: &str| servers.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| id.to_string());
        for (id, m) in &settings.maintenance {
            if m.active(ts) && !old.in_maintenance(id, ts) {
                let (mut a, log) = maintenance_started(&name(id), m);
                a.server_id = Some(id.clone());
                alerts.push(a);
                let _ = state.store.add_prod_log(id, &name(id), "Manutenzione", &log, None).await;
                if !from_calendar && m.event.is_none() {
                    crate::gcal::maintenance_created(app, id, &name(id), m);
                }
            }
        }
        for (id, m) in &old.maintenance {
            if old.in_maintenance(id, ts) && !settings.in_maintenance(id, ts) {
                alerts.push(Alert::new(AlertKind::Maintenance, Some(id.clone()), format!("🔧 {}: manutenzione finita", name(id)), "Il monitoraggio riprende."));
                let _ = state.store.add_prod_log(id, &name(id), "Manutenzione", "terminata", None).await;
                if let (false, Some(ev), None) = (from_calendar, &m.event, settings.maintenance.get(id)) {
                    crate::gcal::maintenance_ended(app, ev, ts);
                }
            }
        }
        notify::dispatch(app, alerts, false);
        self.wake.notify_one();
        refresh_tray(app).await;
        let _ = app.emit("monitor:update", ());
        Ok(())
    }

    /// NetBird peers (cached for a minute); None when NetBird is off, without token or unreachable.
    pub async fn netbird_peers(&self, force: bool) -> Result<Option<Vec<Peer>>> {
        let settings = self.settings().netbird;
        if !settings.enabled {
            return Ok(None);
        }
        if !force
            && let Some((at, p)) = self.inner.lock().unwrap().peers.clone()
            && now() - at < 60
        {
            return Ok(Some(p));
        }
        let Some(token) = crate::secrets::get(notify::SECRETS_ID, notify::NETBIRD_TOKEN).await? else { return Ok(None) };
        let peers = netbird::peers(&settings.url, &token).await?;
        self.inner.lock().unwrap().peers = Some((now(), peers.clone()));
        Ok(Some(peers))
    }

    /// The NetBird client of this Mac (cached for 15 seconds unless `force`).
    pub async fn netbird_local(&self, force: bool) -> LocalStatus {
        if !force
            && let Some((at, l)) = self.inner.lock().unwrap().local.clone()
            && now() - at < 15
        {
            return l;
        }
        let l = netbird::local_status().await;
        self.inner.lock().unwrap().local = Some((now(), l.clone()));
        l
    }

    /// Why an SSH host doesn't answer, from NetBird (this Mac's client, then the management API).
    pub async fn netbird_diagnose(&self, store: &crate::store::Store, host: &str) -> Option<String> {
        let local = self.netbird_local(false).await;
        // The problem is here: the server's peer doesn't matter (and the API is probably unreachable).
        if let Some(p) = local.problem() {
            return Some(format!("NetBird: {p}."));
        }
        let peers = tokio::time::timeout(std::time::Duration::from_secs(2), self.netbird_peers(false)).await.ok().and_then(|r| r.ok()).flatten();
        let manual = store.list_servers().await.unwrap_or_default().into_iter().find(|s| s.ssh.as_ref().is_some_and(|x| x.host.eq_ignore_ascii_case(host.trim()))).and_then(|s| s.netbird_peer);
        netbird::explain(host, manual.as_deref(), Some(&local), peers.as_deref())
    }

    /// The last check of an id (resource, server host or API request).
    pub fn entry(&self, id: &str) -> Option<Entry> {
        self.inner.lock().unwrap().entries.get(id).cloned()
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

/// Loads settings and states, builds the menu bar icon and starts the scheduler.
pub fn start(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let (settings, states) = tauri::async_runtime::block_on(async {
        let s: Option<MonitorSettings> = state.store.get_setting(SETTINGS_KEY).await.ok().flatten();
        let st: Option<HashMap<String, ConnState>> = state.store.get_setting(STATES_KEY).await.ok().flatten();
        (s.unwrap_or_default(), st.unwrap_or_default())
    });
    {
        let mut i = state.monitor.inner.lock().unwrap();
        i.settings = settings;
        i.states = states;
    }
    build_tray(app)?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Let the app start (and NetBird come up after login) before the first round.
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut retry_soon = false;
        loop {
            let (interval, last) = {
                let state = app.state::<AppState>();
                let i = state.monitor.inner.lock().unwrap();
                (i.settings.interval_min, i.last_round)
            };
            match wait_secs(interval, last, now(), retry_soon) {
                Some(0) => {
                    retry_soon = run_scheduled(&app).await;
                    continue;
                }
                wait => {
                    // A wake-up (settings changed, «Controlla ora») only recomputes the due time.
                    let state = app.state::<AppState>();
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(wait.unwrap_or(3600))) => {}
                        _ = state.monitor.wake.notified() => {}
                    }
                }
            }
        }
    });
    Ok(())
}

/// A scheduled round on the watched connections. Returns true when it was only a warm-up (after sleep),
/// so the next round comes soon.
async fn run_scheduled(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Ok(all) = state.store.list().await else {
        // Move the schedule anyway, or the loop would spin.
        state.monitor.inner.lock().unwrap().last_round = Some(now());
        return false;
    };
    let mut ids = state.monitor.watched(&all);
    ids.extend(api_targets(&state).await.into_iter().map(|t| t.id));
    let (interval, last) = {
        let i = state.monitor.inner.lock().unwrap();
        (i.settings.interval_min as i64, i.last_round)
    };
    // After the Mac wakes up the network (NetBird) may still be down: record, don't judge.
    let warmup = last.is_some_and(|l| now() - l > 2 * interval * 60 + 60);
    run_round(app, &all, ids, !warmup).await;
    warmup
}

/// Checks the given connections now (all watched ones when `ids` is None); used by «Ricontrolla».
pub async fn run_now(app: &AppHandle, ids: Option<Vec<String>>) -> Result<()> {
    let state = app.state::<AppState>();
    let all = state.store.list().await?;
    let ids = match ids {
        Some(ids) => ids,
        None => {
            let mut ids = state.monitor.watched(&all);
            ids.extend(api_targets(&state).await.into_iter().map(|t| t.id));
            ids
        }
    };
    run_round(app, &all, ids, true).await;
    Ok(())
}

async fn check_one(state: &AppState, config: &ConnectionConfig) -> DashboardCheck {
    let t = std::time::Instant::now();
    let open = async {
        if let Some(c) = state.open.read().await.get(&config.id).cloned() {
            return Ok::<_, anyhow::Error>((c, false));
        }
        let secrets = state.resolve_secrets(&config.id, &SecretsInput::default()).await?;
        let mut config = config.clone();
        // Node-RED on any free port: the fixed one is the editor's (the resource may open meanwhile).
        if let Some(o) = config.nodered.as_mut() {
            o.local_port = 0;
        }
        Ok((Arc::new(drivers::open(state.ssh.clone(), config, secrets).await?), true))
    };
    let run = async {
        match open.await {
            Ok((conn, dedicated)) => {
                let d = crate::sinlog::multi::dashboard_check(&state.ssh, &conn, t.elapsed().as_millis(), false).await;
                if dedicated {
                    conn.close().await;
                }
                d
            }
            Err(e) => health::finish(DashboardCheck { ok: false, latency_ms: t.elapsed().as_millis(), error: Some(format!("{e:#}")), ..Default::default() }),
        }
    };
    match tokio::time::timeout(CHECK_TIMEOUT, run).await {
        Ok(d) => d,
        Err(_) => health::finish(DashboardCheck { ok: false, error: Some("controllo oltre 90 s: server lento o non raggiungibile".into()), ..Default::default() }),
    }
}

fn sample_of(d: &DashboardCheck, ts: i64) -> HealthSample {
    HealthSample {
        ts,
        level: d.level.as_str().into(),
        latency_ms: d.ok.then_some(d.latency_ms as i64),
        disk_pct: d.host.as_ref().map(|h| h.disk_max_percent as f64),
        load_per_cpu: d.host.as_ref().map(|h| h.load_per_cpu),
        mem_avail_pct: d.host.as_ref().map(|h| h.mem_available_percent as f64),
        redis_mem_pct: health::redis_mem_percent(d),
        jobs_pending: d.jobs_pending.or(d.redis.as_ref().and_then(|r| r.queue_pending)),
        failed_24h: d.failed_24h,
    }
}

/// Checks one connection, stores the sample and the latest entry (with the disk forecast).
async fn check_and_record(state: &AppState, c: &ConnectionConfig, ts: i64, watched: &HashSet<String>) -> (String, DashboardCheck) {
    let d = check_one(state, c).await;
    // History only for monitored resources: an unmonitored card shows no charts.
    if watched.contains(&c.id) {
        let _ = state.store.add_health_sample(&c.id, &sample_of(&d, ts)).await;
    }
    // The disk forecast belongs to the server's host entry (older resource samples still carry disk_pct).
    {
        let mut i = state.monitor.inner.lock().unwrap();
        let confirmed = i.states.get(&c.id).map(|s| s.level).filter(|_| watched.contains(&c.id));
        i.entries.insert(c.id.clone(), Entry { check: d.clone(), at: ts, confirmed, disk_full_days: None, netbird: None });
    }
    (c.id.clone(), d)
}

/// The host of a server (SSH reachable, disk, load, memory, services, certificates): sample, entry, forecast.
async fn check_host_emit(app: AppHandle, server: WatchedServer, ts: i64, watched: Arc<HashSet<String>>) -> (String, DashboardCheck) {
    let state = app.state::<AppState>();
    let run = async {
        match state.ssh_target(&server.id).await {
            Ok((_, target)) => {
                let d = crate::sinlog::multi::host_check(&state.ssh, &target).await;
                // The «Docker» tab appears where the monitor found Docker.
                if d.ok {
                    let docker = d.host.as_ref().and_then(|h| h.docker.as_ref());
                    crate::sinlog::docker::remember(&state.store, &server.id, docker.is_some(), None).await;
                }
                d
            }
            Err(e) => health::finish(DashboardCheck { ok: false, error: Some(format!("{e:#}")), ..Default::default() }),
        }
    };
    let d = match tokio::time::timeout(CHECK_TIMEOUT, run).await {
        Ok(d) => d,
        Err(_) => health::finish(DashboardCheck { ok: false, error: Some("controllo oltre 90 s: server lento o non raggiungibile".into()), ..Default::default() }),
    };
    if watched.contains(&server.id) {
        let _ = state.store.add_health_sample(&server.id, &sample_of(&d, ts)).await;
    }
    let days = match state.store.health_samples(&server.id, ts - 7 * 86400).await {
        Ok(s) => health::days_to_full(&s.iter().filter_map(|s| Some((s.ts, s.disk_pct?))).collect::<Vec<_>>()),
        Err(_) => None,
    };
    {
        let mut i = state.monitor.inner.lock().unwrap();
        let confirmed = i.states.get(&server.id).map(|s| s.level).filter(|_| watched.contains(&server.id));
        i.entries.insert(server.id.clone(), Entry { check: d.clone(), at: ts, confirmed, disk_full_days: days, netbird: None });
    }
    let _ = app.emit("monitor:update", ());
    (server.id, d)
}

/// An API health check: sample, entry, UI told.
async fn check_api_emit(app: AppHandle, t: crate::api::health::HealthTarget, ts: i64) -> (String, DashboardCheck) {
    let state = app.state::<AppState>();
    let d = match tokio::time::timeout(CHECK_TIMEOUT, crate::api::health::check(&state, &t)).await {
        Ok(d) => d,
        Err(_) => crate::api::health::judge(&t.health, &Err(anyhow::anyhow!("nessuna risposta in 90 s")), CHECK_TIMEOUT.as_millis()),
    };
    let _ = state.store.add_health_sample(&t.id, &sample_of(&d, ts)).await;
    {
        let mut i = state.monitor.inner.lock().unwrap();
        let confirmed = i.states.get(&t.id).map(|s| s.level);
        i.entries.insert(t.id.clone(), Entry { check: d.clone(), at: ts, confirmed, disk_full_days: None, netbird: None });
    }
    let _ = app.emit("monitor:update", ());
    (t.id, d)
}

/// Like `check_and_record`, then tells the UI so each card updates as soon as its check ends.
async fn check_record_emit(app: AppHandle, c: ConnectionConfig, ts: i64, watched: Arc<HashSet<String>>) -> (String, DashboardCheck) {
    let r = check_and_record(&app.state::<AppState>(), &c, ts, &watched).await;
    let _ = app.emit("monitor:update", ());
    r
}

async fn run_round(app: &AppHandle, all: &[ConnectionConfig], ids: Vec<String>, judge: bool) {
    let state = app.state::<AppState>();
    let monitor = &state.monitor;
    let _round = monitor.round.lock().await;
    monitor.inner.lock().unwrap().running = true;
    let _ = app.emit("monitor:update", ());

    let by_id: HashMap<&str, &ConnectionConfig> = all.iter().map(|c| (c.id.as_str(), c)).collect();
    let configs: Vec<&ConnectionConfig> = ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).filter(|c| !c.kind.is_files() && !c.kind.is_broker() && !c.kind.is_timeseries() && !c.kind.is_desktop()).collect();
    // Hosts: the servers of the checked resources, plus servers asked for by id.
    let mut hosts = servers_of(configs.iter().copied());
    for s in servers_of(all.iter().filter(|c| ids.contains(&c.server_id))) {
        if !hosts.iter().any(|h| h.id == s.id) {
            hosts.push(s);
        }
    }
    let targets = api_targets(&state).await;
    let mut watched: HashSet<String> = monitor.watched(all).into_iter().collect();
    watched.extend(monitor.watched_servers(all).into_iter().map(|s| s.id));
    watched.extend(targets.iter().map(|t| t.id.clone()));
    let ts = now();
    let mut names: HashMap<String, String> = all.iter().map(|c| (c.id.clone(), full_name(c))).collect();
    names.extend(targets.iter().map(|t| (t.id.clone(), t.full_name())));
    names.extend(hosts.iter().map(|h| (h.id.clone(), h.name.clone())));
    // Server of every checked id (ntfy topics, maintenance).
    let mut server_of: HashMap<String, String> = all.iter().filter(|c| !c.server_id.is_empty()).map(|c| (c.id.clone(), c.server_id.clone())).collect();
    server_of.extend(targets.iter().map(|t| (t.id.clone(), t.server_id.clone())));
    server_of.extend(hosts.iter().map(|h| (h.id.clone(), h.id.clone())));

    // Owned values in each future (borrowed closures trip the higher-ranked lifetime check of spawned tasks).
    let shared = Arc::new(watched.clone());
    let mut jobs: Vec<futures::future::BoxFuture<'static, (String, DashboardCheck)>> =
        hosts.iter().map(|h| check_host_emit(app.clone(), h.clone(), ts, shared.clone()).boxed()).collect();
    jobs.extend(configs.iter().map(|c| check_record_emit(app.clone(), (*c).clone(), ts, shared.clone()).boxed()));
    jobs.extend(targets.into_iter().filter(|t| ids.contains(&t.id)).map(|t| check_api_emit(app.clone(), t, ts).boxed()));
    let mut results: Vec<(String, DashboardCheck)> = futures::stream::iter(jobs).buffer_unordered(4).collect().await;

    // Servers not answering over SSH: their resources' network errors are the same problem, notified once.
    let host_ids: HashSet<&str> = hosts.iter().map(|h| h.id.as_str()).collect();
    let down: HashSet<String> = results.iter().filter(|(id, d)| host_ids.contains(id.as_str()) && d.error_kind == Some(ErrorKind::Network)).map(|(id, _)| id.clone()).collect();
    let covered = |id: &str, d: &DashboardCheck| !host_ids.contains(id) && d.error_kind == Some(ErrorKind::Network) && server_of.get(id).is_some_and(|s| down.contains(s));

    // NetBird: a server off the network says so in its notes.
    let mut netbird_all_connected = None;
    if results.iter().any(|(id, d)| watched.contains(id) && d.error_kind == Some(ErrorKind::Network))
        && let Ok(Some(peers)) = monitor.netbird_peers(false).await
    {
        let servers = state.store.list_servers().await.unwrap_or_default();
        let mut all_connected = true;
        for (id, d) in results.iter_mut().filter(|(id, d)| host_ids.contains(id.as_str()) && d.error_kind == Some(ErrorKind::Network)) {
            let Some(s) = servers.iter().find(|s| &s.id == id) else { continue };
            let Some(peer) = netbird::find(&peers, s.ssh.as_ref().map_or("", |x| x.host.as_str()), s.netbird_peer.as_deref()) else { continue };
            if !peer.connected || peer.login_expired {
                all_connected = false;
                // The SSH error already explains it (see `netbird_diagnose`): no double note.
                let explained = d.error.as_deref().is_some_and(|e| e.contains("NetBird"));
                let seen = netbird::seen(peer.last_seen.as_deref()).map(|t| format!(" (visto alle {t})")).unwrap_or_default();
                if !explained {
                    d.notes.insert(0, if peer.login_expired { format!("login NetBird scaduto{seen}") } else { format!("offline su NetBird{seen}") });
                }
            }
            let mut i = monitor.inner.lock().unwrap();
            if let Some(e) = i.entries.get_mut(id.as_str()) {
                e.check.notes = d.notes.clone();
                e.netbird = Some(PeerInfo::from(peer));
            }
        }
        netbird_all_connected = Some(all_connected);
    }

    // First judged round after the upgrade to per-server hosts: states taken as they are, no notices.
    let baseline = judge && !matches!(state.store.get_setting::<bool>(BASELINE_KEY).await, Ok(Some(true)));
    // Judge the watched connections (state machine + notifications).
    let watched_results: Vec<&(String, DashboardCheck)> = results.iter().filter(|(id, d)| watched.contains(id) && !covered(id, d)).collect();
    let net_errors = watched_results.iter().filter(|(_, d)| d.error_kind == Some(ErrorKind::Network)).count();
    let outage = network_outage(watched_results.len(), net_errors);
    let mut alerts: Vec<Alert> = vec![];
    let today = ts / 86400;
    // During an outage the client of this Mac tells why (login, daemon off), before any guess.
    let local_problem = if outage { monitor.netbird_local(false).await.problem() } else { None };
    {
        let mut i = monitor.inner.lock().unwrap();
        let notify = i.settings.notify;
        if judge && outage && !i.outage && notify {
            let hint = if let Some(p) = &local_problem {
                format!("{p}.")
            } else if netbird_all_connected == Some(true) {
                "NetBird li vede connessi: controlla il client NetBird di questo Mac.".to_string()
            } else {
                "probabilmente il problema è da questa parte.".to_string()
            };
            alerts.push(Alert::new(
                AlertKind::Network,
                None,
                "Rete o NetBird non raggiungibili?",
                format!("{net_errors} risorse su {} non rispondono: {hint}", watched_results.len()),
            ));
        }
        if judge {
            i.outage = outage;
        }
        for (id, d) in &watched_results {
            // Config errors need the user (host key, password); network errors during an outage are ours.
            if !judge || d.error_kind == Some(ErrorKind::Config) || (outage && d.error_kind == Some(ErrorKind::Network)) {
                continue;
            }
            let server = server_of.get(id.as_str()).cloned();
            if server.as_deref().is_some_and(|s| i.settings.in_maintenance(s, ts)) {
                continue;
            }
            if i.last_judged.get(id).is_some_and(|t| ts - t < MIN_JUDGE_GAP) {
                continue;
            }
            i.last_judged.insert(id.clone(), ts);
            if baseline {
                i.states.insert(id.clone(), ConnState { level: d.level, pending: None });
                if let Some(e) = i.entries.get_mut(id) {
                    e.confirmed = Some(d.level);
                }
                continue;
            }
            let prev = i.states.get(id).cloned().unwrap_or_default();
            let (next, notice) = step(&prev, d.level);
            let muted = i.settings.snooze.get(id).is_some_and(|until| *until > ts);
            if let Some(e) = i.entries.get_mut(id) {
                e.confirmed = Some(next.level);
            }
            i.states.insert(id.clone(), next);
            let name = names.get(id.as_str()).cloned().unwrap_or_else(|| id.clone());
            if let (Some(n), true, false) = (notice, notify, muted) {
                let first = d.notes.first().cloned().unwrap_or_default();
                alerts.push(match n {
                    Notice::Worse { level: Level::Bad } => Alert::new(AlertKind::Bad, server.clone(), format!("🔴 {name}: problemi"), d.notes.join(" · ")),
                    Notice::Worse { .. } => Alert::new(AlertKind::Warn, server.clone(), format!("🟡 {name}: attenzione"), d.notes.join(" · ")),
                    Notice::Recovered => Alert::new(AlertKind::Recovered, server.clone(), format!("🟢 {name}: tornato a posto"), first),
                });
            }
            // Disk almost full: once a day.
            let days = i.entries.get(id).and_then(|e| e.disk_full_days);
            if let Some(days) = days.filter(|d| *d < 7.0)
                && notify
                && !muted
                && i.forecast_notified.get(id) != Some(&today)
            {
                i.forecast_notified.insert(id.clone(), today);
                alerts.push(Alert::new(
                    AlertKind::Disk,
                    server.clone(),
                    format!("💾 {name}: disco quasi pieno"),
                    format!("Al ritmo degli ultimi giorni si riempie fra circa {} giorni.", days.ceil() as i64),
                ));
            }
        }
        // Forget states of connections no longer watched.
        i.states.retain(|id, _| watched.contains(id));
        i.running = false;
        i.last_round = Some(ts);
    }
    let states = monitor.inner.lock().unwrap().states.clone();
    let _ = state.store.set_setting(STATES_KEY, Some(&states)).await;
    if baseline {
        let _ = state.store.set_setting(BASELINE_KEY, Some(&true)).await;
    }
    {
        let prune = {
            let mut i = monitor.inner.lock().unwrap();
            let due = ts - i.last_prune > 86400;
            if due {
                i.last_prune = ts;
            }
            due
        };
        if prune {
            let _ = state.store.prune_health_samples(ts - KEEP_DAYS * 86400).await;
        }
    }
    notify::dispatch(app, alerts, true);
    refresh_tray(app).await;
    let _ = app.emit("monitor:update", ());
}

/// «Server / risorsa» (or the workspace for a resource named like its server), as in the
/// Dashboard: the same resource name on two servers stays distinguishable.
pub fn full_name(c: &ConnectionConfig) -> String {
    let p = if !c.server_name.is_empty() && c.server_name != c.name { &c.server_name } else { &c.group };
    if p.is_empty() || *p == c.name { c.name.clone() } else { format!("{p} / {}", c.name) }
}

pub fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log::warn!("notifica non inviata: {e}");
    }
}

/// Whether the main window is visible and focused (job/query notifications only when it isn't).
pub fn window_active(app: &AppHandle) -> bool {
    app.get_window("main").is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
}

pub fn show_main(app: &AppHandle) {
    crate::windows::main_shown();
    if let Some(w) = app.get_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// `blocks`: the network blocks of Questo Mac, when there are any to tell (text of the line).
/// `tunnels`: the tunnels switched on (see `tunnels`), with «Spegni tutti i tunnel».
fn tray_menu(app: &AppHandle, problems: &[(String, String, Level)], summary: &str, brave: &[crate::mcp::brave::BraveStatus], blocks: Option<&str>, tunnels: &[crate::tunnels::ActiveTunnel]) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    if let Some(b) = blocks {
        menu.append(&MenuItem::with_id(app, "netblock", b, true, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    // Passwordless sudo first: it is the thing to switch off.
    for b in brave {
        let at = b.until.as_deref().and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok()).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
        let name = b.server_name.clone().unwrap_or_else(|| b.server_id.clone());
        let scope = if b.scope == crate::mcp::brave::Scope::Services { " (solo servizi)" } else { "" };
        menu.append(&MenuItem::with_id(app, format!("open:{}", b.server_id), format!("🔥 Modalità brave{scope} su {name}: sudo senza password fino alle {at}"), true, None::<&str>)?)?;
    }
    if !brave.is_empty() {
        menu.append(&MenuItem::with_id(app, "brave:revoke-all", if brave.len() == 1 { "Revoca la modalità brave" } else { "Revoca tutte le modalità brave" }, true, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    for t in tunnels.iter().take(12) {
        menu.append(&MenuItem::with_id(app, format!("tunnels:open:{}", t.server_id), format!("⇄ {} / {} → porta {}", t.server_name, t.label, t.local_port), true, None::<&str>)?)?;
    }
    if tunnels.len() > 12 {
        menu.append(&MenuItem::with_id(app, "tunnels:more", format!("…e altri {}", tunnels.len() - 12), false, None::<&str>)?)?;
    }
    if !tunnels.is_empty() {
        menu.append(&MenuItem::with_id(app, "tunnels:stop-all", if tunnels.len() == 1 { "Spegni il tunnel" } else { "Spegni tutti i tunnel" }, true, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&MenuItem::with_id(app, "summary", summary, false, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for (id, name, level) in problems.iter().take(12) {
        let dot = if *level == Level::Bad { "🔴" } else { "🟡" };
        menu.append(&MenuItem::with_id(app, format!("open:{id}"), format!("{dot} {name}"), true, None::<&str>)?)?;
    }
    if !problems.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&MenuItem::with_id(app, "dashboard", "Dashboard", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "check", "Controlla ora", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "show", "Mostra Skipper", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Esci da Skipper", true, None::<&str>)?)?;
    Ok(menu)
}

fn build_tray(app: &AppHandle) -> Result<()> {
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    let menu = tray_menu(app, &[], "Monitoraggio: nessun controllo ancora", &[], None, &[])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .icon_as_template(true)
        .tooltip("Skipper")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| {
            let id = ev.id().as_ref().to_string();
            match id.as_str() {
                "quit" => {
                    crate::windows::quitting();
                    app.exit(0)
                }
                "show" => show_main(app),
                "dashboard" => {
                    show_main(app);
                    let _ = app.emit("monitor:open", "dashboard");
                }
                "netblock" => {
                    show_main(app);
                    let _ = app.emit(crate::menubar::OPEN_EVENT, "blocks");
                }
                "brave:revoke-all" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        state.agents.brave_revoke_all(&app, "Revoca dalla barra dei menu").await;
                        refresh_tray(&app).await;
                    });
                }
                "tunnels:stop-all" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        app.state::<AppState>().tunnels.stop_all().await;
                    });
                }
                "check" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = run_now(&app, None).await;
                    });
                }
                _ => {
                    if let Some(server) = id.strip_prefix("tunnels:open:") {
                        show_main(app);
                        let _ = app.emit("tunnels:open", server);
                    } else if let Some(conn) = id.strip_prefix("open:") {
                        show_main(app);
                        let _ = app.emit("monitor:open", conn);
                    }
                }
            }
        })
        .build(app)?;
    Ok(())
}

/// Updates the menu bar icon (title = number of customers with problems, 🔥 while passwordless
/// sudo is on somewhere), its menu and the Dock badge.
pub(crate) async fn refresh_tray(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Ok(all) = state.store.list().await else { return };
    let targets = api_targets(&state).await;
    let servers = state.monitor.watched_servers(&all);
    let mut watched = state.monitor.watched(&all);
    watched.extend(servers.iter().map(|s| s.id.clone()));
    watched.extend(targets.iter().map(|t| t.id.clone()));
    let (problems, summary, bad) = {
        let i = state.monitor.inner.lock().unwrap();
        let mut problems: Vec<(String, String, Level)> = watched
            .iter()
            .filter_map(|id| {
                let level = i.states.get(id).map(|s| s.level)?;
                let name = all
                    .iter()
                    .find(|c| &c.id == id)
                    .map(full_name)
                    .or_else(|| servers.iter().find(|s| &s.id == id).map(|s| s.name.clone()))
                    .or_else(|| targets.iter().find(|t| &t.id == id).map(|t| t.full_name()))
                    .unwrap_or_else(|| id.clone());
                (level != Level::Ok).then(|| (id.clone(), name, level))
            })
            .collect();
        problems.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
        let bad = problems.iter().filter(|p| p.2 == Level::Bad).count();
        let summary = if i.settings.interval_min == 0 {
            "Monitoraggio disattivato".to_string()
        } else if watched.is_empty() {
            "Nessuna risorsa monitorata".to_string()
        } else if i.outage {
            "Rete o NetBird non raggiungibili?".to_string()
        } else if let Some(t) = i.last_round {
            let at = chrono::DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
            format!("{} monitorate · {} con problemi · alle {at}", watched.len(), problems.len())
        } else {
            format!("{} monitorate · primo controllo fra poco", watched.len())
        };
        (problems, summary, bad)
    };
    let brave = state.agents.brave_list();
    let nb = crate::netblock::state(&state.store).await;
    let active = nb.applied.as_ref().map(|a| a.rules.len()).unwrap_or(0);
    let blocks = match nb.status {
        crate::netblock::Status::Active if active > 0 => Some(format!("🛡 Blocchi di rete attivi: {active}")),
        crate::netblock::Status::Rebooted => Some("⚠️ Blocchi di rete non attivi dopo il riavvio".to_string()),
        crate::netblock::Status::Pending if active > 0 => Some(format!("🛡 Blocchi di rete attivi: {active} (modifiche da applicare)")),
        _ => None,
    };
    let tunnels = state.tunnels.list();
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = tray_menu(app, &problems, &summary, &brave, blocks.as_deref(), &tunnels) {
            let _ = tray.set_menu(Some(menu));
        }
        let count = (!problems.is_empty()).then(|| problems.len().to_string());
        let title = match (brave.is_empty(), count) {
            (true, c) => c,
            (false, Some(c)) => Some(format!("🔥 {c}")),
            (false, None) => Some("🔥".to_string()),
        };
        let _ = tray.set_title(title);
        let mut tip = if brave.is_empty() { String::new() } else { format!(" — sudo senza password attivo su {} server", brave.len()) };
        if !tunnels.is_empty() {
            tip.push_str(&format!(" — tunnel accesi: {}", tunnels.len()));
        }
        let _ = tray.set_tooltip(Some(format!("Skipper — {summary}{tip}")));
    }
    if let Some(w) = app.get_window("main") {
        let _ = w.set_badge_count(if bad > 0 { Some(bad as i64) } else { None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(levels: &[Level]) -> (ConnState, Vec<Notice>) {
        let mut s = ConnState::default();
        let mut out = vec![];
        for l in levels {
            let (n, notice) = step(&s, *l);
            s = n;
            out.extend(notice);
        }
        (s, out)
    }

    #[test]
    fn needs_two_samples() {
        use Level::*;
        assert_eq!(run(&[Bad]), (ConnState { level: Ok, pending: Some(Bad) }, vec![]));
        assert_eq!(run(&[Bad, Bad]).1, vec![Notice::Worse { level: Bad }]);
        // A single blip is forgotten.
        assert_eq!(run(&[Bad, Ok, Bad, Ok]), (ConnState { level: Ok, pending: None }, vec![]));
        // Warn then bad: bad needs its own confirmation.
        assert_eq!(run(&[Warn, Bad, Bad]).1, vec![Notice::Worse { level: Bad }]);
    }

    #[test]
    fn recovery_and_partial_improvement() {
        use Level::*;
        assert_eq!(run(&[Bad, Bad, Ok, Ok]).1, vec![Notice::Worse { level: Bad }, Notice::Recovered]);
        // bad → warn is confirmed silently.
        let (s, n) = run(&[Bad, Bad, Warn, Warn]);
        assert_eq!(s.level, Warn);
        assert_eq!(n, vec![Notice::Worse { level: Bad }]);
        // Staying bad notifies once.
        assert_eq!(run(&[Bad, Bad, Bad, Bad, Bad]).1.len(), 1);
    }

    #[test]
    fn schedule() {
        let t = 1_000_000;
        assert_eq!(wait_secs(0, Some(t), t, false), None);
        assert_eq!(wait_secs(15, None, t, false), Some(0));
        // A settings change (wake-up) right after a round doesn't start another one.
        assert_eq!(wait_secs(15, Some(t), t + 10, false), Some(15 * 60 - 10));
        // 30 → 5 minutes: due as soon as 5 minutes have passed since the last round.
        assert_eq!(wait_secs(5, Some(t), t + 400, false), Some(0));
        assert_eq!(wait_secs(5, Some(t), t + 100, false), Some(200));
        // Off → 15: first round after 15 minutes from the last one, or now if never run.
        assert_eq!(wait_secs(15, Some(t - 3600), t, false), Some(0));
        // After a warm-up round (Mac woke up), retry in 2 minutes.
        assert_eq!(wait_secs(15, Some(t), t + 30, true), Some(90));
    }

    #[test]
    fn outage_detection() {
        assert!(!network_outage(2, 2));
        assert!(network_outage(3, 2));
        assert!(network_outage(10, 5));
        assert!(!network_outage(10, 4));
    }

    #[test]
    fn settings_defaults_survive_missing_fields() {
        let s: MonitorSettings = serde_json::from_str(r#"{"intervalMin":5}"#).unwrap();
        assert_eq!(s.interval_min, 5);
        assert!(s.keep_in_tray && s.notify && s.ids.is_none());
        // Settings saved by 1.8 (no maintenance, ntfy, NetBird).
        let old: MonitorSettings = serde_json::from_str(r#"{"ids":["a"],"intervalMin":15,"keepInTray":true,"notify":true,"snooze":{"a":5}}"#).unwrap();
        assert!(old.maintenance.is_empty() && !old.ntfy.enabled && !old.netbird.enabled);
        assert_eq!(old.ntfy.url, "");
        let m: MonitorSettings = serde_json::from_str(r#"{"maintenance":{"srv":{"until":100,"note":"aggiornamento"}}}"#).unwrap();
        assert!(m.in_maintenance("srv", 99) && !m.in_maintenance("srv", 100) && !m.in_maintenance("x", 0));
    }

    fn res(id: &str, server: &str, ssh: bool) -> ConnectionConfig {
        let mut c: ConnectionConfig = serde_json::from_str(r#"{"name":"db","kind":"mysql"}"#).unwrap();
        c.id = id.into();
        c.server_id = server.into();
        c.server_name = format!("srv {server}");
        if ssh {
            c.ssh = Some(serde_json::from_str(r#"{"host":"h","port":22,"user":"u","auth":{"type":"agent"}}"#).unwrap());
        }
        c
    }

    #[test]
    fn one_host_per_server() {
        let cs = [res("a", "s1", true), res("b", "s1", true), res("c", "s1", true), res("d", "s2", false), res("e", "", true)];
        let s = servers_of(cs.iter());
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!((s[0].id.as_str(), s[0].name.as_str()), ("s1", "srv s1"));
    }
}
