use std::time::Instant;

use tauri::State;

use crate::drivers;
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::model::{ConnectionConfig, SecretsInput, ServerConfig, TestResult};
use crate::secrets;
use crate::team;

/// Opens the connection for a feature kept to MySQL / Postgres / SQLite.
async fn classic(state: &State<'_, AppState>, id: &str, feature: &str) -> anyhow::Result<std::sync::Arc<drivers::OpenConnection>> {
    let open = state.get_open(id).await?;
    open.config.kind.require_classic(feature)?;
    Ok(open)
}

#[tauri::command]
pub async fn list_connections(state: State<'_, AppState>) -> CmdResult<Vec<ConnectionConfig>> {
    Ok(state.store.list().await?)
}

#[tauri::command]
pub async fn list_servers(state: State<'_, AppState>) -> CmdResult<Vec<ServerConfig>> {
    Ok(state.store.list_servers().await?)
}

/// Old connection id → server id, from the 1.4 → 2.0 migration (the UI remaps its saved tabs once).
#[tauri::command]
pub async fn server_id_map(state: State<'_, AppState>) -> CmdResult<std::collections::HashMap<String, String>> {
    Ok(state.store.get_setting(crate::migrate::MAP_KEY).await?.unwrap_or_default())
}

/// Publishes a shared server as it will be after a change (`server`, resources with `change`
/// applied); returns the new sync state. Callers hold `team_lock`.
async fn publish(
    state: &AppState,
    server: &ServerConfig,
    ssh_secret: Option<Option<String>>,
    change: Option<(ConnectionConfig, Option<String>)>,
    remove: Option<&str>,
    expect: team::repo::Expect<'_>,
) -> anyhow::Result<crate::model::ShareInfo> {
    let mut snap = team::sync::snapshot(&state.store, server).await?;
    if let Some(s) = ssh_secret {
        snap.ssh_secret = s;
    }
    if let Some(id) = remove {
        snap.resources.retain(|(c, _)| c.id != id);
    }
    if let Some((c, pw)) = change
        && c.kind != crate::model::DbKind::Sqlite
    {
        match snap.resources.iter_mut().find(|(r, _)| r.id == c.id) {
            Some(slot) => *slot = (c, pw),
            None => snap.resources.push((c, pw)),
        }
    }
    let (repo, key, team) = team::open(state).await?;
    team::sync::push(&repo, &key, &team.display_name, &snap, expect).await
}

/// `base_rev`: team revision the form was opened on ("" = not shared then), to detect a
/// colleague's change even if a background sync already refreshed the local copy.
/// `force`: overwrite the team copy after a conflict.
#[tauri::command]
pub async fn save_server(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    mut server: ServerConfig,
    ssh_secret: Option<String>,
    copy_from: Option<String>,
    force: Option<bool>,
    base_rev: Option<String>,
) -> CmdResult<ServerConfig> {
    server.agent_user = server.agent_user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    if let Some(u) = &server.agent_user
        && !crate::mcp::launch::valid_user(u)
    {
        return Err(crate::error::AppError::other(format!("utente degli agenti non valido: «{u}» (minuscole, cifre, - e _)")));
    }
    let mut ssh_secret = ssh_secret;
    if ssh_secret.is_none()
        && let Some(src) = copy_from.filter(|s| !s.is_empty())
    {
        ssh_secret = secrets::get(&src, secrets::SSH_SECRET).await?;
    }
    if server.id.is_empty() {
        server.id = uuid::Uuid::new_v4().to_string();
    }
    if server.name.trim().is_empty() {
        return Err(crate::error::AppError::other("il nome è obbligatorio"));
    }
    let _team = state.team_lock.lock().await;
    let force = force.unwrap_or(false);
    let prev = state.store.find_server(&server.id).await?;
    let prev_share = prev.as_ref().and_then(|p| p.share.clone());
    crate::tunnels::keep_saved(&mut server, prev.as_ref())?;
    let expect = || team::sync::expect_for(base_rev.as_deref(), prev_share.as_ref(), force);
    // Team archive first: if it cannot be updated, nothing changes locally.
    if server.share.is_some() {
        let password_auth = server.ssh.as_ref().is_some_and(|s| s.auth == crate::model::SshAuth::Password);
        let personal_only = !force
            && prev_share.is_some()
            && prev.as_ref().is_some_and(|p| team::sync::same_shared(p, &server))
            && !(password_auth && ssh_secret.is_some());
        if personal_only {
            // Only this user's SSH auth changed: nothing to publish.
            server.share = prev_share.clone();
        } else {
            let typed = ssh_secret.clone().map(|s| Some(s).filter(|s| !s.is_empty()));
            server.share = Some(publish(&state, &server, typed, None, None, expect()).await?);
        }
    } else if prev_share.is_some() {
        let (repo, _, _) = team::open(&state).await?;
        team::sync::unshare(&repo, &server.id, expect()).await?;
        if let Err(e) = team::investigations::unpublish_server(&state, &repo, &server.id).await {
            log::warn!("indagini di {} non tolte dall'archivio del team: {e:#}", server.id);
        }
    }
    secrets::apply(&server.id, secrets::SSH_SECRET, &ssh_secret).await?;
    let reach_changed = ssh_secret.is_some() || prev.as_ref().is_none_or(|p| serde_json::to_value(&p.ssh).ok() != serde_json::to_value(&server.ssh).ok());
    state.store.upsert_server(&server).await?;
    if reach_changed || !server.agents {
        state.agents.end_server(&app, &server.id).await;
    }
    if reach_changed {
        state.close_server(&server.id).await;
    }
    Ok(server)
}

/// Removes a server with all its resources (for the whole team if shared: the UI asks first).
#[tauri::command]
pub async fn delete_server(app: tauri::AppHandle, state: State<'_, AppState>, id: String, force: Option<bool>, base_rev: Option<String>) -> CmdResult<()> {
    let _team = state.team_lock.lock().await;
    if let Some(share) = state.store.find_server(&id).await?.and_then(|s| s.share) {
        let (repo, _, _) = team::open(&state).await?;
        team::sync::unshare(&repo, &id, team::sync::expect_for(base_rev.as_deref(), Some(&share), force.unwrap_or(false))).await?;
        if let Err(e) = team::investigations::unpublish_server(&state, &repo, &id).await {
            log::warn!("indagini di {id} non tolte dall'archivio del team: {e:#}");
        }
    }
    state.agents.end_server(&app, &id).await;
    state.close_server(&id).await;
    team::sync::forget_server(&state.store, &id).await?;
    Ok(())
}

/// Tests the SSH access of a (possibly unsaved) server.
#[tauri::command]
pub async fn test_server(state: State<'_, AppState>, server: ServerConfig, ssh_secret: Option<String>, copy_from: Option<String>) -> CmdResult<TestResult> {
    let Some(ssh) = server.ssh.clone() else {
        return Ok(TestResult { server_version: "questo computer".into(), latency_ms: 0, via_ssh: false });
    };
    let secret = match ssh_secret {
        Some(s) => Some(s).filter(|s| !s.is_empty()),
        None => {
            let src = copy_from.filter(|s| !s.is_empty()).unwrap_or_else(|| server.id.clone());
            if src.is_empty() { None } else { secrets::get(&src, secrets::SSH_SECRET).await? }
        }
    };
    let start = Instant::now();
    let session = state.ssh.get(&crate::ssh::SshTarget { config: ssh, secret, forward_agent: false }).await?;
    let out = session.exec("uname -srn").await?;
    Ok(TestResult { server_version: out.stdout.trim().to_string(), latency_ms: start.elapsed().as_millis(), via_ssh: true })
}

#[tauri::command]
pub async fn save_connection(
    state: State<'_, AppState>,
    config: ConnectionConfig,
    secrets: SecretsInput,
    force: Option<bool>,
    base_rev: Option<String>,
) -> CmdResult<ConnectionConfig> {
    Ok(save_resource(&state, config, secrets, force.unwrap_or(false), base_rev.as_deref()).await?)
}

/// Saves a resource (the form, or a `propose_resource` approved by the user), for the team too
/// when its server is shared.
pub async fn save_resource(state: &AppState, mut config: ConnectionConfig, secrets: SecretsInput, force: bool, base_rev: Option<&str>) -> anyhow::Result<ConnectionConfig> {
    let secrets = state.with_copied_secrets(secrets).await?;
    if config.id.is_empty() {
        config.id = uuid::Uuid::new_v4().to_string();
    }
    if config.name.trim().is_empty() {
        anyhow::bail!("il nome è obbligatorio");
    }
    let server = state.store.get_server(&config.server_id).await.map_err(|_| anyhow::anyhow!("scegli il server della risorsa"))?;
    crate::tunnels::assign_nodered_port(state, &mut config, server.ssh.is_some()).await?;
    let _team = state.team_lock.lock().await;
    // Moved to another server: out of the old one's team file, or the next sync brings it back there.
    if let Some(prev) = state.store.find(&config.id).await?
        && prev.server_id != config.server_id
        && let Some(mut old) = state.store.find_server(&prev.server_id).await?
        && old.share.is_some()
    {
        let expect = team::sync::expect_for(None, old.share.as_ref(), force);
        old.share = Some(publish(state, &old, None, None, Some(&config.id), expect).await?);
        state.store.upsert_server(&old).await?;
    }
    // Team archive first: if it cannot be updated, nothing changes locally.
    if server.share.is_some() && config.kind != crate::model::DbKind::Sqlite {
        let pw = match &secrets.db_password {
            Some(p) => Some(p.clone()).filter(|p| !p.is_empty()),
            None => secrets::get(&config.id, secrets::DB_PASSWORD).await?,
        };
        let expect = team::sync::expect_for(base_rev, server.share.as_ref(), force);
        let mut updated = server.clone();
        updated.share = Some(publish(state, &server, None, Some((config.clone(), pw)), None, expect).await?);
        state.store.upsert_server(&updated).await?;
    }
    secrets::apply(&config.id, secrets::DB_PASSWORD, &secrets.db_password).await?;
    state.store.upsert(&config).await?;
    // Settings changed: drop the open handle so the next use reconnects.
    state.close_connection(&config.id).await;
    state.store.get(&config.id).await
}

#[tauri::command]
pub async fn delete_connection(state: State<'_, AppState>, id: String, force: Option<bool>, base_rev: Option<String>) -> CmdResult<()> {
    let _team = state.team_lock.lock().await;
    // On a shared server the resource is removed for the whole team (the UI asks first).
    if let Some(c) = state.store.find(&id).await?
        && let Some(mut server) = state.store.find_server(&c.server_id).await?
        && server.share.is_some()
    {
        let expect = team::sync::expect_for(base_rev.as_deref(), server.share.as_ref(), force.unwrap_or(false));
        server.share = Some(publish(&state, &server, None, None, Some(&id), expect).await?);
        state.store.upsert_server(&server).await?;
    }
    state.close_connection(&id).await;
    secrets::delete(&id, secrets::DB_PASSWORD).await?;
    state.store.delete(&id).await?;
    let _ = crate::nodered::forget(&state.store, &id).await;
    Ok(())
}

