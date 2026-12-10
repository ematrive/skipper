use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DbKind {
    Mysql,
    Postgres,
    Sqlite,
    Redis,
    /// Microsoft SQL Server (tiberius, outside sqlx).
    Mssql,
    /// Oracle (official thin driver, outside sqlx). `database` is the service name.
    Oracle,
    /// File server over SFTP: the server is `ssh`, not a database.
    Sftp,
    /// S3 or compatible object storage (`s3` options).
    S3,
    /// MQTT broker (`mqtt` options): subscribe and publish, no database features.
    Mqtt,
    /// InfluxDB 2.x over its HTTP API (`influx` options, the token is the DB password): read only.
    Influx,
    /// Remote desktop over RDP (`host`/`port` as seen from the server, `username`, the DB password):
    /// opened in Windows App through the tunnel.
    Rdp,
    /// Remote desktop over VNC (the DB password is the VNC one): shown in Skipper (noVNC).
    Vnc,
    /// Node-RED (`host`/`port` as seen from the server; `username` and the DB password only with
    /// adminAuth; `nodered` options): the editor shown in Skipper, flows read and deployed over
    /// its Admin API.
    #[serde(rename = "nodered")]
    NodeRed,
}

impl DbKind {
    /// Drivers outside sqlx: only the core features (tree, grid, editor, export, search).
    pub fn is_native(self) -> bool {
        matches!(self, DbKind::Mssql | DbKind::Oracle)
    }

    /// File connections (SFTP, S3): no database features.
    pub fn is_files(self) -> bool {
        matches!(self, DbKind::Sftp | DbKind::S3)
    }

    /// Message brokers: their own workspace, no SQL and no dashboard checks.
    pub fn is_broker(self) -> bool {
        matches!(self, DbKind::Mqtt)
    }

    /// Time series databases (InfluxDB): their own workspace, read only, no SQL features.
    pub fn is_timeseries(self) -> bool {
        matches!(self, DbKind::Influx)
    }

    /// Remote desktops (RDP, VNC): a tunnel and a screen, no database features.
    pub fn is_desktop(self) -> bool {
        matches!(self, DbKind::Rdp | DbKind::Vnc)
    }

    /// Web applications (Node-RED): a tunnel, the page in Skipper and their own API.
    pub fn is_web(self) -> bool {
        matches!(self, DbKind::NodeRed)
    }

