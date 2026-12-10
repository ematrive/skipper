//! Procedure: standard operations on the servers (new SinLog user, …), versioned in a git
//! repository and run step by step by Skipper. They took the place of the Runbook (migrated
//! as drafts). See `format` for the file, `run` for the engine, `repo` for the repository.
pub mod agent;
pub mod format;
pub mod redact;
pub mod repo;
pub mod run;
pub mod template;

use serde::Serialize;
use serde_json::{Map, Value};
use tauri::ipc::Channel;
use tauri::{Manager, State};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use format::Procedure;
use run::{Origin, RunEvent};

const MIGRATED_KEY: &str = "procedures.migratedRunbooks";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcedureInfo {
    pub id: String,
    /// `repo` | `draft`
    pub source: String,
    /// Folder inside the procedures folder (`a/b`, empty = at the top; always empty for drafts).
    pub folder: String,
    pub title: String,
    pub description: String,
    pub version: String,
    pub tags: Vec<String>,
    pub steps: usize,
    /// Can run on several servers at once.
    pub multi_server: bool,
    /// Why the file can't be used.
    pub error: Option<String>,
    /// Changed in the clone and not committed.
    pub changed: bool,
}

fn info(id: &str, source: &str, parsed: &anyhow::Result<Procedure>) -> ProcedureInfo {
    match parsed {
        Ok(p) => ProcedureInfo {
            id: id.into(),
            source: source.into(),
            folder: String::new(),
            title: p.title.clone(),
            description: p.description.clone(),
            version: p.version.clone(),
            tags: p.tags.clone(),
            steps: p.steps.len(),
            multi_server: format::multi_server(p),
            error: None,
            changed: false,
        },
        Err(e) => ProcedureInfo {
            id: id.into(),
            source: source.into(),
            folder: String::new(),
            title: id.into(),
            description: String::new(),
            version: String::new(),
            tags: vec![],
            steps: 0,
            multi_server: false,
            error: Some(format!("{e:#}")),
            changed: false,
        },
    }
}

fn check_source(source: &str) -> CmdResult<()> {
    match source {
        "repo" | "draft" => Ok(()),
        _ => Err(AppError::other(format!("origine «{source}» sconosciuta"))),
    }
}

/// The text of a procedure (repository or draft).
async fn text_of(state: &AppState, source: &str, id: &str) -> CmdResult<String> {
    check_source(source)?;
    if source == "repo" {
        return Ok(repo::read(state, id).await?);
    }
    state.store.list_procedure_drafts().await?.into_iter().find(|(d, _, _)| d == id).map(|(_, t, _)| t).ok_or_else(|| AppError::other(format!("bozza {id} non trovata")))
}

pub(crate) async fn load(state: &AppState, source: &str, id: &str) -> CmdResult<(Procedure, Origin)> {
    let p = format::parse(&text_of(state, source, id).await?)?;
    let origin = if source == "repo" {
        let st = repo::status(state).await.unwrap_or_default();
        let file = format!("{}/{id}.toml", repo::settings(state).await?.subdir.trim().trim_matches('/'));
        Origin { source: source.into(), repo_sha: st.sha.clone(), dirty: st.ahead > 0 || st.changed.iter().any(|c| c.trim_start_matches("./") == file || c.ends_with(&format!("{id}.toml"))) }
    } else {
        Origin { source: source.into(), repo_sha: None, dirty: true }
    };
    Ok((p, origin))
}

// ---------- settings and repository ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub settings: repo::RepoSettings,
    /// Where the clone is (also when `settings.dir` is empty).
    pub dir: String,
}

#[tauri::command]
pub async fn procedure_settings_get(state: State<'_, AppState>) -> CmdResult<SettingsView> {
    let settings = repo::settings(&state).await?;
    Ok(SettingsView { dir: settings.dir().display().to_string(), settings })
}

#[tauri::command]
pub async fn procedure_settings_save(state: State<'_, AppState>, settings: repo::RepoSettings) -> CmdResult<()> {
    Ok(repo::save_settings(&state, &settings).await?)
}

#[tauri::command]
pub async fn procedure_repo_status(state: State<'_, AppState>) -> CmdResult<repo::RepoStatus> {
    Ok(repo::status(&state).await?)
}

#[tauri::command]
pub async fn procedure_repo_sync(state: State<'_, AppState>) -> CmdResult<repo::RepoStatus> {
    Ok(repo::sync(&state).await?)
}

// ---------- list, read, write ----------

