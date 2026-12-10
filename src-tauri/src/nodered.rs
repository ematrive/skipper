//! Node-RED resources: the editor's address for the page in Skipper, and the copies of the flows
//! saved before every deploy Skipper makes (an approved proposal, a restore), so that one can be
//! undone. Copies stay on this computer (settings, the last `MAX_COPIES` per resource); they
//! hold the flows as `GET /flows` gives them, without the nodes' credentials (Node-RED never
//! returns them): a restore brings back nodes and settings, passwords stay as they are now.
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::drivers::nodered;
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::store::Store;

const MAX_COPIES: usize = 30;
const MAX_FREE: usize = 10;

fn key(resource_id: &str) -> String {
    format!("nodered_copies:{resource_id}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowCopy {
    pub id: String,
    /// RFC 3339.
    pub at: String,
    /// Who deployed after it: «Claude Code», «Ripristino»…
    pub by: String,
    pub reason: String,
    pub rev: String,
    pub nodes: Vec<Value>,
    /// Saved for an agent's deploy without approval (a «Node-RED di prova»): at most
    /// `MAX_FREE` of these are kept, so that they do not push out the others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyInfo {
    pub id: String,
    pub at: String,
    pub by: String,
    pub reason: String,
    /// Tabs and subflows, nodes.
    pub flows: usize,
    pub nodes: usize,
}

/// The lists of copies are read and written whole: one change at a time (a deploy from the
/// editor seen by `/comms` can come while an approved proposal saves its copy).
static COPIES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Saves the flows about to be replaced (newest first); returns the copy's id.
pub async fn save_copy(store: &Store, resource_id: &str, nodes: &[Value], rev: &str, by: &str, reason: &str) -> Result<String> {
    save(store, resource_id, nodes, rev, by, reason, false).await
}

/// `save_copy` for an agent's deploy without approval (see `FlowCopy::free`).
pub async fn save_free_copy(store: &Store, resource_id: &str, nodes: &[Value], rev: &str, by: &str, reason: &str) -> Result<String> {
    save(store, resource_id, nodes, rev, by, reason, true).await
}

async fn save(store: &Store, resource_id: &str, nodes: &[Value], rev: &str, by: &str, reason: &str, free: bool) -> Result<String> {
    let _one = COPIES.lock().await;
    let mut list: Vec<FlowCopy> = store.get_setting(&key(resource_id)).await?.unwrap_or_default();
    let id = uuid::Uuid::new_v4().to_string();
    list.insert(0, FlowCopy { id: id.clone(), at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), by: by.into(), reason: reason.into(), rev: rev.into(), nodes: crate::nodered_test::without_tests(nodes), free });
    trim(&mut list);
    store.set_setting(&key(resource_id), Some(&list)).await?;
    Ok(id)
}

/// The newest `MAX_COPIES`, of which at most `MAX_FREE` saved without approval.
fn trim(list: &mut Vec<FlowCopy>) {
    let mut free = 0;
    list.retain(|c| {
        free += c.free as usize;
        !c.free || free <= MAX_FREE
    });
    list.truncate(MAX_COPIES);
}

/// Takes back a copy (the deploy it was saved for did not happen).
pub async fn drop_copy(store: &Store, resource_id: &str, copy_id: &str) -> Result<()> {
    let _one = COPIES.lock().await;
    let mut list: Vec<FlowCopy> = store.get_setting(&key(resource_id)).await?.unwrap_or_default();
    list.retain(|c| c.id != copy_id);
    store.set_setting(&key(resource_id), Some(&list)).await
}

/// Removes the copies of a deleted resource.
pub async fn forget(store: &Store, resource_id: &str) -> Result<()> {
    store.set_setting::<Last>(&last_key(resource_id), None).await?;
    crate::nodered_test::forget(store, resource_id).await?;
    store.set_setting::<Vec<FlowCopy>>(&key(resource_id), None).await
}

// ---------------------------------------------------------------- deploys from the editor

fn last_key(resource_id: &str) -> String {
    format!("nodered_last:{resource_id}")
}

/// The flows last seen (at every deploy, while the resource is open): what a deploy from the
/// editor replaced, kept as a copy when the next deploy comes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Last {
    pub rev: String,
    /// RFC 3339: when Skipper saw this revision (the deploy, or the opening after it).
    pub at: String,
    pub nodes: Vec<Value>,
}

