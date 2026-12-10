//! «Accesso da Claude Code»: Skipper's read-only tools («Agente su tutti i server»), its manual,
//! the Notes and the interface (see `external_tools`) for any Claude Code on this Mac, installed
//! once as the plugin `skipper` (see `plugin`) or registered with `claude mcp add`. A fixed port on 127.0.0.1 and
//! a token kept in the vault (regenerated to revoke it); off by default, it works only while
//! Skipper is running. Requests from a browser (an `Origin` header, or a `Host` that is not
//! this Mac) are refused: a web page cannot use it even if it guessed the token.
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{fleet, launch::sh_quote, random_token, Host};

pub const DEFAULT_PORT: u16 = 47823;
const SETTING: &str = "mcp_external";
const SECRET: (&str, &str) = ("connector-mcp", "token");
/// The key that signs Skipper's answers to the plugin's hook. Unlike the token it never travels
/// on the network: whoever listens on the port in Skipper's place cannot learn it.
const HOOK_KEY: (&str, &str) = ("connector-mcp", "hook-key");
/// The name of the MCP server in Claude Code (until 1.36 `connector`, removed when installing).
pub const NAME: &str = "skipper";
const OLD_NAME: &str = "connector";
/// Skipper's server inside the Assistente's own chat (its tools are `mcp__connector__…` there:
/// the chat's permissions and its parsing of tool calls depend on it).
pub const CHAT_NAME: &str = "connector";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExternalSettings {
    pub enabled: bool,
    pub port: u16,
    /// The plugin was installed by «Aggiungi a Claude Code»: its options follow port and token.
    pub plugin: bool,
    /// Version of Skipper that last wrote the plugin (a new one updates it at startup).
    pub plugin_version: String,
    /// «Vede cosa hai aperto»: what is in front, the terminals' last lines, the Testi.
    pub context: bool,
    /// «Propone modifiche»: SQL, Redis, files of the app and API calls that write, each approved in Skipper.
    pub propose: bool,
    /// «Procedure»: Skipper's procedures, run as a batch the user approves.
    pub procedures: bool,
    /// «Controllo dei comandi di produzione»: Bash commands of Claude Code reaching a production
    /// server wait for the user's approval in Skipper (plugin hook, see `prodguard`). On by default.
    pub prod_guard: bool,
}

