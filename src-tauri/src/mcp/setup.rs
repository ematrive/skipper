//! «Accesso da Claude Code» with «Propone modifiche»: Claude Code proposes new tunnels and new
//! resources of a server (a VNC screen, a database…). Nothing is saved until the user approves
//! it in Skipper; then the same code as the forms saves it (`commands::save_tunnels`,
//! `commands::save_resource`), for the team too when the server is shared.
//!
//! Only additions: changing or removing what exists stays in Skipper's own forms. No secret goes
//! through Claude Code: a resource's password, if any, is typed by the user in the dialog. The
//! target server doesn't need the agents' access, since nothing is read from it.
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use tauri::Emitter;

use super::propose::{self, PreviewItem, Proposal};
use super::tools::Output;
use super::Host;
use crate::model::{ConnectionConfig, DbKind, SecretsInput, ServerConfig, TunnelDef, TunnelKind};

pub const TUNNEL: &str = "propose_tunnel";
pub const RESOURCE: &str = "propose_resource";
pub const NAMES: &[&str] = &[TUNNEL, RESOURCE];

/// Event to the interface: servers or resources changed outside their forms (reload the lists).
pub const CHANGED_EVENT: &str = "servers:changed";

/// Session id of these proposals (they have no session on a server).
const SESSION: &str = "esterno-setup";
const AGENT: &str = "Claude Code esterno";
const MAX_TUNNELS: usize = 20;

/// Kinds a proposed resource may have: the ones fully described by host, port, user and database
/// (no SQLite path, S3 bucket, SFTP folder or InfluxDB organization).
const KINDS: &[(&str, DbKind)] = &[
    ("mysql", DbKind::Mysql),
    ("postgres", DbKind::Postgres),
    ("redis", DbKind::Redis),
    ("mssql", DbKind::Mssql),
    ("oracle", DbKind::Oracle),
    ("mqtt", DbKind::Mqtt),
    ("rdp", DbKind::Rdp),
    ("vnc", DbKind::Vnc),
    ("nodered", DbKind::NodeRed),
];

pub fn definitions() -> Vec<Value> {
    let server = json!({ "type": "string", "description": "Name of a server saved in Skipper (any server, also without the agents' access): the one that reaches the device in the customer's network." });
    let reason = json!({ "type": "string", "description": "Why it is needed, in Italian: the user reads it before approving." });
    let w = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    vec![
        json!({
            "name": TUNNEL,
            "title": "Proponi nuovi tunnel",
            "description": "Proposes new tunnels on a server (Skipper's «Tunnel» tool): a port of a device in the customer's network, as the server sees it (e.g. 192.168.1.69:1880), forwarded to a port of this Mac (127.0.0.1) through the server's SSH connection, switched on by the user when needed. Like a line of socat's tunnels.conf `local_port|host|port|label`. Nothing is saved now: the user sees the tunnels and your reason in Skipper and approves or rejects; the call waits (up to 10 minutes). Only additions: a tunnel to the same device and port that already exists is refused. Without `localPort` Skipper picks a free one (the device's port when ≥ 1024). For a device's screen prefer `propose_resource` with kind `vnc` or `rdp`.",
            "inputSchema": { "type": "object", "properties": {
                "server": server.clone(),
                "tunnels": { "type": "array", "minItems": 1, "maxItems": MAX_TUNNELS, "items": { "type": "object", "properties": {
                    "label": { "type": "string", "description": "What it is, e.g. «Node-RED reparto»" },
                    "host": { "type": "string", "description": "The device's address as seen from the server, e.g. 192.168.1.69" },
                    "port": { "type": "integer", "minimum": 1, "maximum": 65535, "description": "The service's port on the device" },
                    "kind": { "type": "string", "enum": ["http", "https", "tcp"], "description": "http/https for web pages, tcp for anything else (RDP, MQTT, Modbus…). Default: guessed from the port." },
                    "localPort": { "type": "integer", "minimum": 1024, "maximum": 65535, "description": "Port of this Mac (optional)" }
                }, "required": ["label", "host", "port"], "additionalProperties": false } },
                "reason": reason.clone()
            }, "required": ["server", "tunnels", "reason"], "additionalProperties": false },
            "annotations": w.clone(),
        }),
        json!({
            "name": RESOURCE,
            "title": "Proponi una nuova risorsa",
            "description": "Proposes a new resource of a server: a database, Redis, an MQTT broker, a remote desktop (rdp, Windows) or a VNC screen (vnc: panels, HMI, Raspberry kiosks), or a Node-RED. `host` and `port` are as seen from the server (127.0.0.1 for a service on the server itself). Nothing is saved now: the user sees it with your reason in Skipper, may type its password there (you never pass passwords), and approves or rejects; the call waits (up to 10 minutes). A resource with the same name on that server is refused.",
            "inputSchema": { "type": "object", "properties": {
                "server": server,
                "name": { "type": "string", "description": "e.g. «sinlog», «Schermo TV reparto»" },
                "kind": { "type": "string", "enum": KINDS.iter().map(|(k, _)| *k).collect::<Vec<_>>() },
                "host": { "type": "string", "description": "As seen from the server. Default 127.0.0.1" },
                "port": { "type": "integer", "minimum": 1, "maximum": 65535, "description": "Default: the kind's (3306, 5432, 6379, 1433, 1521, 1883, 3389, 5900, 1880)" },
                "username": { "type": "string", "description": "Database user, Windows user (DOMINIO\\utente) or VNC user; empty when the VNC server asks only a password" },
                "database": { "type": "string", "description": "Database (Oracle: service name)" },
                "readOnly": { "type": "boolean", "description": "«Sola lettura»: Skipper refuses every change (replicas)" },
                "notes": { "type": "string" },
                "reason": reason
            }, "required": ["server", "name", "kind", "reason"], "additionalProperties": false },
            "annotations": w,
        }),
    ]
}

