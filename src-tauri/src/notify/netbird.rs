//! NetBird: the management API (which peers are connected, whose login expired) and the client of
//! this Mac (`netbird status --json`), to tell a customer server that is off the network from a
//! problem on this side, in the monitor and in SSH errors.
use std::time::Duration;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub connected: bool,
    pub last_seen: Option<String>,
    pub os: String,
    pub version: String,
    pub hostname: String,
    pub dns_label: String,
    pub login_expired: bool,
    pub login_expiration_enabled: bool,
}

/// What the UI shows about the peer of a server.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeerInfo {
    pub name: String,
    pub ip: String,
    pub connected: bool,
    pub last_seen: Option<String>,
    pub os: String,
    pub version: String,
    pub login_expired: bool,
}

impl From<&Peer> for PeerInfo {
    fn from(p: &Peer) -> Self {
        PeerInfo { name: p.name.clone(), ip: p.ip.clone(), connected: p.connected, last_seen: p.last_seen.clone(), os: p.os.clone(), version: p.version.clone(), login_expired: p.login_expired }
    }
}

pub fn parse(body: &str) -> Result<Vec<Peer>> {
    Ok(serde_json::from_str(body)?)
}

pub async fn peers(url: &str, token: &str) -> Result<Vec<Peer>> {
    let url = url.trim().trim_end_matches('/');
    let res = crate::http::client().get(format!("{url}/api/peers")).timeout(Duration::from_secs(10)).header("Authorization", format!("Token {token}")).header("Accept", "application/json").send().await?;
    let status = res.status();
    let body = res.text().await?;
    if !status.is_success() {
        bail!("NetBird ha risposto {status}: {}", body.chars().take(200).collect::<String>());
    }
    parse(&body)
}

/// The peer of a server: the manual override (name, DNS label or IP) first, then the SSH host.
pub fn find<'a>(peers: &'a [Peer], ssh_host: &str, manual: Option<&str>) -> Option<&'a Peer> {
    for k in keys(ssh_host, manual) {
        let first = k.split('.').next().unwrap_or(&k).to_string();
        if let Some(p) = peers.iter().find(|p| p.ip == k || p.name.to_lowercase() == k || p.dns_label.to_lowercase() == k || p.dns_label.to_lowercase() == first || p.hostname.to_lowercase() == k) {
            return Some(p);
        }
    }
    None
}

/// Lookup keys of a server: the manual peer first, then the SSH host (lowercase, non-empty).
fn keys(host: &str, manual: Option<&str>) -> Vec<String> {
    manual.filter(|m| !m.trim().is_empty()).map(|m| m.trim().to_lowercase()).into_iter().chain([host.trim().to_lowercase()]).filter(|k| !k.is_empty()).collect()
}

/// The server's peer as seen by the client of this Mac (IP, full name or first label).
pub fn find_local<'a>(peers: &'a [LocalPeer], ssh_host: &str, manual: Option<&str>) -> Option<&'a LocalPeer> {
    for k in keys(ssh_host, manual) {
        let first = k.split('.').next().unwrap_or(&k).to_string();
        if let Some(p) = peers.iter().find(|p| {
            let fqdn = p.fqdn.to_lowercase();
            p.ip == k || fqdn == k || fqdn.split('.').next() == Some(first.as_str())
        }) {
            return Some(p);
        }
    }
    None
}

/// A host that only NetBird can resolve or route: CGNAT `100.64/10` or a `.netbird.*` name.
pub fn looks_netbird(host: &str) -> bool {
    let h = host.trim().to_lowercase();
    if h.contains(".netbird.") {
        return true;
    }
    let o: Vec<u8> = h.split('.').filter_map(|x| x.parse().ok()).collect();
    o.len() == 4 && h.split('.').count() == 4 && o[0] == 100 && (64..128).contains(&o[1])
}