/// When Skipper last saw a deploy of the resource (RFC 3339), if ever.
pub async fn last_deploy(store: &Store, resource_id: &str) -> Option<String> {
    store.get_setting::<Last>(&last_key(resource_id)).await.ok().flatten().map(|l| l.at)
}

/// What a deploy announced by `/comms` means for the copies: None when nothing is to be saved
/// (same revision, the first time, or Skipper already saved those flows before its own deploy),
/// else who and why for the copy of the flows before.
fn editor_copy(last: Option<&Last>, newest_copy_rev: Option<&str>, rev: &str, first: bool) -> Option<(&'static str, &'static str)> {
    let last = last?;
    if last.rev == rev || last.rev.is_empty() || newest_copy_rev == Some(last.rev.as_str()) {
        return None;
    }
    Some(if first { ("Fuori da Skipper", "deploy fatto mentre Skipper non era collegato a questo Node-RED") } else { ("Editor", "") })
}

async fn on_deploy(store: &Store, id: &str, h: &nodered::NodeRedHandle, rev: &str, first: bool) -> Result<()> {
    let last: Option<Last> = store.get_setting(&last_key(id)).await?;
    if last.as_ref().is_some_and(|l| l.rev == rev) || rev.is_empty() {
        return Ok(());
    }
    let mut now = h.flows().await?;
    // The temporary tab of a flow test coming or going is not a change of the flows.
    now.nodes = crate::nodered_test::without_tests(&now.nodes);
    if last.as_ref().is_some_and(|l| l.nodes == now.nodes) {
        return Ok(());
    }
    let copies: Vec<FlowCopy> = store.get_setting(&key(id)).await?.unwrap_or_default();
    if let (Some(l), Some((by, reason))) = (last.as_ref(), editor_copy(last.as_ref(), copies.first().map(|c| c.rev.as_str()), &now.rev, first)) {
        save_copy(store, id, &l.nodes, &l.rev, by, reason).await?;
    }
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    store.set_setting(&last_key(id), Some(&Last { rev: now.rev, at, nodes: now.nodes })).await
}

