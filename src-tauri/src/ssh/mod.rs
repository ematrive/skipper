//! SSH sessions (pooled, self-healing), local port forwarding and remote exec.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use russh::client::{self, Handle};
use russh::keys::agent::client::AgentClient;
use russh::keys::{
    known_hosts, load_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, Disconnect};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::error::AppError;
use crate::model::{SshAuth, SshConfig};

pub mod http_guard;

/// SSH target with secrets already resolved (kept in memory to allow reconnects).
#[derive(Clone)]
pub struct SshTarget {
    pub config: SshConfig,
    /// Key passphrase (SshAuth::Key) or password (SshAuth::Password).
    pub secret: Option<String>,
    /// The ssh-agent of this Mac may be forwarded (terminal, Git panel): a session of its own.
    pub forward_agent: bool,
}

impl SshTarget {
    fn pool_key(&self) -> String {
        format!(
            "{}@{}:{}#{:?}{}",
            self.config.user,
            self.config.host,
            self.config.port,
            self.config.auth,
            if self.forward_agent { "#agent" } else { "" }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKeyPolicy {
    /// Unknown hosts are rejected with `AppError::HostKeyUnknown` (the UI asks the user).
    Ask,
    /// Unknown hosts are accepted and recorded (like StrictHostKeyChecking=accept-new).
    AcceptNew,
}

enum HostKeyOutcome {
    Known,
    Unknown(PublicKey),
    Changed(usize),
    Error(String),
}

struct ClientHandler {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    policy: HostKeyPolicy,
    outcome: Arc<StdMutex<Option<HostKeyOutcome>>>,
    /// Remote forwards: port opened on the server → local port on this Mac.
    forwards: Forwards,
    /// Agent channels from the server are accepted (and piped to SSH_AUTH_SOCK) only then.
    forward_agent: bool,
}

type Forwards = Arc<StdMutex<HashMap<u32, u16>>>;

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    /// A connection to a port forwarded with `forward_remote`: piped to the local port.
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let Some(local) = self.forwards.lock().unwrap().get(&connected_port).copied() else {
            // Dropping `reply` rejects the channel.
            return Ok(());
        };
        reply.accept().await;
        tokio::spawn(async move {
            match tokio::net::TcpStream::connect(("127.0.0.1", local)).await {
                Ok(mut socket) => {
                    let mut stream = channel.into_stream();
                    if let Err(e) = tokio::io::copy_bidirectional(&mut socket, &mut stream).await {
                        log::debug!("remote forward {connected_port} → {local}: {e}");
                    }
                }
                Err(e) => log::warn!("remote forward {connected_port} → {local}: {e}"),
            }
        });
        Ok(())
    }

    /// The server opens a channel for the forwarded agent (asked with `agent_forward` on a
    /// channel): piped to this Mac's ssh-agent. Refused unless the server allows it.
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        #[cfg(unix)]
        if self.forward_agent
            && let Some(path) = std::env::var_os("SSH_AUTH_SOCK")
        {
            reply.accept().await;
            tokio::spawn(async move {
                match tokio::net::UnixStream::connect(&path).await {
                    Ok(mut socket) => {
                        let mut stream = channel.into_stream();
                        if let Err(e) = tokio::io::copy_bidirectional(&mut socket, &mut stream).await {
                            log::debug!("agent forward: {e}");
                        }
                    }
                    Err(e) => log::warn!("agent forward: ssh-agent non raggiungibile: {e}"),
                }
            });
            return Ok(());
        }
        // Dropping `reply` rejects the channel.
        drop((channel, reply));
        Ok(())
    }

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(c) => PublicKey::new(c.public_key().clone(), ""),
        };
        let res = known_hosts::check_known_hosts_path(&self.host, self.port, &key, &self.known_hosts);
        let (ok, outcome) = match res {
            Ok(true) => (true, HostKeyOutcome::Known),
            Ok(false) if self.policy == HostKeyPolicy::AcceptNew => {
                match known_hosts::learn_known_hosts_path(&self.host, self.port, &key, &self.known_hosts) {
                    Ok(()) => (true, HostKeyOutcome::Known),
                    Err(e) => (false, HostKeyOutcome::Error(e.to_string())),
                }
            }
            Ok(false) => (false, HostKeyOutcome::Unknown(key)),
            Err(russh::keys::Error::KeyChanged { line }) => (false, HostKeyOutcome::Changed(line)),
            Err(e) => (false, HostKeyOutcome::Error(e.to_string())),
        };
        *self.outcome.lock().unwrap() = Some(outcome);
        Ok(ok)
    }
}