/// Tests a (possibly unsaved) resource on its saved server, without keeping it open.
#[tauri::command]
pub async fn test_connection(
    state: State<'_, AppState>,
    config: ConnectionConfig,
    secrets: SecretsInput,
) -> CmdResult<TestResult> {
    let secrets = state.with_copied_secrets(secrets).await?;
    let config = match state.store.find_server(&config.server_id).await? {
        Some(s) => s.flatten(&config),
        None => config,
    };
    let resolved = state.secrets_for(&config, &secrets).await?;
    let via_ssh = config.ssh.is_some();
    let start = Instant::now();
    if config.kind.is_files() {
        let fs = crate::files::open(state.ssh.clone(), &config, resolved, false).await?;
        fs.list(&fs.info().start).await?;
        return Ok(TestResult { server_version: fs.info().server, latency_ms: start.elapsed().as_millis(), via_ssh });
    }
    let mut config = config;
    // Node-RED: the fixed port may be taken by the open resource itself; any port tests the same.
    if let Some(o) = config.nodered.as_mut() {
        o.local_port = 0;
    }
    let conn = drivers::open(state.ssh.clone(), config, resolved).await?;
    let latency_ms = start.elapsed().as_millis();
    let server_version = conn.server_version.clone();
    conn.close().await;
    Ok(TestResult { server_version, latency_ms, via_ssh })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInfo {
    pub id: String,
    pub server_version: String,
}

#[tauri::command]
pub async fn open_connection(state: State<'_, AppState>, id: String) -> CmdResult<OpenInfo> {
    let config = state.store.get(&id).await?;
    if config.kind.is_files() {
        let fs = state.open_fs(&id).await?;
        return Ok(OpenInfo { id, server_version: fs.info().server });
    }
    let c = state.open_connection(&id).await?;
    Ok(OpenInfo { id, server_version: c.server_version.clone() })
}

#[tauri::command]
pub async fn close_connection(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state.close_connection(&id).await;
    Ok(())
}

#[tauri::command]
pub async fn list_open(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let mut ids: Vec<String> = state.open.read().await.keys().cloned().collect();
    // File resources (SFTP, S3) still alive. Not the `ssh:` views of database connections, nor
    // the File tool of a server: that session stays open for speed but is not «connected».
    let files: Vec<String> = state.files.read().await.iter().filter(|(k, h)| !k.starts_with(crate::files::SSH_PREFIX) && !h.is_closed()).map(|(k, _)| k.clone()).collect();
    for k in files {
        if state.store.find_server(&k).await?.is_none() {
            ids.push(k);
        }
    }
    // Servers with a terminal open or a tunnel on.
    for id in state.terms.conn_ids().into_iter().chain(state.tunnels.server_ids()) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Saves the tunnels of a server («Tunnel» tool), for the team too when the server is shared.
/// Tunnels on whose settings changed (or that were removed) are switched off.
#[tauri::command]
pub async fn server_tunnels_save(
    state: State<'_, AppState>,
    server_id: String,
    tunnels: Vec<crate::model::TunnelDef>,
    base_rev: Option<String>,
    force: Option<bool>,
) -> CmdResult<ServerConfig> {
    Ok(save_tunnels(&state, &server_id, tunnels, base_rev.as_deref(), force.unwrap_or(false)).await?)
}

/// Saves the whole tunnel list of a server (the «Tunnel» tool, or a `propose_tunnel` approved by
/// the user), for the team too when the server is shared.
pub async fn save_tunnels(state: &AppState, server_id: &str, mut tunnels: Vec<crate::model::TunnelDef>, base_rev: Option<&str>, force: bool) -> anyhow::Result<ServerConfig> {
    crate::tunnels::validate(&mut tunnels)?;
    let _team = state.team_lock.lock().await;
    let mut server = state.store.get_server(server_id).await?;
    server.tunnels = tunnels;
    if server.share.is_some() {
        let expect = team::sync::expect_for(base_rev, server.share.as_ref(), force);
        server.share = Some(publish(state, &server, None, None, None, expect).await?);
    }
    state.store.upsert_server(&server).await?;
    state.tunnels.stop_changed(&server.id, &server.tunnels).await;
    Ok(server)
}

/// Accepts the host key shown to the user after a HostKeyUnknown error.
#[tauri::command]
pub async fn trust_host_key(state: State<'_, AppState>, host: String, port: u16) -> CmdResult<()> {
    Ok(state.ssh.trust_pending(&host, port)?)
}

#[tauri::command]
pub async fn has_secrets(state: State<'_, AppState>, id: String) -> CmdResult<(bool, bool)> {
    // The SSH secret of a resource is its server's.
    let server = state.store.find(&id).await?.map(|c| c.server_id).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone());
    Ok((
        secrets::get(&id, secrets::DB_PASSWORD).await?.is_some(),
        secrets::get(&server, secrets::SSH_SECRET).await?.is_some(),
    ))
}

// ---------- Phase 2: schema, data, queries ----------

use crate::drivers::edit::{EditResult, RowEdit};
use crate::drivers::meta::{BrowseOptions, BrowseResult, DbObject, SchemaList, TableInfo};
use crate::drivers::sql::{QueryOutput, ResultSet};

#[tauri::command]
pub async fn list_databases(state: State<'_, AppState>, id: String) -> CmdResult<SchemaList> {
    Ok(state.get_open(&id).await?.list_databases().await?)
}

#[tauri::command]
pub async fn switch_database(state: State<'_, AppState>, id: String, database: String) -> CmdResult<()> {
    Ok(state.switch_database(&id, &database).await?)
}

#[tauri::command]
pub async fn list_schemas(state: State<'_, AppState>, id: String) -> CmdResult<SchemaList> {
    Ok(state.get_open(&id).await?.list_schemas().await?)
}

#[tauri::command]
pub async fn list_objects(state: State<'_, AppState>, id: String, schema: String) -> CmdResult<Vec<DbObject>> {
    Ok(state.get_open(&id).await?.list_objects(&schema).await?)
}

#[tauri::command]
pub async fn describe_table(state: State<'_, AppState>, id: String, schema: String, table: String) -> CmdResult<TableInfo> {
    Ok(state.get_open(&id).await?.describe_table(&schema, &table).await?)
}

#[tauri::command]
pub async fn object_ddl(state: State<'_, AppState>, id: String, schema: String, name: String, kind: String) -> CmdResult<String> {
    Ok(state.get_open(&id).await?.object_ddl(&schema, &name, &kind).await?)
}

#[tauri::command]
pub async fn browse_table(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    table: String,
    options: BrowseOptions,
) -> CmdResult<BrowseResult> {
    Ok(state.get_open(&id).await?.browse_table(&schema, &table, &options).await?)
}

#[tauri::command]
pub async fn count_rows(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    table: String,
    filter: Option<String>,
) -> CmdResult<String> {
    Ok(state.get_open(&id).await?.count_rows(&schema, &table, filter.as_deref()).await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn run_query(
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
    session_id: String,
    schema: Option<String>,
    sql: String,
    limit: Option<usize>,
    query_id: String,
) -> CmdResult<QueryOutput> {
    crate::windows::own_session(window.label(), &id, &session_id);
    // USE only switches database: not a change.
    let is_use = sql.trim_start().get(..4).is_some_and(|w| w.eq_ignore_ascii_case("use ")) && !sql.trim().trim_end_matches(';').contains(';');
    let writes = !crate::sinlog::multi::is_read_only(&sql) && !is_use;
    if writes {
        writable(&state, &id).await?;
    }
    // «Annulla»: rows of single-table UPDATE / DELETE statements, before they run (production only).
    let production = writes && state.store.get(&id).await.is_ok_and(|c| c.production);
    let (taken, undo_notes) = if production {
        let conn = state.get_open(&id).await?;
        let def = schema.clone().filter(|s| !s.is_empty()).or_else(|| conn.config.database.clone()).unwrap_or_default();
        let (targets, others) = crate::drivers::snapshot::targets(&sql, &def);
        let (taken, mut notes) = snapshots_before(&state, &id, &targets).await;
        notes.extend(others.into_iter().map(|o| format!("«{o}…»: forma non supportata (JOIN, sottoquery, LIMIT)")));
        (taken, notes)
    } else {
        (vec![], vec![])
    };
    let conn = state.get_open(&id).await?;
    let out = conn
        .run_query(&session_id, schema.clone(), sql.clone(), limit.unwrap_or(1000).clamp(1, 100_000), &query_id)
        .await?;
    let rows: usize = out.results.iter().map(|r| r.rows.len()).sum();
    if writes {
        let detail = if undo_notes.is_empty() { sql.clone() } else { format!("{sql}\n-- Non annullabile: {}", undo_notes.join("; ")) };
        let log = prod_log(&state, &id, "SQL", &detail, out.error.clone()).await;
        keep_snapshots(&state, log, &id, &taken).await;
    }
    // Best effort: history must never break a query.
    let _ = state
        .store
        .add_history(&id, &sql, schema.as_deref(), out.elapsed_ms as i64, rows as i64, out.error.as_deref())
        .await;
    Ok(out)
}

#[tauri::command]
pub async fn cancel_query(state: State<'_, AppState>, id: String, query_id: String) -> CmdResult<bool> {
    Ok(state.get_open(&id).await?.cancel_query(&query_id).await?)
}

/// Oracle: autocommit of an editor tab.
#[tauri::command]
pub async fn set_autocommit(state: State<'_, AppState>, id: String, session_id: String, on: bool) -> CmdResult<()> {
    Ok(state.get_open(&id).await?.set_autocommit(&session_id, on).await?)
}

/// Oracle: COMMIT (true) or ROLLBACK (false) of an editor tab.
#[tauri::command]
pub async fn end_transaction(state: State<'_, AppState>, id: String, session_id: String, commit: bool) -> CmdResult<()> {
    Ok(state.get_open(&id).await?.end_transaction(&session_id, commit).await?)
}

#[tauri::command]
pub async fn close_session(state: State<'_, AppState>, id: String, session_id: String) -> CmdResult<()> {
    if let Some(c) = state.open.read().await.get(&id).cloned() {
        c.close_session(&session_id).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn preview_edits(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    table: String,
    edits: Vec<RowEdit>,
) -> CmdResult<Vec<String>> {
    Ok(state.get_open(&id).await?.preview_edits(&schema, &table, &edits).await?)
}

#[tauri::command]
pub async fn apply_edits(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    table: String,
    edits: Vec<RowEdit>,
) -> CmdResult<EditResult> {
    writable(&state, &id).await?;
    // «Annulla»: the rows updated or deleted, by primary key, just before the change (production only).
    let kind = state.store.get(&id).await?.kind;
    let keys: Vec<String> = edits
        .iter()
        .filter_map(|e| match e {
            RowEdit::Update { key, .. } | RowEdit::Delete { key } => Some(format!("({})", crate::drivers::snapshot::key_where(kind, key))),
            RowEdit::Insert { .. } => None,
        })
        .collect();
    let targets = if keys.is_empty() { vec![] } else { vec![(schema.clone(), table.clone(), keys.join(" OR "))] };
    let (taken, notes) = snapshots_before(&state, &id, &targets).await;
    let r: CmdResult<EditResult> = async { Ok(state.get_open(&id).await?.apply_edits(&schema, &table, &edits).await?) }.await;
    let note = if notes.is_empty() { String::new() } else { format!("\nNon annullabile: {}", notes.join("; ")) };
    let log = prod_log(&state, &id, "Modifica righe", format!("{schema}.{table}: {} modifiche dalla griglia{note}", edits.len()), r.as_ref().err().map(|e| e.to_string())).await;
    if r.is_ok() {
        keep_snapshots(&state, log, &id, &taken).await;
    }
    r
}

/// The rows saved before a change of the production log (for «Annulla»).
#[tauri::command]
pub async fn prod_snapshots(state: State<'_, AppState>, log_id: i64) -> CmdResult<Vec<crate::store::SnapshotRow>> {
    Ok(state.store.snapshots_of(log_id).await?)
}

async fn restore_plan(state: &AppState, snapshot_id: i64) -> CmdResult<(crate::store::SnapshotRow, Vec<RowEdit>)> {
    let row = state.store.snapshot(snapshot_id).await?;
    let open = state.get_open(&row.conn_id).await?;
    let s = &row.snapshot;
    let cols = open.columns(&s.schema, &s.table).await?;
    let present = crate::drivers::snapshot::existing_keys(&open, s).await?;
    let edits = crate::drivers::snapshot::restore_edits(s, &cols, |k| present.contains(k))?;
    Ok((row, edits))
}

/// The statements that put the rows back as they were (UPDATE or INSERT), for the confirmation.
#[tauri::command]
pub async fn snapshot_restore_preview(state: State<'_, AppState>, snapshot_id: i64) -> CmdResult<Vec<String>> {
    let (row, edits) = restore_plan(&state, snapshot_id).await?;
    let open = state.get_open(&row.conn_id).await?;
    Ok(open.preview_edits(&row.snapshot.schema, &row.snapshot.table, &edits).await?)
}

/// Puts the rows back as they were before the change, in one transaction.
#[tauri::command]
pub async fn snapshot_restore(state: State<'_, AppState>, snapshot_id: i64) -> CmdResult<EditResult> {
    let (row, edits) = restore_plan(&state, snapshot_id).await?;
    writable(&state, &row.conn_id).await?;
    let s = &row.snapshot;
    let r = async { Ok(state.get_open(&row.conn_id).await?.apply_edits(&s.schema, &s.table, &edits).await?) }.await;
    let r = logged(&state, &row.conn_id, "Ripristino righe", format!("{}.{}: {} righe come prima della modifica", s.schema, s.table, edits.len()), r).await;
    if r.is_ok() {
        state.store.mark_restored(snapshot_id).await?;
    }
    r
}

#[tauri::command]
pub async fn list_users(state: State<'_, AppState>, id: String) -> CmdResult<ResultSet> {
    Ok(classic(&state, &id, "Gestione utenti").await?.list_users().await?)
}

#[tauri::command]
pub async fn user_caps(state: State<'_, AppState>, id: String) -> CmdResult<crate::drivers::users::UserCaps> {
    Ok(classic(&state, &id, "Gestione utenti").await?.user_caps().await?)
}

#[tauri::command]
pub async fn user_privileges(state: State<'_, AppState>, id: String, user: String, host: String) -> CmdResult<crate::drivers::users::UserPrivileges> {
    Ok(classic(&state, &id, "Gestione utenti").await?.user_privileges(&user, &host).await?)
}

#[tauri::command]
pub async fn preview_user_ops(state: State<'_, AppState>, id: String, ops: Vec<crate::drivers::users::UserOp>) -> CmdResult<Vec<crate::drivers::users::Statement>> {
    Ok(classic(&state, &id, "Gestione utenti").await?.preview_user_ops(&ops).await?)
}

#[tauri::command]
pub async fn apply_user_ops(state: State<'_, AppState>, id: String, ops: Vec<crate::drivers::users::UserOp>) -> CmdResult<usize> {
    writable(&state, &id).await?;
    let r = async { Ok(classic(&state, &id, "Gestione utenti").await?.apply_user_ops(&ops).await?) }.await;
    logged(&state, &id, "Utenti e permessi", format!("{} operazioni", ops.len()), r).await
}

#[tauri::command]
pub async fn user_grants(state: State<'_, AppState>, id: String, user: String, host: String) -> CmdResult<ResultSet> {
    Ok(classic(&state, &id, "Gestione utenti").await?.user_grants(&user, &host).await?)
}

#[tauri::command]
pub async fn list_processes(state: State<'_, AppState>, id: String) -> CmdResult<ResultSet> {
    Ok(state.get_open(&id).await?.list_processes().await?)
}

// ---------- Phase 3: Redis ----------

use crate::drivers::kv::{ConsoleOutput, DbList, KeyDetail, RBytes, Reply, ScanPage};

#[tauri::command]
pub async fn redis_databases(state: State<'_, AppState>, id: String) -> CmdResult<DbList> {
    Ok(state.get_open(&id).await?.redis()?.databases().await?)
}

#[tauri::command]
pub async fn redis_info(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    Ok(state.get_open(&id).await?.redis()?.info().await?)
}

#[tauri::command]
pub async fn redis_scan(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    cursor: String,
    pattern: String,
    kind: Option<String>,
    count: Option<usize>,
) -> CmdResult<ScanPage> {
    let c = state.get_open(&id).await?;
    let count = count.unwrap_or(500).clamp(1, 10_000);
    Ok(c.redis()?.scan(db, &cursor, &pattern, kind.as_deref(), count).await?)
}

#[tauri::command]
pub async fn redis_get(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    key: RBytes,
    cursor: Option<String>,
    count: Option<usize>,
) -> CmdResult<KeyDetail> {
    let c = state.get_open(&id).await?;
    let cursor = cursor.unwrap_or_else(|| "0".into());
    Ok(c.redis()?.get(db, &key, &cursor, count.unwrap_or(500)).await?)
}

/// Runs a command given as exact arguments (editors in the UI).
#[tauri::command]
pub async fn redis_exec(state: State<'_, AppState>, id: String, db: i64, args: Vec<RBytes>) -> CmdResult<Reply> {
    let c = state.get_open(&id).await?;
    let args = args.iter().map(|a| a.bytes()).collect::<anyhow::Result<Vec<_>>>()?;
    let name = args.first().map(|a| String::from_utf8_lossy(a).into_owned()).unwrap_or_default();
    if !redis_read_only(&name) {
        writable(&state, &id).await?;
    }
    let r = async { Ok(c.redis()?.exec(db, &args).await?) }.await;
    if !redis_read_only(&name) {
        let line: Vec<String> = args.iter().take(4).map(|a| String::from_utf8_lossy(&a[..a.len().min(200)]).into_owned()).collect();
        return logged(&state, &id, "Redis", format!("db {db}: {}", line.join(" ")), r).await;
    }
    r
}

#[tauri::command]
pub async fn redis_console(state: State<'_, AppState>, id: String, db: i64, line: String) -> CmdResult<ConsoleOutput> {
    if !redis_read_only(line.split_whitespace().next().unwrap_or("")) {
        writable(&state, &id).await?;
    }
    let r = async { Ok(state.get_open(&id).await?.redis()?.console(db, &line).await?) }.await;
    if !redis_read_only(line.split_whitespace().next().unwrap_or("")) {
        return logged(&state, &id, "Redis (console)", format!("db {db}: {line}"), r).await;
    }
    r
}

#[tauri::command]
pub async fn redis_monitor_start(
    state: State<'_, AppState>,
    id: String,
    monitor_id: String,
    channel: tauri::ipc::Channel<Vec<String>>,
) -> CmdResult<()> {
    let c = state.get_open(&id).await?;
    c.redis()?.start_monitor(monitor_id, move |lines| channel.send(lines).is_ok()).await?;
    Ok(())
}

#[tauri::command]
pub async fn redis_monitor_stop(state: State<'_, AppState>, id: String, monitor_id: String) -> CmdResult<bool> {
    let open = state.open.read().await.get(&id).cloned();
    Ok(match open {
        Some(c) => c.redis()?.stop_monitor(&monitor_id),
        None => false,
    })
}

// ---------- Phase 4: dump, restore, export, copy ----------

use crate::drivers::copy::{CopyRequest, QuickCopyRequest};
use crate::drivers::dump::{DumpRequest, RestoreRequest};
use crate::drivers::export::ExportRequest;
use crate::jobs::{Emit, JobEvent, Progress};
use tauri::ipc::Channel;
use tauri::Manager;

/// Runs `work` in the background as job `job_id`, reporting through `channel`.
fn spawn_job<F, Fut>(app: tauri::AppHandle, job_id: String, channel: Channel<JobEvent>, work: F)
where
    F: FnOnce(tokio_util::sync::CancellationToken, Progress) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<(Progress, Option<String>, String)>> + Send + 'static,
{
    let emit: Emit = Arc::new(move |e| {
        let _ = channel.send(e);
    });
    let state = app.state::<AppState>();
    let cancel = state.jobs.start(&job_id);
    let p = Progress::new(emit.clone());
    tauri::async_runtime::spawn(async move {
        match work(cancel, p).await {
            Ok((p, path, warnings)) => p.done(path, warnings),
            Err(e) => emit(JobEvent::Failed { message: format!("{e:#}") }),
        }
        app.state::<AppState>().jobs.finish(&job_id);
    });
}

use std::sync::Arc;

#[tauri::command]
pub async fn dump_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    request: DumpRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    let secrets = state.resolve_secrets(&id, &SecretsInput::default()).await?;
    let pool = state.ssh.clone();
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        use drivers::dump::DumpFormat;
        use drivers::export::ExportFormat;
        let zip = match request.format {
            DumpFormat::CsvZip => Some(ExportFormat::Csv),
            DumpFormat::JsonZip => Some(ExportFormat::Json),
            _ => None,
        };
        let w = match zip {
            Some(f) => {
                let sep = request.separator.clone().unwrap_or_default();
                let tables = if request.tables.is_empty() {
                    open.list_objects(&request.schema).await?.into_iter().filter(|o| o.kind == "table").map(|o| o.name).collect()
                } else {
                    request.tables.clone()
                };
                drivers::export::export_tables_zip(open.clone(), &request.schema, &tables, f, &sep, &request.path, cancel, &mut p).await?;
                String::new()
            }
            None => {
                open.config.kind.require_classic("Dump")?;
                drivers::dump::dump(&pool, &open, &secrets, &request, cancel, &mut p).await?
            }
        };
        Ok((p, Some(request.path.clone()), w))
    });
    Ok(())
}

#[tauri::command]
pub async fn restore_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    request: RestoreRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &id).await?;
    let open = classic(&state, &id, "Ripristino").await?;
    let secrets = state.resolve_secrets(&id, &SecretsInput::default()).await?;
    let pool = state.ssh.clone();
    prod_log(&state, &id, "Ripristino avviato", format!("{} → {}", request.path, request.schema), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let w = drivers::dump::restore(&pool, &open, &secrets, &request, cancel, &mut p).await?;
        Ok((p, None, w))
    });
    Ok(())
}

#[tauri::command]
pub async fn export_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    request: ExportRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let path = request.path.clone();
        drivers::export::export(open, request, cancel, &mut p).await?;
        Ok((p, Some(path), String::new()))
    });
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn copy_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    target_id: String,
    job_id: String,
    request: CopyRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &target_id).await?;
    let source = classic(&state, &id, "Copia tra connessioni").await?;
    let target = classic(&state, &target_id, "Copia tra connessioni").await?;
    prod_log(&state, &target_id, "Copia avviata", format!("da {}", source.config.name), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        drivers::copy::copy(source, target, request, cancel, &mut p).await?;
        Ok((p, None, String::new()))
    });
    Ok(())
}

/// Quick copy (drag & drop, context menu): one or more tables, or selected rows,
/// columns mapped by name, conflicts skipped or updated.
#[tauri::command]
pub async fn quick_copy_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    target_id: String,
    job_id: String,
    request: QuickCopyRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &target_id).await?;
    let source = classic(&state, &id, "Copia tra connessioni").await?;
    let target = classic(&state, &target_id, "Copia tra connessioni").await?;
    prod_log(&state, &target_id, "Copia rapida avviata", format!("da {}", source.config.name), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let notes = drivers::copy::quick_copy(source, target, request, cancel, &mut p).await?;
        Ok((p, None, notes))
    });
    Ok(())
}

/// Row-level comparison of a table on two connections; progress on `channel`,
/// cancellable with job_cancel(job_id).
#[tauri::command]
pub async fn data_diff(
    state: State<'_, AppState>,
    a: String,
    b: String,
    job_id: String,
    request: drivers::datadiff::DataDiffRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<drivers::datadiff::DataDiff> {
    let (ca, cb) = (classic(&state, &a, "Confronto").await?, classic(&state, &b, "Confronto").await?);
    let emit: Emit = Arc::new(move |e| {
        let _ = channel.send(e);
    });
    let cancel = state.jobs.start(&job_id);
    let mut p = Progress::new(emit);
    let r = drivers::datadiff::data_diff(ca, cb, request, cancel, &mut p).await;
    state.jobs.finish(&job_id);
    Ok(r?)
}

/// «Info» tab of a table (size, dates, auto-increment, indexes, activity, recent rows).
#[tauri::command]
pub async fn table_info(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    table: String,
    small_bytes: u64,
    force: bool,
) -> CmdResult<drivers::tableinfo::TableStats> {
    Ok(state.get_open(&id).await?.table_stats(&schema, &table, small_bytes, force).await?)
}

#[tauri::command]
pub async fn table_daily_counts(state: State<'_, AppState>, id: String, schema: String, table: String, column: String, days: u32) -> CmdResult<Vec<(String, u64)>> {
    Ok(state.get_open(&id).await?.daily_counts(&schema, &table, &column, days.clamp(1, 366)).await?)
}

#[tauri::command]
pub async fn job_cancel(state: State<'_, AppState>, job_id: String) -> CmdResult<bool> {
    Ok(state.jobs.cancel(&job_id))
}

// ---------- Phase 5: SinLog tools ----------

use crate::sinlog::diff::SchemaDiff;
use crate::sinlog::host::{LogSource, ServerOverview};
use crate::sinlog::multi::{DashboardCheck, MultiResult, PerConnection, ReplicaStatus};
use crate::sinlog::queues::{FailedPage, QueueSummary};

#[tauri::command]
pub async fn server_overview(state: State<'_, AppState>, id: String) -> CmdResult<ServerOverview> {
    if crate::localenv::is_local(&id) {
        let o = crate::sinlog::host::overview_on(&crate::sinlog::runner::Runner::Local).await?;
        crate::sinlog::docker::remember(&state.store, crate::localenv::LOCAL_ID, o.docker.is_some(), None).await;
        return Ok(o);
    }
    let (config, target) = state.ssh_target(&id).await?;
    let o = crate::sinlog::host::overview(&state.ssh, &target).await?;
    let server = if config.server_id.is_empty() { &config.id } else { &config.server_id };
    crate::sinlog::docker::remember(&state.store, server, o.docker.is_some(), None).await;
    Ok(o)
}

/// Streams a systemd unit's journal (or the Laravel log); stop with `job_cancel(streamId)`.
#[tauri::command]
pub async fn logs_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    stream_id: String,
    source: LogSource,
    lines: Option<u32>,
    app_path: Option<String>,
    channel: Channel<Vec<String>>,
) -> CmdResult<()> {
    use crate::sinlog::{host, runner::Runner};
    let chosen = app_path.filter(|p| !p.trim().is_empty());
    // Questo Mac: only the containers' logs (no journal, no Laravel app of its own).
    let (runner, app_path) = if crate::localenv::is_local(&id) {
        if !matches!(source, host::LogSource::Docker { .. }) {
            return Err(crate::error::AppError::other("su Questo Mac si leggono solo i log dei container".to_string()));
        }
        (Runner::Local, None)
    } else {
        let (config, target) = state.ssh_target(&id).await?;
        (Runner::Ssh(state.ssh.get(&target).await?), chosen.or(config.app_path))
    };
    let cmd = host::log_command(&source, app_path.as_deref(), lines.unwrap_or(200))?;
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        let r = host::stream_logs(runner, cmd, cancel, move |lines| ch.send(lines).is_ok()).await;
        if let Err(e) = r {
            let _ = channel.send(vec![format!("[errore] {e:#}")]);
        }
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

/// «Timeline» of a server between two instants (RFC 3339); `git` adds the app's commits read over SSH.
#[tauri::command]
pub async fn server_timeline(state: State<'_, AppState>, server_id: String, from: String, to: String, git: bool) -> CmdResult<crate::sinlog::timeline::Timeline> {
    let p = |s: &str| chrono::DateTime::parse_from_rfc3339(s).map(|d| d.with_timezone(&chrono::Utc)).map_err(|e| anyhow::anyhow!("data non valida «{s}»: {e}"));
    Ok(crate::sinlog::timeline::build(&state, &server_id, p(&from)?, p(&to)?, git).await?)
}

/// App folder for the log explorer: the one given (a resource's own app) or the server's.
async fn log_app(state: &AppState, server_id: &str, app: Option<String>) -> CmdResult<Option<String>> {
    if let Some(a) = app.filter(|a| !a.trim().is_empty()) {
        return Ok(Some(a));
    }
    Ok(state.store.get_server(server_id).await?.app_path)
}

async fn log_ssh(state: &AppState, server_id: &str) -> CmdResult<Arc<crate::ssh::SshSession>> {
    let (_, target) = state.ssh_target(server_id).await?;
    let ssh = tokio::time::timeout(std::time::Duration::from_secs(20), state.ssh.get(&target))
        .await
        .map_err(|_| crate::error::AppError::other("il server non risponde in SSH da 20 secondi".to_string()))??;
    Ok(ssh)
}

/// Laravel errors and warnings of the last days, grouped.
#[tauri::command]
pub async fn logs_errors(state: State<'_, AppState>, server_id: String, days: u32, app: Option<String>) -> CmdResult<crate::sinlog::logs::LaravelErrors> {
    let app = log_app(&state, &server_id, app).await?;
    let ssh = log_ssh(&state, &server_id).await?;
    Ok(crate::sinlog::logs::laravel_errors(&ssh, app.as_deref(), days).await?)
}

/// Lines matching a text in the logs of the last days (newest first), or the last lines when `pattern` is empty.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn logs_find(
    state: State<'_, AppState>,
    server_id: String,
    kind: crate::sinlog::logs::LogKind,
    pattern: String,
    regex: bool,
    days: u32,
    limit: u32,
    app: Option<String>,
) -> CmdResult<String> {
    let app = log_app(&state, &server_id, app).await?;
    let ssh = log_ssh(&state, &server_id).await?;
    let cmd = if pattern.trim().is_empty() {
        crate::sinlog::logs::tail_command(&kind, app.as_deref(), limit)?
    } else {
        crate::sinlog::logs::search_command(&kind, app.as_deref(), pattern.trim(), regex, days, limit)?
    };
    let text = crate::sinlog::logs::run(&ssh, &cmd).await?;
    Ok(if kind == crate::sinlog::logs::LogKind::Caddy { crate::sinlog::logs::compact_caddy(&text) } else { text })
}