    pub fn label(self) -> &'static str {
        match self {
            DbKind::Mysql => "MySQL",
            DbKind::Postgres => "PostgreSQL",
            DbKind::Sqlite => "SQLite",
            DbKind::Redis => "Redis",
            DbKind::Mssql => "SQL Server",
            DbKind::Oracle => "Oracle",
            DbKind::Sftp => "SFTP",
            DbKind::S3 => "S3",
            DbKind::Mqtt => "MQTT",
            DbKind::Influx => "InfluxDB",
            DbKind::Rdp => "Desktop remoto (RDP)",
            DbKind::Vnc => "VNC",
            DbKind::NodeRed => "Node-RED",
        }
    }

    /// Guard for the features kept to MySQL / Postgres / SQLite (dump, users, ALTER, copy, diff…).
    pub fn require_classic(self, feature: &str) -> anyhow::Result<()> {
        if self.is_native() || self.is_files() || self.is_broker() || self.is_timeseries() || self.is_desktop() || self.is_web() {
            anyhow::bail!("{feature}: non disponibile per {}", self.label());
        }
        Ok(())
    }

    pub fn default_port(self) -> u16 {
        match self {
            DbKind::Mysql => 3306,
            DbKind::Postgres => 5432,
            DbKind::Redis => 6379,
            DbKind::Sqlite => 0,
            DbKind::Mssql => 1433,
            DbKind::Oracle => 1521,
            DbKind::Sftp => 22,
            DbKind::S3 => 0,
            DbKind::Mqtt => 1883,
            DbKind::Influx => 8086,
            DbKind::Rdp => 3389,
            DbKind::Vnc => 5900,
            DbKind::NodeRed => 1880,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SshAuth {
    /// Use the running ssh-agent (SSH_AUTH_SOCK).
    Agent,
    /// Private key file; the optional passphrase lives in the keychain.
    Key { path: String },
    /// Password; stored in the keychain.
    Password,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: SshAuth,
}

/// A saved connection. Secrets are NOT part of this struct: they live in the keychain.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    #[serde(default)]
    pub id: String,
    /// Server this resource lives on (see `ServerConfig`). As returned by the store the
    /// connection is already flattened: `ssh`, `group`, `color`, `production` and `share`
    /// come from the server. For a server's own pseudo-connection it equals `id`.
    #[serde(default)]
    pub server_id: String,
    /// Name of the server (filled when flattened, never stored): labels like «Acme prod / sinlog».
    #[serde(default)]
    pub server_name: String,
    pub name: String,
    pub kind: DbKind,
    /// Customer / group name used to organise the sidebar.
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub color: Option<String>,
    /// Production connections get a red frame and confirmations on destructive statements.
    #[serde(default)]
    pub production: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    /// DB host/port as seen from the SSH server (or from this machine without SSH).
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub redis_db: Option<i64>,
    #[serde(default)]
    pub ssh: Option<SshConfig>,
    /// MySQL / Postgres without SSH to a host that is not this computer: `Some(false)` checks the
    /// server's certificate (name and chain), `Some(true)` encrypts without checking it. None:
    /// a connection saved before 1.47 (or from an older colleague), not checked as then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_insecure: Option<bool>,
    #[serde(default)]
    pub notes: String,
    /// Laravel app directory on the server (for log files), optional.
    #[serde(default)]
    pub app_path: Option<String>,
    /// SFTP: folder the file browser starts in (empty = home; `~/` allowed).
    #[serde(default)]
    pub start_path: Option<String>,
    /// S3: endpoint, region, bucket (the access key is `username`, the secret the DB password).
    #[serde(default)]
    pub s3: Option<S3Options>,
    /// MQTT: protocol, client id, TLS, last will (user/password are `username` and the DB password).
    #[serde(default)]
    pub mqtt: Option<MqttOptions>,
    /// InfluxDB: organization and TLS (the API token is the DB password).
    #[serde(default)]
    pub influx: Option<InfluxOptions>,
    /// Node-RED: the port of this computer the editor is served on, and https.
    #[serde(default)]
    pub nodered: Option<NodeRedOptions>,
    /// Agents (MCP): whether they can use this resource and what is masked (`None` = defaults).
    #[serde(default)]
    pub agent: Option<AgentOptions>,
    /// «Sola lettura»: Skipper refuses every change (SQL, grid, imports, copies to it, Redis writes,
    /// agent proposals). For replicas, where a write breaks replication.
    #[serde(default)]
    pub read_only: bool,
    /// Shared with the team through the remote archive (see `team`); `None` = private.
    #[serde(default)]
    pub share: Option<ShareInfo>,
}

/// A server (an SSH host, or this machine when `ssh` is None) with its resources
/// (databases, Redis, S3), grouped by customer in the sidebar. File, Terminale and Host are
/// tools of the server; the SSH settings and secret are entered once here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Customer name used to organise the sidebar.
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub color: Option<String>,
    /// Production servers: red frame and confirmations, for every resource and tool.
    #[serde(default)]
    pub production: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub ssh: Option<SshConfig>,
    /// Default Laravel app directory (resources may override it).
    #[serde(default)]
    pub app_path: Option<String>,
    /// Other Laravel apps on the same server (the first one is `app_path`); resources point to one
    /// of them with their own `app_path`. Shared with the team.
    #[serde(default)]
    pub apps: Vec<LaravelAppDef>,
    /// Folder the «File» tool starts in (empty = app path, then home).
    #[serde(default)]
    pub start_path: Option<String>,
    /// Resource opened by a double click in the sidebar.
    #[serde(default)]
    pub default_resource: Option<String>,
    /// Agents on the server (OpenCode, Codex) may read its resources through Skipper (MCP).
    #[serde(default)]
    pub agents: bool,
    /// «Modalità brave»: passwordless sudo may be switched on for a limited time, for Claude Code
    /// on this Mac (which needs only `agents`). Never shared.
    #[serde(default)]
    pub brave: bool,
    /// The ssh-agent of this Mac is forwarded to the server for the terminal and the Git panel
    /// (git push/pull with the user's key). Never shared.
    #[serde(default)]
    pub forward_agent: bool,
    /// Unix user the agents run as (`sudo -n -u`), instead of the SSH user: its own home and permissions.
    #[serde(default)]
    pub agent_user: Option<String>,
    /// ntfy topics where the monitor alerts of this server are published (shared with the team).
    #[serde(default)]
    pub ntfy_topics: Vec<String>,
    /// NetBird peer of the server (name, DNS label or IP) when the SSH host doesn't identify it.
    #[serde(default)]
    pub netbird_peer: Option<String>,
    /// Ports of devices in the customer's network (RDP, Node-RED, web panels) reached through
    /// the server: «Tunnel» tool, switched on only when needed (shared with the team).
    #[serde(default)]
    pub tunnels: Vec<TunnelDef>,
    /// E-mail domains of the customer (e.g. `cliente.it`): a mail to helpdesk from one of them is
    /// about this server (shared with the team; learnt when an investigation starts from a request).
    #[serde(default)]
    pub mail_domains: Vec<String>,
    #[serde(default)]
    pub share: Option<ShareInfo>,
}