pub struct SshSession {
    handle: Handle<ClientHandler>,
    forwards: Forwards,
    forward_agent: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<u32>,
}

impl SshSession {
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// Opens a port on the server's 127.0.0.1 (chosen by the server) whose connections reach
    /// `local_port` on this Mac (ssh -R). Returns the server's port.
    pub async fn forward_remote(&self, local_port: u16) -> Result<u32> {
        // The port is known only after the reply: a connection arriving before the map entry
        // is rejected (nothing uses the port before this returns).
        let port = {
            let reply = self.handle.tcpip_forward("127.0.0.1", 0).await;
            match reply {
                Ok(p) => p,
                Err(russh::Error::RequestDenied) => bail!("il server SSH non permette di aprire porte verso Skipper (AllowTcpForwarding è disattivato in sshd_config)"),
                Err(e) => return Err(anyhow::Error::new(e).context("apertura della porta sul server")),
            }
        };
        self.forwards.lock().unwrap().insert(port, local_port);
        Ok(port)
    }

    /// Closes a port opened with `forward_remote`.
    pub async fn cancel_forward(&self, port: u32) {
        self.forwards.lock().unwrap().remove(&port);
        let _ = self.handle.cancel_tcpip_forward("127.0.0.1", port).await;
    }

    /// Opens an interactive channel: a pty of `cols`×`rows`, then `command` (a shell).
    pub async fn open_pty(&self, cols: u32, rows: u32, command: &str) -> Result<russh::Channel<client::Msg>> {
        let ch = self.handle.channel_open_session().await?;
        if self.forward_agent {
            // No reply wanted: a server that refuses it still opens the shell.
            ch.agent_forward(false).await?;
        }
        ch.request_pty(true, "xterm-256color", cols, rows, 0, 0, &[]).await?;
        ch.exec(true, command).await?;
        Ok(ch)
    }

    /// Opens a channel running an SSH subsystem (e.g. "sftp") and returns it as a byte stream.
    pub async fn subsystem_stream(&self, name: &str) -> Result<russh::ChannelStream<client::Msg>> {
        let ch = self.handle.channel_open_session().await?;
        ch.request_subsystem(true, name).await?;
        Ok(ch.into_stream())
    }

    /// Runs a command and collects its output. Reads until the channel closes,
    /// because ExitStatus may arrive after Eof.
    pub async fn exec(&self, command: &str) -> Result<ExecOutput> {
        self.exec_input(command, None).await
    }

    /// Like `exec`, with `input` on the command's stdin (secrets stay off the command line).
    pub async fn exec_input(&self, command: &str, input: Option<&[u8]>) -> Result<ExecOutput> {
        self.exec_with(command, input, false).await
    }

    /// Like `exec_input`, with this Mac's ssh-agent forwarded when the server allows it (git).
    pub async fn exec_input_agent(&self, command: &str, input: Option<&[u8]>) -> Result<ExecOutput> {
        self.exec_with(command, input, true).await
    }

    async fn exec_with(&self, command: &str, input: Option<&[u8]>, agent: bool) -> Result<ExecOutput> {
        let mut ch = self.handle.channel_open_session().await?;
        if agent && self.forward_agent {
            ch.agent_forward(false).await?;
        }
        ch.exec(true, command).await?;
        if let Some(data) = input {
            ch.data(data).await?;
            ch.eof().await?;
        }
        let (mut out, mut err, mut code) = (Vec::new(), Vec::new(), None);
        while let Some(msg) = ch.wait().await {
            match msg {
                ChannelMsg::Data { data } => out.extend_from_slice(&data),
                ChannelMsg::ExtendedData { data, ext: 1 } => err.extend_from_slice(&data),
                ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                _ => {}
            }
        }
        Ok(ExecOutput {
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
            exit_code: code,
        })
    }