/// Statistics of the web server's access log (Caddy, else nginx; newest `lines` requests).
#[tauri::command]
pub async fn logs_web_stats(state: State<'_, AppState>, server_id: String, lines: u32) -> CmdResult<crate::sinlog::logs::AccessStats> {
    let ssh = log_ssh(&state, &server_id).await?;
    Ok(crate::sinlog::logs::web_stats(&ssh, lines).await?)
}

/// Live CPU, memory, network and disk of a server (a point every 2 s); stop with `job_cancel(streamId)`.
#[tauri::command]
pub async fn host_live_start(app: tauri::AppHandle, state: State<'_, AppState>, id: String, stream_id: String, channel: Channel<crate::sinlog::live::LivePoint>) -> CmdResult<()> {
    let runner = if crate::localenv::is_local(&id) {
        crate::sinlog::runner::Runner::Local
    } else {
        let (_, target) = state.ssh_target(&id).await?;
        crate::sinlog::runner::Runner::Ssh(state.ssh.get(&target).await?)
    };
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        if let Err(e) = crate::sinlog::live::stream(runner, cancel, move |p| ch.send(p).is_ok()).await {
            log::warn!("grafici dal vivo: {e:#}");
        }
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

/// Questo Mac: `brew services start|stop|restart <name>` (Host → Servizi).
#[tauri::command]
pub async fn local_service_action(name: String, action: String) -> CmdResult<String> {
    Ok(crate::sinlog::machost::service_action(&name, &action).await?)
}

/// «CPU e memoria»: processes grouped by owner, CPU and memory split and advisories, a frame
/// every 3 s until `job_cancel(streamId)`. `id` "local" is this computer.
#[tauri::command]
pub async fn procs_start(app: tauri::AppHandle, state: State<'_, AppState>, id: String, stream_id: String, channel: Channel<crate::sinlog::procs::ProcEvent>) -> CmdResult<()> {
    use crate::sinlog::procs::{self, ProcEvent};
    let target = if crate::localenv::is_local(&id) { None } else { Some(state.ssh_target(&id).await?.1) };
    let pool = state.ssh.clone();
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        let sink = move |e: ProcEvent| ch.send(e).is_ok();
        let r = match target {
            Some(t) => procs::stream_ssh(pool, t, cancel, sink).await,
            None => procs::stream_local(cancel, sink).await,
        };
        if let Err(e) = r {
            let _ = channel.send(ProcEvent::Error { message: format!("{e:#}") });
        }
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

#[tauri::command]
pub async fn queue_summary(state: State<'_, AppState>, id: String, schema: String) -> CmdResult<QueueSummary> {
    Ok(classic(&state, &id, "Code Laravel").await?.queue_summary(&schema).await?)
}

#[tauri::command]
pub async fn failed_jobs(
    state: State<'_, AppState>,
    id: String,
    schema: String,
    class: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> CmdResult<FailedPage> {
    let c = classic(&state, &id, "Code Laravel").await?;
    Ok(c.failed_jobs(&schema, class.as_deref(), limit.unwrap_or(100), offset.unwrap_or(0)).await?)
}

#[tauri::command]
pub async fn failed_retry(state: State<'_, AppState>, id: String, schema: String, ids: Vec<i64>) -> CmdResult<usize> {
    writable(&state, &id).await?;
    let r = async { Ok(classic(&state, &id, "Code Laravel").await?.retry_failed(&schema, &ids).await?) }.await;
    logged(&state, &id, "Job falliti", format!("riprova {} job ({schema})", ids.len()), r).await
}

#[tauri::command]
pub async fn failed_forget(state: State<'_, AppState>, id: String, schema: String, ids: Vec<i64>) -> CmdResult<u64> {
    writable(&state, &id).await?;
    let r = async { Ok(classic(&state, &id, "Code Laravel").await?.forget_failed(&schema, &ids).await?) }.await;
    logged(&state, &id, "Job falliti", format!("elimina {} job ({schema})", ids.len()), r).await
}

#[tauri::command]
pub async fn multi_query(state: State<'_, AppState>, ids: Vec<String>, sql: String, limit: Option<usize>) -> CmdResult<MultiResult> {
    use futures::StreamExt;
    let opened: Vec<(String, anyhow::Result<Arc<crate::drivers::OpenConnection>>)> = futures::stream::iter(ids)
        .map(|id| {
            let state = &state;
            async move {
                let r = classic(state, &id, "Query su più clienti").await;
                (id, r)
            }
        })
        .buffered(4)
        .collect()
        .await;
    let mut ok = vec![];
    let mut failed = vec![];
    for (id, r) in opened {
        match r {
            Ok(c) => ok.push(c),
            Err(e) => {
                let name = state.store.get(&id).await.map(|c| c.name).unwrap_or_else(|_| id.clone());
                failed.push(PerConnection { id, name, rows: 0, elapsed_ms: 0, error: Some(format!("{e:#}")), truncated: false });
            }
        }
    }
    let mut r = crate::sinlog::multi::multi_query(ok, &sql, limit.unwrap_or(1000).clamp(1, 100_000)).await;
    r.per_connection.extend(failed);
    Ok(r)
}

#[tauri::command]
pub async fn replica_status(state: State<'_, AppState>, id: String) -> CmdResult<ReplicaStatus> {
    Ok(crate::sinlog::multi::replica_status(&*classic(&state, &id, "Replica").await?).await?)
}

#[tauri::command]
pub async fn schema_diff(state: State<'_, AppState>, a: String, a_schema: String, b: String, b_schema: String) -> CmdResult<SchemaDiff> {
    let (ca, cb) = (classic(&state, &a, "Confronto").await?, classic(&state, &b, "Confronto").await?);
    Ok(crate::sinlog::diff::schema_diff(&ca, &a_schema, &cb, &b_schema).await?)
}

#[tauri::command]
pub async fn dashboard_check(state: State<'_, AppState>, id: String) -> CmdResult<DashboardCheck> {
    let t = std::time::Instant::now();
    match state.get_open(&id).await {
        Ok(open) => Ok(crate::sinlog::multi::dashboard_check(&state.ssh, &open, t.elapsed().as_millis(), true).await),
        Err(e) => Ok(crate::sinlog::health::finish(DashboardCheck { ok: false, latency_ms: t.elapsed().as_millis(), error: Some(format!("{e:#}")), ..Default::default() })),
    }
}

/// The same shell command on the SSH servers of several connections (output collected).
#[tauri::command]
pub async fn multi_exec(state: State<'_, AppState>, ids: Vec<String>, command: String, timeout_secs: Option<u64>) -> CmdResult<Vec<crate::sinlog::multicmd::ExecResult>> {
    if command.trim().is_empty() {
        return Err(crate::error::AppError::other("comando vuoto"));
    }
    let results = crate::sinlog::multicmd::multi_exec(&state, ids, command, timeout_secs.unwrap_or(60)).await;
    for r in &results {
        let err = r.error.clone().or_else(|| (r.exit_code != Some(0)).then(|| format!("uscita {}", r.exit_code.map_or("?".into(), |c| c.to_string()))));
        prod_log(&state, &r.id, "Comando su più server", &r.command, err).await;
    }
    Ok(results)
}

/// Round trip to an already open connection (status bar): ms, or an error when it dropped.
/// Where the desktop answers from this computer (the tunnel: 127.0.0.1:port), the resource opened first.
#[tauri::command]
pub async fn desktop_address(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    let c = state.open_connection(&id).await?;
    let d = c.desktop()?;
    Ok(format!("{}:{}", d.host, d.port))
}

/// WebSocket address of a VNC resource for noVNC (the resource opened first).
#[tauri::command]
pub async fn desktop_ws_url(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    let c = state.open_connection(&id).await?;
    Ok(c.desktop()?.ws_url().await?)
}

/// Writes the `.rdp` file of an RDP resource (the tunnel opened first) and opens it in Windows App.
#[tauri::command]
pub async fn desktop_open_rdp(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<String> {
    let c = state.open_connection(&id).await?;
    let d = c.desktop()?;
    let addr = format!("{}:{}", d.host, d.port);
    let name: String = c.config.name.chars().map(|ch| if ch.is_alphanumeric() || ch == '-' || ch == ' ' { ch } else { '_' }).collect();
    let dir = std::env::temp_dir().join("skipper-rdp");
    tokio::fs::create_dir_all(&dir).await.map_err(anyhow::Error::from)?;
    let path = dir.join(format!("{}.rdp", if name.trim().is_empty() { "desktop" } else { name.trim() }));
    tokio::fs::write(&path, crate::drivers::desktop::rdp_file(&addr, &c.config.username)).await.map_err(anyhow::Error::from)?;
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| crate::error::AppError::other(format!("Windows App non si apre ({e}): installala dall'App Store, poi riprova")))?;
    Ok(addr)
}

/// Password of a desktop resource (noVNC does the VNC login itself).
async fn desktop_password(state: &AppState, id: &str) -> anyhow::Result<String> {
    let config = state.store.get(id).await?;
    anyhow::ensure!(config.kind.is_desktop(), "«{}» non è un desktop remoto", config.name);
    Ok(state.secrets_for(&config, &SecretsInput::default()).await?.db_password.unwrap_or_default())
}

/// Counts of what the PC sent through the bridge (RDP), for the screen's «ⓘ» panel.
#[tauri::command]
pub async fn desktop_rdp_stats(state: State<'_, AppState>, id: String) -> CmdResult<crate::drivers::desktop::RdpStats> {
    let c = state.open_connection(&id).await?;
    let st = c.desktop()?.stats.lock().unwrap().clone();
    Ok(st)
}

/// The PC's pointer shape after `after` (its `seq`): answers at once if there is a newer one,
/// else waits up to 25 s for it (the screen asks again).
#[tauri::command]
pub async fn desktop_cursor(state: State<'_, AppState>, id: String, after: u64) -> CmdResult<crate::drivers::desktop::CursorShape> {
    let c = state.open_connection(&id).await?;
    let mut rx = c.desktop()?.cursor.subscribe();
    if rx.borrow().seq <= after {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(25), rx.changed()).await;
    }
    let shape = (**rx.borrow()).clone();
    Ok(shape)
}

/// What IronRDP's web client needs: the bridge (its token is the last segment, also the proxy
/// token), the PC as written in the resource, the user split from «DOMINIO\\utente», the password
/// (NLA runs in the client).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpSession {
    pub proxy_url: String,
    pub token: String,
    pub destination: String,
    pub username: String,
    pub domain: String,
    pub password: String,
}

#[tauri::command]
pub async fn desktop_rdp_session(state: State<'_, AppState>, id: String) -> CmdResult<RdpSession> {
    let c = state.open_connection(&id).await?;
    let d = c.desktop()?;
    let proxy_url = d.ws_url().await?;
    let token = proxy_url.rsplit('/').next().unwrap_or_default().to_string();
    let (domain, username) = match c.config.username.split_once('\\') {
        Some((d, u)) => (d.to_string(), u.to_string()),
        None => (String::new(), c.config.username.clone()),
    };
    Ok(RdpSession { proxy_url, token, destination: format!("{}:{}", d.real, d.real_port), username, domain, password: desktop_password(&state, &id).await? })
}

/// A file or folder dragged from the Finder onto a remote desktop, with the folders expanded.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DropEntry {
    pub path: String,
    pub name: String,
    /// Folder relative to the drop, with `\\` as on Windows (empty at the top).
    pub rel_dir: String,
    pub size: u64,
    pub is_dir: bool,
    pub modified_ms: i64,
}

const MAX_DROP_ENTRIES: usize = 10_000;

#[tauri::command]
pub async fn desktop_drop_list(paths: Vec<String>) -> CmdResult<Vec<DropEntry>> {
    fn walk(path: &std::path::Path, rel_dir: &str, out: &mut Vec<DropEntry>) -> anyhow::Result<()> {
        anyhow::ensure!(out.len() < MAX_DROP_ENTRIES, "troppi file trascinati (più di {MAX_DROP_ENTRIES})");
        let meta = std::fs::metadata(path)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        out.push(DropEntry { path: path.to_string_lossy().into_owned(), name: name.clone(), rel_dir: rel_dir.to_string(), size: if meta.is_dir() { 0 } else { meta.len() }, is_dir: meta.is_dir(), modified_ms });
        if meta.is_dir() {
            let inner = if rel_dir.is_empty() { name } else { format!("{rel_dir}\\{name}") };
            let mut children: Vec<_> = std::fs::read_dir(path)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            children.sort();
            for c in children {
                // Finder's own files are not sent.
                if c.file_name().is_some_and(|n| n == ".DS_Store") {
                    continue;
                }
                walk(&c, &inner, out)?;
            }
        }
        Ok(())
    }
    let out = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        for p in &paths {
            walk(std::path::Path::new(p), "", &mut out)?;
        }
        anyhow::Ok(out)
    })
    .await
    .map_err(anyhow::Error::from)??;
    Ok(out)
}

/// Bytes of a file dragged onto a remote desktop (sent to the PC by the web client).
#[tauri::command]
pub async fn desktop_read_file(path: String) -> CmdResult<tauri::ipc::Response> {
    let data = tokio::fs::read(&path).await.map_err(|e| anyhow::anyhow!("lettura di {path}: {e}"))?;
    Ok(tauri::ipc::Response::new(data))
}

/// A number that changes every time this Mac's clipboard changes (NSPasteboard changeCount): the
/// remote desktop sends the clipboard to the PC only when it is new, without reading it each time.
/// `None` elsewhere (the screen then compares the text).
#[tauri::command]
pub fn desktop_clipboard_stamp() -> Option<i64> {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        if pb.is_null() {
            return None;
        }
        let n: isize = msg_send![pb, changeCount];
        Some(n as i64)
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// The files copied in the Finder (⌘C), as paths: the remote desktop puts them in the PC's
/// clipboard, to paste in a folder with Ctrl+V. Empty when the clipboard has no files, and
/// elsewhere than macOS.
#[tauri::command]
pub fn desktop_clipboard_files() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        objc2::rc::autoreleasepool(|_| unsafe {
            use objc2::runtime::AnyObject;
            use objc2::{class, msg_send};
            use objc2_foundation::NSString;
            let mut out = Vec::new();
            let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
            if pb.is_null() {
                return out;
            }
            let items: *mut AnyObject = msg_send![pb, pasteboardItems];
            if items.is_null() {
                return out;
            }
            let kind = NSString::from_str("public.file-url");
            let n: usize = msg_send![items, count];
            for i in 0..n {
                let item: *mut AnyObject = msg_send![items, objectAtIndex: i];
                let s: *mut NSString = msg_send![item, stringForType: &*kind];
                if s.is_null() {
                    continue;
                }
                // Also a file reference (file:///.file/id=…): resolved to a path by NSURL.
                let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: s];
                if url.is_null() {
                    continue;
                }
                let file: *mut AnyObject = msg_send![url, filePathURL];
                if file.is_null() {
                    continue;
                }
                let path: *mut NSString = msg_send![file, path];
                if !path.is_null() {
                    out.push((*path).to_string());
                }
            }
            out
        })
    }
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// Saves a file received from a remote desktop. The body is the file; the headers say the name,
/// its folder inside the copied collection (`\\` separated) and the destination folder (empty =
/// Download). Folders copied on the PC are recreated; an existing file is never overwritten.
/// Returns where it was saved.
#[tauri::command]
pub async fn desktop_save_file(request: tauri::ipc::Request<'_>) -> CmdResult<String> {
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(crate::drivers::desktop::percent_decode).unwrap_or_default();
    let name = crate::drivers::desktop::safe_piece(&header("x-name"));
    let rel: Vec<String> = header("x-dir").split('\\').map(crate::drivers::desktop::safe_piece).filter(|p| !p.is_empty()).collect();
    let base = match header("x-dest") {
        d if !d.is_empty() => std::path::PathBuf::from(d),
        _ => dirs::download_dir().ok_or_else(|| anyhow::anyhow!("cartella Download non trovata"))?,
    };
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err(crate::error::AppError::other("contenuto del file mancante"));
    };
    if name.is_empty() {
        return Err(crate::error::AppError::other("nome del file non valido"));
    }
    let dir = rel.iter().fold(base, |d, p| d.join(p));
    tokio::fs::create_dir_all(&dir).await.map_err(anyhow::Error::from)?;
    let path = crate::drivers::desktop::free_name(&dir, &name);
    tokio::fs::write(&path, data).await.map_err(anyhow::Error::from)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn desktop_vnc_password(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    Ok(desktop_password(&state, &id).await?)
}

/// Copies the password of a desktop (Windows App does not take it from the `.rdp` file); the
/// clipboard is emptied after 30 s if it still holds it.
#[tauri::command]
pub async fn desktop_copy_password(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let pw = desktop_password(&state, &id).await?;
    if pw.is_empty() {
        return Ok(false);
    }
    app.clipboard().write_text(pw.clone()).map_err(anyhow::Error::from)?;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        if app.clipboard().read_text().is_ok_and(|t| t == pw) {
            let _ = app.clipboard().write_text(String::new());
        }
    });
    Ok(true)
}

#[tauri::command]
pub async fn ping_connection(state: State<'_, AppState>, id: String) -> CmdResult<u128> {
    let t = Instant::now();
    // SFTP / S3: a stat of the start folder on the open file system.
    if let Some(fs) = state.files.read().await.get(&id).cloned() {
        let start = fs.info().start;
        return match tokio::time::timeout(std::time::Duration::from_secs(10), fs.stat(&start)).await {
            Ok(Ok(_)) => Ok(t.elapsed().as_millis()),
            Ok(Err(e)) => Err(e.into()),
            Err(_) => Err(crate::error::AppError::other("nessuna risposta in 10 s")),
        };
    }
    let Some(conn) = state.open.read().await.get(&id).cloned() else {
        return Err(crate::error::AppError::other("non connessa"));
    };
    let ping = async {
        match &conn.handle {
            crate::drivers::DbHandle::Redis(r) => r.query::<String>(r.default_db, &redis::cmd("PING")).await.map(|_| ()),
            crate::drivers::DbHandle::Influx(h) => h.ping().await,
            crate::drivers::DbHandle::NodeRed(h) => h.ping().await,
            // A new connection could take the screen from whoever is on it (VNC panels with one viewer).
            crate::drivers::DbHandle::Desktop(_) => Ok(()),
            crate::drivers::DbHandle::Mqtt(m) => {
                let st = m.status();
                if st.connected { Ok(()) } else { Err(anyhow::anyhow!(st.error.unwrap_or_else(|| "riconnessione al broker in corso".into()))) }
            }
            _ => conn.fetch(if conn.config.kind == crate::model::DbKind::Oracle { "SELECT 1 FROM dual" } else { "SELECT 1" }.into(), 1).await.map(|_| ()),
        }
    };
    match tokio::time::timeout(std::time::Duration::from_secs(10), ping).await {
        Ok(Ok(())) => Ok(t.elapsed().as_millis()),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err(crate::error::AppError::other("nessuna risposta in 10 s")),
    }
}

// ---------- Production log ----------

/// Records an action on a production connection in the local log (nothing for the others). Best effort.
pub(crate) async fn prod_log(state: &AppState, id: &str, action: &str, detail: impl AsRef<str>, error: Option<String>) -> Option<i64> {
    let id = id.strip_prefix(crate::files::SSH_PREFIX).unwrap_or(id);
    let Ok(c) = state.store.get(id).await else { return None };
    if !c.production {
        return None;
    }
    let detail = detail.as_ref();
    let detail = if detail.len() > 4000 {
        let mut end = 4000;
        while !detail.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &detail[..end])
    } else {
        detail.to_string()
    };
    state.store.add_prod_log(id, &c.name, action, &detail, error.as_deref()).await.ok()
}

/// Rows about to change, on production only (where «Annulla» is offered): what was snapshotted and,
/// as text for the log, what could not be.
async fn snapshots_before(state: &AppState, id: &str, targets: &[(String, String, String)]) -> (Vec<crate::drivers::snapshot::Snapshot>, Vec<String>) {
    use crate::drivers::snapshot::{take, Outcome};
    let mut taken = vec![];
    let mut notes = vec![];
    let Ok(c) = state.store.get(id).await else { return (taken, notes) };
    if !c.production || targets.is_empty() {
        return (taken, notes);
    }
    let Ok(open) = state.get_open(id).await else { return (taken, notes) };
    for (schema, table, filter) in targets {
        match tokio::time::timeout(std::time::Duration::from_secs(20), take(&open, schema, table, filter)).await {
            Ok(Ok(Outcome::Taken(s))) => taken.push(s),
            Ok(Ok(Outcome::Empty)) => {}
            Ok(Ok(Outcome::NotUndoable(why))) => notes.push(format!("{table}: {why}")),
            Ok(Err(e)) => notes.push(format!("{table}: copia non riuscita ({e:#})")),
            Err(_) => notes.push(format!("{table}: copia delle righe oltre 20 secondi")),
        }
    }
    (taken, notes)
}