/// A Laravel app of a server besides its default one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaravelAppDef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
}

/// A path without spaces around and trailing slashes, to compare app folders.
pub fn norm_app_path(p: &str) -> String {
    let t = p.trim().trim_end_matches('/');
    if t.is_empty() && p.trim().starts_with('/') { "/".into() } else { t.to_string() }
}

/// Name of an app from its folder: the last part, skipping `current` (Deployer) and `public`.
pub fn app_name_from_path(p: &str) -> String {
    let n = norm_app_path(p);
    n.rsplit('/').find(|s| !s.is_empty() && *s != "current" && *s != "public").unwrap_or(&n).to_string()
}

/// What a tunnel leads to: a web page (opened in the browser or in Skipper) or anything else
/// (Remote Desktop, MQTT…: only the address to copy).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TunnelKind {
    #[default]
    Http,
    Https,
    Tcp,
}

/// A port of a device reachable from the server, forwarded to `local_port` of this computer
/// (127.0.0.1) through SSH, like a line of socat's tunnels.conf.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelDef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    #[serde(default)]
    pub kind: TunnelKind,
}

impl ConnectionConfig {
    /// «server / name» (or «workspace / name» for a connection without server), for lists across servers.
    pub fn label(&self) -> String {
        // A server's own pseudo-connection (same name) is labelled with its workspace.
        let prefix = if !self.server_name.is_empty() && self.server_name != self.name { &self.server_name } else { &self.group };
        if prefix.is_empty() || *prefix == self.name { self.name.clone() } else { format!("{prefix} / {}", self.name) }
    }
}

impl ServerConfig {
    /// The server as a connection (SFTP kind): used by the tools that only need the SSH
    /// server (terminal, files, host overview, logs, commands on several servers).
    pub fn as_connection(&self) -> ConnectionConfig {
        ConnectionConfig {
            id: self.id.clone(),
            server_id: self.id.clone(),
            server_name: self.name.clone(),
            name: self.name.clone(),
            kind: DbKind::Sftp,
            group: self.group.clone(),
            color: self.color.clone(),
            production: self.production,
            tags: self.tags.clone(),
            host: String::new(),
            port: 0,
            username: String::new(),
            database: None,
            sqlite_path: None,
            redis_db: None,
            tls_insecure: None,
            ssh: self.ssh.clone(),
            notes: self.notes.clone(),
            app_path: self.app_path.clone(),
            start_path: self.start_path.clone().filter(|p| !p.trim().is_empty()).or_else(|| self.app_path.clone()),
            s3: None,
            mqtt: None,
            influx: None,
            nodered: None,
            agent: None,
            read_only: false,
            share: self.share.clone(),
        }
    }