    /// Runs `command`, feeding `stdin` (then EOF) while streaming stdout into `sink`.
    /// On cancellation the channel is closed, which ends the remote pipeline (SIGPIPE).
    pub async fn exec_stream<R, F>(
        &self,
        command: &str,
        stdin: R,
        sink: F,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Result<StreamExit>
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
        F: FnMut(&[u8]) -> Result<()>,
    {
        let ch = self.handle.channel_open_session().await?;
        ch.exec(true, command).await?;
        let (mut rd, wr) = ch.split();
        let wr = Arc::new(wr);
        let w = wr.clone();
        let writer = tokio::spawn(async move {
            let r = w.data(stdin).await;
            let _ = w.eof().await;
            r
        });
        let mut sink = sink;
        let mut stderr = Vec::new();
        let mut exit_code = None;
        let result: Result<()> = async {
            loop {
                let msg = tokio::select! {
                    m = rd.wait() => m,
                    _ = cancel.cancelled() => bail!("operazione annullata"),
                };
                let Some(msg) = msg else { break };
                match msg {
                    ChannelMsg::Data { data } => sink(&data)?,
                    ChannelMsg::ExtendedData { data, ext: 1 } => push_capped(&mut stderr, &data),
                    ChannelMsg::ExitStatus { exit_status } => exit_code = Some(exit_status),
                    ChannelMsg::ExitSignal { signal_name, .. } => {
                        push_capped(&mut stderr, format!("\nprocesso remoto terminato dal segnale {signal_name:?}\n").as_bytes())
                    }
                    _ => {}
                }
            }
            Ok(())
        }
        .await;
        writer.abort();
        if result.is_err() {
            let _ = wr.close().await;
        }
        result?;
        Ok(StreamExit { stderr: String::from_utf8_lossy(&stderr).into_owned(), exit_code })
    }

    pub async fn disconnect(&self) {
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
    }
}

/// Outcome of a streamed command.
pub struct StreamExit {
    pub stderr: String,
    pub exit_code: Option<u32>,
}

/// Keeps at most 64 KB of stderr (dump tools can be chatty).
fn push_capped(buf: &mut Vec<u8>, data: &[u8]) {
    let room = (64 * 1024usize).saturating_sub(buf.len());
    buf.extend_from_slice(&data[..data.len().min(room)]);
}

/// Folders where macOS installs mysqldump/pg_dump/psql/docker. An app opened from the
/// Finder gets launchd's minimal PATH (/usr/bin:/bin:/usr/sbin:/sbin), not the shell's:
/// without these, dump and restore of local connections would not find the tools.
fn extra_tool_dirs(home: Option<&std::path::Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/local/mysql/bin", "/Applications/Postgres.app/Contents/Versions/latest/bin", "/Applications/Docker.app/Contents/Resources/bin"]
        .iter()
        .map(PathBuf::from)
        .collect();
    // Homebrew's mysql-client / libpq / postgresql@N are keg-only: their bin is not linked.
    for opt in ["/opt/homebrew/opt", "/usr/local/opt"] {
        if let Ok(entries) = std::fs::read_dir(opt) {
            let mut kegs: Vec<PathBuf> = entries
                .flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.starts_with("mysql-client") || n.starts_with("libpq") || n.starts_with("postgresql") || n.starts_with("mariadb")
                })
                .map(|e| e.path().join("bin"))
                .collect();
            kegs.sort();
            kegs.reverse(); // newest versioned keg first (postgresql@17 before @16)
            dirs.extend(kegs);
        }
    }
    if let Some(h) = home {
        dirs.push(h.join(".orbstack/bin"));
    }
    dirs
}

/// `current` PATH followed by the extra folders that exist and are not already in it.
fn tool_path(current: Option<std::ffi::OsString>, extra: Vec<PathBuf>, exists: impl Fn(&std::path::Path) -> bool) -> std::ffi::OsString {
    let mut parts: Vec<PathBuf> = current.as_deref().map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    if parts.is_empty() {
        parts = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].iter().map(PathBuf::from).collect();
    }
    for d in extra {
        if !parts.contains(&d) && exists(&d) {
            parts.push(d);
        }
    }
    std::env::join_paths(parts).unwrap_or_default()
}