async fn keep_snapshots(state: &AppState, log_id: Option<i64>, id: &str, taken: &[crate::drivers::snapshot::Snapshot]) {
    if let Some(log) = log_id {
        for s in taken {
            let _ = state.store.add_snapshot(log, id, s).await;
        }
    }
}

/// Logs the outcome of a command result.
async fn logged<T>(state: &AppState, id: &str, action: &str, detail: impl AsRef<str>, r: CmdResult<T>) -> CmdResult<T> {
    prod_log(state, id, action, detail, r.as_ref().err().map(|e| e.to_string())).await;
    r
}

/// Redis commands that only read (anything else is logged on production).
fn redis_read_only(cmd: &str) -> bool {
    const READ: &[&str] = &[
        "GET", "MGET", "STRLEN", "GETRANGE", "EXISTS", "TYPE", "TTL", "PTTL", "EXPIRETIME", "KEYS", "SCAN", "DBSIZE", "INFO", "PING", "ECHO", "TIME",
        "SELECT", "HGET", "HMGET", "HGETALL", "HKEYS", "HVALS", "HLEN", "HEXISTS", "HSCAN", "HSTRLEN", "LRANGE", "LLEN", "LINDEX", "LPOS", "SMEMBERS",
        "SISMEMBER", "SMISMEMBER", "SCARD", "SSCAN", "SRANDMEMBER", "ZRANGE", "ZRANGEBYSCORE", "ZREVRANGE", "ZREVRANGEBYSCORE", "ZCARD", "ZSCORE",
        "ZRANK", "ZREVRANK", "ZCOUNT", "ZSCAN", "ZMSCORE", "XRANGE", "XREVRANGE", "XLEN", "XINFO", "MEMORY", "OBJECT", "DUMP", "CLIENT", "SLOWLOG",
        "CONFIG", "COMMAND", "LATENCY", "PUBSUB", "RANDOMKEY", "TOUCH", "BITCOUNT", "GETBIT", "PFCOUNT", "JSON.GET", "ROLE", "LASTSAVE",
    ];
    READ.contains(&cmd.to_ascii_uppercase().as_str())
}

#[tauri::command]
pub async fn prod_log_list(state: State<'_, AppState>, conn_id: Option<String>, search: String, limit: Option<i64>) -> CmdResult<Vec<crate::store::ProdLogEntry>> {
    Ok(state.store.list_prod_log(conn_id.as_deref(), &search, limit.unwrap_or(500).clamp(1, 5000)).await?)
}

#[tauri::command]
pub async fn prod_log_clear(state: State<'_, AppState>) -> CmdResult<u64> {
    Ok(state.store.clear_prod_log().await?)
}

// ---------- Background monitor ----------

#[tauri::command]
pub async fn monitor_status(state: State<'_, AppState>) -> CmdResult<crate::monitor::MonitorStatus> {
    Ok(state.monitor.status(&state).await?)
}

#[tauri::command]
pub async fn monitor_set_settings(app: tauri::AppHandle, state: State<'_, AppState>, settings: crate::monitor::MonitorSettings) -> CmdResult<()> {
    Ok(state.monitor.set_settings(&app, settings).await?)
}

/// «Barra dei menu»: the widgets shown next to Skipper's icon.
#[tauri::command]
pub async fn menubar_settings(state: State<'_, AppState>) -> CmdResult<crate::menubar::MenubarState> {
    Ok(crate::menubar::get(&state.store).await)
}

#[tauri::command]
pub async fn menubar_set_settings(state: State<'_, AppState>, settings: crate::menubar::MenubarSettings) -> CmdResult<crate::menubar::MenubarState> {
    Ok(crate::menubar::set(&state.store, settings).await?)
}

/// The panel of a menu bar widget: which one is open, the last hour and the last sample.
#[tauri::command]
pub fn menubar_panel_state() -> crate::menubar_panel::PanelState {
    crate::menubar_panel::state()
}

#[tauri::command]
pub fn menubar_panel_resize(app: tauri::AppHandle, height: f64) {
    crate::menubar_panel::resize(&app, height);
}

#[tauri::command]
pub fn menubar_panel_close(app: tauri::AppHandle) {
    crate::menubar_panel::close(&app);
}

/// «Apri CPU e memoria per app…» and the like, from the panel.
#[tauri::command]
pub fn menubar_panel_goto(app: tauri::AppHandle, target: String) {
    crate::menubar_panel::goto(&app, &target);
}

/// «Qualità della rete»: the squares of the network panel.
#[tauri::command]
pub fn menubar_netquality() -> crate::netquality::Quality {
    crate::netquality::quality()
}

/// The Claude panel's «Aggiorna»: `/usage` and the services read again now.
#[tauri::command]
pub fn menubar_claude_refresh() {
    crate::claudeusage::refresh();
}

/// Claude Code sessions on this Mac seen by the plugin's hooks (Home, «Claude Code»).
#[tauri::command]
pub fn claude_sessions_list() -> Vec<crate::claude_sessions::Session> {
    crate::claude_sessions::list()
}

/// Impostazioni → Barra dei menu, «Prova il pannello».
#[tauri::command]
pub fn menubar_panel_preview(app: tauri::AppHandle, kind: crate::menubar::Kind) {
    crate::menubar_panel::preview(&app, kind);
}

/// «Connessioni» of Questo Mac: the connections now (recorded in the history, new ones notified).
#[tauri::command]
pub async fn netwatch_snapshot(app: tauri::AppHandle) -> CmdResult<Vec<crate::netwatch::Conn>> {
    Ok(crate::netwatch::snapshot(&app).await?)
}

#[tauri::command]
pub async fn netwatch_history(state: State<'_, AppState>, search: String, limit: i64) -> CmdResult<Vec<crate::netwatch::HistRow>> {
    Ok(crate::netwatch::history(state.store.pool(), &search, limit).await?)
}

#[tauri::command]
pub async fn netwatch_settings(state: State<'_, AppState>) -> CmdResult<crate::netwatch::NetwatchState> {
    Ok(crate::netwatch::get(&state.store).await)
}

#[tauri::command]
pub async fn netwatch_set_settings(state: State<'_, AppState>, settings: crate::netwatch::NetwatchSettings) -> CmdResult<crate::netwatch::NetwatchState> {
    Ok(crate::netwatch::set(&state.store, settings).await?)
}

/// «Blocchi» of Questo Mac → Connessioni: the rules and what is applied.
#[tauri::command]
pub async fn netblock_state(state: State<'_, AppState>) -> CmdResult<crate::netblock::BlockState> {
    Ok(crate::netblock::state(&state.store).await)
}

/// Saves the rules without applying them («da applicare»).
#[tauri::command]
pub async fn netblock_save(state: State<'_, AppState>, rules: Vec<crate::netblock::Rule>) -> CmdResult<crate::netblock::BlockState> {
    Ok(crate::netblock::save_rules(&state.store, rules).await?)
}

/// The addresses each enabled rule would block now, or why it can't (before «Applica»).
#[tauri::command]
pub async fn netblock_preview(state: State<'_, AppState>) -> CmdResult<crate::netblock::Preview> {
    Ok(crate::netblock::preview(&state.store).await)
}

/// Applies the enabled rules with the Mac's administrator password (used once, not kept).
#[tauri::command]
pub async fn netblock_apply(app: tauri::AppHandle, state: State<'_, AppState>, password: String, daemon: bool) -> CmdResult<crate::netblock::BlockState> {
    let r = crate::netblock::apply(&state.store, &password, daemon).await?;
    crate::monitor::refresh_tray(&app).await;
    Ok(r)
}

#[tauri::command]
pub async fn netblock_disable(app: tauri::AppHandle, state: State<'_, AppState>, password: String) -> CmdResult<crate::netblock::BlockState> {
    let r = crate::netblock::disable(&state.store, &password).await?;
    crate::monitor::refresh_tray(&app).await;
    Ok(r)
}

#[tauri::command]
pub async fn netblock_remove(app: tauri::AppHandle, state: State<'_, AppState>, password: String) -> CmdResult<crate::netblock::BlockState> {
    let r = crate::netblock::remove_all(&state.store, &password).await?;
    crate::monitor::refresh_tray(&app).await;
    Ok(r)
}

#[tauri::command]
pub async fn netblock_verify(password: String) -> CmdResult<String> {
    Ok(crate::netblock::verify(&password).await?)
}

/// Checks now: the given connections, or every watched one.
#[tauri::command]
pub async fn monitor_run_now(app: tauri::AppHandle, ids: Option<Vec<String>>) -> CmdResult<()> {
    Ok(crate::monitor::run_now(&app, ids).await?)
}

#[tauri::command]
pub async fn health_history(state: State<'_, AppState>, id: String, hours: i64) -> CmdResult<Vec<crate::store::HealthSample>> {
    let since = chrono::Utc::now().timestamp() - hours.clamp(1, 24 * 30) * 3600;
    Ok(state.store.health_samples(&id, since).await?)
}

/// Worst level per hour (heatmap) of an id over `days`; a server id includes its resources.
#[tauri::command]
pub async fn health_levels(state: State<'_, AppState>, id: String, days: i64) -> CmdResult<Vec<(i64, i64)>> {
    let since = chrono::Utc::now().timestamp() - days.clamp(1, 30) * 86400;
    let mut ids = vec![id.clone()];
    ids.extend(state.store.resources_of(&id).await?.into_iter().map(|c| c.id));
    Ok(state.store.health_levels(&ids, since).await?)
}

/// Stores (non-empty) or forgets (empty) the ntfy or NetBird token, in the keychain.
#[tauri::command]
pub async fn monitor_set_token(kind: String, token: String) -> CmdResult<()> {
    let kind = match kind.as_str() {
        "ntfy" => crate::notify::NTFY_TOKEN,
        "netbird" => crate::notify::NETBIRD_TOKEN,
        _ => return Err(anyhow::anyhow!("token sconosciuto: {kind}").into()),
    };
    let token = token.trim();
    if token.is_empty() {
        crate::secrets::delete(crate::notify::SECRETS_ID, kind).await?;
    } else {
        crate::secrets::set(crate::notify::SECRETS_ID, kind, token).await?;
    }
    Ok(())
}

/// «Invia prova»: a test message on one topic, even when this Mac doesn't publish yet.
#[tauri::command]
pub async fn ntfy_test(state: State<'_, AppState>, topic: String) -> CmdResult<()> {
    let settings = state.monitor.settings().ntfy;
    let token = crate::secrets::get(crate::notify::SECRETS_ID, crate::notify::NTFY_TOKEN).await?;
    let a = crate::notify::Alert::new(crate::notify::AlertKind::Test, None, "Skipper: prova", "Messaggio di prova del monitoraggio di Skipper.");
    Ok(crate::notify::ntfy::publish(&settings.url, token.as_deref(), topic.trim(), &a).await?)
}

/// Workspaces with a Google Chat webhook ("" = the default space); the URLs stay in the vault.
#[tauri::command]
pub async fn gchat_webhooks() -> CmdResult<Vec<String>> {
    Ok(crate::notify::gchat::webhooks().await?.into_keys().collect())
}

/// Sets ("" removes) the Google Chat webhook of a workspace ("" = the default space).
#[tauri::command]
pub async fn gchat_set_webhook(group: String, url: String) -> CmdResult<Vec<String>> {
    crate::notify::gchat::set_webhook(&group, &url).await?;
    gchat_webhooks().await
}

/// «Prova»: a test message in the space of a workspace, even when this Mac doesn't publish yet.
#[tauri::command]
pub async fn gchat_test(group: String) -> CmdResult<()> {
    let hooks = crate::notify::gchat::webhooks().await?;
    let url = crate::notify::gchat::webhook_for(&hooks, &group).ok_or_else(|| anyhow::anyhow!("nessuno spazio di Google Chat per «{group}» né predefinito"))?;
    let a = crate::notify::Alert::new(crate::notify::AlertKind::Test, None, "🧪 Skipper: prova", if group.is_empty() { "Messaggio di prova del monitoraggio di Skipper (spazio predefinito).".to_string() } else { format!("Messaggio di prova del monitoraggio di Skipper per il workspace {group}.") });
    Ok(crate::notify::gchat::publish(url, &a).await?)
}

/// NetBird peers (fresh read), for the settings test and the server overview.
#[tauri::command]
pub async fn netbird_peers(state: State<'_, AppState>) -> CmdResult<Option<Vec<crate::notify::netbird::PeerInfo>>> {
    Ok(state.monitor.netbird_peers(true).await?.map(|p| p.iter().map(Into::into).collect()))
}

/// The NetBird peer of a server: from the management API (cached; None when off or unknown) and
/// as the client of this Mac sees it (None when not installed or not listed).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetbirdPeerView {
    pub api: Option<crate::notify::netbird::PeerInfo>,
    /// The API is on and has a token (so `api: None` means «no peer matches»).
    pub api_on: bool,
    pub local: Option<crate::notify::netbird::LocalPeer>,
}

#[tauri::command]
pub async fn netbird_peer(state: State<'_, AppState>, server_id: String) -> CmdResult<NetbirdPeerView> {
    let Some(s) = state.store.find_server(&server_id).await? else { return Ok(NetbirdPeerView { api: None, api_on: false, local: None }) };
    let host = s.ssh.as_ref().map_or("", |x| x.host.as_str());
    let peers = state.monitor.netbird_peers(false).await.ok().flatten();
    let local = state.monitor.netbird_local(false).await;
    Ok(NetbirdPeerView {
        api_on: peers.is_some(),
        api: peers.as_deref().and_then(|p| crate::notify::netbird::find(p, host, s.netbird_peer.as_deref())).map(Into::into),
        local: crate::notify::netbird::find_local(&local.peers, host, s.netbird_peer.as_deref()).cloned(),
    })
}

/// The NetBird client of this Mac (fresh read): settings, dashboard banner.
#[tauri::command]
pub async fn netbird_local(state: State<'_, AppState>, force: Option<bool>) -> CmdResult<crate::notify::netbird::LocalStatus> {
    let mut l = state.monitor.netbird_local(force.unwrap_or(true)).await;
    l.problem = l.problem();
    Ok(l)
}

/// Refuses changes to a resource marked «sola lettura» (for example a replica: a write would break it).
pub async fn writable(state: &AppState, id: &str) -> CmdResult<()> {
    if let Some(c) = state.store.find(id).await?
        && c.read_only
    {
        return Err(crate::error::AppError::other(format!("«{}» è in sola lettura: niente modifiche (si toglie in Modifica risorsa)", c.name)));
    }
    Ok(())
}

// ---------- Notifications ----------

/// System notification, only when the window is hidden or not focused (end of a long query or job).
#[tauri::command]
pub fn notify_if_background(app: tauri::AppHandle, title: String, body: String) -> bool {
    // Any window of the app in front: the user is here (windows.rs).
    if crate::windows::any_focused(&app) {
        return false;
    }
    crate::monitor::notify(&app, &title, &body);
    true
}

// ---------- Editor: autocompletion, history, saved queries ----------

use crate::store::{HistoryEntry, SavedQuery};

#[tauri::command]
pub async fn schema_columns(state: State<'_, AppState>, id: String, schema: String) -> CmdResult<std::collections::BTreeMap<String, Vec<String>>> {
    Ok(state.get_open(&id).await?.schema_columns(&schema).await?)
}

#[tauri::command]
pub async fn history_list(state: State<'_, AppState>, id: String, search: Option<String>, limit: Option<i64>) -> CmdResult<Vec<HistoryEntry>> {
    Ok(state.store.list_history(&id, search.as_deref().unwrap_or(""), limit.unwrap_or(200)).await?)
}

#[tauri::command]
pub async fn history_clear(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.store.clear_history(&id).await?)
}

#[tauri::command]
pub async fn saved_list(state: State<'_, AppState>, id: Option<String>) -> CmdResult<Vec<SavedQuery>> {
    Ok(state.store.list_saved(id.as_deref()).await?)
}

#[tauri::command]
pub async fn saved_upsert(state: State<'_, AppState>, query: SavedQuery) -> CmdResult<SavedQuery> {
    if query.name.trim().is_empty() {
        return Err(crate::error::AppError::other("il nome è obbligatorio"));
    }
    Ok(state.store.upsert_saved(query).await?)
}

#[tauri::command]
pub async fn saved_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.store.delete_saved(&id).await?)
}

#[tauri::command]
pub async fn profile_list(state: State<'_, AppState>) -> CmdResult<Vec<crate::store::CopyProfile>> {
    Ok(state.store.list_profiles().await?)
}

#[tauri::command]
pub async fn profile_upsert(state: State<'_, AppState>, profile: crate::store::CopyProfile) -> CmdResult<crate::store::CopyProfile> {
    if profile.name.trim().is_empty() {
        return Err(crate::error::AppError::other("il nome è obbligatorio"));
    }
    Ok(state.store.upsert_profile(profile).await?)
}

#[tauri::command]
pub async fn profile_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.store.delete_profile(&id).await?)
}

// ---------- Structure changes, CSV import, search ----------

use crate::drivers::ddl::AlterOp;
use crate::drivers::import::{CsvOptions, CsvPreview, ImportRequest};
use crate::drivers::search::{SearchEvent, SearchRequest};

#[tauri::command]
pub async fn preview_alter(state: State<'_, AppState>, id: String, schema: String, table: String, ops: Vec<AlterOp>) -> CmdResult<Vec<String>> {
    Ok(classic(&state, &id, "Modifica struttura").await?.preview_alter(&schema, &table, &ops)?)
}

#[tauri::command]
pub async fn apply_alter(state: State<'_, AppState>, id: String, schema: String, table: String, ops: Vec<AlterOp>) -> CmdResult<usize> {
    writable(&state, &id).await?;
    let r = async { Ok(classic(&state, &id, "Modifica struttura").await?.apply_alter(&schema, &table, &ops).await?) }.await;
    logged(&state, &id, "Modifica struttura", format!("{schema}.{table}: {} operazioni", ops.len()), r).await
}

#[tauri::command]
pub async fn import_preview(options: CsvOptions) -> CmdResult<CsvPreview> {
    Ok(tokio::task::spawn_blocking(move || crate::drivers::import::preview(&options)).await.map_err(anyhow::Error::from)??)
}

#[tauri::command]
pub async fn import_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    request: ImportRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &id).await?;
    let open = classic(&state, &id, "Import CSV").await?;
    prod_log(&state, &id, "Import CSV avviato", format!("{}.{}", request.schema, request.table), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        crate::drivers::import::import(open, request, cancel, &mut p).await?;
        Ok((p, None, String::new()))
    });
    Ok(())
}

/// Searches names, types, comments and definitions in the schema catalog.
#[tauri::command]
pub async fn search_structure(state: State<'_, AppState>, id: String, schema: String, term: String) -> CmdResult<crate::drivers::search::StructSearch> {
    Ok(crate::drivers::search::search_structure(&*state.get_open(&id).await?, &schema, &term).await?)
}

/// Searches a value in every table; stop with `job_cancel(jobId)`.
#[tauri::command]
pub async fn search_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    request: SearchRequest,
    channel: Channel<SearchEvent>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    let cancel = state.jobs.start(&job_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        if let Err(e) = crate::drivers::search::search(&open, &request, cancel, move |ev| {
            let _ = ch.send(ev);
        })
        .await
        {
            let _ = channel.send(SearchEvent::TableError { table: String::new(), message: format!("{e:#}") });
            let _ = channel.send(SearchEvent::Done { tables: 0, matches: 0, elapsed_ms: 0, cancelled: false });
        }
        app.state::<AppState>().jobs.finish(&job_id);
    });
    Ok(())
}

// ---------- Redis tools ----------

