//! App state: store, SSH pool and currently open connections.
use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use tokio::sync::RwLock;

use crate::drivers::{self, OpenConnection};
use crate::files::{self, FsHandle, SSH_PREFIX};
use crate::model::{ConnectionConfig, ResolvedSecrets, SecretsInput};
use crate::secrets;
use crate::ssh::SshPool;
use crate::store::Store;

pub struct AppState {
    pub store: Store,
    pub ssh: Arc<SshPool>,
    pub open: RwLock<HashMap<String, Arc<OpenConnection>>>,
    /// One opening at a time per resource (see `open_connection`).
    opening: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Database chosen from the «DB» menu of a Postgres resource, in place of the configured one,
    /// until the app quits (the resource is not changed: it may be shared with the team).
    db_override: std::sync::Mutex<HashMap<String, String>>,
    /// Open file systems by fs id (see `files`).
    pub files: RwLock<HashMap<String, Arc<FsHandle>>>,
    /// Interactive SSH terminals by id.
    pub terms: crate::term::Terms,
    /// Serial ports open in «Questo Mac → Seriale», by tab id.
    pub serial: crate::serial::Serials,
    pub jobs: crate::jobs::Jobs,
    /// Serializes team sync with saves of shared connections (pull + merge vs push + upsert).
    pub team_lock: tokio::sync::Mutex<()>,
    /// Background health checks (see `monitor`).
    pub monitor: crate::monitor::Monitor,
    /// Agents on the servers reading resources through Skipper (MCP).
    pub agents: crate::mcp::Agents,
    /// Sudo passwords typed for the service actions, in memory for 15 minutes (see `sinlog::units`).
    pub sudo: crate::sinlog::units::SudoCache,
    /// Tunnels to the devices of the customers' networks switched on (see `tunnels`).
    pub tunnels: crate::tunnels::Tunnels,
}

impl AppState {
    pub fn new(store: Store, ssh: Arc<SshPool>) -> Self {
        Self {
            store,
            ssh,
            open: RwLock::new(HashMap::new()),
            opening: Default::default(),
            db_override: Default::default(),
            files: RwLock::new(HashMap::new()),
            terms: Default::default(),
            serial: Default::default(),
            jobs: Default::default(),
            team_lock: Default::default(),
            monitor: Default::default(),
            agents: Default::default(),
            sudo: Default::default(),
            tunnels: Default::default(),
        }
    }

    /// Secrets for a connection: values typed in the form win over stored ones. The DB
    /// password belongs to the resource (`config.id`), the SSH secret to its server.
    pub async fn secrets_for(&self, config: &ConnectionConfig, input: &SecretsInput) -> Result<ResolvedSecrets> {
        async fn pick(id: &str, kind: &str, typed: &Option<String>) -> Result<Option<String>> {
            match typed {
                Some(v) => Ok(Some(v.clone()).filter(|v| !v.is_empty())),
                None if id.is_empty() => Ok(None),
                None => secrets::get(id, kind).await,
            }
        }
        let server = if config.server_id.is_empty() { &config.id } else { &config.server_id };
        Ok(ResolvedSecrets {
            db_password: pick(&config.id, secrets::DB_PASSWORD, &input.db_password).await?,
            ssh_secret: pick(server, secrets::SSH_SECRET, &input.ssh_secret).await?,
        })
    }

    /// Stored secrets of a saved resource or server.
    pub async fn resolve_secrets(&self, id: &str, input: &SecretsInput) -> Result<ResolvedSecrets> {
        let config = self.store.get(id).await?;
        self.secrets_for(&config, input).await
    }

    pub async fn open_connection(&self, id: &str) -> Result<Arc<OpenConnection>> {
        if let Some(c) = self.open.read().await.get(id) {
            return Ok(c.clone());
        }
        // Two callers opening the same resource together: the second waits and gets the first's
        // connection, instead of opening another one that replaces it (left open, never closed).
        let gate = self.opening.lock().unwrap().entry(id.to_string()).or_default().clone();
        let _gate = gate.lock().await;
        if let Some(c) = self.open.read().await.get(id) {
            return Ok(c.clone());
        }
        let mut config: ConnectionConfig = self.store.get(id).await?;
        if let Some(db) = self.db_override.lock().unwrap().get(id).cloned() {
            config.database = Some(db);
        }
        let secrets = self.secrets_for(&config, &SecretsInput::default()).await?;
        let conn = Arc::new(drivers::open(self.ssh.clone(), config, secrets).await?);
        if let drivers::DbHandle::NodeRed(h) = &conn.handle {
            crate::nodered::watch(self.store.clone(), id.to_string(), h);
        }
        self.open.write().await.insert(id.to_string(), conn.clone());
        Ok(conn)
    }