/// Same contract as `SshSession::exec_stream`, for connections without SSH:
/// runs `sh -c command` on this machine.
pub async fn local_exec_stream<R, F>(
    command: &str,
    mut stdin: R,
    mut sink: F,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<StreamExit>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    F: FnMut(&[u8]) -> Result<()>,
{
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let path = tool_path(std::env::var_os("PATH"), extra_tool_dirs(home.as_deref()), |d| d.is_dir());
    let mut child = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("PATH", path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("avvio comando locale")?;
    let mut cin = child.stdin.take().unwrap();
    let writer = tokio::spawn(async move {
        let r = tokio::io::copy(&mut stdin, &mut cin).await;
        let _ = cin.shutdown().await;
        r
    });
    let mut cerr = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        while let Ok(n) = cerr.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            push_capped(&mut buf, &chunk[..n]);
        }
        buf
    });
    let mut out = child.stdout.take().unwrap();
    let mut chunk = vec![0u8; 64 * 1024];
    let result: Result<()> = async {
        loop {
            let n = tokio::select! {
                n = out.read(&mut chunk) => n?,
                _ = cancel.cancelled() => bail!("operazione annullata"),
            };
            if n == 0 {
                break;
            }
            sink(&chunk[..n])?;
        }
        Ok(())
    }
    .await;
    writer.abort();
    if let Err(e) = result {
        let _ = child.kill().await;
        err_task.abort();
        return Err(e);
    }
    let status = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    Ok(StreamExit {
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code: status.code().map(|c| c as u32),
    })
}

/// One slot per target, so a slow/unreachable host only blocks callers of that host.
type Slot = Arc<Mutex<Option<Arc<SshSession>>>>;

/// Explains a network error towards a host (NetBird, see `Monitor::netbird_diagnose`).
pub type Diagnose = Arc<dyn Fn(String) -> futures::future::BoxFuture<'static, Option<String>> + Send + Sync>;

pub struct SshPool {
    sessions: StdMutex<HashMap<String, Slot>>,
    /// Last `get` of each pool key (see `evict_idle`).
    last_used: StdMutex<HashMap<String, Instant>>,
    known_hosts: PathBuf,
    policy: HostKeyPolicy,
    /// Host keys seen but not yet trusted, keyed by "host:port".
    pending: StdMutex<HashMap<String, PublicKey>>,
    /// Appended to network errors when set (at most 3 seconds).
    diagnose: std::sync::OnceLock<Diagnose>,
}

fn default_known_hosts() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".ssh")
        .join("known_hosts")
}

impl SshPool {
    pub fn new(known_hosts: Option<PathBuf>, policy: HostKeyPolicy) -> Arc<Self> {
        Arc::new(Self {
            sessions: StdMutex::new(HashMap::new()),
            last_used: StdMutex::new(HashMap::new()),
            known_hosts: known_hosts.unwrap_or_else(default_known_hosts),
            policy,
            pending: StdMutex::new(HashMap::new()),
            diagnose: Default::default(),
        })
    }

    pub fn set_diagnose(&self, d: Diagnose) {
        let _ = self.diagnose.set(d);
    }

    /// Returns a live session for the target, reconnecting if the cached one is closed.
    pub async fn get(&self, target: &SshTarget) -> Result<Arc<SshSession>> {
        let key = target.pool_key();
        self.last_used.lock().unwrap().insert(key.clone(), Instant::now());
        let slot = self.sessions.lock().unwrap().entry(key).or_default().clone();
        let mut guard = slot.lock().await;
        if let Some(s) = guard.as_ref().filter(|s| !s.is_closed()) {
            return Ok(s.clone());
        }
        let s = match self.connect(target).await {
            Ok(s) => Arc::new(s),
            Err(e) => return Err(self.explain(e, &target.config.host).await),
        };
        *guard = Some(s.clone());
        Ok(s)
    }

    /// A network error (not a host key or credentials one) with what NetBird knows about the host.
    async fn explain(&self, e: anyhow::Error, host: &str) -> anyhow::Error {
        let Some(d) = self.diagnose.get() else { return e };
        if e.downcast_ref::<crate::error::AppError>().is_some() {
            return e;
        }
        let msg = format!("{e:#}");
        if crate::sinlog::health::classify(&msg) != crate::sinlog::health::ErrorKind::Network {
            return e;
        }
        match tokio::time::timeout(Duration::from_secs(3), d(host.to_string())).await {
            Ok(Some(hint)) => anyhow!("{msg}. {hint}"),
            _ => e,
        }
    }