use crate::drivers::kv_tools::{self, AnalysisEvent, BulkAction, BulkPreview, LaravelQueue, PubMsg, QueuePage, QueuePart, WriteMode};

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_bulk_preview(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    pattern: String,
    kind: Option<String>,
    all_keys: bool,
) -> CmdResult<BulkPreview> {
    let c = state.get_open(&id).await?;
    Ok(kv_tools::bulk_preview(c.redis()?, db, &pattern, kind.as_deref(), all_keys, &tokio_util::sync::CancellationToken::new()).await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_bulk_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    db: i64,
    pattern: String,
    kind: Option<String>,
    all_keys: bool,
    action: BulkAction,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &id).await?;
    let open = state.get_open(&id).await?;
    open.redis()?;
    prod_log(&state, &id, "Redis: azione su più chiavi", format!("db {db}, pattern {pattern}"), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let n = kv_tools::bulk_apply(open.redis()?, db, &pattern, kind.as_deref(), all_keys, &action, cancel, &mut p).await?;
        Ok((p, None, format!("{n} chiavi modificate")))
    });
    Ok(())
}

/// Memory analysis; events on `channel`, stop with `job_cancel(jobId)` (partial report).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_analyze_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    db: i64,
    pattern: String,
    max_keys: Option<u64>,
    channel: Channel<AnalysisEvent>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    open.redis()?;
    let cancel = state.jobs.start(&job_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        let r = kv_tools::analyze(open.redis().unwrap(), db, &pattern, max_keys.unwrap_or(200_000), cancel, move |e| {
            let _ = ch.send(e);
        })
        .await;
        let _ = channel.send(match r {
            Ok(report) => AnalysisEvent::Done { report },
            Err(e) => AnalysisEvent::Failed { message: format!("{e:#}") },
        });
        app.state::<AppState>().jobs.finish(&job_id);
    });
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_export_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    db: i64,
    pattern: String,
    kind: Option<String>,
    path: String,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    open.redis()?;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        kv_tools::export(open.redis()?, db, &pattern, kind.as_deref(), &path, cancel, &mut p).await?;
        Ok((p, Some(path), String::new()))
    });
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_import_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    db: i64,
    path: String,
    mode: WriteMode,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &id).await?;
    let open = state.get_open(&id).await?;
    open.redis()?;
    prod_log(&state, &id, "Redis: import avviato", format!("db {db} da {path}"), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let (w, s) = kv_tools::import(open.redis()?, db, &path, mode, cancel, &mut p).await?;
        Ok((p, None, if s > 0 { format!("{w} chiavi scritte, {s} saltate (già presenti)") } else { String::new() }))
    });
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_copy_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    job_id: String,
    db: i64,
    pattern: String,
    kind: Option<String>,
    target_id: String,
    target_db: i64,
    mode: WriteMode,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    writable(&state, &target_id).await?;
    let src = state.get_open(&id).await?;
    let dst = state.get_open(&target_id).await?;
    src.redis()?;
    dst.redis()?;
    if id == target_id && db == target_db {
        return Err(crate::error::AppError::other("sorgente e destinazione coincidono"));
    }
    prod_log(&state, &target_id, "Redis: copia avviata", format!("db {target_db} da {id}, pattern {pattern}"), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let (w, s) = kv_tools::copy(src.redis()?, db, &pattern, kind.as_deref(), dst.redis()?, target_db, mode, cancel, &mut p).await?;
        Ok((p, None, if s > 0 { format!("{w} chiavi copiate, {s} saltate") } else { String::new() }))
    });
    Ok(())
}

#[tauri::command]
pub async fn redis_search_in_key(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    key: RBytes,
    needle: String,
    case_sensitive: Option<bool>,
    limit: Option<usize>,
) -> CmdResult<kv_tools::KeySearch> {
    let c = state.get_open(&id).await?;
    Ok(kv_tools::search_in_key(c.redis()?, db, &key, &needle, case_sensitive.unwrap_or(false), limit.unwrap_or(500)).await?)
}

#[tauri::command]
pub async fn redis_laravel_queues(state: State<'_, AppState>, id: String, db: i64) -> CmdResult<Vec<LaravelQueue>> {
    Ok(kv_tools::laravel_queues(state.get_open(&id).await?.redis()?, db).await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_queue_jobs(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    prefix: String,
    name: String,
    part: QueuePart,
    offset: Option<i64>,
    count: Option<i64>,
) -> CmdResult<QueuePage> {
    let c = state.get_open(&id).await?;
    Ok(kv_tools::queue_jobs(c.redis()?, db, &prefix, &name, part, offset.unwrap_or(0), count.unwrap_or(100)).await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redis_queue_job_delete(
    state: State<'_, AppState>,
    id: String,
    db: i64,
    prefix: String,
    name: String,
    part: QueuePart,
    payload: RBytes,
) -> CmdResult<i64> {
    writable(&state, &id).await?;
    let c = state.get_open(&id).await?;
    let r = async { Ok(kv_tools::queue_job_delete(c.redis()?, db, &prefix, &name, part, &payload).await?) }.await;
    logged(&state, &id, "Code Redis", format!("elimina un job dalla coda {name}"), r).await
}

/// Pub/Sub subscription streamed on `channel`; stop with `job_cancel(streamId)`.
#[tauri::command]
pub async fn redis_pubsub_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    stream_id: String,
    channels: Vec<String>,
    patterns: Vec<String>,
    channel: Channel<Vec<PubMsg>>,
) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    open.redis()?;
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        let r = kv_tools::pubsub(open.redis().unwrap(), &channels, &patterns, cancel, move |b| ch.send(b).is_ok()).await;
        if let Err(e) = r {
            let _ = channel.send(vec![PubMsg { channel: "[errore]".into(), pattern: None, payload: RBytes::text(format!("{e:#}")), at_ms: chrono::Utc::now().timestamp_millis() }]);
        }
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

#[tauri::command]
pub async fn redis_pubsub_channels(state: State<'_, AppState>, id: String, pattern: String) -> CmdResult<Vec<(String, i64)>> {
    Ok(kv_tools::pubsub_channels(state.get_open(&id).await?.redis()?, &pattern).await?)
}

// ---------- Remote files (SFTP / S3) ----------

use crate::files::transfer::{DownloadRequest, UploadRequest};
use crate::files::{FsEntry, FsInfo};

/// Opens (or reuses) the file system: a file connection id, or `ssh:<connection id>`.
#[tauri::command]
pub async fn fs_open(state: State<'_, AppState>, fs_id: String) -> CmdResult<FsInfo> {
    Ok(state.open_fs(&fs_id).await?.info())
}

#[tauri::command]
pub async fn fs_close(state: State<'_, AppState>, fs_id: String) -> CmdResult<()> {
    state.files.write().await.remove(&fs_id);
    Ok(())
}

#[tauri::command]
pub async fn fs_list(state: State<'_, AppState>, fs_id: String, path: String) -> CmdResult<Vec<FsEntry>> {
    Ok(state.open_fs(&fs_id).await?.list(&path).await?)
}

#[tauri::command]
pub async fn fs_mkdir(state: State<'_, AppState>, fs_id: String, path: String) -> CmdResult<()> {
    let r = async { Ok(state.open_fs(&fs_id).await?.mkdir(&path).await?) }.await;
    logged(&state, &fs_id, "Nuova cartella", &path, r).await
}

#[tauri::command]
pub async fn fs_rename(state: State<'_, AppState>, fs_id: String, from: String, to: String) -> CmdResult<()> {
    let r = async { Ok(state.open_fs(&fs_id).await?.rename(&from, &to).await?) }.await;
    logged(&state, &fs_id, "Rinomina/sposta", format!("{from} → {to}"), r).await
}

/// Deletes files and folders (with their content); cancel with `job_cancel(jobId)`.
#[tauri::command]
pub async fn fs_delete(state: State<'_, AppState>, fs_id: String, paths: Vec<String>, job_id: String) -> CmdResult<()> {
    let fs = state.open_fs(&fs_id).await?;
    let cancel = state.jobs.start(&job_id);
    let result: anyhow::Result<()> = async {
        for p in &paths {
            fs.remove(p, &cancel).await?;
        }
        Ok(())
    }
    .await;
    state.jobs.finish(&job_id);
    prod_log(&state, &fs_id, "Elimina", paths.join(", "), result.as_ref().err().map(|e| format!("{e:#}"))).await;
    Ok(result?)
}

/// Copies files and folders into `dest_dir` on the same server; cancel with `job_cancel(jobId)`.
/// In their own folder they become «nome copia» («Duplica»); elsewhere a name already there is
/// skipped (`conflict` "skip") or kept with «nome (2)» ("rename"). Returns the new paths.
#[tauri::command]
pub async fn fs_copy(state: State<'_, AppState>, fs_id: String, paths: Vec<String>, dest_dir: String, conflict: String, job_id: String) -> CmdResult<Vec<String>> {
    use crate::files::{base_name, free_name, join, ops, parent};
    let fs = state.open_fs(&fs_id).await?;
    let dest = if dest_dir.len() > 1 { dest_dir.trim_end_matches('/').to_string() } else { dest_dir.clone() };
    let cancel = state.jobs.start(&job_id);
    let result: anyhow::Result<Vec<String>> = async {
        let mut taken: std::collections::HashSet<String> = fs.list(&dest).await?.into_iter().map(|e| e.name).collect();
        let mut out = Vec::new();
        for p in &paths {
            if dest == *p || dest.starts_with(&format!("{p}/")) {
                anyhow::bail!("una cartella non si può copiare dentro sé stessa: {p}");
            }
            let name = base_name(p).to_string();
            let to_name = if parent(p) == dest {
                let dir = fs.stat(p).await?.is_some_and(|e| e.dir && !e.link);
                ops::copy_name(&name, dir, &taken)
            } else if taken.contains(&name) {
                if conflict == "skip" {
                    continue;
                }
                free_name(&name, |c| taken.contains(c))
            } else {
                name
            };
            taken.insert(to_name.clone());
            let to = join(&dest, &to_name);
            fs.copy(p, &to, &cancel).await?;
            out.push(to);
        }
        Ok(out)
    }
    .await;
    state.jobs.finish(&job_id);
    prod_log(&state, &fs_id, "Copia", format!("{} → {dest}", paths.join(", ")), result.as_ref().err().map(|e| format!("{e:#}"))).await;
    Ok(result?)
}

/// Bytes and files under a folder; cancel with `job_cancel(jobId)`.
#[tauri::command]
pub async fn fs_dir_size(state: State<'_, AppState>, fs_id: String, path: String, job_id: String) -> CmdResult<crate::files::ops::DirSize> {
    let fs = state.open_fs(&fs_id).await?;
    let cancel = state.jobs.start(&job_id);
    let result = fs.dir_size(&path, &cancel).await;
    state.jobs.finish(&job_id);
    Ok(result?)
}

/// Compresses items of one folder next to them (`format` "zip" or "tar.gz"); returns the archive.
#[tauri::command]
pub async fn fs_compress(state: State<'_, AppState>, fs_id: String, paths: Vec<String>, format: String, job_id: String) -> CmdResult<String> {
    let fs = state.open_fs(&fs_id).await?;
    let cancel = state.jobs.start(&job_id);
    let result = fs.compress(&paths, format == "zip", &cancel).await;
    state.jobs.finish(&job_id);
    prod_log(&state, &fs_id, "Comprimi", format!("{} → {}", paths.join(", "), result.as_deref().unwrap_or("?")), result.as_ref().err().map(|e| format!("{e:#}"))).await;
    Ok(result?)
}

/// Extracts an archive next to it; returns what was made (a file or a folder).
#[tauri::command]
pub async fn fs_extract(state: State<'_, AppState>, fs_id: String, path: String, job_id: String) -> CmdResult<String> {
    let fs = state.open_fs(&fs_id).await?;
    let cancel = state.jobs.start(&job_id);
    let result = fs.extract(&path, &cancel).await;
    state.jobs.finish(&job_id);
    prod_log(&state, &fs_id, "Estrai", format!("{path} → {}", result.as_deref().unwrap_or("?")), result.as_ref().err().map(|e| format!("{e:#}"))).await;
    Ok(result?)
}

#[tauri::command]
pub async fn fs_chmod(state: State<'_, AppState>, fs_id: String, path: String, mode: u32) -> CmdResult<()> {
    let r = async { Ok(state.open_fs(&fs_id).await?.chmod(&path, mode).await?) }.await;
    logged(&state, &fs_id, "Permessi", format!("{path} → {mode:o}"), r).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    pub text: String,
    pub size: u64,
    /// Only part of the file was read (`max` bytes).
    pub truncated: bool,
    /// Not valid UTF-8 (or contains NUL bytes): shown read-only.
    pub binary: bool,
    /// Byte offset of `text` in the file (> 0 when reading the end).
    pub offset: u64,
    /// Last modification (unix seconds) when read: to detect changes made by others.
    pub modified: Option<i64>,
}

/// `tail`: the last `max` bytes instead of the first (logs).
#[tauri::command]
pub async fn fs_read_text(state: State<'_, AppState>, fs_id: String, path: String, max: Option<usize>, tail: Option<bool>) -> CmdResult<TextFile> {
    let max = max.unwrap_or(2 * 1024 * 1024);
    let fs = state.open_fs(&fs_id).await?;
    let modified = fs.stat_follow(&path).await?.and_then(|e| e.modified);
    let (bytes, size, offset) = fs.read_range(&path, tail.unwrap_or(false), max).await?;
    let truncated = (bytes.len() as u64) < size;
    let binary = bytes.contains(&0) || (std::str::from_utf8(&bytes).is_err() && !truncated);
    Ok(TextFile { text: String::from_utf8_lossy(&bytes).into_owned(), size, truncated, binary, offset, modified })
}

/// The entry (symlinks followed); None if it does not exist.
#[tauri::command]
pub async fn fs_stat(state: State<'_, AppState>, fs_id: String, path: String) -> CmdResult<Option<FsEntry>> {
    Ok(state.open_fs(&fs_id).await?.stat_follow(&path).await?)
}

#[tauri::command]
pub async fn fs_history_list(state: State<'_, AppState>, fs_id: String, path: String) -> CmdResult<Vec<crate::store::FileVersion>> {
    Ok(state.store.list_file_versions(&fs_id, &path).await?)
}

#[tauri::command]
pub async fn fs_history_read(state: State<'_, AppState>, id: i64) -> CmdResult<String> {
    Ok(state.store.read_file_version(id).await?)
}

/// Clears the local history of one file (or of every file when `path` is omitted).
#[tauri::command]
pub async fn fs_history_clear(state: State<'_, AppState>, fs_id: Option<String>, path: Option<String>) -> CmdResult<u64> {
    Ok(state.store.clear_file_versions(fs_id.as_deref(), path.as_deref()).await?)
}

/// Bytes of a small file (images), base64-encoded.
#[tauri::command]
pub async fn fs_read_bytes(state: State<'_, AppState>, fs_id: String, path: String, max: Option<usize>) -> CmdResult<String> {
    use base64::Engine;
    let max = max.unwrap_or(10 * 1024 * 1024);
    let (bytes, size) = state.open_fs(&fs_id).await?.read_head(&path, max).await?;
    if (bytes.len() as u64) < size {
        return Err(crate::error::AppError::other(format!("file troppo grande per l'anteprima (oltre {} MB)", max / 1024 / 1024)));
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhpLint {
    pub ok: bool,
    /// `php` is not installed on the server (or this is not an SSH file system).
    pub unavailable: bool,
    pub line: Option<u32>,
    pub message: String,
}

/// `php -l` on the server, with the text on stdin (read-only: nothing is written).
#[tauri::command]
pub async fn fs_php_lint(state: State<'_, AppState>, fs_id: String, text: String) -> CmdResult<PhpLint> {
    let fs = state.open_fs(&fs_id).await?;
    if let crate::files::FsHandle::Local(_) = &*fs {
        let (out, code) = crate::localenv::run_stdin("command -v php >/dev/null 2>&1 || { echo __NO_PHP__; exit 0; }; php -n -d display_errors=1 -l 2>&1", text.into_bytes()).await?;
        if out.contains("__NO_PHP__") {
            return Ok(PhpLint { unavailable: true, message: "php non trovato su questo Mac (brew install php)".into(), ..Default::default() });
        }
        return Ok(crate::files::parse_php_lint(&out, code.map(|c| c as u32)));
    }
    let crate::files::FsHandle::Sftp(sftp) = &*fs else {
        return Ok(PhpLint { unavailable: true, message: "verifica disponibile solo sui server SSH".into(), ..Default::default() });
    };
    let (out, err, code) = sftp.exec_stdin("php -n -d display_errors=1 -l 2>&1", text.into_bytes()).await?;
    Ok(crate::files::parse_php_lint(&format!("{out}{err}"), code))
}

/// Saves a text file (temporary file + rename; owner, group and permissions kept).
/// `previous`: the content the editor started from, archived in the local history first.
#[tauri::command]
pub async fn fs_write_text(state: State<'_, AppState>, fs_id: String, path: String, text: String, previous: Option<String>) -> CmdResult<()> {
    let fs = state.open_fs(&fs_id).await?;
    if let Some(prev) = previous.filter(|p| *p != text) {
        state.store.add_file_version(&fs_id, &path, &prev).await?;
    }
    let cancel = tokio_util::sync::CancellationToken::new();
    let mut reader = std::io::Cursor::new(text.into_bytes());
    let mut on_bytes = |_| {};
    let r = fs.put(&mut reader, &path, crate::files::CopyCtl { cancel: &cancel, on_bytes: &mut on_bytes }).await;
    prod_log(&state, &fs_id, "File salvato", &path, r.as_ref().err().map(|e| format!("{e:#}"))).await;
    r?;
    Ok(())
}

#[tauri::command]
pub async fn fs_upload_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    fs_id: String,
    job_id: String,
    request: UploadRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    let fs = state.open_fs(&fs_id).await?;
    prod_log(&state, &fs_id, "Caricamento avviato", format!("{} file in {}", request.local_paths.len(), request.remote_dir), None).await;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        let warnings = crate::files::transfer::upload(&fs, request, cancel, &mut p).await?;
        Ok((p, None, warnings))
    });
    Ok(())
}

#[tauri::command]
pub async fn fs_download_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    fs_id: String,
    job_id: String,
    request: DownloadRequest,
    channel: Channel<JobEvent>,
) -> CmdResult<()> {
    let fs = state.open_fs(&fs_id).await?;
    spawn_job(app, job_id, channel, move |cancel, mut p| async move {
        // Revealing the first item shows the folder with the downloads selected.
        let first = request.remote_paths.first().map(|r| std::path::Path::new(&request.local_dir).join(crate::files::base_name(r)));
        let warnings = crate::files::transfer::download(&fs, request, cancel, &mut p).await?;
        Ok((p, first.filter(|f| f.exists()).map(|f| f.to_string_lossy().into_owned()), warnings))
    });
    Ok(())
}

/// Fresh temporary folder for dragging remote files out to the Finder; folders of earlier
/// drags older than an hour are removed (the Finder copies the files when they are dropped).
#[tauri::command]
pub async fn fs_drag_dir() -> CmdResult<String> {
    let root = std::env::temp_dir().join("connector-drag");
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 3600);
            if old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let dir = root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).map_err(|e| crate::error::AppError::other(format!("cartella temporanea: {e}")))?;
    Ok(dir.to_string_lossy().into_owned())
}

// ---------- SSH terminal ----------

/// Opens (or reopens, same id) an interactive shell on the connection's SSH server.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn term_open(
    window: tauri::Window,
    state: State<'_, AppState>,
    conn_id: String,
    term_id: String,
    cols: u32,
    rows: u32,
    cwd: Option<String>,
    tmux: Option<String>,
    tmux_mouse: Option<bool>,
    channel: Channel<crate::term::TermEvent>,
) -> CmdResult<()> {
    let tmux_mouse = tmux_mouse.unwrap_or(true);
    crate::windows::own_term(window.label(), &term_id);
    if crate::localenv::is_local(&conn_id) {
        let path = crate::localenv::terminal_path().await;
        state.terms.close(&term_id).await;
        state.terms.open_local(&conn_id, &term_id, cols, rows, cwd.as_deref(), tmux.as_deref(), tmux_mouse, &path, channel)?;
        return Ok(());
    }
    let (_, target) = state.ssh_target_agent(&conn_id).await?;
    let what = match &tmux {
        Some(t) => format!("sessione tmux {t}; i comandi digitati non vengono registrati"),
        None => "i comandi digitati non vengono registrati".into(),
    };
    prod_log(&state, &conn_id, "Terminale aperto", what, None).await;
    let session = state.ssh.get(&target).await?;
    state.terms.open(&session, &conn_id, &term_id, cols, rows, cwd.as_deref(), tmux.as_deref(), tmux_mouse, channel).await?;
    Ok(())
}