/// One sentence on why a server may not answer, from what NetBird knows (None: nothing useful).
/// Order: this Mac's client, then the server's peer in the management API, then as seen locally.
pub fn explain(host: &str, manual: Option<&str>, local: Option<&LocalStatus>, peers: Option<&[Peer]>) -> Option<String> {
    if let Some(p) = local.and_then(LocalStatus::problem) {
        return Some(format!("NetBird: {p}."));
    }
    if let Some(peers) = peers {
        if let Some(p) = find(peers, host, manual) {
            let at = seen(p.last_seen.as_deref()).map(|t| format!(", visto alle {t}")).unwrap_or_default();
            if p.login_expired {
                return Some(format!("NetBird: il login del peer «{}» è scaduto{at}; va rifatto sul server (o tolta la scadenza nella console NetBird).", p.name));
            }
            if !p.connected {
                return Some(format!("NetBird: il server è offline (peer «{}»{at}): è spento o ha perso la rete.", p.name));
            }
        } else if looks_netbird(host) && manual.is_none_or(|m| m.trim().is_empty()) {
            return Some(format!("NetBird: nessun peer corrisponde a {host}."));
        }
    }
    if let Some(local) = local.filter(|l| l.found && !l.peers.is_empty())
        && let Some(p) = find_local(&local.peers, host, manual)
        && !p.status.eq_ignore_ascii_case("connected")
        && !p.status.eq_ignore_ascii_case("idle")
    {
        return Some(format!("NetBird: questo Mac non è collegato al peer {} (stato {}).", p.fqdn, p.status));
    }
    None
}

/// The client of this Mac, from `netbird status --json`.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    /// The `netbird` command exists on this Mac.
    pub found: bool,
    /// The daemon answered.
    pub running: bool,
    /// Connected, Idle, Connecting, NeedsLogin, LoginFailed, SessionExpired.
    pub daemon_status: String,
    pub management_url: String,
    pub management_connected: bool,
    pub management_error: String,
    pub ip: String,
    pub fqdn: String,
    pub version: String,
    pub peers_total: u32,
    pub peers_connected: u32,
    pub peers: Vec<LocalPeer>,
    /// What the command said when the daemon did not answer.
    pub error: String,
    /// `problem()`, filled for the UI.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalPeer {
    pub fqdn: String,
    pub ip: String,
    /// Connected, Idle (lazy connection, not an error), Connecting.
    pub status: String,
    pub since: Option<String>,
    /// P2P or Relayed.
    pub connection_type: String,
    pub latency_ms: Option<f64>,
}