    /// Records the pending host key of host:port into known_hosts.
    pub fn trust_pending(&self, host: &str, port: u16) -> Result<()> {
        let key = self
            .pending
            .lock()
            .unwrap()
            .remove(&format!("{host}:{port}"))
            .ok_or_else(|| anyhow!("nessuna host key in attesa per {host}:{port}"))?;
        known_hosts::learn_known_hosts_path(host, port, &key, &self.known_hosts)?;
        Ok(())
    }

    /// Forgets the sessions nobody asked for in `idle` and nobody holds but the pool (closed
    /// ones too). Dropping the handle does not cut what is still open on it: russh keeps the
    /// connection while a channel lives (a terminal, a tunnel's connection) and closes it after
    /// the last one. The next `get` connects again. Returns how many were forgotten.
    pub fn evict_idle(&self, idle: Duration) -> usize {
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap();
        let mut used = self.last_used.lock().unwrap();
        let before = sessions.len();
        sessions.retain(|key, slot| {
            if used.get(key).is_some_and(|t| now.duration_since(*t) < idle) {
                return true;
            }
            // Locked: a `get` is connecting.
            let Ok(mut guard) = slot.try_lock() else { return true };
            if guard.as_ref().is_some_and(|s| !s.is_closed() && Arc::strong_count(s) > 1) {
                return true;
            }
            *guard = None;
            used.remove(key);
            false
        });
        before - sessions.len()
    }

    pub async fn close_all(&self) {
        let slots: Vec<Slot> = self.sessions.lock().unwrap().drain().map(|(_, s)| s).collect();
        self.last_used.lock().unwrap().clear();
        for slot in slots {
            if let Some(s) = slot.lock().await.take() {
                s.disconnect().await;
            }
        }
    }

    async fn connect(&self, target: &SshTarget) -> Result<SshSession> {
        let cfg = &target.config;
        let config = Arc::new(client::Config {
            keepalive_interval: Some(Duration::from_secs(20)),
            keepalive_max: 3,
            inactivity_timeout: None,
            nodelay: true,
            ..Default::default()
        });
        let outcome = Arc::new(StdMutex::new(None));
        let forwards: Forwards = Default::default();
        let handler = ClientHandler {
            host: cfg.host.clone(),
            port: cfg.port,
            known_hosts: self.known_hosts.clone(),
            policy: self.policy,
            outcome: outcome.clone(),
            forwards: forwards.clone(),
            forward_agent: target.forward_agent,
        };
        let addr = (cfg.host.as_str(), cfg.port);
        let connected = tokio::time::timeout(Duration::from_secs(15), client::connect(config, addr, handler))
            .await
            .map_err(|_| anyhow!("timeout connettendo a {}:{} via SSH", cfg.host, cfg.port))?;

        let mut handle = match connected {
            Ok(h) => h,
            Err(e) => {
                let taken = outcome.lock().unwrap().take();
                return Err(match taken {
                    Some(HostKeyOutcome::Unknown(key)) => {
                        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
                        self.pending
                            .lock()
                            .unwrap()
                            .insert(format!("{}:{}", cfg.host, cfg.port), key);
                        AppError::HostKeyUnknown {
                            host: cfg.host.clone(),
                            port: cfg.port,
                            message: format!(
                                "L'host {}:{} non è in known_hosts. Fingerprint {fingerprint}",
                                cfg.host, cfg.port
                            ),
                            fingerprint,
                        }
                        .into()
                    }
                    Some(HostKeyOutcome::Changed(line)) => AppError::HostKeyChanged {
                        host: cfg.host.clone(),
                        port: cfg.port,
                        line,
                        message: format!(
                            "ATTENZIONE: la host key di {}:{} non corrisponde a known_hosts (riga {line}). Possibile attacco MITM o server reinstallato.",
                            cfg.host, cfg.port
                        ),
                    }
                    .into(),
                    Some(HostKeyOutcome::Error(m)) => anyhow!("verifica host key: {m}"),
                    _ => anyhow::Error::new(e)
                        .context(format!("connessione SSH a {}:{}", cfg.host, cfg.port)),
                });
            }
        };

        authenticate(&mut handle, target)
            .await
            .with_context(|| format!("autenticazione SSH come {}@{}", cfg.user, cfg.host))?;
        Ok(SshSession { handle, forwards, forward_agent: target.forward_agent })
    }
}