/// Listens to the Node-RED of an open resource: debug messages and status for the agents, and a
/// copy of the flows replaced by every deploy that Skipper did not make.
pub fn watch(store: Store, id: String, h: &nodered::NodeRedHandle) {
    let api = h.detached();
    let on: crate::drivers::nodered_live::OnDeploy = std::sync::Arc::new(move |rev, first| {
        let (store, id, api) = (store.clone(), id.clone(), api.clone());
        Box::pin(async move {
            if let Err(e) = on_deploy(&store, &id, &api, &rev, first).await {
                log::warn!("Node-RED {id}: copia del deploy non salvata: {e:#}");
            }
        })
    });
    h.listen(on);
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeRedInfo {
    /// The editor: the local end of the tunnel, or Node-RED itself without SSH.
    pub url: String,
    pub auth: bool,
    pub version: String,
    /// When Skipper last saw a deploy (RFC 3339).
    pub last_deploy: Option<String>,
}

#[tauri::command]
pub async fn nodered_info(state: State<'_, AppState>, id: String) -> CmdResult<NodeRedInfo> {
    let open = state.get_open(&id).await?;
    let h = open.nodered()?;
    Ok(NodeRedInfo { url: h.base.to_string(), auth: h.auth, version: h.version.clone(), last_deploy: last_deploy(&state.store, &id).await })
}

#[tauri::command]
pub async fn nodered_copies(state: State<'_, AppState>, id: String) -> CmdResult<Vec<CopyInfo>> {
    let list: Vec<FlowCopy> = state.store.get_setting(&key(&id)).await?.unwrap_or_default();
    Ok(list
        .into_iter()
        .map(|c| {
            let (flows, _) = nodered::summary(&c.nodes);
            CopyInfo { id: c.id, at: c.at, by: c.by, reason: c.reason, flows: flows.len(), nodes: c.nodes.len() }
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyDiff {
    /// Compared with the flows of now (the newest copy) rather than with the next copy.
    pub with_now: bool,
    pub flows: Vec<nodered::FlowDiff>,
}

/// The state after the deploy a copy was saved for: the next newer copy (the flows before the
/// following deploy), `None` for the newest one (compared with the flows of now).
fn after_copy<'a>(list: &'a [FlowCopy], copy_id: &str) -> Result<Option<&'a FlowCopy>> {
    let i = list.iter().position(|c| c.id == copy_id).ok_or_else(|| anyhow!("copia non trovata"))?;
    Ok(if i == 0 { None } else { list.get(i - 1) })
}

/// What changed after a copy: the deploy it was saved for (and, for the newest, any deploy made
/// from the editor since).
#[tauri::command]
pub async fn nodered_copy_diff(state: State<'_, AppState>, id: String, copy_id: String) -> CmdResult<CopyDiff> {
    let list: Vec<FlowCopy> = state.store.get_setting(&key(&id)).await?.unwrap_or_default();
    let copy = list.iter().find(|c| c.id == copy_id).ok_or_else(|| anyhow!("copia non trovata"))?;
    Ok(match after_copy(&list, &copy_id)? {
        Some(next) => CopyDiff { with_now: false, flows: nodered::diff(&copy.nodes, &next.nodes) },
        None => {
            let open = state.get_open(&id).await?;
            let now = open.nodered()?.flows().await?;
            CopyDiff { with_now: true, flows: nodered::diff(&copy.nodes, &now.nodes) }
        }
    })
}

// ---------------------------------------------------------------- modules of the palette

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    pub module: String,
    pub version: String,
    /// On npm; None offline or for a module that is not public.
    pub latest: Option<String>,
    pub outdated: bool,
    /// Node-RED's own nodes (updated with Node-RED).
    pub core: bool,
    pub types: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Modules {
    pub version: String,
    pub latest: Option<String>,
    pub outdated: bool,
    pub modules: Vec<ModuleInfo>,
}

/// The installed modules with the latest version of each on npm (asked all together).
pub async fn modules(h: &nodered::NodeRedHandle) -> Result<Modules> {
    let v = h.nodes().await?;
    let list: Vec<(String, String, Vec<String>)> = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| (m["module"].as_str().unwrap_or("").to_string(), m["version"].as_str().unwrap_or("").to_string(), m["types"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect()))
        .filter(|(m, _, _)| !m.is_empty())
        .collect();
    let (core_latest, latest) = futures::future::join(crate::npm::latest("node-red"), futures::future::join_all(list.iter().map(|(m, _, _)| async move { if m == "node-red" { None } else { crate::npm::latest(m).await } }))).await;
    let modules = list
        .into_iter()
        .zip(latest)
        .map(|((module, version, types), latest)| {
            let core = module == "node-red";
            let latest = if core { core_latest.clone() } else { latest };
            let outdated = latest.as_deref().is_some_and(|l| crate::npm::newer(&version, l));
            ModuleInfo { module, version, latest, outdated, core, types }
        })
        .collect();
    let outdated = core_latest.as_deref().is_some_and(|l| crate::npm::newer(&h.version, l));
    Ok(Modules { version: h.version.clone(), latest: core_latest, outdated, modules })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub module: String,
    /// The version Node-RED uses now.
    pub version: String,
    /// Another version was installed over a loaded one: it is used after Node-RED restarts.
    pub restart: bool,
}

/// Installs or updates a module, logged on production resources under `by`.
pub async fn install(store: &Store, c: &crate::model::ConnectionConfig, h: &nodered::NodeRedHandle, module: &str, version: Option<&str>, by: &str) -> Result<Installed> {
    if c.read_only {
        return Err(anyhow!("«{}» è in sola lettura", c.name));
    }
    let before = h.nodes().await?;
    let had = before.as_array().into_iter().flatten().find(|m| m["module"] == module).and_then(|m| m["version"].as_str().map(str::to_string));
    // Node-RED refuses a module already loaded without another version.
    match (&had, version) {
        (Some(have), None) => return Err(anyhow!("{module} è già installato ({have}): indica la versione da installare")),
        (Some(have), Some(v)) if have == v => return Err(anyhow!("{module} è già alla versione {v}")),
        _ => {}
    }
    let r = h.install_module(module, version).await;
    let what = format!("Node-RED: {} {module}{}", if had.is_some() { "aggiornato" } else { "installato" }, version.map(|v| format!("@{v}")).unwrap_or_default());
    if c.production {
        let err = r.as_ref().err().map(|e| format!("{e:#}"));
        let _ = store.add_prod_log(&c.id, &format!("{} / {}", c.server_name, c.name), by, &what, err.as_deref()).await;
    }
    let v = r?;
    // The module answered is the one loaded: the code of an update runs after a restart.
    Ok(Installed { module: module.to_string(), version: v["version"].as_str().unwrap_or("").to_string(), restart: had.is_some() })
}

#[tauri::command]
pub async fn nodered_modules(state: State<'_, AppState>, id: String) -> CmdResult<Modules> {
    let open = state.get_open(&id).await?;
    Ok(modules(open.nodered()?).await?)
}

#[tauri::command]
pub async fn nodered_install(state: State<'_, AppState>, id: String, module: String, version: Option<String>) -> CmdResult<Installed> {
    let config = state.store.get(&id).await?;
    let open = state.get_open(&id).await?;
    Ok(install(&state.store, &config, open.nodered()?, module.trim(), version.as_deref().map(str::trim).filter(|v| !v.is_empty()), "Skipper").await?)
}

/// Units and containers that look like Node-RED: `systemctl list-units` (plain), then `---`,
/// then `docker ps` as «name<TAB>image<TAB>ports».
const DETECT: &str = "systemctl list-units --type=service --all --no-legend --plain 'node-red*' 'nodered*' 'node_red*' 2>/dev/null; echo ---; docker ps --format '{{.Names}}\t{{.Image}}\t{{.Ports}}' 2>/dev/null";

/// The service of the Node-RED on `port`: a container publishing that port, else a unit, else a
/// container of the node-red image.
fn pick_service(out: &str, port: u16) -> Option<crate::model::NodeRedService> {
    use crate::model::NodeRedService;
    let (units, containers) = out.split_once("---").unwrap_or((out, ""));
    let rows: Vec<(&str, &str, &str)> = containers
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?.trim(), f.next().unwrap_or("").trim(), f.next().unwrap_or("").trim()))
        })
        .filter(|(n, _, _)| !n.is_empty())
        .collect();
    let docker = |name: &str| Some(NodeRedService { kind: "docker".into(), name: name.into() });
    if let Some((n, _, _)) = rows.iter().find(|(_, _, ports)| ports.contains(&format!(":{port}->"))) {
        return docker(n);
    }
    if let Some(u) = units.lines().filter_map(|l| l.split_whitespace().next()).find(|u| u.ends_with(".service")) {
        return Some(NodeRedService { kind: "systemd".into(), name: u.into() });
    }
    rows.iter().find(|(_, image, _)| image.contains("node-red")).and_then(|(n, _, _)| docker(n))
}