impl LocalStatus {
    /// Why this Mac cannot reach the customers through NetBird, None when the client looks fine
    /// (or is not installed: then the network is something else).
    pub fn problem(&self) -> Option<String> {
        if !self.found {
            return None;
        }
        if !self.running {
            return Some("il client NetBird di questo Mac non è attivo".into());
        }
        match self.daemon_status.to_lowercase().as_str() {
            "needslogin" | "sessionexpired" | "loginfailed" => return Some(format!("il client NetBird di questo Mac richiede il login ({})", self.daemon_status)),
            "idle" => return Some("il client NetBird di questo Mac è disconnesso".into()),
            "connecting" => return Some("il client NetBird di questo Mac si sta ancora connettendo".into()),
            _ => {}
        }
        // An empty URL: the profile belongs to another user of this computer, nothing to say.
        if !self.management_url.is_empty() && !self.management_connected {
            let err = if self.management_error.is_empty() { String::new() } else { format!(": {}", self.management_error.chars().take(120).collect::<String>()) };
            return Some(format!("il client NetBird di questo Mac non raggiunge il management{err}"));
        }
        None
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawStatus {
    daemon_status: String,
    daemon_version: String,
    cli_version: String,
    management: RawService,
    netbird_ip: String,
    fqdn: String,
    peers: RawPeers,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawService {
    url: String,
    connected: bool,
    error: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPeers {
    total: u32,
    connected: u32,
    details: Option<Vec<RawPeer>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawPeer {
    fqdn: String,
    netbird_ip: String,
    status: String,
    status_since: Option<String>,
    connection_type: String,
    /// Go `time.Duration`: nanoseconds.
    latency: Option<i64>,
}

/// Parses `netbird status --json` (the JSON may follow warnings on the same output). When a login
/// is needed the command prints only «Daemon status: NeedsLogin» and how to log in, without JSON.
pub fn parse_local(out: &str) -> Result<LocalStatus> {
    let Some(start) = out.find('{') else {
        if let Some(st) = out.lines().find_map(|l| l.trim().strip_prefix("Daemon status:")).map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(LocalStatus { found: true, running: true, daemon_status: st.to_string(), ..Default::default() });
        }
        bail!("risposta di netbird non riconosciuta: {}", out.trim().chars().take(200).collect::<String>())
    };
    let r: RawStatus = serde_json::from_str(out[start..].trim_end())?;
    let ip = r.netbird_ip.split('/').next().unwrap_or_default().to_string();
    let peers = r
        .peers
        .details
        .unwrap_or_default()
        .into_iter()
        .map(|p| LocalPeer {
            fqdn: p.fqdn,
            ip: p.netbird_ip.split('/').next().unwrap_or_default().to_string(),
            status: p.status,
            since: p.status_since.filter(|s| !s.starts_with("0001-")),
            connection_type: p.connection_type,
            latency_ms: p.latency.filter(|l| *l > 0).map(|l| (l as f64 / 1e5).round() / 10.0),
        })
        .collect();
    Ok(LocalStatus {
        found: true,
        running: true,
        daemon_status: r.daemon_status,
        management_url: r.management.url,
        management_connected: r.management.connected,
        management_error: r.management.error,
        ip,
        fqdn: r.fqdn,
        version: if r.daemon_version.is_empty() { r.cli_version } else { r.daemon_version },
        peers_total: r.peers.total,
        peers_connected: r.peers.connected,
        peers,
        error: String::new(),
        problem: None,
    })
}

const NO_CLIENT: &str = "__CONNECTOR_NO_NETBIRD__";

/// Reads the client of this Mac. The command is looked up in the login PATH, then where the
/// installer and Homebrew put it.
pub async fn local_status() -> LocalStatus {
    let cmd = format!(
        "for b in netbird /usr/local/bin/netbird /opt/homebrew/bin/netbird /Applications/NetBird.app/Contents/MacOS/netbird; do command -v \"$b\" >/dev/null 2>&1 && exec \"$b\" status --json; done; echo {NO_CLIENT}"
    );
    match crate::localenv::run(&cmd).await {
        Ok((out, _)) if out.contains(NO_CLIENT) => LocalStatus::default(),
        Ok((out, code)) => match parse_local(&out) {
            Ok(s) => s,
            Err(e) => LocalStatus { found: true, running: false, error: if code == Some(0) { format!("{e:#}") } else { out.trim().chars().take(300).collect() }, ..Default::default() },
        },
        Err(e) => LocalStatus { found: true, running: false, error: format!("{e:#}"), ..Default::default() },
    }
}

/// «HH:MM» (or «gg/mm HH:MM» for older days) of a last-seen timestamp.
pub fn seen(last_seen: Option<&str>) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(last_seen?).ok()?.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    Some(if t.date_naive() == today { t.format("%H:%M").to_string() } else { t.format("%d/%m %H:%M").to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"id":"a1","name":"acme-prod","ip":"100.100.0.4","connected":false,"last_seen":"2026-11-09T14:32:00Z","os":"Linux","version":"0.30.1","hostname":"acme-prod-01","dns_label":"acme-prod.netbird.cloud","groups":[]},
      {"id":"a2","name":"db-replica","ip":"100.100.0.213","connected":true,"last_seen":"2026-11-09T15:00:00Z","os":"Linux","version":"0.30.1","hostname":"replica","dns_label":"db-replica.netbird.cloud","extra":1}
    ]"#;

    #[test]
    fn parses_and_matches() {
        let p = parse(SAMPLE).unwrap();
        assert_eq!(p.len(), 2);
        assert!(!p[0].connected);
        assert_eq!(find(&p, "100.100.0.213", None).unwrap().id, "a2");
        assert_eq!(find(&p, "acme-prod.netbird.cloud", None).unwrap().id, "a1");
        assert_eq!(find(&p, "10.0.0.1", Some("Acme-PROD")).unwrap().id, "a1");
        assert!(find(&p, "10.0.0.1", None).is_none());
        assert!(seen(Some("2026-11-09T14:32:00Z")).is_some());
    }

    /// `netbird status --json` of 0.83 with the profile of another user: no peers, no management.
    const LOCAL_OTHER_USER: &str = r#"{"peers":{"total":0,"connected":0,"details":null},"cliVersion":"0.83.0","daemonVersion":"0.83.0","daemonStatus":"Connected","management":{"url":"","connected":false,"error":""},"signal":{"url":"","connected":false,"error":""},"relays":{"total":0,"available":0,"details":null},"netbirdIp":"","publicKey":"","usesKernelInterface":false,"fqdn":"","networks":null,"events":null}"#;

    const LOCAL: &str = r#"Warning: something
{"peers":{"total":3,"connected":1,"details":[
  {"fqdn":"db-replica.netbird.cloud","netbirdIp":"100.100.0.213","status":"Connected","statusSince":"2026-11-13T08:00:00Z","connectionType":"P2P","latency":12345678},
  {"fqdn":"acme-prod.netbird.cloud","netbirdIp":"100.100.0.4","status":"Connecting","statusSince":"0001-01-01T00:00:00Z","connectionType":"-","latency":0},
  {"fqdn":"team-server.netbird.cloud","netbirdIp":"100.100.1.1","status":"Idle","connectionType":"Relayed","latency":80000000}]},
 "daemonVersion":"0.31.0","daemonStatus":"Connected","management":{"url":"https://api.netbird.io:443","connected":true,"error":""},"netbirdIp":"100.100.5.5/16","fqdn":"mac.netbird.cloud"}"#;

    #[test]
    fn parses_local_status() {
        let o = parse_local(LOCAL_OTHER_USER).unwrap();
        assert!(o.found && o.running && o.peers.is_empty());
        assert_eq!(o.problem(), None);

        let l = parse_local(LOCAL).unwrap();
        assert_eq!(l.ip, "100.100.5.5");
        assert_eq!(l.version, "0.31.0");
        assert_eq!((l.peers_total, l.peers_connected), (3, 1));
        assert_eq!(l.peers[0].latency_ms, Some(12.3));
        assert_eq!(l.peers[0].connection_type, "P2P");
        assert_eq!(l.peers[1].since, None);
        assert_eq!(l.peers[1].latency_ms, None);
        assert_eq!(l.problem(), None);
        assert_eq!(find_local(&l.peers, "acme-prod", None).unwrap().ip, "100.100.0.4");
        assert_eq!(find_local(&l.peers, "100.100.1.1", None).unwrap().status, "Idle");
        assert!(parse_local("Error: failed to connect to daemon").is_err());
        // Login needed: plain text even with --json.
        let n = parse_local("Daemon status: NeedsLogin\n\nRun UP command to log in with SSO (interactive login):\n\n netbird up \n").unwrap();
        assert!(n.running && n.daemon_status == "NeedsLogin");
        assert!(n.problem().unwrap().contains("richiede il login"));
    }

    #[test]
    fn local_problems() {
        let ok = parse_local(LOCAL).unwrap();
        let with = |f: &dyn Fn(&mut LocalStatus)| {
            let mut s = ok.clone();
            f(&mut s);
            s.problem()
        };
        assert_eq!(LocalStatus::default().problem(), None);
        assert!(with(&|s| s.running = false).unwrap().contains("non è attivo"));
        assert!(with(&|s| s.daemon_status = "NeedsLogin".into()).unwrap().contains("richiede il login"));
        assert!(with(&|s| s.daemon_status = "SessionExpired".into()).unwrap().contains("richiede il login"));
        assert!(with(&|s| s.daemon_status = "Idle".into()).unwrap().contains("disconnesso"));
        assert!(with(&|s| s.management_connected = false).unwrap().contains("management"));
    }

    #[test]
    fn explains_network_errors() {
        use crate::sinlog::health::{classify, ErrorKind};
        let mut peers = parse(SAMPLE).unwrap();
        let local = parse_local(LOCAL).unwrap();
        // This Mac first.
        let mut down = local.clone();
        down.daemon_status = "LoginFailed".into();
        let m = explain("db-replica", None, Some(&down), Some(&peers)).unwrap();
        assert!(m.contains("richiede il login"));
        assert_eq!(classify(&format!("timeout connettendo a x:22 via SSH. {m}")), ErrorKind::Network);
        // Peer offline, then login expired.
        let m = explain("acme-prod.netbird.cloud", None, Some(&local), Some(&peers)).unwrap();
        assert!(m.contains("offline") && m.contains("acme-prod"));
        peers[0].login_expired = true;
        let m = explain("100.100.0.4", None, None, Some(&peers)).unwrap();
        assert!(m.contains("scaduto"));
        assert_eq!(classify(&m), ErrorKind::Network);
        // Connected everywhere: nothing to add.
        assert_eq!(explain("db-replica", None, Some(&local), Some(&peers)), None);
        // Unknown NetBird host, unknown other host.
        assert!(explain("100.64.0.250", None, None, Some(&peers)).unwrap().contains("nessun peer"));
        assert_eq!(explain("db.example.com", None, None, Some(&peers)), None);
        // Without the API: the local client tells a peer it cannot reach (Idle is lazy, not an error).
        assert!(explain("acme-prod", None, Some(&local), None).unwrap().contains("Connecting"));
        assert_eq!(explain("team-server", None, Some(&local), None), None);
    }

    #[test]
    fn netbird_hosts() {
        assert!(looks_netbird("100.100.0.4"));
        assert!(looks_netbird("acme.netbird.cloud"));
        assert!(!looks_netbird("100.1.2.3"));
        assert!(!looks_netbird("10.0.0.1"));
        assert!(!looks_netbird("sinlog-globex"));
    }
}