#[tauri::command]
pub async fn procedure_list(state: State<'_, AppState>) -> CmdResult<Vec<ProcedureInfo>> {
    if state.store.get_setting::<bool>(MIGRATED_KEY).await?.is_none() {
        if let Err(e) = migrate_runbooks(&state).await {
            log::warn!("migrazione dei runbook: {e:#}");
        }
        state.store.set_setting(MIGRATED_KEY, Some(&true)).await?;
    }
    Ok(list_all(&state).await?)
}

/// The procedures of the repository and the drafts.
pub(crate) async fn list_all(state: &AppState) -> anyhow::Result<Vec<ProcedureInfo>> {
    let st = repo::status(state).await.unwrap_or_default();
    let mut out: Vec<ProcedureInfo> = repo::list(state)
        .await?
        .iter()
        .map(|f| {
            let mut i = info(&f.id, "repo", &f.parsed);
            i.folder = f.folder.clone();
            i.changed = st.changed.iter().any(|c| c.ends_with(&format!("{}.toml", f.id)));
            i
        })
        .collect();
    for (id, text, _) in state.store.list_procedure_drafts().await? {
        out.push(info(&id, "draft", &format::parse(&text)));
    }
    Ok(out)
}

// ---------- Claude Code of the Mac ----------

/// «Usa Claude Code del Mac»: a session with the procedure tools for `server_id`, starting from
/// procedure `id`; the command for the Mac's terminal.
#[tauri::command]
pub async fn procedure_agent_launch(app: tauri::AppHandle, state: State<'_, AppState>, server_id: String, source: String, id: String, request: String, files: Vec<String>) -> CmdResult<crate::mcp::AgentLaunch> {
    let (p, _) = load(&state, &source, &id).await?;
    Ok(state.agents.procedure_launch(app, &server_id, &p, &request, &files).await?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRun {
    /// The steps that only read (the dry runs), with their outcome.
    pub steps: Vec<run::CheckedStep>,
    /// The steps a real run would do next, not run here.
    pub not_run: Vec<String>,
}

/// «Prova senza scrivere»: values, preconditions and the read-only steps at the start of the
/// procedure (its dry runs) on the server; nothing that writes runs.
#[tauri::command]
pub async fn procedure_dry_run(state: State<'_, AppState>, server_id: String, source: String, id: String, values: Map<String, Value>, app: Option<String>) -> CmdResult<DryRun> {
    let (p, _) = load(&state, &source, &id).await?;
    let cancel = tokio_util::sync::CancellationToken::new();
    let t = run::target_app(&state, &server_id, app.as_deref()).await?;
    let src = run::read_sources(&state, &p, &t, &cancel).await?;
    let steps = run::check_only(&state, &p, &t, &src, &values, &cancel).await?;
    let not_run = p.steps.iter().skip(steps.len()).map(|s| s.label()).collect();
    Ok(DryRun { steps, not_run })
}

/// Batches of Claude Code waiting for the user's approval.
#[tauri::command]
pub fn procedure_batches() -> Vec<agent::BatchView> {
    agent::pending()
}

#[tauri::command]
pub fn procedure_batch_decide(id: String, decision: agent::Decision) -> bool {
    agent::decide(&id, decision)
}

/// Texts for the customer of Claude Code's batches, until «Fatto».
#[tauri::command]
pub fn procedure_batch_messages() -> Vec<agent::BatchMessage> {
    agent::messages()
}

#[tauri::command]
pub fn procedure_batch_message_done(key: String) {
    agent::message_done(&key)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcedureText {
    pub text: String,
    pub procedure: Option<Procedure>,
    pub error: Option<String>,
}

fn parsed(text: String) -> ProcedureText {
    match format::parse(&text) {
        Ok(p) => ProcedureText { text, procedure: Some(p), error: None },
        Err(e) => ProcedureText { text, procedure: None, error: Some(format!("{e:#}")) },
    }
}

#[tauri::command]
pub async fn procedure_get(state: State<'_, AppState>, source: String, id: String) -> CmdResult<ProcedureText> {
    Ok(parsed(text_of(&state, &source, &id).await?))
}

#[tauri::command]
pub fn procedure_validate(text: String) -> ProcedureText {
    parsed(text)
}

/// Saves a procedure: into the clone of the repository (not committed) or as a draft.
/// `replaces`: its id before the edit (renamed = the old file goes).
#[tauri::command]
pub async fn procedure_write(state: State<'_, AppState>, source: String, replaces: Option<String>, text: String, folder: Option<String>) -> CmdResult<ProcedureInfo> {
    check_source(&source)?;
    let p = format::parse(&text)?;
    if source == "repo" {
        repo::write(&state, &text, replaces.as_deref(), folder.as_deref()).await?;
    } else {
        let drafts = state.store.list_procedure_drafts().await?;
        if replaces.as_deref() != Some(p.id.as_str()) && drafts.iter().any(|(d, _, _)| *d == p.id) {
            return Err(AppError::other(format!("esiste già una bozza «{}»", p.id)));
        }
        state.store.save_procedure_draft(&p.id, &text, None).await?;
        if let Some(old) = replaces.filter(|o| *o != p.id) {
            state.store.delete_procedure_draft(&old).await?;
        }
    }
    Ok(info(&p.id, &source, &Ok(p.clone())))
}

/// Moves a procedure of the repository into another folder (`git mv`, then «Pubblica…»).
#[tauri::command]
pub async fn procedure_move(state: State<'_, AppState>, id: String, folder: String) -> CmdResult<String> {
    Ok(repo::move_to(&state, &id, &folder).await?)
}

#[tauri::command]
pub async fn procedure_delete(state: State<'_, AppState>, source: String, id: String) -> CmdResult<()> {
    check_source(&source)?;
    if source == "repo" {
        Ok(repo::delete(&state, &id).await?)
    } else {
        Ok(state.store.delete_procedure_draft(&id).await?)
    }
}

/// A draft into the repository, in `folder` (then «Pubblica…» commits and pushes it).
#[tauri::command]
pub async fn procedure_publish_draft(state: State<'_, AppState>, id: String, folder: Option<String>) -> CmdResult<ProcedureInfo> {
    let text = text_of(&state, "draft", &id).await?;
    let p = repo::write(&state, &text, None, folder.as_deref()).await?;
    state.store.delete_procedure_draft(&id).await?;
    Ok(info(&p.id, "repo", &Ok(p.clone())))
}

// ---------- running ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    /// What the sources read, by id (sensitive `.env` values masked).
    pub values: Value,
    /// Choices of the enum/multi params, by param name: `[{value, label, sub}]`.
    pub choices: Map<String, Value>,
    pub checks: Vec<run::CheckResult>,
    pub error: Option<String>,
    pub production: bool,
    pub app_path: Option<String>,
}

/// The app folder of a run: the one chosen (validated against the server's apps) or the default.
async fn chosen_app(state: &AppState, config: &crate::model::ConnectionConfig, app: Option<&str>) -> anyhow::Result<Option<String>> {
    match app.map(str::trim).filter(|a| !a.is_empty()) {
        None => Ok(config.app_path.clone()),
        Some(a) => {
            let server = state.store.get_server(if config.server_id.is_empty() { &config.id } else { &config.server_id }).await?;
            let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
            server.resolve_app(&resources, Some(a))
        }
    }
}

/// Runs the sources on a server (read-only) and checks the preconditions: the run dialog
/// fills its menus from here.
#[tauri::command]
pub async fn procedure_prepare(state: State<'_, AppState>, server_id: String, source: String, id: String, app: Option<String>) -> CmdResult<Prepared> {
    let (p, _) = load(&state, &source, &id).await?;
    let config = state.store.get(&server_id).await?;
    let app_path = chosen_app(&state, &config, app.as_deref()).await?;
    let mut out = Prepared { values: Value::Object(Map::new()), choices: Map::new(), checks: vec![], error: None, production: config.production, app_path: app_path.clone() };
    if p.requires_app && app_path.as_deref().is_none_or(|a| a.trim().is_empty()) {
        out.error = Some("Il server non ha il percorso dell'app Laravel: impostalo in Modifica server.".into());
        return Ok(out);
    }
    let r: anyhow::Result<()> = async {
        let t = run::target_app(&state, &server_id, app.as_deref()).await?;
        let mut ctx = serde_json::json!({ "server": { "id": server_id, "name": config.name } });
        run::run_sources(&state, &p, &t, &mut ctx, &tokio_util::sync::CancellationToken::new()).await?;
        let red = redact::Redactor::new(run::source_secrets(&p, &ctx).iter().map(String::as_str));
        out.checks = run::preconditions(&p, &ctx).into_iter().map(|mut c| {
            c.value = red.mask(&c.value).into_owned();
            c.message = c.message.map(|m| red.mask(&m).into_owned());
            c
        }).collect();
        for x in p.params.iter().filter(|x| x.source.is_some() || !x.options.is_empty()) {
            out.choices.insert(x.name.clone(), Value::Array(run::choices(x, &ctx)));
        }
        out.values = red.mask_json(&run::shown_sources(&p, &ctx));
        Ok(())
    }
    .await;
    if let Err(e) = r {
        out.error = Some(format!("{e:#}"));
    }
    Ok(out)
}

/// The commands as they will run, for the confirmation (`values`: what the sources read plus
/// the dialog's values).
#[tauri::command]
pub async fn procedure_preview(state: State<'_, AppState>, server_id: String, source: String, id: String, values: Value, app: Option<String>) -> CmdResult<Vec<String>> {
    let (p, _) = load(&state, &source, &id).await?;
    let config = state.store.get(&server_id).await?;
    let app = chosen_app(&state, &config, app.as_deref()).await?.map(|a| a.trim().trim_end_matches('/').to_string()).filter(|a| !a.is_empty());
    let mut ctx = values;
    for x in p.params.iter().filter(|x| x.is_secret()) {
        ctx[&x.name] = Value::String(crate::redact::MASK.into());
    }
    Ok(run::preview(&p, &ctx, app.as_deref()))
}

fn spawn(app: tauri::AppHandle, job_id: String, channel: Channel<RunEvent>, work: impl FnOnce(run::Ctx<'_>) -> futures::future::BoxFuture<'_, String> + Send + 'static) {
    let emit: run::Emit = std::sync::Arc::new(move |e| {
        let _ = channel.send(e);
    });
    let cancel = app.state::<AppState>().jobs.start(&job_id);
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let cx = run::Ctx { app: Some(app.clone()), state: &state, emit: emit.clone(), cancel, job_id: job_id.clone() };
        let status = work(cx).await;
        emit(RunEvent::Finished { status });
        state.jobs.finish(&job_id);
    });
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn procedure_run_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    server_ids: Vec<String>,
    source: String,
    id: String,
    values: Map<String, Value>,
    ntfy: bool,
    job_id: String,
    channel: Channel<RunEvent>,
    app_path: Option<String>,
) -> CmdResult<()> {
    let (p, origin) = load(&state, &source, &id).await?;
    // The app is one server's: with several servers each uses its default one.
    let chosen = app_path.filter(|a| !a.trim().is_empty() && server_ids.len() == 1);
    if server_ids.is_empty() {
        return Err(AppError::other("scegli almeno un server"));
    }
    if server_ids.len() > 1 && !format::multi_server(&p) {
        return Err(AppError::other("questa procedura si esegue su un server alla volta"));
    }
    spawn(app, job_id, channel, move |cx| {
        Box::pin(async move {
            let mut worst = "ok".to_string();
            for sid in &server_ids {
                if cx.cancel.is_cancelled() {
                    worst = "cancelled".into();
                    break;
                }
                let s = run::run_fresh(&cx, &p, &origin, sid, &values, ntfy, chosen.as_deref()).await;
                if s != "ok" && worst != "cancelled" {
                    worst = s;
                }
            }
            worst
        })
    });
    Ok(())
}

#[tauri::command]
pub async fn procedure_run_resume(app: tauri::AppHandle, run_id: String, from_step: usize, job_id: String, channel: Channel<RunEvent>) -> CmdResult<()> {
    spawn(app, job_id, channel, move |cx| {
        Box::pin(async move {
            match run::run_resume(&cx, &run_id, from_step).await {
                Ok(s) => s,
                Err(e) => {
                    (cx.emit)(RunEvent::ServerEnd { server_id: String::new(), run_id: run_id.clone(), status: "failed".into(), why: Some(format!("{e:#}")), report: String::new(), message: None, resume_from: None });
                    "failed".into()
                }
            }
        })
    });
    Ok(())
}

/// The user's answer to a waiting run (confirm step, sudo password).
#[tauri::command]
pub fn procedure_answer(job_id: String, answer: run::Answer) -> bool {
    run::answer(&job_id, answer)
}

#[tauri::command]
pub async fn procedure_runs(state: State<'_, AppState>, procedure_id: Option<String>, server_id: Option<String>, limit: Option<i64>) -> CmdResult<Vec<crate::store::ProcedureRunRow>> {
    Ok(state.store.list_procedure_runs(procedure_id.as_deref(), server_id.as_deref(), limit.unwrap_or(100).clamp(1, 1000)).await?)
}

// ---------- runbook migration ----------

fn slug(name: &str) -> String {
    let folded = template::ascii(&name.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "-"));
    let mut s = String::new();
    for c in folded.chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if c == '-' && (s.is_empty() || s.ends_with('-')) {
            continue;
        }
        s.push(c);
    }
    let s: String = s.trim_end_matches('-').chars().take(60).collect();
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "runbook".into()
    } else {
        s
    }
}