    /// «DB» menu of a Postgres resource: connects to another database of the same server. The new
    /// connection opens first (on error the current one stays), then replaces the old one.
    pub async fn switch_database(&self, id: &str, db: &str) -> Result<()> {
        let gate = self.opening.lock().unwrap().entry(id.to_string()).or_default().clone();
        let _gate = gate.lock().await;
        let mut config: ConnectionConfig = self.store.get(id).await?;
        anyhow::ensure!(config.kind == crate::model::DbKind::Postgres, "«{}» non è una connessione PostgreSQL", config.name);
        let configured = config.database.clone().unwrap_or_default() == db;
        config.database = Some(db.to_string());
        let secrets = self.secrets_for(&config, &SecretsInput::default()).await?;
        let conn = Arc::new(drivers::open(self.ssh.clone(), config, secrets).await?);
        {
            let mut over = self.db_override.lock().unwrap();
            if configured {
                over.remove(id);
            } else {
                over.insert(id.to_string(), db.to_string());
            }
        }
        if let Some(old) = self.open.write().await.insert(id.to_string(), conn) {
            old.close().await;
        }
        Ok(())
    }

    /// Closes a server's tools (terminals, files, tunnels) and every open resource on it.
    pub async fn close_server(&self, server_id: &str) {
        self.tunnels.stop_server(server_id).await;
        let ids: Vec<String> = self.store.list_raw().await.unwrap_or_default().into_iter().filter(|c| c.server_id == server_id).map(|c| c.id).collect();
        for id in ids {
            self.close_connection(&id).await;
        }
        self.close_connection(server_id).await;
    }

    pub async fn close_connection(&self, id: &str) {
        if let Some(c) = self.open.write().await.remove(id) {
            c.close().await;
        }
        {
            let mut files = self.files.write().await;
            files.remove(id);
            files.remove(&format!("{SSH_PREFIX}{id}"));
        }
        self.terms.close_conn(id).await;
    }

    /// Fills the secrets not typed in the form from the connection being duplicated (`copy_from`).
    pub async fn with_copied_secrets(&self, mut input: SecretsInput) -> Result<SecretsInput> {
        if let Some(src) = input.copy_from.take().filter(|s| !s.is_empty()) {
            // Only the DB password: the SSH secret belongs to the server, not to the resource.
            if input.db_password.is_none() {
                input.db_password = secrets::get(&src, secrets::DB_PASSWORD).await?;
            }
        }
        Ok(input)
    }

    /// SSH server of a connection (SFTP, or a database reached through SSH), secrets resolved.
    pub async fn ssh_target(&self, conn_id: &str) -> Result<(ConnectionConfig, crate::ssh::SshTarget)> {
        let config: ConnectionConfig = self.store.get(conn_id).await?;
        let Some(ssh) = config.ssh.clone() else {
            anyhow::bail!("«{}» non usa SSH: niente terminale", config.name);
        };
        let secrets = self.secrets_for(&config, &SecretsInput::default()).await?;
        Ok((config, crate::ssh::SshTarget { config: ssh, secret: secrets.ssh_secret, forward_agent: false }))
    }

    /// Like `ssh_target`, for the terminal and the Git panel: with the server's «Inoltra l'agente
    /// SSH» on, a connection of its own that forwards this Mac's ssh-agent. sshd keeps the agent
    /// socket for the whole connection, so the other features never share it.
    pub async fn ssh_target_agent(&self, conn_id: &str) -> Result<(ConnectionConfig, crate::ssh::SshTarget)> {
        let (config, mut target) = self.ssh_target(conn_id).await?;
        target.forward_agent = self.store.get_server(&config.server_id).await.is_ok_and(|s| s.forward_agent);
        Ok((config, target))
    }

    /// File system for an fs id (connection id, or `ssh:<connection id>`); a handle whose
    /// SSH session died is replaced.
    pub async fn open_fs(&self, fs_id: &str) -> Result<Arc<FsHandle>> {
        if let Some(h) = self.files.read().await.get(fs_id).filter(|h| !h.is_closed()) {
            return Ok(h.clone());
        }
        if crate::localenv::is_local(fs_id) {
            let h = Arc::new(FsHandle::Local(files::local::LocalFs::new()));
            self.files.write().await.insert(fs_id.to_string(), h.clone());
            return Ok(h);
        }
        let (id, via_ssh) = match fs_id.strip_prefix(SSH_PREFIX) {
            Some(id) => (id, true),
            None => (fs_id, false),
        };
        let config: ConnectionConfig = self.store.get(id).await?;
        if !via_ssh && !config.kind.is_files() {
            anyhow::bail!("«{}» è una connessione a un database, non a un server di file", config.name);
        }
        let secrets = self.secrets_for(&config, &SecretsInput::default()).await?;
        let h = Arc::new(files::open(self.ssh.clone(), &config, secrets, via_ssh).await?);
        self.files.write().await.insert(fs_id.to_string(), h.clone());
        Ok(h)
    }

    pub async fn get_open(&self, id: &str) -> Result<Arc<OpenConnection>> {
        self.open_connection(id).await
    }
}