async fn authenticate(handle: &mut Handle<ClientHandler>, target: &SshTarget) -> Result<()> {
    let user = target.config.user.clone();
    match &target.config.auth {
        SshAuth::Agent => {
            let mut agent = AgentClient::connect_env()
                .await
                .context("ssh-agent non raggiungibile (SSH_AUTH_SOCK)")?;
            let identities = agent.request_identities().await?;
            if identities.is_empty() {
                bail!("ssh-agent non contiene chiavi (usa ssh-add)");
            }
            let rsa_hash = handle.best_supported_rsa_hash().await?.flatten();
            for id in identities {
                let key = id.public_key().into_owned();
                let hash = if key.algorithm().is_rsa() { rsa_hash } else { None };
                match handle
                    .authenticate_publickey_with(user.clone(), key, hash, &mut agent)
                    .await
                {
                    Ok(r) if r.success() => return Ok(()),
                    Ok(_) => continue,
                    Err(e) => log::warn!("agent signing failed: {e}"),
                }
            }
            bail!("nessuna chiave dell'agent è stata accettata dal server")
        }
        SshAuth::Key { path } => {
            let path = expand_tilde(path);
            let key = load_secret_key(&path, target.secret.as_deref().filter(|s| !s.is_empty()))
                .with_context(|| format!("lettura chiave {}", path.display()))?;
            let hash = if key.algorithm().is_rsa() {
                handle.best_supported_rsa_hash().await?.flatten()
            } else {
                None
            };
            let r = handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await?;
            if !r.success() {
                bail!("chiave rifiutata dal server");
            }
            Ok(())
        }
        SshAuth::Password => {
            let pw = target.secret.clone().unwrap_or_default();
            let r = handle.authenticate_password(user, pw).await?;
            if !r.success() {
                bail!("password SSH rifiutata");
            }
            Ok(())
        }
    }
}

pub fn expand_tilde(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        dirs::home_dir().unwrap_or_default().join(rest)
    } else {
        PathBuf::from(p)
    }
}