/// A runbook (the JSON of the old Runbook view) as a procedure.
pub fn from_runbook(rb: &Value, id: &str) -> Procedure {
    use format::{Expect, Param, Step, StepKind};
    let s = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let re = regex::Regex::new(r"\{\{\s*([A-Za-z_]\w*)\s*\}\}").expect("valid regex");
    let mut names: Vec<String> = Vec::new();
    let mut steps = Vec::new();
    for st in rb.get("steps").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let kind = s(&st, "kind");
        let title = s(&st, "title");
        if kind == "confirm" {
            steps.push(Step { title, kind: StepKind::Confirm, note: s(&st, "note"), stop_on_fail: true, timeout_secs: 60, ..Default::default() });
            continue;
        }
        let mut command = s(&st, "command");
        if command.trim().is_empty() {
            continue;
        }
        // A placeholder named like a reserved name gets a prefix.
        command = re
            .replace_all(&command, |c: &regex::Captures| {
                let n = &c[1];
                let n = if format::RESERVED.contains(&n) { format!("p_{n}") } else { n.to_string() };
                if !names.contains(&n) {
                    names.push(n.clone());
                }
                format!("{{{{{n}}}}}")
            })
            .into_owned();
        let contains = s(&st, "contains");
        steps.push(Step {
            title,
            kind: StepKind::Command,
            command,
            expect: Expect { exit0: st.get("expectExit0").and_then(|x| x.as_bool()).unwrap_or(true), contains: Some(contains.trim().to_string()).filter(|c| !c.is_empty()), json: Default::default() },
            stop_on_fail: st.get("stopOnFail").and_then(|x| x.as_bool()).unwrap_or(true),
            timeout_secs: st.get("timeoutSecs").and_then(|x| x.as_u64()).unwrap_or(60).clamp(5, 600),
            ..Default::default()
        });
    }
    let name = s(rb, "name");
    Procedure {
        format: format::FORMAT,
        id: id.into(),
        version: "1.0.0".into(),
        title: if name.trim().is_empty() { id.into() } else { name.trim().into() },
        description: s(rb, "description").trim().into(),
        tags: vec!["runbook".into()],
        production: Default::default(),
        requires_app: false,
        params: names.into_iter().map(|n| Param { name: n, required: true, ..Default::default() }).collect(),
        sources: vec![],
        preconditions: vec![],
        steps,
        message: None,
        api: None,
    }
}

