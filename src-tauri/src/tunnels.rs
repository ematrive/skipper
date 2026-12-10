//! «Tunnel» of a server: ports of devices in the customer's network (RDP, Node-RED, web panels)
//! forwarded to a fixed port of this computer through the server's SSH session, switched on
//! only when needed. Nothing runs on the server (no socat): the forward lives in Skipper and
//! ends with it.
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::error::CmdResult;
use crate::manager::AppState;
use crate::model::{ServerConfig, TunnelDef, TunnelKind};
use crate::ssh::{Tunnel, TunnelStats};

/// Event to the interface when tunnels are switched on or off.
pub const CHANGED_EVENT: &str = "tunnels:changed";

/// How long switching a tunnel on may take (SSH connection and the device answering).
const START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

struct Active {
    tunnel: Tunnel,
    stats: Arc<TunnelStats>,
    def: TunnelDef,
    server_name: String,
    started_at: i64,
}

/// Tunnels switched on, by (server id, tunnel id).
#[derive(Default)]
pub struct Tunnels {
    active: StdMutex<HashMap<(String, String), Active>>,
    /// Tunnels being switched on (two clicks must not open the same one twice), with their port.
    pending: StdMutex<HashMap<(String, String), u16>>,
    app: OnceLock<AppHandle>,
}

/// A tunnel switched on, as the interface shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTunnel {
    pub server_id: String,
    pub server_name: String,
    pub tunnel_id: String,
    pub label: String,
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    pub kind: TunnelKind,
    pub started_at: i64,
    /// Connections open now and since the start.
    pub connections: u32,
    pub total: u64,
    pub sent: u64,
    pub received: u64,
    /// Unix time of the last connection (0 = none yet).
    pub last_used: i64,
    pub last_error: Option<String>,
}

impl Tunnels {
    pub fn set_app(&self, app: AppHandle) {
        let _ = self.app.set(app);
    }

    fn changed(&self) {
        if let Some(app) = self.app.get() {
            let _ = app.emit(CHANGED_EVENT, ());
            let app = app.clone();
            tauri::async_runtime::spawn(async move { crate::monitor::refresh_tray(&app).await });
        }
    }

    pub fn list(&self) -> Vec<ActiveTunnel> {
        let mut out: Vec<ActiveTunnel> = self
            .active
            .lock()
            .unwrap()
            .iter()
            .map(|((server_id, tunnel_id), a)| ActiveTunnel {
                server_id: server_id.clone(),
                server_name: a.server_name.clone(),
                tunnel_id: tunnel_id.clone(),
                label: a.def.label.clone(),
                remote_host: a.def.remote_host.clone(),
                remote_port: a.def.remote_port,
                local_port: a.def.local_port,
                kind: a.def.kind,
                started_at: a.started_at,
                connections: a.stats.active.load(Ordering::Relaxed),
                total: a.stats.total.load(Ordering::Relaxed),
                sent: a.stats.sent.load(Ordering::Relaxed),
                received: a.stats.received.load(Ordering::Relaxed),
                last_used: a.stats.last_used.load(Ordering::Relaxed),
                last_error: a.stats.last_error.lock().unwrap().clone(),
            })
            .collect();
        out.sort_by(|a, b| a.server_name.cmp(&b.server_name).then(a.local_port.cmp(&b.local_port)));
        out
    }

    pub fn count(&self) -> usize {
        self.active.lock().unwrap().len()
    }