#[tauri::command]
pub async fn term_write(state: State<'_, AppState>, term_id: String, data: String) -> CmdResult<()> {
    Ok(state.terms.write(&term_id, &data).await?)
}

#[tauri::command]
pub async fn term_resize(state: State<'_, AppState>, term_id: String, cols: u32, rows: u32) -> CmdResult<()> {
    Ok(state.terms.resize(&term_id, cols, rows).await?)
}

#[tauri::command]
pub async fn term_close(state: State<'_, AppState>, term_id: String) -> CmdResult<()> {
    state.terms.close(&term_id).await;
    Ok(())
}

/// Starts (`path`) or stops (None) recording the terminal output to a local text file.
#[tauri::command]
pub async fn term_record(state: State<'_, AppState>, term_id: String, path: Option<String>, header: Option<String>) -> CmdResult<()> {
    let header = header.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
    Ok(state.terms.record(&term_id, path.as_deref(), &header)?)
}

/// Current directory of a shell (its PID from the terminal), read on the server (Linux /proc).
#[tauri::command]
pub async fn term_cwd(state: State<'_, AppState>, conn_id: String, pid: u32, tmux: Option<String>) -> CmdResult<String> {
    if crate::localenv::is_local(&conn_id) {
        if let Some(t) = tmux.as_deref().filter(|t| crate::term::valid_tmux_target(t)) {
            let (out, code) = crate::localenv::run(&format!("{} 2>/dev/null", crate::term::tmux_cwd_command(t))).await?;
            if code == Some(0) && out.trim().starts_with('/') {
                return Ok(out.trim().to_string());
            }
        }
        return Ok(crate::localenv::cwd_of(pid).await?);
    }
    let (_, target) = state.ssh_target(&conn_id).await?;
    let cmd = match tmux.as_deref().filter(|t| crate::term::valid_tmux_target(t)) {
        // Under tmux the PID is the client's: ask tmux for the active pane's folder.
        Some(t) => format!("{} 2>/dev/null || readlink /proc/{pid}/cwd", crate::term::tmux_cwd_command(t)),
        None => format!("readlink /proc/{pid}/cwd"),
    };
    let out = state.ssh.get(&target).await?.exec(&cmd).await?;
    let dir = out.stdout.trim().to_string();
    if dir.is_empty() {
        return Err(crate::error::AppError::other("cartella corrente non disponibile su questo server"));
    }
    Ok(dir)
}

/// tmux sessions on the server of a connection (installed: false when tmux is missing).
#[tauri::command]
pub async fn tmux_sessions(state: State<'_, AppState>, conn_id: String) -> CmdResult<crate::term::TmuxList> {
    if crate::localenv::is_local(&conn_id) {
        return Ok(crate::term::parse_tmux_list(&crate::localenv::run(crate::term::TMUX_LIST).await?.0));
    }
    let (_, target) = state.ssh_target(&conn_id).await?;
    let out = state.ssh.get(&target).await?.exec(crate::term::TMUX_LIST).await?;
    Ok(crate::term::parse_tmux_list(&out.stdout))
}

/// Ends a tmux session (and the programs running in it).
#[tauri::command]
pub async fn tmux_kill(state: State<'_, AppState>, conn_id: String, name: String) -> CmdResult<()> {
    let kill = format!("tmux kill-session -t {} 2>&1", crate::term::shell_quote(&format!("={name}")));
    if crate::localenv::is_local(&conn_id) {
        let (out, code) = crate::localenv::run(&kill).await?;
        if code != Some(0) {
            return Err(crate::error::AppError::other(format!("tmux: {}", out.trim())));
        }
        return Ok(());
    }
    let r = async {
        let (_, target) = state.ssh_target(&conn_id).await?;
        let out = state.ssh.get(&target).await?.exec(&kill).await?;
        if out.exit_code != Some(0) {
            return Err(crate::error::AppError::other(format!("tmux: {}", out.stdout.trim())));
        }
        Ok(())
    }
    .await;
    logged(&state, &conn_id, "Sessione tmux terminata", &name, r).await
}

/// Runs a tmux command on the connection's server (or this Mac): stdout, or the error text.
async fn tmux_run(state: &AppState, conn_id: &str, cmd: &str) -> CmdResult<String> {
    let cmd = format!("{cmd} 2>&1");
    let (out, code) = if crate::localenv::is_local(conn_id) {
        crate::localenv::run(&cmd).await?
    } else {
        let (_, target) = state.ssh_target(conn_id).await?;
        let o = state.ssh.get(&target).await?.exec(&cmd).await?;
        (o.stdout, o.exit_code.map(|c| c as i32))
    };
    if code != Some(0) {
        return Err(crate::error::AppError::other(format!("tmux: {}", out.trim())));
    }
    Ok(out)
}

/// Windows of a tmux session (the strip under the tabs).
#[tauri::command]
pub async fn tmux_windows(state: State<'_, AppState>, conn_id: String, session: String) -> CmdResult<Vec<crate::term::TmuxWindow>> {
    if !crate::term::valid_tmux_target(&session) {
        return Err(crate::error::AppError::other("sessione tmux non valida"));
    }
    Ok(crate::term::parse_tmux_windows(&tmux_run(&state, &conn_id, &crate::term::tmux_windows_command(&session)).await?))
}

/// A new tmux session with the name chosen by the user, set up as Skipper's (see `tmux_new_command`).
#[tauri::command]
pub async fn tmux_new(state: State<'_, AppState>, conn_id: String, name: String) -> CmdResult<()> {
    let cmd = crate::term::tmux_new_command(&name).map_err(crate::error::AppError::other)?;
    let r = tmux_run(&state, &conn_id, &cmd).await.map(|_| ());
    logged(&state, &conn_id, "Sessione tmux creata", &name, r).await
}

/// An action on a tmux session: windows, split, zoom, detach the other clients.
#[tauri::command]
pub async fn tmux_action(state: State<'_, AppState>, conn_id: String, session: String, action: crate::term::TmuxAction) -> CmdResult<()> {
    if !crate::term::valid_tmux_target(&session) {
        return Err(crate::error::AppError::other("sessione tmux non valida"));
    }
    let cmd = crate::term::tmux_action_command(&session, &action).map_err(crate::error::AppError::other)?;
    let r = tmux_run(&state, &conn_id, &cmd).await.map(|_| ());
    // Changing window is no news for the production log; the rest is.
    if matches!(action, crate::term::TmuxAction::SelectWindow { .. }) {
        return r;
    }
    logged(&state, &conn_id, "tmux", format!("{session}: {}", action.label()), r).await
}

use crate::store::QuickCommand;

#[tauri::command]
pub async fn quick_list(state: State<'_, AppState>, conn_id: Option<String>) -> CmdResult<Vec<QuickCommand>> {
    Ok(state.store.list_quick(conn_id.as_deref()).await?)
}

#[tauri::command]
pub async fn quick_upsert(state: State<'_, AppState>, command: QuickCommand) -> CmdResult<QuickCommand> {
    Ok(state.store.upsert_quick(command).await?)
}

#[tauri::command]
pub async fn quick_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.store.delete_quick(&id).await?)
}

// ---------- InfluxDB ----------

use crate::drivers::influx::{InfluxBucket, InfluxResult, SchemaRequest};

#[tauri::command]
pub async fn influx_buckets(state: State<'_, AppState>, id: String) -> CmdResult<Vec<InfluxBucket>> {
    Ok(state.get_open(&id).await?.influx()?.buckets().await?)
}

/// Measurements, fields, tag keys or tag values of a bucket (see `SchemaRequest`).
#[tauri::command]
pub async fn influx_schema(state: State<'_, AppState>, id: String, req: SchemaRequest) -> CmdResult<Vec<String>> {
    let open = state.get_open(&id).await?;
    Ok(open.influx()?.schema(&req, &tokio_util::sync::CancellationToken::new()).await?)
}

/// A Flux query (read-only check first), at most `max_rows` rows; cancel with `job_cancel(jobId)`.
#[tauri::command]
pub async fn influx_query(state: State<'_, AppState>, id: String, flux: String, max_rows: Option<usize>, job_id: String) -> CmdResult<InfluxResult> {
    let open = state.get_open(&id).await?;
    let cancel = state.jobs.start(&job_id);
    let r = open.influx()?.query(&flux, max_rows.unwrap_or(50_000).clamp(1, 1_000_000), &cancel).await;
    state.jobs.finish(&job_id);
    Ok(r?)
}

// ---------- MQTT ----------

use crate::drivers::mqtt::{MqttEvent, MqttProps, MqttStatus};
use crate::store::MqttItem;

/// Messages and state changes of an open broker, in batches (~150 ms); stop with
/// `job_cancel(streamId)`. Several streams may follow the same broker.
#[tauri::command]
pub async fn mqtt_stream(app: tauri::AppHandle, state: State<'_, AppState>, id: String, stream_id: String, channel: Channel<Vec<MqttEvent>>) -> CmdResult<()> {
    let open = state.get_open(&id).await?;
    let mut rx = open.mqtt()?.events();
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(150));
        let mut buf: Vec<MqttEvent> = vec![];
        let mut lost = 0u64;
        loop {
            tokio::select! {
                m = rx.recv() => match m {
                    Ok(e) => {
                        if buf.len() < 2000 { buf.push(e) } else { lost += 1 }
                    }
                    Err(RecvError::Lagged(n)) => lost += n,
                    Err(RecvError::Closed) => break,
                },
                _ = tick.tick() => {
                    if lost > 0 {
                        buf.push(MqttEvent::Notice { text: format!("{lost} messaggi non mostrati: ne arrivano troppi, restringi le sottoscrizioni") });
                        lost = 0;
                    }
                    if !buf.is_empty() && channel.send(std::mem::take(&mut buf)).is_err() {
                        break;
                    }
                }
                _ = cancel.cancelled() => break,
            }
        }
        drop(open);
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

#[tauri::command]
pub async fn mqtt_status(state: State<'_, AppState>, id: String) -> CmdResult<MqttStatus> {
    Ok(state.get_open(&id).await?.mqtt()?.status())
}

#[tauri::command]
pub async fn mqtt_subscribe(state: State<'_, AppState>, id: String, filters: Vec<(String, u8)>) -> CmdResult<MqttStatus> {
    let open = state.get_open(&id).await?;
    let m = open.mqtt()?;
    m.subscribe(&filters).await?;
    Ok(m.status())
}

#[tauri::command]
pub async fn mqtt_unsubscribe(state: State<'_, AppState>, id: String, topics: Vec<String>) -> CmdResult<MqttStatus> {
    let open = state.get_open(&id).await?;
    let m = open.mqtt()?;
    m.unsubscribe(&topics).await?;
    Ok(m.status())
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MqttPublish {
    pub topic: String,
    pub payload: String,
    /// `text` (default), `hex` or `base64`.
    #[serde(default)]
    pub encoding: String,
    #[serde(default)]
    pub qos: u8,
    #[serde(default)]
    pub retain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<MqttProps>,
}

fn mqtt_payload(p: &MqttPublish) -> anyhow::Result<Vec<u8>> {
    use base64::Engine;
    Ok(match p.encoding.as_str() {
        "hex" => {
            let h: String = p.payload.chars().filter(|c| !c.is_whitespace()).collect();
            if !h.len().is_multiple_of(2) {
                anyhow::bail!("payload esadecimale con un numero dispari di cifre");
            }
            (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16)).collect::<Result<_, _>>().map_err(|_| anyhow::anyhow!("payload esadecimale non valido"))?
        }
        "base64" => base64::engine::general_purpose::STANDARD.decode(p.payload.trim()).map_err(|_| anyhow::anyhow!("payload base64 non valido"))?,
        _ => p.payload.as_bytes().to_vec(),
    })
}

/// Publishes, logs it on production servers and keeps it in the broker's history.
#[tauri::command]
pub async fn mqtt_publish(state: State<'_, AppState>, id: String, message: MqttPublish) -> CmdResult<()> {
    writable(&state, &id).await?;
    let r = async {
        let bytes = mqtt_payload(&message)?;
        state.get_open(&id).await?.mqtt()?.publish(&message.topic, bytes, message.qos, message.retain, message.props.clone()).await?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let r: CmdResult<()> = r.map_err(Into::into);
    let preview: String = message.payload.chars().take(200).collect();
    let r = logged(&state, &id, "MQTT", format!("pubblica su {} (QoS {}{}): {preview}", message.topic, message.qos, if message.retain { ", retain" } else { "" }), r).await;
    if r.is_ok()
        && let Ok(data) = serde_json::to_value(&message)
    {
        let _ = state.store.add_mqtt_sent(&id, &data).await;
    }
    r
}

#[tauri::command]
pub async fn mqtt_items(state: State<'_, AppState>, id: String, kind: String) -> CmdResult<Vec<MqttItem>> {
    Ok(state.store.list_mqtt(&id, &kind).await?)
}

#[tauri::command]
pub async fn mqtt_item_save(state: State<'_, AppState>, item: MqttItem) -> CmdResult<MqttItem> {
    Ok(state.store.upsert_mqtt(item).await?)
}

// ---------- Testi (Questo Mac) ----------

#[tauri::command]
pub async fn texts_list(state: State<'_, AppState>) -> CmdResult<Vec<serde_json::Value>> {
    Ok(state.store.list_texts().await?)
}

#[tauri::command]
pub async fn texts_save(window: tauri::Window, state: State<'_, AppState>, id: String, ord: i64, data: serde_json::Value) -> CmdResult<()> {
    crate::texts_owner::check_write(window.label())?;
    Ok(state.store.save_text(&id, ord, &data).await?)
}

#[tauri::command]
pub async fn texts_delete(window: tauri::Window, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    crate::texts_owner::check_write(window.label())?;
    Ok(state.store.delete_text(&id).await?)
}

/// Files given to Skipper by the Finder («Apri con», drag on the Dock icon) before the
/// window was ready: taken once by the frontend.
pub static OPENED_FILES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[tauri::command]
pub fn texts_opened() -> Vec<String> {
    std::mem::take(&mut *OPENED_FILES.lock().unwrap())
}

#[tauri::command]
pub async fn mqtt_item_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.store.delete_mqtt(&id).await?)
}

/// Writes an export chosen with the save dialog (MQTT messages as JSON/CSV).
#[tauri::command]
pub async fn save_local_text(path: String, text: String) -> CmdResult<()> {
    tokio::fs::write(&path, text).await.map_err(|e| anyhow::anyhow!("scrittura di {path}: {e}"))?;
    Ok(())
}

// ---------- Laravel ----------

use crate::sinlog::laravel::{self, ArtisanCommand, CmdOutput, EnvResource, Migrations};

/// App directory: the one given, else the server's (or the resource's) app path.
fn app_of(config: &ConnectionConfig, app: Option<String>) -> String {
    app.filter(|a| !a.trim().is_empty()).or_else(|| config.app_path.clone()).unwrap_or_default()
}

/// Databases, Redis and MQTT brokers the app's `.env` points at, marked when the server
/// already has them.
#[tauri::command]
pub async fn laravel_env_resources(state: State<'_, AppState>, id: String, app: Option<String>) -> CmdResult<Vec<EnvResource>> {
    let (config, target) = state.ssh_target(&id).await?;
    let vars = laravel::read_env(&state.ssh, &target, &app_of(&config, app)).await?;
    let mut found = laravel::resources_from_env(&vars);
    let existing: Vec<ConnectionConfig> = state.store.list().await?.into_iter().filter(|c| c.server_id == config.server_id && c.id != config.server_id).collect();
    laravel::mark_existing(&mut found, &existing);
    Ok(found)
}

#[tauri::command]
pub async fn laravel_migrations(state: State<'_, AppState>, id: String, schema: Option<String>) -> CmdResult<Migrations> {
    let conn = state.get_open(&id).await?;
    Ok(laravel::migrations(&state.ssh, &conn, schema.as_deref()).await?)
}

#[tauri::command]
pub async fn laravel_artisan_list(state: State<'_, AppState>, id: String, app: Option<String>) -> CmdResult<Vec<ArtisanCommand>> {
    let (config, target) = state.ssh_target(&id).await?;
    let out = laravel::artisan(&state.ssh, &target, &app_of(&config, app), "list --format=json").await?;
    if !out.ok {
        return Err(crate::error::AppError::other(format!("php artisan list: {}", out.output.trim())));
    }
    Ok(laravel::parse_artisan_list(&out.output)?)
}

/// App down or not, Horizon running or paused: the Host view shows one button per pair.
#[tauri::command]
pub async fn laravel_app_state(state: State<'_, AppState>, id: String, app: Option<String>) -> CmdResult<laravel::LaravelState> {
    let (config, target) = state.ssh_target(&id).await?;
    Ok(laravel::app_state(&state.ssh, &target, &app_of(&config, app)).await?)
}

// ---------- systemd services (Host) ----------

// ---------- Window lock (Touch ID) ----------

#[tauri::command]
pub async fn app_lock_state() -> CmdResult<crate::lockwatch::LockState> {
    Ok(crate::lockwatch::state())
}

/// Touch ID, then the window is usable again.
#[tauri::command]
pub async fn app_unlock() -> CmdResult<crate::lockwatch::LockState> {
    Ok(crate::lockwatch::unlock().await?)
}

/// Turns the lock on or off (off needs Touch ID).
#[tauri::command]
pub async fn app_lock_set(state: State<'_, AppState>, on: bool) -> CmdResult<crate::lockwatch::LockState> {
    Ok(crate::lockwatch::set_enabled(&state.store, on).await?)
}

/// Name of a server or resource, for Touch ID prompts.
async fn conn_name(state: &AppState, id: &str) -> String {
    state.store.get(id).await.map(|c| c.name).unwrap_or_else(|_| id.to_string())
}

/// Whether a sudo password is remembered for the server (Touch ID instead of typing it).
#[tauri::command]
pub async fn sudo_saved(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    let config = state.store.get(&id).await?;
    let server = if config.server_id.is_empty() { config.id } else { config.server_id };
    Ok(crate::sinlog::units::sudo_saved(&server).await)
}

/// Forgets the sudo password remembered for the server.
#[tauri::command]
pub async fn sudo_forget(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let config = state.store.get(&id).await?;
    let server = if config.server_id.is_empty() { config.id } else { config.server_id };
    state.sudo.forget(&server);
    Ok(crate::secrets::delete(&server, crate::sinlog::units::SUDO_SECRET).await?)
}

/// Where the Docker and Host commands of `id` run: «Questo Mac» ("local") or the server over SSH.
async fn runner_for(state: &AppState, id: &str) -> CmdResult<(String, crate::sinlog::runner::Runner)> {
    if crate::localenv::is_local(id) {
        return Ok((crate::localenv::LOCAL_ID.to_string(), crate::sinlog::runner::Runner::Local));
    }
    let (server, ssh) = unit_ssh(state, id).await?;
    Ok((server, crate::sinlog::runner::Runner::Ssh(ssh)))
}

async fn unit_ssh(state: &AppState, id: &str) -> CmdResult<(String, Arc<crate::ssh::SshSession>)> {
    let (config, target) = state.ssh_target(id).await?;
    let server = if config.server_id.is_empty() { config.id.clone() } else { config.server_id.clone() };
    Ok((server, state.ssh.get(&target).await?))
}

/// Start, stop, restart, reload, enable, disable or reset-failed a service, as root (see `sinlog::units`).
#[tauri::command]
pub async fn service_action(state: State<'_, AppState>, id: String, unit: String, action: String, password: Option<String>, remember: Option<bool>) -> CmdResult<crate::sinlog::units::UnitState> {
    use crate::sinlog::units;
    let script = units::action_script(&unit, &action)?;
    let (server, ssh) = unit_ssh(&state, &id).await?;
    let reason = format!("eseguire «systemctl {action} {unit}» con sudo su «{}»", conn_name(&state, &id).await);
    let out = units::sudo_run(&state.sudo, &server, &ssh, &script, password.as_deref(), remember.unwrap_or(false), &reason).await?;
    let r: CmdResult<units::UnitState> = if out.exit_code == Some(0) { Ok(units::state(&ssh, &unit).await?) } else { Err(units::failure(&out).into()) };
    logged(&state, &id, "Servizio", format!("systemctl {action} {unit} ({})", units::label(&action)), r).await
}