/// Every runbook becomes a draft (once each: a draft remembers its runbook).
/// Ids already used by drafts and by the repository.
async fn taken_ids(state: &AppState, drafts: &[(String, String, Option<String>)]) -> std::collections::HashSet<String> {
    let mut taken: std::collections::HashSet<String> = drafts.iter().map(|(id, _, _)| id.clone()).collect();
    for f in repo::list(state).await.unwrap_or_default() {
        taken.insert(f.id);
    }
    taken
}

/// `base`, or `base-2`, `base-3`… when taken.
fn free_id(taken: &std::collections::HashSet<String>, base: &str) -> String {
    let base = if base.is_empty() { "procedura" } else { base };
    let mut id = base.to_string();
    let mut k = 2;
    while taken.contains(&id) {
        id = format!("{base}-{k}");
        k += 1;
    }
    id
}

/// One command (with `{app}` and `{{nome}}`) as a one-step procedure: «Salva come procedura» of Comandi su più server.
pub fn from_command(title: &str, command: &str, timeout_secs: u64, id: &str) -> Procedure {
    let rb = serde_json::json!({ "name": title, "steps": [{ "kind": "command", "title": title, "command": command, "timeoutSecs": timeout_secs }] });
    let mut p = from_runbook(&rb, id);
    p.tags = vec![];
    p.requires_app = command.contains("{app}");
    p
}

