//! Connections shared with the team through an encrypted archive on a server everybody
//! reaches over SSH. No accounts: access = an SSH key accepted by the server + the team passphrase.
pub mod brave;
pub mod crypto;
pub mod investigations;
pub mod repo;
pub mod sync;
pub mod update;

use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use tauri::State;

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use crate::model::TeamSettings;
use crate::secrets;
use crate::ssh::SshTarget;
use crypto::TeamKey;
use repo::{Repo, Transport};
use sync::SyncReport;

const SETTINGS_KEY: &str = "team";

pub async fn settings(state: &AppState) -> Result<Option<TeamSettings>> {
    state.store.get_setting(SETTINGS_KEY).await
}

async fn repo_for(state: &AppState, s: &TeamSettings) -> Result<Repo> {
    let target = SshTarget { config: s.ssh.clone(), secret: secrets::get(secrets::TEAM, secrets::SSH_SECRET).await?, forward_agent: false };
    let session = state.ssh.get(&target).await?;
    Ok(Repo::new(Transport::Ssh(session), &s.dir))
}

async fn configured(state: &AppState) -> Result<TeamSettings> {
    settings(state).await?.ok_or_else(|| anyhow!("il team non è configurato: apri «Team» nella barra laterale"))
}

/// Archive, key and settings of a joined team.
pub async fn open(state: &AppState) -> Result<(Repo, TeamKey, TeamSettings)> {
    let s = configured(state).await?;
    let key = secrets::get(secrets::TEAM, secrets::TEAM_KEY)
        .await?
        .ok_or_else(|| anyhow!("questo computer non è ancora collegato al team: apri «Team» e inserisci la passphrase"))?;
    let key = TeamKey::from_b64(&key)?;
    let repo = repo_for(state, &s).await.context("archivio del team non raggiungibile (VPN attiva?)")?;
    Ok((repo, key, s))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamStatus {
    pub settings: Option<TeamSettings>,
    pub joined: bool,
    pub has_ssh_secret: bool,
    /// Suggested «modificata da» name (the OS user).
    pub default_display_name: String,
}

#[tauri::command]
pub async fn team_status(state: State<'_, AppState>) -> CmdResult<TeamStatus> {
    Ok(TeamStatus {
        settings: settings(&state).await?,
        joined: secrets::get(secrets::TEAM, secrets::TEAM_KEY).await?.is_some(),
        has_ssh_secret: secrets::get(secrets::TEAM, secrets::SSH_SECRET).await?.is_some(),
        default_display_name: std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default(),
    })
}

#[tauri::command]
pub async fn team_save_settings(state: State<'_, AppState>, settings: TeamSettings, ssh_secret: Option<String>) -> CmdResult<()> {
    if settings.ssh.host.trim().is_empty() || settings.dir.trim().is_empty() {
        return Err(AppError::other("server e cartella dell'archivio sono obbligatori"));
    }
    if settings.display_name.trim().is_empty() {
        return Err(AppError::other("il nome visualizzato è obbligatorio (lo vedono i colleghi)"));
    }
    let previous = self::settings(&state).await?;
    secrets::apply(secrets::TEAM, secrets::SSH_SECRET, &ssh_secret).await?;
    state.store.set_setting(SETTINGS_KEY, Some(&settings)).await?;
    // Another server/dir is another archive: the old key does not belong to it.
    if previous.is_some_and(|p| p.ssh.host != settings.ssh.host || p.ssh.port != settings.ssh.port || p.dir != settings.dir) {
        leave(&state).await?;
    }
    Ok(())
}

async fn derive_blocking(passphrase: String, kdf: crypto::KdfParams) -> Result<TeamKey> {
    tokio::task::spawn_blocking(move || crypto::derive(&passphrase, &kdf)).await?
}

/// First user only: creates the archive on the server and joins it.
#[tauri::command]
pub async fn team_init(state: State<'_, AppState>, passphrase: String) -> CmdResult<()> {
    let s = configured(&state).await?;
    let repo = repo_for(&state, &s).await?;
    let (meta, key) = tokio::task::spawn_blocking(move || crypto::new_meta(&passphrase, crypto::KdfParams::default_new()?)).await.map_err(anyhow::Error::from)??;
    repo.init(&meta).await?;
    secrets::set(secrets::TEAM, secrets::TEAM_KEY, &key.to_b64()).await?;
    Ok(())
}

/// Colleagues: checks the passphrase against the archive, keeps the derived key and syncs.
#[tauri::command]
pub async fn team_join(state: State<'_, AppState>, passphrase: String) -> CmdResult<SyncReport> {
    let s = configured(&state).await?;
    let repo = repo_for(&state, &s).await?;
    let meta = repo.read_meta().await?;
    let key = derive_blocking(passphrase, meta.kdf.clone()).await?;
    if !crypto::verify(&meta, &key) {
        return Err(AppError::other("passphrase del team errata"));
    }
    secrets::set(secrets::TEAM, secrets::TEAM_KEY, &key.to_b64()).await?;
    Ok(run_sync(&state, &repo, &key).await?)
}

async fn run_sync(state: &AppState, repo: &Repo, key: &TeamKey) -> Result<SyncReport> {
    let _team = state.team_lock.lock().await;
    let report = sync_locked(state, repo, key).await?;
    // API changes not published yet (offline, or the app closed before): now.
    for sid in crate::api::share::dirty_servers(&state.store).await.unwrap_or_default() {
        if let Err(e) = crate::api::share::publish_locked(state, &sid).await {
            log::warn!("API di {sid} non pubblicate: {e:#}");
        }
    }
    let mut report = report;
    // Investigations of the shared servers: best effort, the servers are already in.
    let me = settings(state).await.ok().flatten().map(|s| s.display_name).unwrap_or_default();
    match investigations::sync(state, repo, key, &me).await {
        Ok(n) => report.investigations = n,
        Err(e) => log::warn!("indagini del team non sincronizzate: {e:#}"),
    }
    Ok(report)
}

/// Mirrors the archive locally and closes what must reconnect. Callers hold `team_lock`.
pub async fn sync_locked(state: &AppState, repo: &Repo, key: &TeamKey) -> Result<SyncReport> {
    // Resources as they were: a sync may remove some, and their open handles must go too.
    let before = state.store.list_raw().await?;
    let report = sync::sync(&state.store, repo, key).await?;
    // Changed host/user/password…: the next use reconnects with them.
    for id in &report.reconnect_ids {
        for r in before.iter().filter(|r| &r.server_id == id) {
            state.close_connection(&r.id).await;
        }
        state.close_server(id).await;
    }
    // Tunnels changed or removed by a colleague: the ones on are switched off.
    if state.tunnels.count() > 0 {
        for s in state.store.list_servers().await? {
            state.tunnels.stop_changed(&s.id, &s.tunnels).await;
        }
    }
    Ok(report)
}

#[tauri::command]
pub async fn team_sync(state: State<'_, AppState>) -> CmdResult<SyncReport> {
    let (repo, key, _) = open(&state).await?;
    let mut report = run_sync(&state, &repo, &key).await?;
    // Passwordless sudo switched on by colleagues: shown on their servers here.
    report.brave = brave::list(&repo, &key).await.unwrap_or_else(|e| {
        log::warn!("avvisi brave del team non letti: {e:#}");
        vec![]
    });
    Ok(report)
}

/// Forgets the team key on this computer; shared copies become private connections.
async fn leave(state: &AppState) -> Result<()> {
    let _team = state.team_lock.lock().await;
    secrets::delete(secrets::TEAM, secrets::TEAM_KEY).await?;
    for mut s in state.store.list_servers().await?.into_iter().filter(|s| s.share.is_some()) {
        s.share = None;
        state.store.upsert_server(&s).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn team_leave(state: State<'_, AppState>) -> CmdResult<()> {
    Ok(leave(&state).await?)
}