/// «Sistema» (Uptime tile): restarts, reboot needed, kernel, pending updates, automatic updates,
/// clock. One read-only command, no sudo.
#[tauri::command]
pub async fn host_system(state: State<'_, AppState>, id: String) -> CmdResult<crate::sinlog::system::SystemInfo> {
    use crate::sinlog::system;
    let (_, ssh) = unit_ssh(&state, &id).await?;
    let out = ssh.exec(&format!("sh -c {}", crate::drivers::dump::sh_quote(system::SCRIPT))).await?;
    Ok(system::parse(&out.stdout)?)
}

/// «Diagnosi dei servizi» (Servizi in errore tile): units in error or restarting, why, last log
/// lines, processes killed for lack of memory. Read only, no sudo.
#[tauri::command]
pub async fn services_diagnosis(state: State<'_, AppState>, id: String) -> CmdResult<crate::sinlog::svcdiag::ServicesDiag> {
    use crate::sinlog::svcdiag as sd;
    let (_, ssh) = unit_ssh(&state, &id).await?;
    let out = ssh.exec(&format!("sh -c {}", crate::drivers::dump::sh_quote(sd::LIST_SCRIPT))).await?;
    let listing = sd::parse_list(&out.stdout);
    let (units, more) = sd::chosen(&listing);
    let details = if units.is_empty() {
        Vec::new()
    } else {
        let out = ssh.exec(&format!("sh -c {}", crate::drivers::dump::sh_quote(&sd::detail_script(&units)))).await?;
        sd::parse_details(&out.stdout, &listing)
    };
    Ok(sd::finish(listing, details, more)?)
}

/// «Spazio su disco»: the folders of `path`, largest first, and the large files in it (read only;
/// with `sudo` also the folders the SSH user cannot read). `id` "local" is this Mac (no sudo).
#[tauri::command]
pub async fn disk_scan(state: State<'_, AppState>, id: String, path: String, sudo: Option<bool>, password: Option<String>, remember: Option<bool>) -> CmdResult<crate::sinlog::diskusage::DirScan> {
    use crate::sinlog::diskusage as du;
    if crate::localenv::is_local(&id) {
        return Ok(du::scan_local(&path).await?);
    }
    let path = du::check_path(&path)?;
    let (server, ssh) = unit_ssh(&state, &id).await?;
    let script = du::scan_script(&path);
    let t0 = std::time::Instant::now();
    let sudo = sudo.unwrap_or(false);
    let out = if sudo {
        let reason = format!("analizzare lo spazio di «{path}» con sudo su «{}»", conn_name(&state, &id).await);
        crate::sinlog::units::sudo_run(&state.sudo, &server, &ssh, &script, password.as_deref(), remember.unwrap_or(false), &reason).await?
    } else {
        ssh.exec(&format!("sh -c {}", crate::drivers::dump::sh_quote(&script))).await?
    };
    let mut scan = du::parse_scan(&path, &out.stdout)?;
    scan.sudo = sudo;
    scan.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(scan)
}

/// Disks of this Mac and the home folder, for «Spazio su disco» in «Questo Mac».
#[tauri::command]
pub async fn local_disks() -> CmdResult<crate::sinlog::diskusage::LocalDisks> {
    Ok(crate::sinlog::diskusage::local_disks().await?)
}

/// «Cosa si può liberare»: well-known reclaimable space with the command to free it (never run here).
/// With `path` (a folder that is not the root of its disk) only what is in that folder, or contains it.
#[tauri::command]
pub async fn disk_candidates(state: State<'_, AppState>, id: String, app_paths: Option<Vec<String>>, path: Option<String>) -> CmdResult<Vec<crate::sinlog::diskusage::Candidate>> {
    use crate::sinlog::diskusage as du;
    let scope = path.as_deref().map(du::check_path).transpose()?;
    if crate::localenv::is_local(&id) {
        return Ok(du::candidates_local(scope.as_deref()).await?);
    }
    let (config, ssh) = {
        let (config, target) = state.ssh_target(&id).await?;
        (config, state.ssh.get(&target).await?)
    };
    let mut apps = app_paths.unwrap_or_default();
    apps.extend(config.app_path.clone());
    // The server's other apps (the list in its form).
    if let Ok(server) = state.store.get_server(&config.server_id).await {
        apps.extend(server.apps.iter().map(|a| a.path.clone()).filter(|p| !p.trim().is_empty()));
    }
    apps.sort();
    apps.dedup();
    let out = ssh.exec(&format!("sh -c {}", crate::drivers::dump::sh_quote(&du::server_candidates_script(&apps, scope.as_deref())))).await?;
    Ok(du::parse_server_candidates(&out.stdout)?)
}

/// The unit file of a service and its drop-ins.
#[tauri::command]
pub async fn service_unit_file(state: State<'_, AppState>, id: String, unit: String) -> CmdResult<crate::sinlog::units::UnitFile> {
    let (_, ssh) = unit_ssh(&state, &id).await?;
    Ok(crate::sinlog::units::unit_file(&ssh, &unit).await?)
}

/// Writes the unit file (or an override of it), with a backup, then daemon-reload and, if asked, a restart.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn service_unit_save(
    state: State<'_, AppState>,
    id: String,
    unit: String,
    path: String,
    content: String,
    restart: bool,
    password: Option<String>,
    remember: Option<bool>,
) -> CmdResult<crate::sinlog::units::SaveResult> {
    use crate::sinlog::units;
    let (server, ssh) = unit_ssh(&state, &id).await?;
    // Where systemd loads the unit from now, asked again here: the only file besides overrides we write.
    let current = units::unit_file(&ssh, &unit).await?;
    units::writable(&unit, &path, &current.path)?;
    let tmp = units::upload_tmp(&ssh, &content).await?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let script = units::save_script(&unit, &path, &tmp, restart, &stamp)?;
    let reason = format!("salvare {path} con sudo su «{}»", conn_name(&state, &id).await);
    let out = match units::sudo_run(&state.sudo, &server, &ssh, &script, password.as_deref(), remember.unwrap_or(false), &reason).await {
        Ok(o) => o,
        Err(e) => {
            let _ = ssh.exec(&format!("rm -f -- {}", crate::drivers::dump::sh_quote(&tmp))).await;
            return Err(e);
        }
    };
    let r: CmdResult<units::SaveResult> = if out.exit_code == Some(0) {
        Ok(units::SaveResult { path: path.clone(), backup: units::backup_of(&out.stdout), warnings: units::verify(&ssh, &current.path).await, state: units::state(&ssh, &unit).await? })
    } else {
        let _ = ssh.exec(&format!("rm -f -- {}", crate::drivers::dump::sh_quote(&tmp))).await;
        Err(units::failure(&out).into())
    };
    let what = if restart { "salvato, daemon-reload e riavvio" } else { "salvato e daemon-reload" };
    logged(&state, &id, "Servizio", format!("{path} ({unit}): {what}\n\n{content}"), r).await
}

/// `systemctl daemon-reload`, as root.
#[tauri::command]
pub async fn systemd_reload(state: State<'_, AppState>, id: String, password: Option<String>, remember: Option<bool>) -> CmdResult<()> {
    let (server, ssh) = unit_ssh(&state, &id).await?;
    let reason = format!("eseguire «systemctl daemon-reload» con sudo su «{}»", conn_name(&state, &id).await);
    let out = crate::sinlog::units::sudo_run(&state.sudo, &server, &ssh, "systemctl daemon-reload 2>&1", password.as_deref(), remember.unwrap_or(false), &reason).await?;
    let r: CmdResult<()> = if out.exit_code == Some(0) { Ok(()) } else { Err(crate::sinlog::units::failure(&out).into()) };
    logged(&state, &id, "Servizio", "systemctl daemon-reload", r).await
}

// ---------- Docker ----------

/// Whether Docker is installed on the server (and remembers it, for the «Docker» tab).
#[tauri::command]
pub async fn docker_probe(state: State<'_, AppState>, id: String) -> CmdResult<crate::sinlog::docker::DockerInfo> {
    let (server, ssh) = runner_for(&state, &id).await?;
    let info = crate::sinlog::docker::probe(&ssh).await?;
    crate::sinlog::docker::remember(&state.store, &server, info.installed, info.version.clone()).await;
    Ok(info)
}

/// What Skipper knows about Docker on each server: server id → installed, version, when.
#[tauri::command]
pub async fn docker_detected(state: State<'_, AppState>) -> CmdResult<std::collections::HashMap<String, crate::sinlog::docker::Detected>> {
    Ok(crate::sinlog::docker::detected(&state.store).await)
}

/// Containers; `df` adds the disk usage (slow on big hosts: first load and manual refresh only).
#[tauri::command]
pub async fn docker_overview(state: State<'_, AppState>, id: String, df: Option<bool>) -> CmdResult<crate::sinlog::docker::DockerOverview> {
    let (_, ssh) = runner_for(&state, &id).await?;
    Ok(crate::sinlog::docker::overview(&ssh, df.unwrap_or(false)).await?)
}

#[tauri::command]
pub async fn docker_inspect(state: State<'_, AppState>, id: String, container: String) -> CmdResult<serde_json::Value> {
    let (_, ssh) = runner_for(&state, &id).await?;
    Ok(crate::sinlog::docker::inspect(&ssh, &container).await?)
}

/// Images, volumes and networks, with the containers using them.
#[tauri::command]
pub async fn docker_resources(state: State<'_, AppState>, id: String) -> CmdResult<crate::sinlog::docker::DockerResources> {
    let (_, ssh) = runner_for(&state, &id).await?;
    Ok(crate::sinlog::docker::resources(&ssh).await?)
}

/// Volume name → size (slow: `docker system df -v`).
#[tauri::command]
pub async fn docker_volume_sizes(state: State<'_, AppState>, id: String) -> CmdResult<std::collections::HashMap<String, String>> {
    let (_, ssh) = runner_for(&state, &id).await?;
    Ok(crate::sinlog::docker::volume_sizes(&ssh).await?)
}

/// Removes images, volumes or networks not in use (`kind`: image, volume, network).
#[tauri::command]
pub async fn docker_remove(state: State<'_, AppState>, id: String, kind: String, names: Vec<String>) -> CmdResult<String> {
    let (_, ssh) = runner_for(&state, &id).await?;
    let r: CmdResult<String> = crate::sinlog::docker::remove(&ssh, &kind, &names).await.map_err(Into::into);
    logged(&state, &id, "Docker", format!("docker {kind} rm {}", names.join(" ")), r).await
}

/// `docker <what> prune` (container, image, volume, network, builder); returns the space freed.
#[tauri::command]
pub async fn docker_prune(state: State<'_, AppState>, id: String, what: String, all: bool) -> CmdResult<Option<String>> {
    use crate::sinlog::docker;
    let (_, ssh) = runner_for(&state, &id).await?;
    let r: CmdResult<Option<String>> = docker::prune(&ssh, &what, all).await.map(|o| docker::reclaimed(&o)).map_err(Into::into);
    let freed = r.as_ref().ok().cloned().flatten().map(|f| format!(" (liberati {f})")).unwrap_or_default();
    logged(&state, &id, "Docker", format!("docker {what} prune{}{freed}", if all { " -a" } else { "" }), r).await
}

/// Live `docker stats` of the running containers, a frame every ~2 s; stop with `job_cancel(streamId)`.
#[tauri::command]
pub async fn docker_stats_start(app: tauri::AppHandle, state: State<'_, AppState>, id: String, stream_id: String, channel: Channel<crate::sinlog::docker::StatFrame>) -> CmdResult<()> {
    let (_, ssh) = runner_for(&state, &id).await?;
    let cancel = state.jobs.start(&stream_id);
    tauri::async_runtime::spawn(async move {
        let ch = channel.clone();
        if let Err(e) = crate::sinlog::docker::stream_stats(ssh, cancel, move |f| ch.send(f).is_ok()).await {
            log::warn!("docker stats: {e:#}");
        }
        app.state::<AppState>().jobs.finish(&stream_id);
    });
    Ok(())
}

/// start, stop, restart, pause, unpause, kill or rm on one or more containers (a compose project
/// is the list of its containers); `names` are only for the log.
#[tauri::command]
pub async fn docker_action(state: State<'_, AppState>, id: String, containers: Vec<String>, names: Vec<String>, action: String) -> CmdResult<String> {
    use crate::sinlog::docker;
    let (_, ssh) = runner_for(&state, &id).await?;
    let r: CmdResult<String> = docker::action(&ssh, &containers, &action).await.map_err(Into::into);
    let who = if names.is_empty() { containers.join(", ") } else { names.join(", ") };
    logged(&state, &id, "Docker", format!("docker {action} {who} ({})", docker::label(&action)), r).await
}

/// One of the maintenance commands of the Host view (`SAFE_ACTIONS`); the others are
/// logged on production servers.
#[tauri::command]
pub async fn laravel_artisan_action(state: State<'_, AppState>, id: String, app: Option<String>, action: String) -> CmdResult<CmdOutput> {
    if !laravel::SAFE_ACTIONS.contains(&action.as_str()) {
        return Err(crate::error::AppError::other(format!("«{action}» si esegue dal terminale")));
    }
    let (config, target) = state.ssh_target(&id).await?;
    let app = app_of(&config, app);
    let r: CmdResult<CmdOutput> = laravel::artisan(&state.ssh, &target, &app, &action).await.map_err(Into::into);
    if laravel::is_read_only(&action) {
        return r;
    }
    let r = match r {
        Ok(o) if !o.ok => Err(crate::error::AppError::other(o.output.trim().to_string())),
        r => r,
    };
    logged(&state, &id, "Laravel", format!("php artisan {action} ({app})"), r).await
}

// ---------- Agents (MCP) ----------

/// Agents installed on the server (OpenCode, Codex) with their version.
#[tauri::command]
pub async fn agent_detect(state: State<'_, AppState>, id: String) -> CmdResult<Vec<crate::mcp::launch::DetectedAgent>> {
    let (_, target) = state.ssh_target(&id).await?;
    let ssh = state.ssh.get(&target).await?;
    let user = state.store.find_server(&id).await?.and_then(|s| s.agent_user).filter(|u| !u.trim().is_empty());
    Ok(crate::mcp::launch::detect(&ssh, user.as_deref()).await?)
}

/// Opens read-only access for an agent on the server; returns the command that starts it.
#[tauri::command]
pub async fn agent_launch(app: tauri::AppHandle, state: State<'_, AppState>, id: String, agent: String, app_path: Option<String>) -> CmdResult<crate::mcp::AgentLaunch> {
    Ok(state.agents.launch(app.clone(), &id, &agent, app_path.as_deref()).await?)
}