    /// Server ids with at least one tunnel on (green dot in the sidebar).
    pub fn server_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.active.lock().unwrap().keys().map(|(s, _)| s.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    fn get(&self, key: &(String, String)) -> Option<ActiveTunnel> {
        self.list().into_iter().find(|t| t.server_id == key.0 && t.tunnel_id == key.1)
    }

    /// Switches a tunnel on (nothing to do if it is on already). Starts of different tunnels run
    /// side by side: a device that doesn't answer delays only its own.
    pub async fn start(&self, state: &AppState, server_id: &str, tunnel_id: &str) -> Result<ActiveTunnel> {
        let key = (server_id.to_string(), tunnel_id.to_string());
        if let Some(t) = self.get(&key) {
            return Ok(t);
        }
        let server = state.store.get_server(server_id).await?;
        let def = server.tunnels.iter().find(|t| t.id == tunnel_id).cloned().ok_or_else(|| anyhow!("tunnel non trovato: forse è stato tolto"))?;
        {
            let active = self.active.lock().unwrap();
            // Switched on meanwhile (another click).
            if active.contains_key(&key) {
                drop(active);
                return self.get(&key).ok_or_else(|| anyhow!("tunnel chiuso"));
            }
            // The same port taken by another tunnel of Skipper: say which one.
            if let Some(((sid, _), a)) = active.iter().find(|(_, a)| a.def.local_port == def.local_port) {
                let other = if sid == server_id { a.def.label.clone() } else { format!("{} / {}", a.server_name, a.def.label) };
                bail!("la porta {} è già usata dal tunnel «{other}»: spegnilo o cambia porta", def.local_port);
            }
            let mut pending = self.pending.lock().unwrap();
            if pending.contains_key(&key) {
                bail!("il tunnel si sta già accendendo");
            }
            pending.insert(key.clone(), def.local_port);
        }
        let opened = async {
            let (_, target) = state.ssh_target(server_id).await?;
            let stats = Arc::new(TunnelStats::default());
            let open = Tunnel::open_on(state.ssh.clone(), target, def.remote_host.clone(), def.remote_port, def.local_port, Some(stats.clone()), def.kind == crate::model::TunnelKind::Http);
            // A device that is off doesn't answer: the server would wait minutes before giving up.
            match tokio::time::timeout(START_TIMEOUT, open).await {
                Ok(t) => Ok((t?, stats)),
                Err(_) => Err(anyhow!(
                    "il server non raggiunge {}:{} entro {} secondi: il device è acceso e collegato alla rete del cliente?",
                    def.remote_host,
                    def.remote_port,
                    START_TIMEOUT.as_secs()
                )),
            }
        }
        .await;
        self.pending.lock().unwrap().remove(&key);
        let (tunnel, stats) = opened?;
        let started_at = chrono::Utc::now().timestamp();
        self.active.lock().unwrap().insert(key.clone(), Active { tunnel, stats, def, server_name: server.name.clone(), started_at });
        self.changed();
        self.get(&key).ok_or_else(|| anyhow!("tunnel chiuso"))
    }

    pub async fn stop(&self, server_id: &str, tunnel_id: &str) {
        let (s, t) = (server_id.to_string(), tunnel_id.to_string());
        self.stop_where(|k, _| k.0 == s && k.1 == t).await;
    }

    /// The server's tunnels (its SSH settings changed, it was removed): the next start uses the new ones.
    pub async fn stop_server(&self, server_id: &str) {
        self.stop_where(|k, _| k.0 == server_id).await;
    }

    /// Tunnels whose definition changed or is gone (the list was saved, or came from the team).
    pub async fn stop_changed(&self, server_id: &str, defs: &[TunnelDef]) {
        self.stop_where(|k, a| k.0 == server_id && !defs.iter().any(|d| d.id == k.1 && *d == a.def)).await;
    }

    pub async fn stop_all(&self) -> usize {
        self.stop_where(|_, _| true).await
    }

    /// Switches off the matching tunnels and waits until their ports are free.
    async fn stop_where(&self, f: impl Fn(&(String, String), &Active) -> bool) -> usize {
        let gone: Vec<Active> = {
            let mut a = self.active.lock().unwrap();
            let keys: Vec<(String, String)> = a.iter().filter(|(k, v)| f(k, v)).map(|(k, _)| k.clone()).collect();
            keys.iter().filter_map(|k| a.remove(k)).collect()
        };
        let n = gone.len();
        for a in gone {
            a.tunnel.shutdown().await;
        }
        if n > 0 {
            self.changed();
        }
        n
    }
}

/// Checks and tidies a server's tunnel list before saving it: ids for the new ones, trimmed
/// fields, valid ports, local ports not repeated.
pub fn validate(defs: &mut [TunnelDef]) -> Result<()> {
    let mut ports: HashMap<u16, String> = HashMap::new();
    for d in defs.iter_mut() {
        if d.id.trim().is_empty() {
            d.id = uuid::Uuid::new_v4().to_string();
        }
        d.label = d.label.trim().to_string();
        d.remote_host = d.remote_host.trim().to_string();
        let name = if d.label.is_empty() { format!("{}:{}", d.remote_host, d.remote_port) } else { d.label.clone() };
        if d.remote_host.is_empty() {
            bail!("«{name}»: manca l'indirizzo del device");
        }
        if d.remote_host.chars().any(|c| c.is_whitespace() || c == '/' || c == '|') {
            bail!("«{name}»: indirizzo del device non valido ({})", d.remote_host);
        }
        if d.remote_port == 0 {
            bail!("«{name}»: manca la porta del device");
        }
        if d.local_port == 0 {
            bail!("«{name}»: manca la porta su questo computer");
        }
        if let Some(other) = ports.insert(d.local_port, name.clone()) {
            bail!("la porta {} è usata sia da «{other}» sia da «{name}»", d.local_port);
        }
    }
    Ok(())
}

/// Tunnels of a server saved by its form: the ones already stored (they are saved by the
/// «Tunnel» tool, and a form opened before must not undo its changes); a new server (or a
/// duplicated one) keeps those it comes with.
pub fn keep_saved(server: &mut ServerConfig, prev: Option<&ServerConfig>) -> Result<()> {
    match prev {
        Some(p) => server.tunnels = p.tunnels.clone(),
        None => validate(&mut server.tunnels)?,
    }
    Ok(())
}

/// First port from `from` up that nothing on this computer listens on (nor a tunnel of Skipper).
pub fn free_port(from: u16, taken: &[u16]) -> Option<u16> {
    let start = from.max(1024);
    (start..=u16::MAX).take(2000).find(|p| !taken.contains(p) && std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
}

/// Node-RED behind SSH needs a fixed port of this computer (the editor's page keeps its origin):
/// the first free one from 11880 for a new resource; a chosen one must not be another Node-RED's
/// or a tunnel's of any server (a new resource with a taken port, a duplicate, gets a free one).
/// Without SSH Node-RED is reached directly: no port.
pub async fn assign_nodered_port(state: &AppState, config: &mut crate::model::ConnectionConfig, has_ssh: bool) -> Result<()> {
    if config.kind != crate::model::DbKind::NodeRed {
        return Ok(());
    }
    let o = config.nodered.get_or_insert_with(Default::default);
    if !has_ssh {
        o.local_port = 0;
        return Ok(());
    }
    let mut taken: Vec<(u16, String)> = vec![];
    for s in state.store.list_servers().await? {
        taken.extend(s.tunnels.iter().map(|t| (t.local_port, format!("il tunnel «{}» di {}", t.label, s.name))));
    }
    for c in state.store.list_raw().await? {
        if c.id != config.id
            && c.kind == crate::model::DbKind::NodeRed
            && let Some(p) = c.nodered.as_ref().map(|o| o.local_port).filter(|p| *p != 0)
        {
            taken.push((p, format!("la risorsa Node-RED «{}»", c.name)));
        }
    }
    if o.local_port != 0 {
        let Some((_, who)) = taken.iter().find(|(p, _)| *p == o.local_port) else { return Ok(()) };
        if state.store.find(&config.id).await?.is_some() {
            anyhow::bail!("la porta {} di questo computer è già usata da {who}: scegline un'altra", o.local_port);
        }
    }
    let ports: Vec<u16> = taken.iter().map(|(p, _)| *p).chain(state.tunnels.list().iter().map(|t| t.local_port)).collect();
    o.local_port = free_port(11880, &ports).ok_or_else(|| anyhow::anyhow!("nessuna porta libera su questo computer da 11880 in su"))?;
    Ok(())
}

#[tauri::command]
pub async fn tunnel_list(state: State<'_, AppState>) -> CmdResult<Vec<ActiveTunnel>> {
    Ok(state.tunnels.list())
}

#[tauri::command]
pub async fn tunnel_start(state: State<'_, AppState>, server_id: String, tunnel_id: String) -> CmdResult<ActiveTunnel> {
    let st: &AppState = &state;
    Ok(st.tunnels.start(st, &server_id, &tunnel_id).await?)
}

#[tauri::command]
pub async fn tunnel_stop(state: State<'_, AppState>, server_id: String, tunnel_id: String) -> CmdResult<()> {
    state.tunnels.stop(&server_id, &tunnel_id).await;
    Ok(())
}

/// Switches off the tunnels of one server, or all of them.
#[tauri::command]
pub async fn tunnel_stop_all(state: State<'_, AppState>, server_id: Option<String>) -> CmdResult<()> {
    match server_id {
        Some(id) => state.tunnels.stop_server(&id).await,
        None => {
            state.tunnels.stop_all().await;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn tunnel_free_port(state: State<'_, AppState>, from: u16) -> CmdResult<Option<u16>> {
    let taken: Vec<u16> = state.tunnels.list().iter().map(|t| t.local_port).collect();
    Ok(free_port(from, &taken))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(label: &str, host: &str, port: u16, local: u16) -> TunnelDef {
        TunnelDef { id: String::new(), label: label.into(), remote_host: host.into(), remote_port: port, local_port: local, kind: TunnelKind::Http }
    }

    #[test]
    fn validation() {
        let mut ok = vec![def(" Node-RED reparto ", " 192.168.1.69 ", 1880, 11880), def("RDP", "192.168.1.12", 3389, 3389)];
        validate(&mut ok).unwrap();
        assert!(!ok[0].id.is_empty() && ok[0].id != ok[1].id);
        assert_eq!((ok[0].label.as_str(), ok[0].remote_host.as_str()), ("Node-RED reparto", "192.168.1.69"));
        // Ids kept on a second save.
        let id = ok[0].id.clone();
        validate(&mut ok).unwrap();
        assert_eq!(ok[0].id, id);

        let e = validate(&mut [def("a", "10.0.0.1", 80, 8080), def("b", "10.0.0.2", 80, 8080)]).unwrap_err().to_string();
        assert!(e.contains("8080") && e.contains("«a»") && e.contains("«b»"), "{e}");
        assert!(validate(&mut [def("a", "", 80, 8080)]).unwrap_err().to_string().contains("indirizzo"));
        assert!(validate(&mut [def("a", "10.0.0.1", 0, 8080)]).unwrap_err().to_string().contains("porta del device"));
        assert!(validate(&mut [def("a", "10.0.0.1", 80, 0)]).unwrap_err().to_string().contains("questo computer"));
        assert!(validate(&mut [def("", "10.0.0.1 x", 80, 1)]).is_err());
    }

    #[test]
    fn server_form_keeps_the_saved_tunnels() {
        let saved = ServerConfig { id: "s".into(), tunnels: vec![TunnelDef { id: "t1".into(), ..def("RDP", "192.168.1.12", 3389, 3389) }], ..Default::default() };
        // A form opened before the tunnel was added sends none: the stored ones stay.
        let mut form = ServerConfig { id: "s".into(), name: "rinominato".into(), ..Default::default() };
        keep_saved(&mut form, Some(&saved)).unwrap();
        assert_eq!(form.tunnels, saved.tunnels);
        // A duplicated server keeps the copied ones, checked.
        let mut dup = ServerConfig { tunnels: vec![def("Node-RED", " 192.168.1.69 ", 1880, 11880)], ..Default::default() };
        keep_saved(&mut dup, None).unwrap();
        assert_eq!(dup.tunnels[0].remote_host, "192.168.1.69");
        assert!(!dup.tunnels[0].id.is_empty());
        let mut bad = ServerConfig { tunnels: vec![def("a", "", 80, 8080)], ..Default::default() };
        assert!(keep_saved(&mut bad, None).is_err());
    }

    #[test]
    fn free_port_skips_busy_ones() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let busy = l.local_addr().unwrap().port();
        let p = free_port(busy, &[]).unwrap();
        assert!(p > busy);
        let q = free_port(busy, &[p]).unwrap();
        assert!(q > p);
        assert!(free_port(80, &[]).unwrap() >= 1024);
    }
}