pub async fn call<H: Host>(host: &H, name: &str, args: &Value) -> Result<Output> {
    match name {
        TUNNEL => tunnel(host, args).await,
        RESOURCE => resource(host, args).await,
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

fn reason_of(args: &Value) -> Result<String> {
    args.get("reason").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| anyhow!("manca «reason»: spiega all'utente perché serve"))
}

async fn find_server(host: &impl Host, args: &Value) -> Result<ServerConfig> {
    let wanted = args.get("server").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «server»"))?;
    let servers = host.state().store.list_servers().await?;
    if let Some(s) = servers.iter().find(|s| s.name.eq_ignore_ascii_case(wanted) || s.id == wanted) {
        return Ok(s.clone());
    }
    let names = servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    bail!("server «{wanted}» non trovato in Skipper. Server salvati: {names}. Un server nuovo lo aggiunge l'utente in Skipper")
}

fn proposal(server: &ServerConfig, kind: &str, resource: String, reason: String, items: Vec<PreviewItem>) -> Proposal {
    Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session: SESSION.into(),
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        production: server.production,
        agent: AGENT.into(),
        resource,
        resource_id: server.id.clone(),
        db_kind: None,
        kind: kind.into(),
        reason,
        schema: None,
        db: None,
        items,
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    }
}

fn changed(host: &impl Host) {
    if let Some(app) = host.app_handle() {
        let _ = Emitter::emit(&app, CHANGED_EVENT, ());
    }
}

/// Like `guessKind` of `src/lib/tunnels.ts`.
pub(crate) fn guess_kind(port: u16) -> TunnelKind {
    match port {
        443 | 8443 | 9443 => TunnelKind::Https,
        80 | 81 | 1880 | 3000 | 5000 | 8000 | 8080 | 8081 | 8088 | 8888 | 9000 => TunnelKind::Http,
        _ => TunnelKind::Tcp,
    }
}

fn kind_label(k: TunnelKind) -> &'static str {
    match k {
        TunnelKind::Http => "web http",
        TunnelKind::Https => "web https",
        TunnelKind::Tcp => "altro",
    }
}