/// Local TCP listener on 127.0.0.1 forwarding every connection to remote host:port
/// through SSH. Aborted on drop.
pub struct Tunnel {
    pub local_port: u16,
    task: JoinHandle<()>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Tunnel {
    /// Closes the listener and its connections, and waits until the port is free again.
    pub async fn shutdown(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

/// Traffic of a tunnel (the «Tunnel» tool of a server shows it).
#[derive(Default)]
pub struct TunnelStats {
    /// Connections open now.
    pub active: std::sync::atomic::AtomicU32,
    /// Connections since the tunnel was opened.
    pub total: std::sync::atomic::AtomicU64,
    /// Bytes sent to the device / received from it (counted when a connection ends).
    pub sent: std::sync::atomic::AtomicU64,
    pub received: std::sync::atomic::AtomicU64,
    /// Unix time of the last connection.
    pub last_used: std::sync::atomic::AtomicI64,
    /// Last connection that failed (device off, refused…).
    pub last_error: StdMutex<Option<String>>,
}

impl Tunnel {
    /// On a random local port (the drivers, the API tool…).
    pub async fn open(pool: Arc<SshPool>, target: SshTarget, remote_host: String, remote_port: u16) -> Result<Tunnel> {
        Self::open_on(pool, target, remote_host, remote_port, 0, None, false).await
    }

    /// On `bind_port` of 127.0.0.1 (0 = random). The listener outlives the SSH session: each
    /// connection asks the pool, which reconnects if the session dropped. `web`: a fixed port a
    /// browser reaches (HTTP tunnels, Node-RED): the first request must name this computer in
    /// `Host` (`http_guard`, against DNS rebinding).
    pub async fn open_on(pool: Arc<SshPool>, target: SshTarget, remote_host: String, remote_port: u16, bind_port: u16, stats: Option<Arc<TunnelStats>>, web: bool) -> Result<Tunnel> {
        use std::sync::atomic::Ordering;
        // Bound first: a busy port is said before trying the server.
        let listener = TcpListener::bind(("127.0.0.1", bind_port)).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                anyhow!("la porta {bind_port} di questo computer è già in uso")
            } else {
                anyhow!("non riesco ad aprire la porta {bind_port}: {e}")
            }
        })?;
        // Fail fast if SSH does not work, and verify the remote end is reachable.
        let session = pool.get(&target).await?;
        let probe = session
            .handle
            .channel_open_direct_tcpip(remote_host.clone(), remote_port as u32, "127.0.0.1", 0)
            .await
            .with_context(|| format!("il server SSH non riesce a raggiungere {remote_host}:{remote_port}"))?;
        drop(probe);

        let local_port = listener.local_addr()?.port();
        let task = tokio::spawn(async move {
            // The connections belong to the listener's task: closing the tunnel ends them too.
            let mut conns = tokio::task::JoinSet::new();
            loop {
                while conns.try_join_next().is_some() {}
                let (mut socket, peer) = match listener.accept().await {
                    Ok(x) => x,
                    Err(e) => {
                        log::error!("tunnel accept: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let (pool, target, rh, stats) = (pool.clone(), target.clone(), remote_host.clone(), stats.clone());
                conns.spawn(async move {
                    if let Some(s) = &stats {
                        s.active.fetch_add(1, Ordering::Relaxed);
                        s.total.fetch_add(1, Ordering::Relaxed);
                        s.last_used.store(chrono::Utc::now().timestamp(), Ordering::Relaxed);
                    }
                    let result: Result<(u64, u64)> = async {
                        let session = pool.get(&target).await?;
                        let ch = session
                            .handle
                            .channel_open_direct_tcpip(rh.clone(), remote_port as u32, peer.ip().to_string(), peer.port() as u32)
                            .await
                            .with_context(|| format!("il server SSH non riesce a raggiungere {rh}:{remote_port}"))?;
                        let mut stream = ch.into_stream();
                        if web && !http_guard::check(&mut socket, &mut stream).await? {
                            return Ok((0, 0));
                        }
                        Ok(tokio::io::copy_bidirectional(&mut socket, &mut stream).await?)
                    }
                    .await;
                    if let Some(s) = &stats {
                        s.active.fetch_sub(1, Ordering::Relaxed);
                        match &result {
                            Ok((up, down)) => {
                                s.sent.fetch_add(*up, Ordering::Relaxed);
                                s.received.fetch_add(*down, Ordering::Relaxed);
                            }
                            Err(e) => *s.last_error.lock().unwrap() = Some(format!("{e:#}")),
                        }
                    }
                    if let Err(e) = result {
                        log::debug!("tunnel connection ended: {e:#}");
                    }
                });
            }
        });
        Ok(Tunnel { local_port, task })
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[tokio::test]
    async fn evict_idle_keeps_recent_and_busy_slots() {
        let pool = SshPool::new(Some(PathBuf::from("/nonexistent")), HostKeyPolicy::Ask);
        let old = Instant::now() - Duration::from_secs(700);
        let busy: Slot = Default::default();
        for (k, t) in [("old", old), ("recent", Instant::now()), ("busy", old)] {
            let slot = if k == "busy" { busy.clone() } else { Default::default() };
            pool.sessions.lock().unwrap().insert(k.into(), slot);
            pool.last_used.lock().unwrap().insert(k.into(), t);
        }
        let _connecting = busy.lock().await;
        assert_eq!(pool.evict_idle(Duration::from_secs(600)), 1);
        let mut keys: Vec<String> = pool.sessions.lock().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["busy", "recent"]);
        assert!(!pool.last_used.lock().unwrap().contains_key("old"));
    }

    #[test]
    fn local_tool_path() {
        let extra = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/bin"), PathBuf::from("/missing")];
        let p = tool_path(Some("/usr/bin:/bin".into()), extra.clone(), |d| d != std::path::Path::new("/missing"));
        assert_eq!(p, std::ffi::OsString::from("/usr/bin:/bin:/opt/homebrew/bin"));
        // Empty PATH (launchd edge cases): system folders first.
        let p = tool_path(None, extra, |_| true);
        assert!(p.to_string_lossy().starts_with("/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin"), "{p:?}");
        let dirs = extra_tool_dirs(Some(std::path::Path::new("/Users/x")));
        assert!(dirs.contains(&PathBuf::from("/Users/x/.orbstack/bin")) && dirs[0] == std::path::Path::new("/opt/homebrew/bin"));
    }
}