    /// The Laravel apps of the server: the default one, the others of the list, then the folders
    /// of resources not listed (older data); one per folder, the default first.
    pub fn laravel_apps(&self, resources: &[ConnectionConfig]) -> Vec<LaravelAppDef> {
        let mut out: Vec<LaravelAppDef> = vec![];
        let mut add = |name: Option<&str>, path: Option<&str>| {
            let Some(path) = path.map(norm_app_path).filter(|p| !p.is_empty()) else { return };
            if out.iter().any(|a| a.path == path) {
                return;
            }
            let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| app_name_from_path(&path));
            out.push(LaravelAppDef { name, path });
        };
        add(None, self.app_path.as_deref());
        for a in &self.apps {
            add(Some(&a.name), Some(&a.path));
        }
        for r in resources {
            add(None, r.app_path.as_deref());
        }
        out
    }

    /// The app folder asked for (a name or a path of one of the server's apps), or the default one.
    /// A path that isn't one of the apps is refused, so an agent can't point the tools elsewhere.
    pub fn resolve_app(&self, resources: &[ConnectionConfig], wanted: Option<&str>) -> anyhow::Result<Option<String>> {
        let apps = self.laravel_apps(resources);
        let Some(w) = wanted.map(str::trim).filter(|w| !w.is_empty()) else {
            return Ok(apps.first().map(|a| a.path.clone()));
        };
        let np = norm_app_path(w);
        if let Some(a) = apps.iter().find(|a| a.path == np).or_else(|| apps.iter().find(|a| a.name.eq_ignore_ascii_case(w))) {
            return Ok(Some(a.path.clone()));
        }
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        anyhow::bail!("«{w}» non è un'app Laravel di «{}» (app: {})", self.name, if names.is_empty() { "nessuna".to_string() } else { names.join(", ") })
    }

    /// A stored resource with the server's fields filled in (what drivers and UI use).
    pub fn flatten(&self, resource: &ConnectionConfig) -> ConnectionConfig {
        let mut c = resource.clone();
        c.server_id = self.id.clone();
        c.server_name = self.name.clone();
        c.group = self.group.clone();
        c.color = self.color.clone();
        c.production = self.production;
        c.ssh = self.ssh.clone();
        c.share = self.share.clone();
        if c.app_path.as_deref().is_none_or(|p| p.trim().is_empty()) {
            c.app_path = self.app_path.clone();
        }
        c
    }
}

/// A resource as stored: the server-level fields are cleared.
pub fn strip_server_fields(c: &ConnectionConfig) -> ConnectionConfig {
    let mut c = c.clone();
    c.server_name = String::new();
    c.group = String::new();
    c.color = None;
    c.production = false;
    c.ssh = None;
    c.share = None;
    c
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct S3Options {
    /// Empty = AWS (from the region); otherwise e.g. `https://minio.example.com:9000`.
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub region: String,
    /// Empty = list the buckets of the account.
    #[serde(default)]
    pub bucket: Option<String>,
    /// `https://host/bucket/key` instead of `https://bucket.host/key` (MinIO and most compatibles).
    #[serde(default)]
    pub path_style: bool,
}

/// What an agent may see of a resource.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentOptions {
    /// Offered to the agents (default yes).
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Masks the columns / JSON keys whose name looks personal (email, phone, tax code, IBAN…).
    #[serde(default = "yes")]
    pub mask_auto: bool,
    /// More columns to mask: `column` or `table.column`.
    #[serde(default)]
    pub mask_columns: Vec<String>,
}