/// The tunnels asked, checked; local ports still 0 where Skipper has to choose.
pub(crate) fn parse_tunnels(args: &Value, existing: &[TunnelDef]) -> Result<Vec<TunnelDef>> {
    let list = args.get("tunnels").and_then(|v| v.as_array()).filter(|a| !a.is_empty()).ok_or_else(|| anyhow!("manca «tunnels»"))?;
    if list.len() > MAX_TUNNELS {
        bail!("troppi tunnel ({}): al massimo {MAX_TUNNELS} per proposta", list.len());
    }
    let mut out: Vec<TunnelDef> = vec![];
    for (i, t) in list.iter().enumerate() {
        let n = i + 1;
        let label = t.get("label").and_then(|v| v.as_str()).map(str::trim).unwrap_or("").to_string();
        let remote_host = t.get("host").and_then(|v| v.as_str()).map(str::trim).unwrap_or("").to_string();
        let remote_port = t.get("port").and_then(|v| v.as_u64()).filter(|p| (1..=65535).contains(p)).ok_or_else(|| anyhow!("tunnel {n}: «port» non valida"))? as u16;
        if label.is_empty() {
            bail!("tunnel {n}: manca «label»");
        }
        let kind = match t.get("kind").and_then(|v| v.as_str()) {
            None => guess_kind(remote_port),
            Some(k) => serde_json::from_value(json!(k)).map_err(|_| anyhow!("tunnel {n}: «kind» deve essere http, https o tcp"))?,
        };
        let local_port = match t.get("localPort") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().filter(|p| (1024..=65535).contains(p)).ok_or_else(|| anyhow!("tunnel {n}: «localPort» deve essere tra 1024 e 65535"))? as u16,
        };
        let same = |d: &TunnelDef| d.remote_host.eq_ignore_ascii_case(&remote_host) && d.remote_port == remote_port;
        if let Some(d) = existing.iter().find(|d| same(d)) {
            bail!("c'è già il tunnel «{}» verso {remote_host}:{remote_port} (porta {} di questo computer)", d.label, d.local_port);
        }
        if out.iter().any(same) {
            bail!("{remote_host}:{remote_port} compare due volte");
        }
        out.push(TunnelDef { id: String::new(), label, remote_host, remote_port, local_port, kind });
    }
    // Same checks as the «Tunnel» tool (address, ports), on the list as it would be saved.
    let mut all: Vec<TunnelDef> = existing.iter().cloned().chain(out.iter().cloned().enumerate().map(|(i, mut d)| {
        if d.local_port == 0 {
            d.local_port = 65535 - i as u16; // placeholder: only the explicit ports are checked here
        }
        d
    }))
    .collect();
    crate::tunnels::validate(&mut all)?;
    Ok(out)
}

/// Local ports for the tunnels without one, free on this computer and not used by the server's
/// other tunnels (nor by the ones of this proposal).
fn assign_ports(defs: &mut [TunnelDef], existing: &[TunnelDef], active: &[u16]) -> Result<()> {
    let mut taken: Vec<u16> = existing.iter().map(|d| d.local_port).chain(active.iter().copied()).chain(defs.iter().map(|d| d.local_port).filter(|p| *p != 0)).collect();
    for d in defs.iter_mut().filter(|d| d.local_port == 0) {
        let from = if d.remote_port >= 1024 { d.remote_port } else { 8000 + d.remote_port };
        let p = crate::tunnels::free_port(from, &taken).ok_or_else(|| anyhow!("nessuna porta libera su questo computer per «{}»", d.label))?;
        d.local_port = p;
        taken.push(p);
    }
    Ok(())
}

async fn tunnel<H: Host>(host: &H, args: &Value) -> Result<Output> {
    let state = host.state();
    let reason = reason_of(args)?;
    let server = find_server(host, args).await?;
    if server.ssh.is_none() {
        bail!("«{}» non ha SSH: i tunnel passano dalla connessione SSH di un server", server.name);
    }
    let mut defs = parse_tunnels(args, &server.tunnels)?;
    let active: Vec<u16> = state.tunnels.list().iter().map(|t| t.local_port).collect();
    assign_ports(&mut defs, &server.tunnels, &active)?;
    let items = defs
        .iter()
        .map(|d| PreviewItem {
            text: format!("{}: {}:{} → 127.0.0.1:{} ({})", d.label, d.remote_host, d.remote_port, d.local_port, kind_label(d.kind)),
            count: None,
            before: Some(json!({ "label": d.label, "host": d.remote_host, "port": d.remote_port, "localPort": d.local_port, "kind": d.kind, "shared": server.share.is_some() })),
            note: None,
        })
        .collect();
    let p = proposal(&server, "tunnel", "Tunnel".into(), reason, items);
    let what = p.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join("\n");
    let decision = match propose::wait(host, &p).await {
        Err(text) => return Ok(Output { text, rows: None }),
        Ok(d) => d,
    };
    if !decision.approve {
        let n = propose::not_approved(&decision, "L'utente ha RIFIUTATO i tunnel: NON sono stati aggiunti.", "i tunnel NON sono stati aggiunti");
        propose::log(host, &p, &propose::not_approved_action(&n, "nuovi tunnel rifiutati", "nuovi tunnel"), &what, n.why.as_deref()).await;
        return Ok(Output { text: n.text, rows: None });
    }
    // The server may have changed while the user decided: add to its tunnels as they are now.
    let saved = async {
        let now = state.store.get_server(&server.id).await?;
        for d in &defs {
            if now.tunnels.iter().any(|t| t.remote_host.eq_ignore_ascii_case(&d.remote_host) && t.remote_port == d.remote_port) {
                bail!("nel frattempo è stato aggiunto un tunnel verso {}:{}", d.remote_host, d.remote_port);
            }
        }
        let mut all = now.tunnels.clone();
        all.extend(defs.iter().cloned());
        crate::commands::save_tunnels(state, &server.id, all, None, false).await
    }
    .await;
    let outcome = saved.as_ref().err().map(|e| format!("{e:#}"));
    propose::log(host, &p, "nuovi tunnel approvati", &what, outcome.as_deref()).await;
    if let Some(e) = &outcome {
        propose::failed(host, &p, e);
    }
    saved?;
    changed(host);
    Ok(Output {
        text: format!(
            "Approvati e aggiunti al server «{}» (spenti: l'utente li accende dallo strumento Tunnel):\n{what}",
            server.name
        ),
        rows: Some(defs.len()),
    })
}