/// Brave mode: opens access for Claude Code on this Mac; returns the command for the Mac's terminal.
/// «Agente su tutti i server»: Claude Code on this Mac, read-only on every server with agents on.
#[tauri::command]
pub async fn agent_fleet_launch(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<crate::mcp::AgentLaunch> {
    Ok(state.agents.fleet_launch(app.clone()).await?)
}

#[tauri::command]
pub async fn agent_fleet_list(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::fleet::FleetInfo>> {
    Ok(state.agents.fleet_list().await)
}

#[tauri::command]
pub async fn agent_launch_local(app: tauri::AppHandle, state: State<'_, AppState>, id: String, app_path: Option<String>) -> CmdResult<crate::mcp::AgentLaunch> {
    Ok(state.agents.launch_local(app.clone(), &id, app_path.as_deref()).await?)
}

/// Passwordless sudo of a server, as the server says it is now.
#[tauri::command]
pub async fn brave_status(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<crate::mcp::brave::BraveStatus> {
    Ok(state.agents.brave_status(&app, &id).await?)
}

/// Passwordless sudo switched on from this Mac and still running (all servers).
#[tauri::command]
pub async fn brave_list(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::brave::BraveStatus>> {
    Ok(state.agents.brave_list())
}

/// Switches passwordless sudo on for `minutes` (the password is used once, never stored).
#[tauri::command]
pub async fn brave_enable(app: tauri::AppHandle, state: State<'_, AppState>, id: String, password: Option<String>, minutes: u32, reason: String, scope: Option<crate::mcp::brave::Scope>) -> CmdResult<crate::mcp::brave::BraveStatus> {
    let password = password.filter(|p| !p.is_empty());
    Ok(state.agents.brave_enable(app.clone(), &id, password.as_deref(), minutes, &reason, scope.unwrap_or_default()).await?)
}

#[tauri::command]
pub async fn brave_disable(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<crate::mcp::brave::BraveStatus> {
    Ok(state.agents.brave_disable(&app, &id, "Revoca ora").await?)
}

/// Moves the expiry of passwordless sudo (the password only under «solo servizi»).
#[tauri::command]
pub async fn brave_extend(app: tauri::AppHandle, state: State<'_, AppState>, id: String, minutes: u32, password: Option<String>) -> CmdResult<crate::mcp::brave::BraveStatus> {
    Ok(state.agents.brave_extend(app.clone(), &id, minutes, password.as_deref()).await?)
}

/// The «rapporto d'intervento» of the latest brave intervention (or of the last `hours`).
#[tauri::command]
pub async fn brave_report(state: State<'_, AppState>, id: String, hours: Option<u32>) -> CmdResult<crate::mcp::report::Report> {
    let server = state.store.get_server(&id).await?;
    Ok(crate::mcp::report::build(&state.store, &server.id, &server.name, hours).await?)
}

#[tauri::command]
pub async fn brave_settings_get(state: State<'_, AppState>) -> CmdResult<crate::mcp::brave::BraveSettings> {
    Ok(crate::mcp::brave::BraveSettings::load(&state.store).await)
}

#[tauri::command]
pub async fn brave_settings_set(state: State<'_, AppState>, settings: crate::mcp::brave::BraveSettings) -> CmdResult<crate::mcp::brave::BraveSettings> {
    Ok(crate::mcp::brave::BraveSettings::save(&state.store, settings).await?)
}

#[tauri::command]
pub async fn agent_stop(app: tauri::AppHandle, state: State<'_, AppState>, session: String) -> CmdResult<()> {
    state.agents.end(&app, &session, "interrotto da Skipper").await;
    Ok(())
}

#[tauri::command]
pub async fn agent_list(state: State<'_, AppState>, id: Option<String>) -> CmdResult<Vec<crate::mcp::AgentInfo>> {
    Ok(state.agents.list(id.as_deref()))
}

/// Proposals of the agents waiting for the user.
#[tauri::command]
pub async fn agent_pending(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::propose::Proposal>> {
    Ok(state.agents.pending())
}

/// Approves (possibly with edited SQL) or rejects a proposal; the agent's call returns.
#[tauri::command]
pub async fn agent_decide(state: State<'_, AppState>, id: String, decision: crate::mcp::propose::Decision) -> CmdResult<()> {
    Ok(state.agents.decide(&id, decision)?)
}

/// Files of the app changed since the agent session started (written by Skipper, or otherwise).
#[tauri::command]
pub async fn agent_changes(app: tauri::AppHandle, state: State<'_, AppState>, session: String) -> CmdResult<Vec<crate::mcp::files::FileChange>> {
    Ok(state.agents.changes(&app, &session).await?)
}

/// Puts a changed file back as it was when the session started.
#[tauri::command]
pub async fn agent_revert(app: tauri::AppHandle, state: State<'_, AppState>, session: String, path: String) -> CmdResult<String> {
    Ok(state.agents.revert(&app, &session, &path).await?)
}

// ---------- Investigations ----------

/// The customer's text with e-mails, phones, tax codes and IBANs masked.
#[tauri::command]
pub async fn investigation_mask(text: String) -> CmdResult<String> {
    Ok(crate::mcp::mask::free_text(&text))
}

#[tauri::command]
pub async fn investigation_default_guide() -> CmdResult<String> {
    Ok(crate::mcp::investigate::DEFAULT_GUIDE.to_string())
}

/// In the team archive in the background, when the server is shared (or at the next sync).
fn publish_investigation(app: &tauri::AppHandle, id: &str) {
    let (app, id) = (app.clone(), id.to_string());
    tauri::async_runtime::spawn(async move {
        let state = tauri::Manager::state::<AppState>(&app);
        crate::team::investigations::publish(&state, &id).await;
    });
}

#[tauri::command]
pub async fn investigation_save(app: tauri::AppHandle, state: State<'_, AppState>, input: crate::mcp::investigate::InvestigationInput) -> CmdResult<crate::mcp::investigate::Investigation> {
    let inv = crate::mcp::investigate::save(&state, input).await?;
    publish_investigation(&app, &inv.id);
    Ok(inv)
}

#[tauri::command]
pub async fn investigation_list(state: State<'_, AppState>, server_id: Option<String>) -> CmdResult<Vec<crate::mcp::investigate::Investigation>> {
    Ok(crate::mcp::investigate::list(&state, server_id.as_deref()).await?)
}

/// A new draft reply to the customer in the tone given (not saved).
#[tauri::command]
pub async fn investigation_reply(state: State<'_, AppState>, id: String, tone: String, outcome: Option<String>, current: String) -> CmdResult<String> {
    Ok(crate::mcp::investigate::draft_reply(&state, &id, &tone, outcome.as_deref(), &current).await?)
}

#[tauri::command]
pub async fn investigation_get(state: State<'_, AppState>, id: String) -> CmdResult<crate::mcp::investigate::Investigation> {
    Ok(crate::mcp::investigate::get(&state, &id).await?)
}

#[tauri::command]
pub async fn investigation_images(state: State<'_, AppState>, id: String) -> CmdResult<Vec<crate::mcp::investigate::ImageData>> {
    Ok(crate::mcp::investigate::images(&state, &id).await?)
}

#[tauri::command]
pub async fn investigation_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    // On a shared server, from the archive first: if it cannot be reached, nothing changes.
    if let Ok(inv) = crate::mcp::investigate::get(&state, &id).await {
        crate::team::investigations::unpublish(&state, &inv).await?;
    }
    Ok(state.store.delete_investigation(&id).await?)
}

/// Starts an agent on the investigation: returns the command and the first message to type.
#[tauri::command]
pub async fn investigation_launch(app: tauri::AppHandle, state: State<'_, AppState>, id: String, agent: String) -> CmdResult<crate::mcp::AgentLaunch> {
    let l = state.agents.launch_investigation(app.clone(), &id, &agent).await?;
    publish_investigation(&app, &id);
    Ok(l)
}

/// Starts Claude Code on this Mac on the investigation (brief through Skipper's MCP).
#[tauri::command]
pub async fn investigation_launch_local(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<crate::mcp::AgentLaunch> {
    let l = state.agents.launch_investigation_local(app.clone(), &id).await?;
    publish_investigation(&app, &id);
    Ok(l)
}

/// «Accesso da Claude Code»: state of the endpoint and the command to register it.
#[tauri::command]
pub async fn mcp_external_status(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<crate::mcp::external::ExternalStatus> {
    Ok(state.agents.external_status(&app).await)
}

#[tauri::command]
pub async fn mcp_external_set(app: tauri::AppHandle, state: State<'_, AppState>, settings: crate::mcp::external::ExternalSettings) -> CmdResult<crate::mcp::external::ExternalStatus> {
    if settings.port < 1024 {
        return Err(anyhow::anyhow!("porta non valida: usane una da 1024 in su").into());
    }
    // The plugin's options are Skipper's, not the page's.
    let old = crate::mcp::external::load(&state.store).await;
    let settings = crate::mcp::external::ExternalSettings { plugin: old.plugin, plugin_version: old.plugin_version, ..settings };
    crate::mcp::external::save(&state.store, &settings).await?;
    // Only switching on/off or the port restart the endpoint (and drop the proposals waiting):
    // the permissions are read again at every call.
    if old.enabled == settings.enabled && old.port == settings.port {
        return Ok(state.agents.external_status(&app).await);
    }
    let st = state.agents.external_apply(app.clone()).await;
    if old.port != settings.port {
        crate::mcp::external::plugin_sync(&state.store).await?;
    }
    Ok(st)
}

/// A new token: the registered Claude Code stops working until registered again.
#[tauri::command]
pub async fn mcp_external_regenerate(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<crate::mcp::external::ExternalStatus> {
    crate::mcp::external::regenerate().await?;
    let st = state.agents.external_apply(app.clone()).await;
    crate::mcp::external::plugin_sync(&state.store).await?;
    Ok(st)
}

/// The main window answers a question of «Accesso da Claude Code» (see `mcp::uiquery`).
#[tauri::command]
pub fn ui_answer(id: String, value: serde_json::Value) -> bool {
    crate::mcp::uiquery::answer(&id, value)
}

/// Installs the plugin `skipper` in Claude Code (user scope) on this Mac.
#[tauri::command]
pub async fn mcp_external_register(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<String> {
    let dir = app.path().app_data_dir().map_err(anyhow::Error::from)?;
    Ok(state.agents.external_register(&app, &dir).await?)
}

/// «Server MCP» of the user (Tracker…): in the Assistente's chat and in «Servizi MCP».
#[tauri::command]
pub async fn mcp_servers_list(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    Ok(crate::mcp::servers::list(&state.store).await)
}

#[tauri::command]
pub async fn mcp_server_save(state: State<'_, AppState>, input: crate::mcp::servers::ServerInput) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    if let Some(id) = &input.id {
        crate::mcp::client::forget(id);
    }
    Ok(crate::mcp::servers::save(&state.store, input).await?)
}

#[tauri::command]
pub async fn mcp_server_enable(state: State<'_, AppState>, id: String, enabled: bool) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    Ok(crate::mcp::servers::set_enabled(&state.store, &id, enabled).await?)
}

#[tauri::command]
pub async fn mcp_server_delete(state: State<'_, AppState>, id: String) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    crate::mcp::client::forget(&id);
    Ok(crate::mcp::servers::delete(&state.store, &id).await?)
}

/// The configuration as JSON (with the token), for «Modifica».
#[tauri::command]
pub async fn mcp_server_config(id: String) -> CmdResult<String> {
    Ok(crate::mcp::servers::config_text(&id).await?)
}

/// The servers in `~/.claude.json` (no header values).
#[tauri::command]
pub async fn mcp_import_scan(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::servers::ImportCandidate>> {
    Ok(crate::mcp::servers::import_scan(&state.store).await?)
}

#[tauri::command]
pub async fn mcp_import_apply(state: State<'_, AppState>, keys: Vec<String>) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    let all = crate::mcp::servers::import_apply(&state.store, &keys).await?;
    for s in &all {
        crate::mcp::client::forget(&s.id);
    }
    Ok(all)
}

/// The tools of a server (http), called directly.
#[tauri::command]
pub async fn mcp_tools(id: String) -> CmdResult<Vec<serde_json::Value>> {
    let cfg = crate::mcp::servers::config(&id).await?;
    Ok(crate::mcp::client::tools(&id, &cfg).await?)
}

/// Calls a tool of a server (http) directly, without Claude.
#[tauri::command]
pub async fn mcp_call(state: State<'_, AppState>, id: String, tool: String, args: serde_json::Value, origin: Option<String>) -> CmdResult<crate::mcp::client::CallOutput> {
    let origin = origin.unwrap_or_else(|| "strumenti".into());
    let server = crate::mcp::servers::list(&state.store).await.into_iter().find(|s| s.id == id).ok_or_else(|| anyhow::anyhow!("server MCP non trovato"))?;
    if server.perm(&tool) == "deny" {
        return Err(anyhow::anyhow!("lo strumento {tool} è vietato (Servizi MCP → Strumenti → permessi)").into());
    }
    let cfg = crate::mcp::servers::config(&id).await?;
    let t0 = std::time::Instant::now();
    let out = crate::mcp::client::call(&id, &cfg, &tool, args.clone()).await;
    let ms = Some(t0.elapsed().as_millis() as i64);
    match &out {
        Ok(o) => crate::mcp::servers::record(&state.store, &id, &tool, &origin, &args, !o.is_error, o.is_error.then_some(o.text.as_str()), ms, (!o.is_error).then_some(o.text.as_str())).await,
        Err(e) => crate::mcp::servers::record(&state.store, &id, &tool, &origin, &args, false, Some(&format!("{e:#}")), ms, None).await,
    }
    Ok(out?)
}

/// «Registro» of the MCP calls made from Skipper, newest first (`before`: id, for the next page).
#[tauri::command]
pub async fn mcp_calls_list(state: State<'_, AppState>, server_id: Option<String>, search: String, before: Option<i64>) -> CmdResult<Vec<crate::store::McpCall>> {
    Ok(state.store.list_mcp_calls(server_id.as_deref(), &search, before, 200).await?)
}

#[tauri::command]
pub async fn mcp_calls_clear(state: State<'_, AppState>, server_id: Option<String>) -> CmdResult<u64> {
    Ok(state.store.clear_mcp_calls(server_id.as_deref()).await?)
}

/// Permissions of a server's tools: default ("allow"/"ask") and per tool ("allow"/"ask"/"deny").
#[tauri::command]
pub async fn mcp_server_perms(state: State<'_, AppState>, id: String, default_perm: String, perms: std::collections::BTreeMap<String, String>) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    Ok(crate::mcp::servers::set_perms(&state.store, &id, &default_perm, perms).await?)
}

#[tauri::command]
pub async fn mcp_server_perm(state: State<'_, AppState>, id: String, tool: String, perm: String) -> CmdResult<Vec<crate::mcp::servers::McpServer>> {
    Ok(crate::mcp::servers::set_perm(&state.store, &id, &tool, &perm).await?)
}

/// Saved calls of «Servizi MCP».
#[tauri::command]
pub async fn mcp_saved_list(state: State<'_, AppState>) -> CmdResult<Vec<crate::mcp::servers::SavedCall>> {
    Ok(crate::mcp::servers::saved_list(&state.store).await)
}

#[tauri::command]
pub async fn mcp_saved_save(state: State<'_, AppState>, call: crate::mcp::servers::SavedCall) -> CmdResult<Vec<crate::mcp::servers::SavedCall>> {
    Ok(crate::mcp::servers::saved_save(&state.store, call).await?)
}

/// A recipe's call to Skipper itself (server "skipper"): the hours worked or the news, which just read.
#[tauri::command]
pub async fn recipe_skipper_call(state: State<'_, AppState>, tool: String, args: serde_json::Value) -> CmdResult<String> {
    Ok(crate::mcp::servers::skipper_box_call(&state, &tool, &args).await?)
}

#[tauri::command]
pub async fn mcp_saved_reorder(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<Vec<crate::mcp::servers::SavedCall>> {
    Ok(crate::mcp::servers::saved_reorder(&state.store, &ids).await?)
}

#[tauri::command]
pub async fn mcp_saved_delete(state: State<'_, AppState>, id: String) -> CmdResult<Vec<crate::mcp::servers::SavedCall>> {
    // A box of a personal dashboard goes among the boxes removed lately, to be put back.
    if let Some(old) = crate::mcp::servers::saved_list(&state.store).await.into_iter().find(|c| c.id == id) {
        if old.board.is_empty() {
            crate::mcp::box_versions::forget_box(&state.store, &id).await?;
        } else {
            crate::mcp::box_versions::removed(&state.store, &old, "utente").await?;
        }
    }
    Ok(crate::mcp::servers::saved_delete(&state.store, &id).await?)
}

/// «Memoria dell'Assistente»: the general part and one per MCP server.
#[tauri::command]
pub async fn ai_memory_get(state: State<'_, AppState>) -> CmdResult<crate::ai_memory::Memory> {
    Ok(crate::ai_memory::get(&state.store).await)
}

#[tauri::command]
pub async fn ai_memory_set(state: State<'_, AppState>, memory: crate::ai_memory::Memory) -> CmdResult<()> {
    Ok(crate::ai_memory::save(&state.store, &memory).await?)
}

/// «Ore lavorate»: settings (hours, sources, Tracker tool, tasks remembered).
#[tauri::command]
pub async fn worklog_settings_get(state: State<'_, AppState>) -> CmdResult<crate::worklog::Settings> {
    Ok(crate::worklog::settings(&state.store).await)
}

#[tauri::command]
pub async fn worklog_settings_set(state: State<'_, AppState>, settings: crate::worklog::Settings) -> CmdResult<()> {
    Ok(crate::worklog::save_settings(&state.store, &settings).await?)
}

/// «Rimanda» on the end-of-day summary of the hours: again in `minutes`.
#[tauri::command]
pub fn worklog_reminder_snooze(minutes: u64) {
    crate::worklog::reminder::snooze(minutes);
}

/// The version of Claude Code on this Mac (None: not installed or not in the PATH of `agent_path`).
#[tauri::command]
pub async fn agent_detect_local() -> Option<String> {
    let (out, code) = crate::localenv::run_agent("claude --version").await.ok()?;
    let v = out.lines().next().unwrap_or("").trim().to_string();
    (code == Some(0) && !v.is_empty()).then_some(v)
}

/// «Assistente»: one answer of Claude Code on this Mac, streamed on `channel`; stop with `job_cancel(jobId)`.
#[tauri::command]
pub async fn ai_ask(app: tauri::AppHandle, state: State<'_, AppState>, job_id: String, request: crate::ai::AiRequest, channel: Channel<crate::ai::AiEvent>) -> CmdResult<()> {
    let cancel = state.jobs.start(&job_id);
    tauri::async_runtime::spawn(async move {
        let send = |e: crate::ai::AiEvent| {
            let _ = channel.send(e);
        };
        if let Err(e) = crate::ai::ask(request, cancel, send).await {
            let _ = channel.send(crate::ai::AiEvent::Failed { message: format!("{e:#}") });
        }
        app.state::<AppState>().jobs.finish(&job_id);
    });
    Ok(())
}

/// The Assistente's chat: starts Claude Code with Skipper's tools; events on `channel`. Returns the chat id.
#[tauri::command]
pub async fn chat_start(app: tauri::AppHandle, model: String, dashboard: Option<String>, channel: Channel<crate::ai::ChatEvent>) -> CmdResult<String> {
    Ok(crate::ai::chat_start(app, &model, dashboard, move |e| {
        let _ = channel.send(e);
    })
    .await?)
}

#[tauri::command]
pub async fn chat_send(id: String, text: String, screen: Option<(String, String)>, mask: bool) -> CmdResult<()> {
    Ok(crate::ai::chat_send(&id, &text, screen, mask).await?)
}

#[tauri::command]
pub async fn chat_stop(id: String) -> CmdResult<()> {
    Ok(crate::ai::chat_stop(&id).await?)
}

#[tauri::command]
pub async fn chat_end(app: tauri::AppHandle, id: String) -> CmdResult<()> {
    crate::ai::chat_end(&app, &id).await;
    Ok(())
}

/// Takes back the access to a server opened for a chat; returns the servers still open for it.
#[tauri::command]
pub async fn chat_revoke(state: State<'_, AppState>, id: String, server_id: String) -> CmdResult<Vec<String>> {
    let a = state.agents.assistant(&id).ok_or_else(|| anyhow::anyhow!("chat chiusa"))?;
    a.revoke(&server_id).await;
    Ok(a.granted())
}

/// Why a file (path relative to its repository) holds secrets and must not reach the Assistente.
#[tauri::command]
pub fn ai_secret_file(path: String) -> Option<String> {
    crate::mcp::secrets::secret(&crate::mcp::secrets::Project::default(), &path).map(str::to_string)
}

/// What the Assistente reads from a repository (diff for the commit message, a commit to explain).
#[tauri::command]
pub async fn git_ai_context(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, source: crate::git::AiSource) -> CmdResult<crate::git::AiContextText> {
    Ok(crate::git::ai_context(&state, &conn_id, &top, trusted.as_deref(), &source).await?)
}

/// A screenshot dragged from the Finder (the webview gets paths, not files): as a data URL.
#[tauri::command]
pub async fn investigation_read_local(path: String) -> CmdResult<crate::mcp::investigate::ImageData> {
    use base64::Engine;
    let p = std::path::Path::new(&path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "pdf" => "application/pdf",
        _ => return Err(anyhow::anyhow!("{} non è un'immagine (PNG, JPEG, GIF, WebP) né un PDF", p.display()).into()),
    };
    let meta = tokio::fs::metadata(p).await.map_err(anyhow::Error::from)?;
    if meta.len() > 15 * 1024 * 1024 {
        return Err(anyhow::anyhow!("{} è troppo grande (al massimo 15 MB)", p.display()).into());
    }
    let bytes = tokio::fs::read(p).await.map_err(anyhow::Error::from)?;
    Ok(crate::mcp::investigate::ImageData {
        name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "screenshot".into()),
        mime: mime.into(),
        data_url: format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)),
    })
}

// ---------- Git (File and Terminale) ----------

async fn git_read(state: &AppState, conn_id: &str, script: String) -> CmdResult<String> {
    let out = crate::git::exec_on(state, conn_id, &script, None, 20).await?;
    if out.stdout.starts_with("__GIT_NODIR__") {
        return Err(crate::error::AppError::other("la cartella del repository non esiste più"));
    }
    if out.exit_code != Some(0) {
        return Err(crate::error::AppError::other(format!("git: {}", format!("{}{}", out.stdout, out.stderr).trim())));
    }
    Ok(out.stdout)
}

/// State of the repository containing `dir` (kind "none" outside a repository). Read only, no locks.
#[tauri::command]
pub async fn git_status(state: State<'_, AppState>, conn_id: String, dir: String, trusted: Option<String>, untracked_all: Option<bool>) -> CmdResult<crate::git::GitStatus> {
    Ok(crate::git::status(&state, &conn_id, &dir, trusted.as_deref(), untracked_all.unwrap_or(false)).await?)
}

/// A file in a version: `rev` a commit, "" the index, missing = the file on disk.
#[tauri::command]
pub async fn git_text(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, rev: Option<String>, path: String) -> CmdResult<crate::git::GitText> {
    Ok(crate::git::text(&state, &conn_id, &top, trusted.as_deref(), rev.as_deref(), &path).await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn git_log(
    state: State<'_, AppState>,
    conn_id: String,
    top: String,
    trusted: Option<String>,
    all: bool,
    limit: Option<u32>,
    path: Option<String>,
    refs: Option<Vec<String>>,
    authors: Option<Vec<String>>,
) -> CmdResult<Vec<crate::git::GitCommit>> {
    let script = crate::git::log_script_with(&top, trusted.as_deref(), all, limit.unwrap_or(200), path.as_deref(), &refs.unwrap_or_default(), &authors.unwrap_or_default())?;
    let out = git_read(&state, &conn_id, script).await;
    match out {
        Ok(o) => Ok(crate::git::parse_log(&o)),
        // A repository without commits.
        Err(e) if e.to_string().contains("does not have any commits") => Ok(vec![]),
        Err(e) => Err(e),
    }
}

/// Files changed by a commit (against `parent`, or the empty tree for the first commit).
#[tauri::command]
pub async fn git_commit_files(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, hash: String, parent: Option<String>) -> CmdResult<Vec<crate::git::GitChange>> {
    let out = git_read(&state, &conn_id, crate::git::show_script(&top, trusted.as_deref(), &hash, parent.as_deref())?).await?;
    Ok(crate::git::parse_name_status(&out))
}

/// The whole message of a commit.
#[tauri::command]
pub async fn git_commit_body(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, hash: String) -> CmdResult<String> {
    Ok(git_read(&state, &conn_id, crate::git::body_script(&top, trusted.as_deref(), &hash)?).await?.trim_end().to_string())
}

#[tauri::command]
pub async fn git_refs(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>) -> CmdResult<Vec<crate::git::GitRef>> {
    Ok(crate::git::parse_refs(&git_read(&state, &conn_id, crate::git::refs_script(&top, trusted.as_deref())).await?))
}

#[tauri::command]
pub async fn git_stashes(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>) -> CmdResult<Vec<crate::git::GitStash>> {
    Ok(crate::git::parse_stashes(&git_read(&state, &conn_id, crate::git::stash_script(&top, trusted.as_deref())).await?))
}

#[tauri::command]
pub async fn git_blame(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, path: String) -> CmdResult<Vec<crate::git::BlameLine>> {
    let out = crate::git::exec_on(&state, &conn_id, &crate::git::blame_script(&top, trusted.as_deref(), &path)?, None, 30).await?;
    Ok(crate::git::parse_blame(&out.stdout)?)
}

/// The command an action runs, for the confirmation box.
#[tauri::command]
pub async fn git_preview(action: crate::git::GitAction) -> CmdResult<String> {
    Ok(action.preview()?)
}

/// Runs an action of the Git panel (in the production log on production servers).
#[tauri::command]
pub async fn git_run(state: State<'_, AppState>, conn_id: String, top: String, trusted: Option<String>, action: crate::git::GitAction) -> CmdResult<crate::git::GitRunResult> {
    let preview = action.preview()?;
    let r = crate::git::run(&state, &conn_id, &top, trusted.as_deref(), &action).await;
    let err = match &r {
        Ok(x) if !x.ok => Some(x.output.clone()),
        Ok(_) => None,
        Err(e) => Some(format!("{e:#}")),
    };
    if !crate::localenv::is_local(&conn_id) {
        prod_log(&state, &conn_id, "Git", format!("{top}: {preview}"), err).await;
    }
    Ok(r?)
}