impl Default for AgentOptions {
    fn default() -> Self {
        AgentOptions { enabled: true, mask_auto: true, mask_columns: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InfluxOptions {
    /// Organization name; empty = the only one the token can see.
    #[serde(default)]
    pub org: String,
    #[serde(default)]
    pub https: bool,
    /// Accept any certificate (self-signed servers).
    #[serde(default)]
    pub tls_insecure: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NodeRedOptions {
    /// Port of this computer (127.0.0.1) the editor is served on, fixed so that the page keeps
    /// its origin (the editor's login and settings live in the page's storage). 0 = any free one.
    #[serde(default)]
    pub local_port: u16,
    /// Node-RED serves https (`https` in settings.js): through the tunnel the certificate is not
    /// checked (the SSH channel protects it), without SSH it is.
    #[serde(default)]
    pub https: bool,
    /// `httpAdminRoot` when it is not `/` (e.g. `/admin`).
    #[serde(default)]
    pub path: String,
    /// The service running Node-RED on the server (log, restart); None = found when the view opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<NodeRedService>,
    /// «Node-RED di prova»: the agents' writes and injects go without approval (never on a
    /// production server or resource; module installs always ask).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sandbox: bool,
}

/// A systemd unit or a Docker container.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NodeRedService {
    /// `systemd` | `docker`.
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MqttOptions {
    /// 3 = MQTT 3.1.1, 5 = MQTT 5.
    #[serde(default = "mqtt_v5")]
    pub version: u8,
    /// Empty = `skipper-<random>` at every connection.
    #[serde(default)]
    pub client_id: String,
    #[serde(default = "mqtt_keepalive")]
    pub keepalive: u16,
    #[serde(default = "yes")]
    pub clean_session: bool,
    #[serde(default)]
    pub tls: bool,
    /// Accept any certificate (self-signed brokers).
    #[serde(default)]
    pub tls_insecure: bool,
    /// PEM; empty = the system's trusted authorities.
    #[serde(default)]
    pub ca_pem: String,
    /// Client certificate authentication (PEM), both or neither.
    #[serde(default)]
    pub client_cert_pem: String,
    #[serde(default)]
    pub client_key_pem: String,
    #[serde(default)]
    pub last_will: Option<MqttWill>,
}

fn mqtt_v5() -> u8 {
    5
}
fn mqtt_keepalive() -> u16 {
    60
}
fn yes() -> bool {
    true
}

impl Default for MqttOptions {
    fn default() -> Self {
        Self { version: 5, client_id: String::new(), keepalive: 60, clean_session: true, tls: false, tls_insecure: false, ca_pem: String::new(), client_cert_pem: String::new(), client_key_pem: String::new(), last_will: None }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MqttWill {
    pub topic: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub qos: u8,
    #[serde(default)]
    pub retain: bool,
}

/// Sync state of a shared connection. Filled by the backend: the form only
/// decides whether it is `Some` (shared) or `None` (private).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShareInfo {
    /// sha256 of the remote file this local copy matches.
    #[serde(default)]
    pub remote_rev: Option<String>,
    #[serde(default)]
    pub updated_by: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Where the team archive lives and who this user is. Stored in the local `settings` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSettings {
    pub ssh: SshConfig,
    /// Archive directory on the server (`~/` is the remote home).
    pub dir: String,
    /// Shown to colleagues as «modificata da».
    pub display_name: String,
}

/// Secrets sent by the form. `None` = leave as stored, `Some("")` = remove.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretsInput {
    #[serde(default)]
    pub db_password: Option<String>,
    /// SSH key passphrase or SSH password, depending on `SshAuth`.
    #[serde(default)]
    pub ssh_secret: Option<String>,
    /// «Duplica»: secrets not typed are taken from this connection's stored ones.
    #[serde(default)]
    pub copy_from: Option<String>,
}

/// Secrets resolved for an actual connection attempt.
#[derive(Debug, Clone, Default)]
pub struct ResolvedSecrets {
    pub db_password: Option<String>,
    pub ssh_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub server_version: String,
    pub latency_ms: u128,
    pub via_ssh: bool,
}