/// «Salva come procedura»: a local draft (to share with «Condividi»); returns its id.
#[tauri::command]
pub async fn procedure_draft_from_command(state: State<'_, AppState>, title: String, command: String, timeout_secs: Option<u64>) -> CmdResult<String> {
    let drafts = state.store.list_procedure_drafts().await?;
    let id = free_id(&taken_ids(&state, &drafts).await, &slug(&title));
    let p = from_command(title.trim(), &command, timeout_secs.unwrap_or(60), &id);
    let text = format::to_toml(&p)?;
    state.store.save_procedure_draft(&id, &text, None).await?;
    Ok(id)
}

async fn migrate_runbooks(state: &AppState) -> anyhow::Result<usize> {
    let drafts = state.store.list_procedure_drafts().await?;
    let mut taken = taken_ids(state, &drafts).await;
    let done: std::collections::HashSet<String> = drafts.iter().filter_map(|(_, _, r)| r.clone()).collect();
    let mut n = 0;
    for rb in state.store.list_runbooks().await? {
        let rid = rb.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if rid.is_empty() || done.contains(&rid) {
            continue;
        }
        let id = free_id(&taken, &slug(rb.get("name").and_then(|x| x.as_str()).unwrap_or("")));
        let p = from_runbook(&rb, &id);
        if p.steps.is_empty() {
            continue;
        }
        // Saved even when it doesn't validate: the draft shows the error and can be fixed.
        let text = match format::to_toml(&p) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("runbook {rid} non convertito: {e:#}");
                continue;
            }
        };
        if let Err(e) = format::parse(&text) {
            log::warn!("runbook {rid}: la bozza ha un errore: {e:#}");
        }
        state.store.save_procedure_draft(&id, &text, Some(&rid)).await?;
        taken.insert(id);
        n += 1;
    }
    Ok(n)
}