/// Looks on the server (`id`: the server or one of its resources) for the service running the
/// Node-RED on `port`; None when there is none (or it runs on another device).
#[tauri::command]
pub async fn nodered_detect_service(state: State<'_, AppState>, id: String, port: u16) -> CmdResult<Option<crate::model::NodeRedService>> {
    let (_, target) = state.ssh_target(&id).await?;
    let ssh = state.ssh.get(&target).await?;
    Ok(detect(&ssh, port).await?)
}

pub async fn detect(ssh: &crate::ssh::SshSession, port: u16) -> Result<Option<crate::model::NodeRedService>> {
    let out = ssh.exec(DETECT).await?;
    Ok(pick_service(&out.stdout, port))
}

/// Deploys a copy; the flows it replaces become a copy themselves (the restore can be undone).
#[tauri::command]
pub async fn nodered_restore(state: State<'_, AppState>, id: String, copy_id: String) -> CmdResult<()> {
    let list: Vec<FlowCopy> = state.store.get_setting(&key(&id)).await?.unwrap_or_default();
    let copy = list.into_iter().find(|c| c.id == copy_id).ok_or_else(|| anyhow!("copia non trovata"))?;
    let config = state.store.get(&id).await?;
    if config.read_only {
        return Err(anyhow!("«{}» è in sola lettura", config.name).into());
    }
    let open = state.get_open(&id).await?;
    let h = open.nodered()?;
    let now = h.flows().await?;
    let saved = save_copy(&state.store, &id, &now.nodes, &now.rev, "Ripristino", &format!("prima del ripristino della copia del {}", copy.at)).await?;
    if let Err(e) = h.deploy(&copy.nodes, &now.rev).await {
        let _ = drop_copy(&state.store, &id, &saved).await;
        return Err(e.into());
    }
    if config.production {
        let _ = state.store.add_prod_log(&id, &format!("{} / {}", config.server_name, config.name), "Skipper", &format!("Node-RED: ripristinata la copia del {} ({})", copy.at, copy.by), None).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(id: &str) -> FlowCopy {
        FlowCopy { id: id.into(), at: String::new(), by: String::new(), reason: String::new(), rev: String::new(), nodes: vec![], free: false }
    }

    #[test]
    fn free_copies_do_not_push_out_the_others() {
        let mut list: Vec<FlowCopy> = (0..12).map(|i| FlowCopy { free: true, ..copy(&format!("f{i}")) }).chain((0..25).map(|i| copy(&format!("c{i}")))).collect();
        trim(&mut list);
        assert_eq!(list.iter().filter(|c| c.free).count(), MAX_FREE);
        assert_eq!(list.len(), MAX_COPIES);
        assert_eq!(list[0].id, "f0", "the newest free ones stay");
        assert!(list.iter().any(|c| c.id == "c19") && !list.iter().any(|c| c.id == "c20"));
    }

    #[test]
    fn copies_of_the_deploys_from_the_editor() {
        let last = Last { rev: "a".into(), at: String::new(), nodes: vec![] };
        assert_eq!(editor_copy(None, None, "b", true), None, "the first time: nothing to compare");
        assert_eq!(editor_copy(Some(&last), None, "a", false), None, "same revision");
        assert_eq!(editor_copy(Some(&last), Some("a"), "b", false), None, "Skipper saved them before its deploy");
        assert_eq!(editor_copy(Some(&last), Some("x"), "b", false).map(|c| c.0), Some("Editor"));
        assert_eq!(editor_copy(Some(&last), None, "b", true).map(|c| c.0), Some("Fuori da Skipper"));
    }

    #[test]
    fn service_found() {
        let units = "nodered.service loaded active running Node-RED graphical event wiring tool\n";
        let docker = "web\tnginx\t0.0.0.0:80->80/tcp\nmynr\tnodered/node-red:4.1\t0.0.0.0:1880->1880/tcp\nnr2\tnodered/node-red\t0.0.0.0:1881->1880/tcp\n";
        let p = |out: &str, port| pick_service(out, port).map(|s| (s.kind, s.name));
        assert_eq!(p(&format!("{units}---\n{docker}"), 1881), Some(("docker".into(), "nr2".into())));
        assert_eq!(p(&format!("{units}---\n"), 1880), Some(("systemd".into(), "nodered.service".into())));
        assert_eq!(p(&format!("---\n{docker}"), 1999), Some(("docker".into(), "mynr".into())));
        assert_eq!(p("---\nweb\tnginx\t0.0.0.0:80->80/tcp\n", 1880), None);
        // As this computer answered (no unit; other Node-RED containers not published come first).
        let real = "---\nconnector-dev-nodered-auth-1\tnodered/node-red:3.1\t1880/tcp\nconnector-dev-nodered-1\tnodered/node-red:5.0\t1880/tcp\nnode-red\tnodered/node-red:5.0\t0.0.0.0:1880->1880/tcp, [::]:1880->1880/tcp\n";
        assert_eq!(p(real, 1880), Some(("docker".into(), "node-red".into())));
    }

    #[test]
    fn after_copy_is_the_next_newer() {
        // Newest first.
        let list = vec![copy("c"), copy("b"), copy("a")];
        assert!(after_copy(&list, "c").unwrap().is_none());
        assert_eq!(after_copy(&list, "b").unwrap().unwrap().id, "c");
        assert_eq!(after_copy(&list, "a").unwrap().unwrap().id, "b");
        assert!(after_copy(&list, "x").is_err());
    }
}