/// The resource asked, checked (without id: the save gives it one).
pub(crate) fn parse_resource(args: &Value, server: &ServerConfig, existing: &[ConnectionConfig]) -> Result<ConnectionConfig> {
    let name = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("manca «name»"))?;
    let k = args.get("kind").and_then(|v| v.as_str()).map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
    let kind = KINDS.iter().find(|(n, _)| *n == k).map(|(_, d)| *d).ok_or_else(|| anyhow!("«kind» deve essere uno tra {}", KINDS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")))?;
    if let Some(c) = existing.iter().find(|c| c.name.eq_ignore_ascii_case(name)) {
        bail!("il server «{}» ha già una risorsa «{}» ({})", server.name, c.name, c.kind.label());
    }
    let host = args.get("host").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("127.0.0.1");
    if host.chars().any(|c| c.is_whitespace() || c == '/') {
        bail!("indirizzo non valido: {host}");
    }
    let port = match args.get("port") {
        None | Some(Value::Null) => kind.default_port(),
        Some(v) => v.as_u64().filter(|p| (1..=65535).contains(p)).ok_or_else(|| anyhow!("«port» non valida"))? as u16,
    };
    let text = |key: &str| args.get(key).and_then(|v| v.as_str()).map(str::trim).unwrap_or("").to_string();
    let database = Some(text("database")).filter(|d| !d.is_empty());
    let config: ConnectionConfig = serde_json::from_value(json!({
        "serverId": server.id,
        "name": name,
        "kind": kind,
        "host": host,
        "port": port,
        "username": text("username"),
        "database": database,
        "notes": text("notes"),
        "readOnly": args.get("readOnly").and_then(|v| v.as_bool()).unwrap_or(false),
    }))?;
    Ok(config)
}

async fn resource<H: Host>(host: &H, args: &Value) -> Result<Output> {
    let state = host.state();
    let reason = reason_of(args)?;
    let server = find_server(host, args).await?;
    let existing = state.store.resources_of(&server.id).await?;
    let config = parse_resource(args, &server, &existing)?;
    let mut text = format!("{} ({}) → {}:{}", config.name, config.kind.label(), config.host, config.port);
    if !config.username.is_empty() {
        text.push_str(&format!(" · utente {}", config.username));
    }
    if let Some(db) = &config.database {
        text.push_str(&format!(" · database {db}"));
    }
    if config.read_only {
        text.push_str(" · sola lettura");
    }
    let item = PreviewItem {
        text: text.clone(),
        count: None,
        before: Some(json!({ "name": config.name, "kind": config.kind, "kindLabel": config.kind.label(), "host": config.host, "port": config.port, "username": config.username, "database": config.database, "readOnly": config.read_only, "notes": config.notes, "shared": server.share.is_some() })),
        note: None,
    };
    let p = proposal(&server, "resource", config.name.clone(), reason, vec![item]);
    let decision = match propose::wait(host, &p).await {
        Err(text) => return Ok(Output { text, rows: None }),
        Ok(d) => d,
    };
    if !decision.approve {
        let n = propose::not_approved(&decision, "L'utente ha RIFIUTATO la risorsa: NON è stata aggiunta.", "la risorsa NON è stata aggiunta");
        propose::log(host, &p, &propose::not_approved_action(&n, "nuova risorsa rifiutata", "nuova risorsa"), &text, n.why.as_deref()).await;
        return Ok(Output { text: n.text, rows: None });
    }
    let has_password = decision.secret.as_deref().is_some_and(|s| !s.is_empty());
    let secrets = SecretsInput { db_password: decision.secret.filter(|s| !s.is_empty()), ssh_secret: None, copy_from: None };
    let saved = async {
        // Added meanwhile with the same name: refuse rather than duplicate.
        let now = state.store.resources_of(&server.id).await?;
        if let Some(c) = now.iter().find(|c| c.name.eq_ignore_ascii_case(&config.name)) {
            bail!("nel frattempo è stata aggiunta una risorsa «{}»", c.name);
        }
        crate::commands::save_resource(state, config.clone(), secrets, false, None).await
    }
    .await;
    let outcome = saved.as_ref().err().map(|e| format!("{e:#}"));
    propose::log(host, &p, "nuova risorsa approvata", &text, outcome.as_deref()).await;
    if let Some(e) = &outcome {
        propose::failed(host, &p, e);
    }
    let saved = saved?;
    changed(host);
    Ok(Output {
        text: format!(
            "Approvata e aggiunta al server «{}»: {text}{}. L'utente la apre dalla barra laterale; «Test connessione» nella sua Modifica controlla che il server la raggiunga.",
            server.name,
            if has_password { " (password inserita dall'utente)" } else if saved.kind == DbKind::Vnc || saved.kind == DbKind::Rdp { " (senza password: se serve, l'utente la aggiunge con Modifica)" } else { "" }
        ),
        rows: Some(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> ServerConfig {
        ServerConfig { id: "s1".into(), name: "gw-apr".into(), ..Default::default() }
    }

    #[test]
    fn tunnels_are_checked_and_kinds_guessed() {
        let existing = vec![TunnelDef { id: "t".into(), label: "Node-RED".into(), remote_host: "192.168.0.10".into(), remote_port: 1880, local_port: 11880, kind: TunnelKind::Http }];
        let defs = parse_tunnels(&json!({ "tunnels": [{ "label": "TV", "host": "192.168.0.37", "port": 5900 }, { "label": "Pannello", "host": "192.168.0.40", "port": 80, "localPort": 18080 }] }), &existing).unwrap();
        assert_eq!(defs[0].kind, TunnelKind::Tcp);
        assert_eq!(defs[0].local_port, 0);
        assert_eq!(defs[1].kind, TunnelKind::Http);
        assert_eq!(defs[1].local_port, 18080);
        // Same device and port as an existing tunnel.
        assert!(parse_tunnels(&json!({ "tunnels": [{ "label": "x", "host": "192.168.0.10", "port": 1880 }] }), &existing).unwrap_err().to_string().contains("Node-RED"));
        // A local port already used by the server.
        assert!(parse_tunnels(&json!({ "tunnels": [{ "label": "x", "host": "192.168.0.11", "port": 80, "localPort": 11880 }] }), &existing).is_err());
        // Invalid address, missing label, wrong kind.
        assert!(parse_tunnels(&json!({ "tunnels": [{ "label": "x", "host": "a b", "port": 80 }] }), &[]).is_err());
        assert!(parse_tunnels(&json!({ "tunnels": [{ "label": " ", "host": "10.0.0.1", "port": 80 }] }), &[]).is_err());
        assert!(parse_tunnels(&json!({ "tunnels": [{ "label": "x", "host": "10.0.0.1", "port": 80, "kind": "ftp" }] }), &[]).is_err());
    }

    #[test]
    fn free_ports_skip_the_taken_ones() {
        let existing = vec![TunnelDef { id: "t".into(), label: "a".into(), remote_host: "h".into(), remote_port: 1, local_port: 45900, kind: TunnelKind::Tcp }];
        let mut defs = vec![
            TunnelDef { label: "b".into(), remote_host: "h2".into(), remote_port: 45900, ..Default::default() },
            TunnelDef { label: "c".into(), remote_host: "h3".into(), remote_port: 45900, ..Default::default() },
        ];
        assign_ports(&mut defs, &existing, &[]).unwrap();
        assert!(defs[0].local_port > 45900 && defs[1].local_port > defs[0].local_port, "{defs:?}");
    }

    #[test]
    fn resources_get_defaults_and_no_duplicates() {
        let c = parse_resource(&json!({ "name": "Schermo TV", "kind": "vnc", "host": "192.168.0.37" }), &server(), &[]).unwrap();
        assert_eq!((c.kind, c.port, c.server_id.as_str(), c.database.clone()), (DbKind::Vnc, 5900, "s1", None));
        let db = parse_resource(&json!({ "name": "sinlog", "kind": "MySQL", "database": "sinlog", "username": "sinlog", "readOnly": true }), &server(), &[]).unwrap();
        assert_eq!((db.host.as_str(), db.port, db.read_only), ("127.0.0.1", 3306, true));
        assert!(parse_resource(&json!({ "name": "SCHERMO tv", "kind": "rdp" }), &server(), &[c]).is_err());
        assert!(parse_resource(&json!({ "name": "x", "kind": "sqlite" }), &server(), &[]).is_err());
        assert!(parse_resource(&json!({ "name": "x", "kind": "vnc", "port": 0 }), &server(), &[]).is_err());
    }
}