/// Runs the migration again (runbooks already migrated are skipped).
#[tauri::command]
pub async fn procedure_migrate_runbooks(state: State<'_, AppState>) -> CmdResult<usize> {
    Ok(migrate_runbooks(&state).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn runbook_to_procedure() {
        let rb = json!({
            "id": "r1", "name": "Riavvio dei worker dopo un deploy", "description": "Svuota le cache",
            "steps": [
                {"kind": "command", "title": "Cache", "command": "cd {app} && php artisan optimize:clear", "expectExit0": true, "contains": "", "stopOnFail": true, "timeoutSecs": 60},
                {"kind": "confirm", "title": "Controlla", "note": "Apri l'app", "command": ""},
                {"kind": "command", "title": "", "command": "grep {{ testo }} {{app}} /var/log/x", "expectExit0": false, "contains": "ok", "stopOnFail": false, "timeoutSecs": 900},
                {"kind": "command", "command": "  "},
                {"kind": "command", "title": "Container", "command": "docker ps --format '{{.Names}}' | grep {{nome}}"},
            ]
        });
        assert_eq!(slug("Riavvio dei worker dopo un deploy!"), "riavvio-dei-worker-dopo-un-deploy");
        assert_eq!(slug("Più càché"), "piu-cache");
        let p = from_runbook(&rb, "riavvio");
        let text = format::to_toml(&p).unwrap();
        let back = format::parse(&text).unwrap();
        assert_eq!(back.steps.len(), 4);
        assert_eq!(back.params.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["testo", "p_app", "nome"]);
        assert_eq!(back.steps[3].command, "docker ps --format '{{.Names}}' | grep {{nome}}");
        assert_eq!(back.steps[2].command, "grep {{testo}} {{p_app}} /var/log/x");
        assert_eq!(back.steps[2].timeout_secs, 600);
        assert!(!back.steps[2].expect.exit0 && back.steps[2].expect.contains.as_deref() == Some("ok") && !back.steps[2].stop_on_fail);
        assert_eq!(back.steps[1].kind, format::StepKind::Confirm);
        assert!(format::multi_server(&back));
    }

    #[test]
    fn command_to_procedure() {
        let p = from_command("Cerca nei log", "grep {{testo}} {app}/storage/logs/laravel.log | tail -{{ app }}", 900, "cerca-nei-log");
        let back = format::parse(&format::to_toml(&p).unwrap()).unwrap();
        assert_eq!(back.title, "Cerca nei log");
        assert!(back.requires_app && back.tags.is_empty());
        assert_eq!(back.params.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["testo", "p_app"]);
        assert_eq!(back.steps.len(), 1);
        assert_eq!(back.steps[0].command, "grep {{testo}} {app}/storage/logs/laravel.log | tail -{{p_app}}");
        assert_eq!(back.steps[0].timeout_secs, 600);
        assert!(format::multi_server(&back));
        let taken: std::collections::HashSet<String> = ["x".to_string(), "x-2".to_string()].into();
        assert_eq!(free_id(&taken, "x"), "x-3");
        assert_eq!(free_id(&taken, ""), "procedura");
    }
}