impl Default for ExternalSettings {
    fn default() -> Self {
        Self { enabled: false, port: DEFAULT_PORT, plugin: false, plugin_version: String::new(), context: false, propose: false, procedures: false, prod_guard: true }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalStatus {
    pub enabled: bool,
    pub port: u16,
    pub listening: bool,
    /// Why it is not listening (port taken…).
    pub error: Option<String>,
    pub url: String,
    /// The command that registers Skipper in Claude Code (with the token).
    pub command: Option<String>,
    pub calls: u32,
    pub servers: usize,
    /// Installed as the Claude Code plugin.
    pub plugin: bool,
    pub context: bool,
    pub propose: bool,
    pub procedures: bool,
    pub prod_guard: bool,
}

/// The running endpoint.
pub struct External {
    pub fleet: Arc<fleet::FleetSession>,
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for External {
    fn drop(&mut self) {
        // The listener goes with its task: the port closes.
        self.task.abort();
    }
}

pub async fn load(store: &crate::store::Store) -> ExternalSettings {
    store.get_setting::<ExternalSettings>(SETTING).await.ok().flatten().unwrap_or_default()
}

pub async fn save(store: &crate::store::Store, s: &ExternalSettings) -> Result<()> {
    store.set_setting(SETTING, Some(s)).await
}

/// The token, created the first time.
async fn token() -> Result<String> {
    if let Some(t) = crate::secrets::get(SECRET.0, SECRET.1).await?.filter(|t| !t.is_empty()) {
        return Ok(t);
    }
    regenerate().await
}

/// A new token: the old one stops working (Claude Code must be registered again).
pub async fn regenerate() -> Result<String> {
    let t = random_token()?;
    crate::secrets::set(SECRET.0, SECRET.1, &t).await?;
    Ok(t)
}

/// The hook's key, created the first time.
pub async fn hook_key() -> Result<String> {
    if let Some(k) = crate::secrets::get(HOOK_KEY.0, HOOK_KEY.1).await?.filter(|k| !k.is_empty()) {
        return Ok(k);
    }
    let k = random_token()?;
    crate::secrets::set(HOOK_KEY.0, HOOK_KEY.1, &k).await?;
    Ok(k)
}

/// Proof that an answer to the hook comes from Skipper: HMAC-SHA256(key, nonce "\n" body), in
/// hex. The hook (`plugin/hook.sh`) computes the same and drops an answer that does not match.
pub fn hook_proof(key: &str, nonce: &str, body: &[u8]) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    let mut m = <Hmac<sha2::Sha256> as KeyInit>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    m.update(nonce.as_bytes());
    m.update(b"\n");
    m.update(body);
    m.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// `claude mcp add` for the user's scope (every project of this Mac).
pub fn command(port: u16, token: &str) -> String {
    format!("claude mcp add --scope user --transport http {NAME} {} --header {}", url(port), sh_quote(&format!("Authorization: Bearer {token}")))
}

/// Starts the endpoint on 127.0.0.1:`port` with a read-only session for `token`.
pub async fn start<H: Host + Clone>(host: H, port: u16, token: String) -> Result<External> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.with_context(|| format!("porta {port} già in uso o non disponibile"))?;
    let port = listener.local_addr()?.port();
    let mut f = fleet::FleetSession::new(format!("esterno-{}", uuid::Uuid::new_v4()), token);
    f.external = true;
    let task = tokio::spawn(super::serve(listener, host, true));
    Ok(External { fleet: Arc::new(f), port, task })
}

/// Whether a request may come from Claude Code on this Mac: no browser (`Origin`), and
/// addressed to 127.0.0.1 or localhost (a rebinding DNS name is refused).
pub fn local_request(origin: Option<&str>, host: Option<&str>) -> bool {
    if origin.is_some() {
        return false;
    }
    let Some(h) = host.map(str::trim) else { return false };
    let name = if h.starts_with('[') { h.split(']').next().map(|x| format!("{x}]")).unwrap_or_default() } else { h.split(':').next().unwrap_or("").to_string() };
    matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

impl super::Agents {
    /// Applies the saved settings: stops the endpoint, starts it again when on.
    pub async fn external_apply<H: Host + Clone>(&self, host: H) -> ExternalStatus {
        let settings = load(&host.state().store).await;
        let mut ext = self.external.lock().await;
        // The old listener must be gone before the port is bound again.
        if let Some(mut old) = ext.take() {
            old.task.abort();
            let _ = (&mut old.task).await;
            // Its proposals still waiting fail at once (the token may have been revoked).
            let prefix = format!("flotta-{}", &old.fleet.id[..8.min(old.fleet.id.len())]);
            self.pending.lock().unwrap().retain(|_, (p, _)| !p.session.starts_with(&prefix));
            super::external_tools::end_procedures(&host);
        }
        let mut error = None;
        if settings.enabled {
            match token().await {
                Ok(t) => match start(host.clone(), settings.port, t).await {
                    Ok(e) => *ext = Some(e),
                    Err(e) => error = Some(format!("{e:#}")),
                },
                Err(e) => error = Some(format!("{e:#}")),
            }
        }
        drop(ext);
        *self.external_error.lock().unwrap() = error;
        self.external_status(&host).await
    }

    pub async fn external_status<H: Host>(&self, host: &H) -> ExternalStatus {
        let settings = load(&host.state().store).await;
        let ext = self.external.lock().await;
        let (calls, servers) = match &*ext {
            Some(e) => {
                let i = e.fleet.info().await;
                (i.calls, i.servers)
            }
            None => (0, 0),
        };
        let command = (*ext).as_ref().map(|e| command(e.port, &e.fleet.token));
        ExternalStatus { enabled: settings.enabled, port: settings.port, listening: ext.is_some(), error: self.external_error.lock().unwrap().clone(), url: url(settings.port), command, calls, servers, plugin: settings.plugin, context: settings.context, propose: settings.propose, procedures: settings.procedures, prod_guard: settings.prod_guard }
    }

    /// Starts the endpoint with this token, without settings or vault (tests); returns the port.
    pub async fn external_start_with<H: Host + Clone>(&self, host: H, port: u16, token: String) -> Result<u16> {
        let e = start(host, port, token).await?;
        let p = e.port;
        *self.external.lock().await = Some(e);
        Ok(p)
    }

    /// Session id of the proposals of «Accesso da Claude Code»: they fail when the endpoint stops.
    pub(super) async fn external_session_id(&self) -> Option<String> {
        self.external.lock().await.as_ref().map(|e| format!("flotta-{}", e.fleet.id))
    }

    pub(super) async fn external_by_token(&self, token: &str) -> Option<Arc<fleet::FleetSession>> {
        if token.is_empty() {
            return None;
        }
        self.external.lock().await.as_ref().filter(|e| super::constant_eq(&e.fleet.token, token)).map(|e| e.fleet.clone())
    }

    /// Installs the plugin `skipper` in Claude Code (user scope) with port and token, replacing
    /// a registration made with `claude mcp add` (also the old `connector`).
    pub async fn external_register<H: Host>(&self, host: &H, data_dir: &std::path::Path) -> Result<String> {
        let store = &host.state().store;
        let mut settings = load(store).await;
        if !self.external_status(host).await.listening {
            anyhow::bail!("attiva prima l'accesso da Claude Code");
        }
        let root = super::plugin::dir(data_dir);
        super::plugin::write_all(&root, env!("CARGO_PKG_VERSION"))?;
        let (out, code) = claude(&format!("claude plugin marketplace add {}", sh_quote(&root.to_string_lossy())), None).await?;
        if code != Some(0) {
            // Added before (another install): read it again from the folder.
            let (out2, code2) = claude(&format!("claude plugin marketplace update {}", super::plugin::NAME), None).await?;
            if code2 != Some(0) {
                anyhow::bail!("claude plugin marketplace add non riuscito: {} {}", out.trim(), out2.trim());
            }
        }
        let (out, code) = claude(&format!("claude plugin install {} --scope user", super::plugin::ID), None).await?;
        if code != Some(0) {
            let (out2, code2) = claude(&format!("claude plugin update {}", super::plugin::ID), None).await?;
            if code2 != Some(0) {
                anyhow::bail!("claude plugin install non riuscito: {} {}", out.trim(), out2.trim());
            }
        }
        plugin_configure(settings.port, &token().await?).await?;
        let _ = super::prodguard::write_hosts(store, &root).await;
        // Installed: a registration made with `claude mcp add` (also the old `connector`) goes,
        // or Claude Code would see Skipper twice.
        for old in [OLD_NAME, NAME] {
            let _ = crate::localenv::run_agent(&format!("claude mcp remove --scope user {old}")).await;
        }
        settings.plugin = true;
        settings.plugin_version = env!("CARGO_PKG_VERSION").into();
        save(store, &settings).await?;
        Ok(out.trim().to_string())
    }
}

/// `claude …` with the agents' PATH, at most a minute (a marketplace is read from a folder).
async fn claude(cmd: &str, input: Option<Vec<u8>>) -> Result<(String, Option<i32>)> {
    crate::localenv::run_agent_with(cmd, input, 60).await
}

/// The plugin's options: the port, the token and the hook's key (on stdin, never on the command line).
pub async fn plugin_configure(port: u16, token: &str) -> Result<()> {
    let values = serde_json::json!({ "port": port.to_string(), "token": token, "key": hook_key().await? }).to_string();
    let (out, code) = claude(&format!("claude plugin configure {} --values-stdin", super::plugin::ID), Some(values.into_bytes())).await?;
    if code != Some(0) {
        anyhow::bail!("claude plugin configure non riuscito: {}", out.trim());
    }
    Ok(())
}

/// After a token or a port change: the installed plugin gets the new values.
pub async fn plugin_sync(store: &crate::store::Store) -> Result<()> {
    let s = load(store).await;
    if s.plugin {
        plugin_configure(s.port, &token().await?).await?;
    }
    Ok(())
}

/// At startup: a new version of Skipper writes the plugin again and updates it in Claude Code
/// (a plugin from a local folder does not update by itself).
pub async fn plugin_refresh(store: &crate::store::Store, data_dir: &std::path::Path) -> Result<()> {
    let mut s = load(store).await;
    let version = env!("CARGO_PKG_VERSION");
    if !s.plugin || s.plugin_version == version {
        return Ok(());
    }
    super::plugin::write_all(&super::plugin::dir(data_dir), version)?;
    let _ = claude(&format!("claude plugin marketplace update {}", super::plugin::NAME), None).await?;
    let (out, code) = claude(&format!("claude plugin update {}", super::plugin::ID), None).await?;
    if code != Some(0) {
        anyhow::bail!("claude plugin update non riuscito: {}", out.trim());
    }
    // Until 1.46 the plugin had no key: its options again, with the key.
    plugin_configure(s.port, &token().await?).await?;
    let _ = super::prodguard::write_hosts(store, &super::plugin::dir(data_dir)).await;
    s.plugin_version = version.into();
    save(store, &s).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_requests() {
        assert!(local_request(None, Some("127.0.0.1:47823")));
        assert!(local_request(None, Some("localhost:47823")));
        assert!(local_request(None, Some("[::1]:47823")));
        assert!(!local_request(Some("https://evil.example"), Some("127.0.0.1:47823")));
        assert!(!local_request(Some("null"), Some("127.0.0.1:47823")));
        assert!(!local_request(None, Some("evil.example:47823")));
        assert!(!local_request(None, Some("127.0.0.1.evil.example")));
        assert!(!local_request(None, None));
    }

    #[test]
    fn command_quotes_the_header() {
        let c = command(47823, "abc");
        assert_eq!(c, "claude mcp add --scope user --transport http skipper http://127.0.0.1:47823/mcp --header 'Authorization: Bearer abc'");
    }
}
