//! Local app database (connections metadata, no secrets).
use std::path::Path;

use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::Row;

use crate::model::{ConnectionConfig, ServerConfig, strip_server_fields};
use crate::redact::redact_secrets;

#[derive(Clone)]
pub struct Store {
    pub(crate) pool: SqlitePool,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context("creazione cartella dati")?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(opts)
            .await
            .context("apertura DB locale")?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS connections (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .execute(&pool)
        .await?;
        for ddl in [
            // Servers (SSH host or this machine); `connections` holds their resources.
            "CREATE TABLE IF NOT EXISTS servers (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "CREATE TABLE IF NOT EXISTS query_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conn_id TEXT NOT NULL,
                sql TEXT NOT NULL,
                schema_name TEXT,
                ran_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                elapsed_ms INTEGER NOT NULL DEFAULT 0,
                rows INTEGER NOT NULL DEFAULT 0,
                error TEXT
            )",
            "CREATE INDEX IF NOT EXISTS query_history_conn ON query_history (conn_id, id)",
            "CREATE TABLE IF NOT EXISTS saved_queries (
                id TEXT PRIMARY KEY,
                conn_id TEXT,
                name TEXT NOT NULL,
                sql TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS copy_profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            // Previous versions of remote files overwritten from the editor (local only).
            "CREATE TABLE IF NOT EXISTS file_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                fs_id TEXT NOT NULL,
                path TEXT NOT NULL,
                saved_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                size INTEGER NOT NULL,
                content TEXT NOT NULL
            )",
            "CREATE INDEX IF NOT EXISTS file_history_path ON file_history (fs_id, path, id)",
            // Terminal quick commands; conn_id NULL = every connection.
            // Runbooks: saved sequences of shell steps with expected outcomes (`data` is JSON).
            "CREATE TABLE IF NOT EXISTS runbooks (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            // Pagine web: sites shown inside Skipper (`data` is JSON: name, url, server…).
            "CREATE TABLE IF NOT EXISTS web_pages (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            // Password: logins kept in Skipper (`data` is JSON: name, url, user…; the password
            // and the notes are in the vault, see passwords.rs).
            "CREATE TABLE IF NOT EXISTS logins (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "CREATE TABLE IF NOT EXISTS quick_commands (
                id TEXT PRIMARY KEY,
                conn_id TEXT,
                name TEXT NOT NULL,
                command TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            // MQTT: saved subscriptions (`topic`), payload templates (`template`, conn_id NULL =
            // every broker) and the last published messages (`sent`). `data` is JSON.
            "CREATE TABLE IF NOT EXISTS mqtt_items (
                id TEXT PRIMARY KEY,
                conn_id TEXT,
                kind TEXT NOT NULL,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "CREATE INDEX IF NOT EXISTS mqtt_items_conn ON mqtt_items (conn_id, kind)",
            // Testi (Questo Mac): open tabs with their unsaved text, back after a restart.
            "CREATE TABLE IF NOT EXISTS text_buffers (
                id TEXT PRIMARY KEY,
                ord INTEGER NOT NULL DEFAULT 0,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            // Note: notes, to-dos and meetings (notes.rs); the whole note in `data`.
            "CREATE TABLE IF NOT EXISTS notes (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                data TEXT NOT NULL,
                remind_at TEXT,
                reminded INTEGER NOT NULL DEFAULT 0,
                done INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            "CREATE INDEX IF NOT EXISTS notes_remind ON notes (reminded, remind_at)",
            // Versions of Note and Testi, and their trash (versions.rs): the whole text each.
            "CREATE TABLE IF NOT EXISTS versions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                item_id TEXT NOT NULL,
                ts INTEGER NOT NULL,
                reason TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                size INTEGER NOT NULL,
                meta TEXT
            )",
            "CREATE INDEX IF NOT EXISTS versions_item ON versions (kind, item_id, ts)",
            // Background health checks (monitor), one row per connection per round; 30 days kept.
            "CREATE TABLE IF NOT EXISTS health_samples (
                conn_id TEXT NOT NULL,
                ts INTEGER NOT NULL,
                level TEXT NOT NULL,
                latency_ms INTEGER,
                disk_pct REAL,
                load_per_cpu REAL,
                mem_avail_pct REAL,
                redis_mem_pct REAL,
                jobs_pending INTEGER,
                failed_24h INTEGER
            )",
            "CREATE INDEX IF NOT EXISTS health_samples_conn ON health_samples (conn_id, ts)",
            // Changes made on production connections from this computer (local only, 180 days).
            "CREATE TABLE IF NOT EXISTS prod_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                conn_id TEXT NOT NULL,
                conn_name TEXT NOT NULL,
                action TEXT NOT NULL,
                detail TEXT NOT NULL,
                error TEXT
            )",
            "CREATE INDEX IF NOT EXISTS prod_log_at ON prod_log (at)",
            // Calls to the user's MCP servers made from Skipper (boxes, Strumenti, actions, chats): 90 days.
            "CREATE TABLE IF NOT EXISTS mcp_calls (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                server_id TEXT NOT NULL,
                server_name TEXT NOT NULL,
                tool TEXT NOT NULL,
                origin TEXT NOT NULL,
                args TEXT NOT NULL,
                ok INTEGER NOT NULL,
                error TEXT,
                ms INTEGER,
                preview TEXT
            )",
            "CREATE INDEX IF NOT EXISTS mcp_calls_at ON mcp_calls (at)",
            "CREATE INDEX IF NOT EXISTS mcp_calls_server ON mcp_calls (server_id, id)",
            // Rows as they were before a change on production, to undo it (30 days: customer data).
            "CREATE TABLE IF NOT EXISTS prod_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                log_id INTEGER NOT NULL,
                conn_id TEXT NOT NULL,
                created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                data TEXT NOT NULL,
                restored_at TEXT
            )",
            "CREATE INDEX IF NOT EXISTS prod_snapshots_log ON prod_snapshots (log_id)",
            // Agents' investigations (customer reports): on this Mac, and in the team archive when the
            // server is shared (without the original text: see `team::investigations`).
            "CREATE TABLE IF NOT EXISTS investigations (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            )",
            "CREATE TABLE IF NOT EXISTS investigation_images (
                inv_id TEXT NOT NULL,
                n INTEGER NOT NULL,
                name TEXT NOT NULL,
                mime TEXT NOT NULL,
                data BLOB NOT NULL,
                PRIMARY KEY (inv_id, n)
            )",
            // API (tool of the server): folders, requests and environments; `data` is JSON
            // (with `parentId` and `sort`). Local only.
            "CREATE TABLE IF NOT EXISTS api_items (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "CREATE INDEX IF NOT EXISTS api_items_server ON api_items (server_id)",
            // Last responses of each saved request (see `api::HISTORY_KEEP`).
            "CREATE TABLE IF NOT EXISTS api_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                request_id TEXT NOT NULL,
                server_id TEXT NOT NULL,
                data TEXT NOT NULL
            )",
            "CREATE INDEX IF NOT EXISTS api_history_request ON api_history (request_id, id)",
            // Procedure: runs (params, steps and report with the secrets masked; 365 days) and
            // drafts not published to the repository yet (`text` is the TOML; see `procedures`).
            "CREATE TABLE IF NOT EXISTS procedure_runs (
                id TEXT PRIMARY KEY,
                procedure_id TEXT NOT NULL,
                procedure_version TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                repo_sha TEXT,
                dirty INTEGER NOT NULL DEFAULT 0,
                server_id TEXT NOT NULL,
                server_name TEXT NOT NULL,
                production INTEGER NOT NULL DEFAULT 0,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                status TEXT NOT NULL,
                data TEXT NOT NULL
            )",
            "CREATE INDEX IF NOT EXISTS procedure_runs_at ON procedure_runs (started_at)",
            // A run still «running» at startup was cut off by the app closing.
            "UPDATE procedure_runs SET status = 'interrupted' WHERE status IN ('running', 'waiting')",
            // Connections of this Mac's apps (see `netwatch`): one row per app, direction and far
            // end, for the history, the «new» ones and the alerts; 30 days.
            "CREATE TABLE IF NOT EXISTS netconn (
                app TEXT NOT NULL,
                dir TEXT NOT NULL,
                proto TEXT NOT NULL,
                remote TEXT NOT NULL,
                port INTEGER NOT NULL,
                host TEXT,
                first_seen INTEGER NOT NULL,
                last_seen INTEGER NOT NULL,
                samples INTEGER NOT NULL DEFAULT 1,
                bytes_in INTEGER NOT NULL DEFAULT 0,
                bytes_out INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (app, dir, proto, remote, port)
            )",
            "CREATE INDEX IF NOT EXISTS netconn_seen ON netconn (last_seen)",
            // «Qualità della rete» (see `netquality`): one row per minute of pings to the router
            // and to the Internet (count, lost, median ms); the last 24 hours.
            "CREATE TABLE IF NOT EXISTS netquality (
                minute INTEGER PRIMARY KEY,
                r_n INTEGER NOT NULL,
                r_lost INTEGER NOT NULL,
                r_ms REAL,
                i_n INTEGER NOT NULL,
                i_lost INTEGER NOT NULL,
                i_ms REAL
            )",
            "CREATE TABLE IF NOT EXISTS procedure_drafts (
                id TEXT PRIMARY KEY,
                text TEXT NOT NULL,
                source_runbook TEXT,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            )",
            // Notizie (news/): the categories with their feeds in `data`, the news read from the
            // feeds (one row per category and address, dates RFC 3339 UTC), the digests of Claude.
            "CREATE TABLE IF NOT EXISTS news_categories (id TEXT PRIMARY KEY, ord INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS news_items (
                category_id TEXT NOT NULL,
                url_key TEXT NOT NULL,
                url TEXT NOT NULL,
                title TEXT NOT NULL,
                title_key TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                source TEXT NOT NULL,
                feed_id TEXT NOT NULL,
                published TEXT NOT NULL,
                first_seen TEXT NOT NULL,
                read INTEGER NOT NULL DEFAULT 0,
                saved INTEGER NOT NULL DEFAULT 0,
                also TEXT NOT NULL DEFAULT '[]',
                PRIMARY KEY (category_id, url_key)
            )",
            "CREATE INDEX IF NOT EXISTS news_items_published ON news_items (category_id, published)",
            "CREATE INDEX IF NOT EXISTS news_items_title ON news_items (category_id, title_key)",
            "CREATE INDEX IF NOT EXISTS news_items_key ON news_items (url_key)",
            "CREATE TABLE IF NOT EXISTS news_digests (
                id TEXT PRIMARY KEY,
                category_id TEXT NOT NULL,
                hours INTEGER NOT NULL,
                items INTEGER NOT NULL,
                text TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS news_articles (url_key TEXT PRIMARY KEY, text TEXT NOT NULL, removed INTEGER NOT NULL, cleaned_at TEXT NOT NULL)",
        ] {
            sqlx::query(ddl).execute(&pool).await?;
        }
        // Columns added after the tables: an error means the column is already there.
        for ddl in [
            "ALTER TABLE news_items ADD COLUMN relevance INTEGER",
            "ALTER TABLE news_items ADD COLUMN relevance_at TEXT",
            "ALTER TABLE news_digests ADD COLUMN auto INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE news_articles ADD COLUMN source_hash TEXT NOT NULL DEFAULT ''",
        ] {
            if let Err(e) = sqlx::query(ddl).execute(&pool).await {
                if !e.to_string().contains("duplicate column") {
                    return Err(e.into());
                }
            }
        }
        let store = Self { pool };
        store.scrub_history().await?;
        Ok(store)
    }

    /// Resources as stored (server fields empty), in no particular order.
    pub async fn list_raw(&self) -> Result<Vec<ConnectionConfig>> {
        let rows = sqlx::query("SELECT data FROM connections").fetch_all(&self.pool).await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let data: String = r.try_get("data")?;
            // A connection saved by a newer version (e.g. an unknown DB type) must not hide all the others.
            match serde_json::from_str(&data) {
                Ok(c) => out.push(c),
                Err(e) => log::warn!("connessione salvata ignorata: {e}"),
            }
        }
        Ok(out)
    }

    pub async fn list_servers(&self) -> Result<Vec<ServerConfig>> {
        let rows = sqlx::query("SELECT data FROM servers").fetch_all(&self.pool).await?;
        let mut out: Vec<ServerConfig> = Vec::with_capacity(rows.len());
        for r in rows {
            let data: String = r.try_get("data")?;
            match serde_json::from_str(&data) {
                Ok(c) => out.push(c),
                Err(e) => log::warn!("server salvato ignorato: {e}"),
            }
        }
        out.sort_by_key(|a| (a.group.to_lowercase(), a.name.to_lowercase()));
        Ok(out)
    }

    pub async fn find_server(&self, id: &str) -> Result<Option<ServerConfig>> {
        if id.is_empty() {
            return Ok(None);
        }
        let row = sqlx::query("SELECT data FROM servers WHERE id = ?").bind(id).fetch_optional(&self.pool).await?;
        row.map(|r| Ok(serde_json::from_str(&r.try_get::<String, _>("data")?)?)).transpose()
    }

    pub async fn get_server(&self, id: &str) -> Result<ServerConfig> {
        self.find_server(id).await?.with_context(|| format!("server {id} non trovato"))
    }

    pub async fn upsert_server(&self, server: &ServerConfig) -> Result<()> {
        sqlx::query(
            "INSERT INTO servers (id, data) VALUES (?, ?)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&server.id)
        .bind(serde_json::to_string(server)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Removes the server row only (the caller removes its resources and secrets).
    pub async fn delete_server(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM servers WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    fn flatten(servers: &[ServerConfig], raw: ConnectionConfig) -> ConnectionConfig {
        match servers.iter().find(|s| s.id == raw.server_id) {
            Some(s) => s.flatten(&raw),
            None => raw,
        }
    }

    /// Resources with their server's fields filled in, by customer and name.
    pub async fn list(&self) -> Result<Vec<ConnectionConfig>> {
        let servers = self.list_servers().await?;
        let mut out: Vec<ConnectionConfig> = self.list_raw().await?.into_iter().map(|c| Self::flatten(&servers, c)).collect();
        out.sort_by(|a: &ConnectionConfig, b| {
            (a.group.to_lowercase(), a.name.to_lowercase())
                .cmp(&(b.group.to_lowercase(), b.name.to_lowercase()))
        });
        Ok(out)
    }

    /// Resources of one server, flattened.
    pub async fn resources_of(&self, server_id: &str) -> Result<Vec<ConnectionConfig>> {
        Ok(self.list().await?.into_iter().filter(|c| c.server_id == server_id).collect())
    }

    /// A resource (flattened), or a server as its SFTP pseudo-connection.
    pub async fn get(&self, id: &str) -> Result<ConnectionConfig> {
        if let Some(c) = self.find(id).await? {
            return Ok(c);
        }
        if let Some(s) = self.find_server(id).await? {
            return Ok(s.as_connection());
        }
        anyhow::bail!("connessione {id} non trovata")
    }

    /// Stores a resource; the server-level fields are not kept on it.
    pub async fn upsert(&self, conn: &ConnectionConfig) -> Result<()> {
        let raw = strip_server_fields(conn);
        sqlx::query(
            "INSERT INTO connections (id, data) VALUES (?, ?)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&raw.id)
        .bind(serde_json::to_string(&raw)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM connections WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// A resource (flattened); None for unknown ids and for servers.
    pub async fn find(&self, id: &str) -> Result<Option<ConnectionConfig>> {
        if id.is_empty() {
            return Ok(None);
        }
        let row = sqlx::query("SELECT data FROM connections WHERE id = ?").bind(id).fetch_optional(&self.pool).await?;
        let Some(row) = row else { return Ok(None) };
        let raw: ConnectionConfig = serde_json::from_str(&row.try_get::<String, _>("data")?)?;
        Ok(Some(match self.find_server(&raw.server_id).await? {
            Some(s) => s.flatten(&raw),
            None => raw,
        }))
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// A JSON value from the `settings` table.
    pub async fn get_setting<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let row = sqlx::query("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(&self.pool).await?;
        row.map(|r| Ok(serde_json::from_str(&r.try_get::<String, _>("value")?)?)).transpose()
    }

    pub async fn set_setting<T: serde::Serialize>(&self, key: &str, value: Option<&T>) -> Result<()> {
        match value {
            Some(v) => {
                sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
                    .bind(key)
                    .bind(serde_json::to_string(v)?)
                    .execute(&self.pool)
                    .await?;
            }
            None => {
                sqlx::query("DELETE FROM settings WHERE key = ?").bind(key).execute(&self.pool).await?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub sql: String,
    pub schema: Option<String>,
    pub ran_at: String,
    pub elapsed_ms: i64,
    pub rows: i64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedQuery {
    #[serde(default)]
    pub id: String,
    /// None = available on every connection.
    pub conn_id: Option<String>,
    pub name: String,
    pub sql: String,
    #[serde(default)]
    pub updated_at: String,
}

const HISTORY_KEEP: i64 = 1000;

/// MQTT subscription, template or published message of a broker (`conn_id` None = all).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MqttItem {
    #[serde(default)]
    pub id: String,
    pub conn_id: Option<String>,
    pub kind: String,
    pub data: serde_json::Value,
    #[serde(default)]
    pub updated_at: String,
}

/// Published messages kept per broker, and the largest payload worth keeping.
pub const MQTT_SENT_KEEP: i64 = 50;
pub const MQTT_SENT_MAX_BYTES: usize = 256 * 1024;

/// A terminal command saved for one connection (or all: `conn_id` None).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuickCommand {
    #[serde(default)]
    pub id: String,
    pub conn_id: Option<String>,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Store {
    pub async fn add_history(&self, conn_id: &str, sql: &str, schema: Option<&str>, elapsed_ms: i64, rows: i64, error: Option<&str>) -> Result<()> {
        let sql = sql.trim();
        if sql.is_empty() {
            return Ok(());
        }
        // Never store credentials typed in a query (IDENTIFIED BY '…', PASSWORD '…', …).
        let sql = &*redact_secrets(sql);
        let error = error.map(redact_secrets);
        let error = error.as_deref();
        // Re-running the same text just bumps it to the top.
        sqlx::query("DELETE FROM query_history WHERE conn_id = ? AND sql = ?").bind(conn_id).bind(sql).execute(&self.pool).await?;
        sqlx::query("INSERT INTO query_history (conn_id, sql, schema_name, elapsed_ms, rows, error) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(conn_id)
            .bind(sql)
            .bind(schema)
            .bind(elapsed_ms)
            .bind(rows)
            .bind(error)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "DELETE FROM query_history WHERE conn_id = ?1 AND id NOT IN \
             (SELECT id FROM query_history WHERE conn_id = ?1 ORDER BY id DESC LIMIT ?2)",
        )
        .bind(conn_id)
        .bind(HISTORY_KEEP)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Masks credentials already in the history (entries saved before redaction existed).
    async fn scrub_history(&self) -> Result<()> {
        let rows = sqlx::query(
            "SELECT id, sql, error FROM query_history WHERE lower(sql) LIKE '%password%' OR lower(sql) LIKE '%identified%' \
             OR lower(coalesce(error, '')) LIKE '%password%' OR lower(coalesce(error, '')) LIKE '%identified%'",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let id: i64 = r.try_get("id")?;
            let sql: String = r.try_get("sql")?;
            let error: Option<String> = r.try_get("error")?;
            let (s2, e2) = (redact_secrets(&sql), error.as_deref().map(redact_secrets));
            if s2 != sql || e2.as_deref() != error.as_deref() {
                sqlx::query("UPDATE query_history SET sql = ?, error = ? WHERE id = ?")
                    .bind(&*s2)
                    .bind(e2.as_deref())
                    .bind(id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn list_history(&self, conn_id: &str, search: &str, limit: i64) -> Result<Vec<HistoryEntry>> {
        let rows = sqlx::query(
            "SELECT id, sql, schema_name, ran_at, elapsed_ms, rows, error FROM query_history \
             WHERE conn_id = ? AND sql LIKE ? ORDER BY id DESC LIMIT ?",
        )
        .bind(conn_id)
        .bind(format!("%{search}%"))
        .bind(limit.clamp(1, HISTORY_KEEP))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(HistoryEntry {
                    id: r.try_get(0)?,
                    sql: r.try_get(1)?,
                    schema: r.try_get(2)?,
                    ran_at: r.try_get(3)?,
                    elapsed_ms: r.try_get(4)?,
                    rows: r.try_get(5)?,
                    error: r.try_get(6)?,
                })
            })
            .collect()
    }

    pub async fn clear_history(&self, conn_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM query_history WHERE conn_id = ?").bind(conn_id).execute(&self.pool).await?;
        Ok(())
    }

    /// Queries of `conn_id` plus the global ones (all of them when `conn_id` is None).
    pub async fn list_saved(&self, conn_id: Option<&str>) -> Result<Vec<SavedQuery>> {
        let rows = sqlx::query(
            "SELECT id, conn_id, name, sql, updated_at FROM saved_queries \
             WHERE ?1 IS NULL OR conn_id IS NULL OR conn_id = ?1 ORDER BY lower(name)",
        )
        .bind(conn_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| Ok(SavedQuery { id: r.try_get(0)?, conn_id: r.try_get(1)?, name: r.try_get(2)?, sql: r.try_get(3)?, updated_at: r.try_get(4)? }))
            .collect()
    }

    pub async fn upsert_saved(&self, mut q: SavedQuery) -> Result<SavedQuery> {
        if q.id.is_empty() {
            q.id = uuid::Uuid::new_v4().to_string();
        }
        sqlx::query(
            "INSERT INTO saved_queries (id, conn_id, name, sql) VALUES (?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET conn_id = excluded.conn_id, name = excluded.name, sql = excluded.sql, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&q.id)
        .bind(&q.conn_id)
        .bind(&q.name)
        .bind(&q.sql)
        .execute(&self.pool)
        .await?;
        Ok(q)
    }

    /// Quick commands of `conn_id` plus the global ones.
    /// Runbooks as stored (JSON values the UI defines), by name.
    pub async fn list_runbooks(&self) -> Result<Vec<serde_json::Value>> {
        let rows = sqlx::query("SELECT data FROM runbooks").fetch_all(&self.pool).await?;
        let mut v: Vec<serde_json::Value> = rows.into_iter().filter_map(|r| serde_json::from_str(&r.try_get::<String, _>(0).ok()?).ok()).collect();
        v.sort_by_key(|x| x.get("name").and_then(|n| n.as_str()).unwrap_or("").to_lowercase());
        Ok(v)
    }


    /// Procedure drafts: (id, TOML text, runbook it came from), by id.
    pub async fn list_procedure_drafts(&self) -> Result<Vec<(String, String, Option<String>)>> {
        let rows = sqlx::query("SELECT id, text, source_runbook FROM procedure_drafts ORDER BY id").fetch_all(&self.pool).await?;
        rows.into_iter().map(|r| Ok((r.try_get(0)?, r.try_get(1)?, r.try_get(2)?))).collect()
    }

    pub async fn save_procedure_draft(&self, id: &str, text: &str, source_runbook: Option<&str>) -> Result<()> {
        sqlx::query(
            "INSERT INTO procedure_drafts (id, text, source_runbook) VALUES (?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET text = excluded.text, source_runbook = COALESCE(excluded.source_runbook, procedure_drafts.source_runbook), \
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        )
        .bind(id)
        .bind(text)
        .bind(source_runbook)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_procedure_draft(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM procedure_drafts WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Inserts or replaces a run (the engine saves it when it starts and when it ends).
    pub async fn save_procedure_run(&self, r: &ProcedureRunRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO procedure_runs (id, procedure_id, procedure_version, title, repo_sha, dirty, server_id, server_name, production, started_at, ended_at, status, data) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET ended_at = excluded.ended_at, status = excluded.status, data = excluded.data",
        )
        .bind(&r.id)
        .bind(&r.procedure_id)
        .bind(&r.procedure_version)
        .bind(&r.title)
        .bind(&r.repo_sha)
        .bind(r.dirty)
        .bind(&r.server_id)
        .bind(&r.server_name)
        .bind(r.production)
        .bind(&r.started_at)
        .bind(&r.ended_at)
        .bind(&r.status)
        .bind(r.data.to_string())
        .execute(&self.pool)
        .await?;
        sqlx::query("DELETE FROM procedure_runs WHERE started_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-365 days')").execute(&self.pool).await?;
        Ok(())
    }

    /// Latest runs, newest first; filtered by procedure and/or server.
    pub async fn list_procedure_runs(&self, procedure_id: Option<&str>, server_id: Option<&str>, limit: i64) -> Result<Vec<ProcedureRunRow>> {
        let rows = sqlx::query(
            "SELECT id, procedure_id, procedure_version, title, repo_sha, dirty, server_id, server_name, production, started_at, ended_at, status, data FROM procedure_runs \
             WHERE (?1 IS NULL OR procedure_id = ?1) AND (?2 IS NULL OR server_id = ?2) ORDER BY started_at DESC LIMIT ?3",
        )
        .bind(procedure_id)
        .bind(server_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(ProcedureRunRow {
                    id: r.try_get(0)?,
                    procedure_id: r.try_get(1)?,
                    procedure_version: r.try_get(2)?,
                    title: r.try_get(3)?,
                    repo_sha: r.try_get(4)?,
                    dirty: r.try_get(5)?,
                    server_id: r.try_get(6)?,
                    server_name: r.try_get(7)?,
                    production: r.try_get(8)?,
                    started_at: r.try_get(9)?,
                    ended_at: r.try_get(10)?,
                    status: r.try_get(11)?,
                    data: serde_json::from_str(&r.try_get::<String, _>(12)?).unwrap_or_default(),
                })
            })
            .collect()
    }

    /// Pagine web as stored, by name.
    pub async fn list_web_pages(&self) -> Result<Vec<serde_json::Value>> {
        let rows = sqlx::query("SELECT data FROM web_pages").fetch_all(&self.pool).await?;
        let mut v: Vec<serde_json::Value> = rows.into_iter().filter_map(|r| serde_json::from_str(&r.try_get::<String, _>(0).ok()?).ok()).collect();
        v.sort_by_key(|x| x.get("name").and_then(|n| n.as_str()).unwrap_or("").to_lowercase());
        Ok(v)
    }

    pub async fn save_web_page(&self, id: &str, data: &serde_json::Value) -> Result<()> {
        sqlx::query("INSERT INTO web_pages (id, data) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data, updated_at = CURRENT_TIMESTAMP")
            .bind(id)
            .bind(data.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_web_page(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM web_pages WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Logins of «Password» as stored (no secrets in them).
    pub async fn list_logins(&self) -> Result<Vec<serde_json::Value>> {
        let rows = sqlx::query("SELECT data FROM logins").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().filter_map(|r| serde_json::from_str(&r.try_get::<String, _>(0).ok()?).ok()).collect())
    }

    pub async fn save_login(&self, id: &str, data: &serde_json::Value) -> Result<()> {
        sqlx::query("INSERT INTO logins (id, data) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data, updated_at = CURRENT_TIMESTAMP")
            .bind(id)
            .bind(data.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_login(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM logins WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn list_quick(&self, conn_id: Option<&str>) -> Result<Vec<QuickCommand>> {
        let rows = sqlx::query(
            "SELECT id, conn_id, name, command, updated_at FROM quick_commands \
             WHERE ?1 IS NULL OR conn_id IS NULL OR conn_id = ?1 ORDER BY lower(name)",
        )
        .bind(conn_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| Ok(QuickCommand { id: r.try_get(0)?, conn_id: r.try_get(1)?, name: r.try_get(2)?, command: r.try_get(3)?, updated_at: r.try_get(4)? }))
            .collect()
    }

    pub async fn upsert_quick(&self, mut q: QuickCommand) -> Result<QuickCommand> {
        if q.id.is_empty() {
            q.id = uuid::Uuid::new_v4().to_string();
        }
        sqlx::query(
            "INSERT INTO quick_commands (id, conn_id, name, command) VALUES (?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET conn_id = excluded.conn_id, name = excluded.name, command = excluded.command, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&q.id)
        .bind(&q.conn_id)
        .bind(&q.name)
        .bind(&q.command)
        .execute(&self.pool)
        .await?;
        Ok(q)
    }

    /// MQTT items of a kind for a broker (plus the global ones); `sent` newest first.
    pub async fn list_mqtt(&self, conn_id: &str, kind: &str) -> Result<Vec<MqttItem>> {
        let sql = if kind == "sent" {
            "SELECT id, conn_id, kind, data, updated_at FROM mqtt_items WHERE kind = ?2 AND (conn_id IS NULL OR conn_id = ?1) ORDER BY rowid DESC"
        } else {
            "SELECT id, conn_id, kind, data, updated_at FROM mqtt_items WHERE kind = ?2 AND (conn_id IS NULL OR conn_id = ?1) ORDER BY rowid"
        };
        let rows = sqlx::query(sql)
        .bind(conn_id)
        .bind(kind)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let data: String = r.try_get(3)?;
                Ok(MqttItem { id: r.try_get(0)?, conn_id: r.try_get(1)?, kind: r.try_get(2)?, data: serde_json::from_str(&data).unwrap_or_default(), updated_at: r.try_get(4)? })
            })
            .collect()
    }

    pub async fn upsert_mqtt(&self, mut item: MqttItem) -> Result<MqttItem> {
        if item.id.is_empty() {
            item.id = uuid::Uuid::new_v4().to_string();
        }
        sqlx::query(
            "INSERT INTO mqtt_items (id, conn_id, kind, data) VALUES (?, ?, ?, ?)              ON CONFLICT(id) DO UPDATE SET conn_id = excluded.conn_id, data = excluded.data, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&item.id)
        .bind(&item.conn_id)
        .bind(&item.kind)
        .bind(item.data.to_string())
        .execute(&self.pool)
        .await?;
        Ok(item)
    }

    /// Open tabs of Testi, in tab order (the JSON is the frontend's buffer).
    pub async fn list_texts(&self) -> Result<Vec<serde_json::Value>> {
        let rows = sqlx::query("SELECT data FROM text_buffers ORDER BY ord, rowid").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().filter_map(|r| r.try_get::<String, _>(0).ok().and_then(|d| serde_json::from_str(&d).ok())).collect())
    }

    async fn get_text(&self, id: &str) -> Result<Option<serde_json::Value>> {
        let d: Option<String> = sqlx::query_scalar("SELECT data FROM text_buffers WHERE id = ?").bind(id).fetch_optional(&self.pool).await?;
        Ok(d.and_then(|d| serde_json::from_str(&d).ok()))
    }

    /// Saves a tab of Testi; its previous text may become a version (versions.rs). A file tab
    /// without changes is stored without text (it is on disk): nothing to keep then.
    pub async fn save_text(&self, id: &str, ord: i64, data: &serde_json::Value) -> Result<()> {
        let new = data.get("text").and_then(|t| t.as_str()).filter(|t| t.len() <= crate::versions::MAX_BODY);
        if let (Some(new), Some(old)) = (new, if new.is_some() { self.get_text(id).await? } else { None })
            && let Some(prev) = old.get("text").and_then(|t| t.as_str())
        {
            let title = crate::versions::text_title(&old);
            if self.version_on_change("text", id, &title, prev, new, Some(&crate::versions::text_meta(&old)), None).await? == Some("big-change") {
                log::warn!("testo «{title}» accorciato da {} a {} byte: la versione precedente è nelle Versioni", prev.len(), new.len());
            }
        }
        sqlx::query("INSERT INTO text_buffers (id, ord, data) VALUES (?, ?, ?) ON CONFLICT(id) DO UPDATE SET ord = excluded.ord, data = excluded.data, updated_at = CURRENT_TIMESTAMP")
            .bind(id)
            .bind(ord)
            .bind(data.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Closes a tab of Testi: an untitled text or unsaved changes go to the trash (versions.rs).
    pub async fn delete_text(&self, id: &str) -> Result<()> {
        if let Some(old) = self.get_text(id).await? {
            let text = old.get("text").and_then(|t| t.as_str()).unwrap_or("");
            let saved = old.get("saved").and_then(|t| t.as_str());
            let has_path = old.get("path").and_then(|p| p.as_str()).is_some();
            if !text.trim().is_empty() && (!has_path || saved != Some(text)) {
                self.add_version("text", id, &crate::versions::text_title(&old), text, "deleted", Some(&crate::versions::text_meta(&old))).await?;
            }
        }
        sqlx::query("DELETE FROM text_buffers WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn delete_mqtt(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM mqtt_items WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Adds a published message to the broker's history: the same message moves to the
    /// top instead of repeating, and only the last `MQTT_SENT_KEEP` stay.
    pub async fn add_mqtt_sent(&self, conn_id: &str, data: &serde_json::Value) -> Result<()> {
        let text = data.to_string();
        if text.len() > MQTT_SENT_MAX_BYTES {
            return Ok(());
        }
        sqlx::query("DELETE FROM mqtt_items WHERE conn_id = ? AND kind = 'sent' AND data = ?").bind(conn_id).bind(&text).execute(&self.pool).await?;
        sqlx::query("INSERT INTO mqtt_items (id, conn_id, kind, data) VALUES (?, ?, 'sent', ?)")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(conn_id)
            .bind(&text)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "DELETE FROM mqtt_items WHERE conn_id = ?1 AND kind = 'sent' AND rowid NOT IN \
             (SELECT rowid FROM mqtt_items WHERE conn_id = ?1 AND kind = 'sent' ORDER BY rowid DESC LIMIT ?2)",
        )
        .bind(conn_id)
        .bind(MQTT_SENT_KEEP)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_quick(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM quick_commands WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn delete_saved(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM saved_queries WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn list_profiles(&self) -> Result<Vec<CopyProfile>> {
        let rows = sqlx::query("SELECT id, name, data, updated_at FROM copy_profiles ORDER BY lower(name)").fetch_all(&self.pool).await?;
        rows.into_iter()
            .map(|r| {
                let data: String = r.try_get(2)?;
                Ok(CopyProfile { id: r.try_get(0)?, name: r.try_get(1)?, data: serde_json::from_str(&data)?, updated_at: r.try_get(3)? })
            })
            .collect()
    }

    pub async fn upsert_profile(&self, mut p: CopyProfile) -> Result<CopyProfile> {
        if p.id.is_empty() {
            p.id = uuid::Uuid::new_v4().to_string();
        }
        sqlx::query(
            "INSERT INTO copy_profiles (id, name, data) VALUES (?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data, updated_at = CURRENT_TIMESTAMP",
        )
        .bind(&p.id)
        .bind(&p.name)
        .bind(serde_json::to_string(&p.data)?)
        .execute(&self.pool)
        .await?;
        Ok(p)
    }

    pub async fn delete_profile(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM copy_profiles WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Archives the version of a remote file about to be overwritten (unless identical to the
    /// last archived one); keeps the last 30 per file and nothing older than 90 days.
    pub async fn add_file_version(&self, fs_id: &str, path: &str, content: &str) -> Result<()> {
        let last: Option<String> = sqlx::query_scalar("SELECT content FROM file_history WHERE fs_id = ? AND path = ? ORDER BY id DESC LIMIT 1")
            .bind(fs_id)
            .bind(path)
            .fetch_optional(&self.pool)
            .await?;
        if last.as_deref() == Some(content) {
            return Ok(());
        }
        sqlx::query("INSERT INTO file_history (fs_id, path, size, content) VALUES (?, ?, ?, ?)")
            .bind(fs_id)
            .bind(path)
            .bind(content.len() as i64)
            .bind(content)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "DELETE FROM file_history WHERE fs_id = ? AND path = ? AND id NOT IN \
             (SELECT id FROM file_history WHERE fs_id = ? AND path = ? ORDER BY id DESC LIMIT 30)",
        )
        .bind(fs_id)
        .bind(path)
        .bind(fs_id)
        .bind(path)
        .execute(&self.pool)
        .await?;
        sqlx::query("DELETE FROM file_history WHERE saved_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-90 days')").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn list_file_versions(&self, fs_id: &str, path: &str) -> Result<Vec<FileVersion>> {
        let rows = sqlx::query("SELECT id, saved_at, size FROM file_history WHERE fs_id = ? AND path = ? ORDER BY id DESC")
            .bind(fs_id)
            .bind(path)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(|r| Ok(FileVersion { id: r.try_get(0)?, saved_at: r.try_get(1)?, size: r.try_get(2)? })).collect()
    }

    pub async fn read_file_version(&self, id: i64) -> Result<String> {
        sqlx::query_scalar("SELECT content FROM file_history WHERE id = ?").bind(id).fetch_optional(&self.pool).await?.context("versione non trovata")
    }

    pub async fn add_health_sample(&self, conn_id: &str, s: &HealthSample) -> Result<()> {
        sqlx::query(
            "INSERT INTO health_samples (conn_id, ts, level, latency_ms, disk_pct, load_per_cpu, mem_avail_pct, redis_mem_pct, jobs_pending, failed_24h) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(conn_id)
        .bind(s.ts)
        .bind(&s.level)
        .bind(s.latency_ms)
        .bind(s.disk_pct)
        .bind(s.load_per_cpu)
        .bind(s.mem_avail_pct)
        .bind(s.redis_mem_pct)
        .bind(s.jobs_pending)
        .bind(s.failed_24h)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Samples of a connection since `since` (unix seconds), oldest first.
    pub async fn health_samples(&self, conn_id: &str, since: i64) -> Result<Vec<HealthSample>> {
        let rows = sqlx::query(
            "SELECT ts, level, latency_ms, disk_pct, load_per_cpu, mem_avail_pct, redis_mem_pct, jobs_pending, failed_24h \
             FROM health_samples WHERE conn_id = ? AND ts >= ? ORDER BY ts",
        )
        .bind(conn_id)
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(HealthSample {
                    ts: r.try_get(0)?,
                    level: r.try_get(1)?,
                    latency_ms: r.try_get(2)?,
                    disk_pct: r.try_get(3)?,
                    load_per_cpu: r.try_get(4)?,
                    mem_avail_pct: r.try_get(5)?,
                    redis_mem_pct: r.try_get(6)?,
                    jobs_pending: r.try_get(7)?,
                    failed_24h: r.try_get(8)?,
                })
            })
            .collect()
    }

    /// Worst level per hour of some ids since `since` (unix seconds): (hour start, 0 ok / 1 warn / 2 bad),
    /// all ids merged (a server and its resources make one strip).
    pub async fn health_levels(&self, ids: &[String], since: i64) -> Result<Vec<(i64, i64)>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let marks = vec!["?"; ids.len()].join(", ");
        let sql = format!(
            "SELECT (ts / 3600) * 3600 AS h, MAX(CASE level WHEN 'bad' THEN 2 WHEN 'warn' THEN 1 ELSE 0 END) \
             FROM health_samples WHERE ts >= ? AND conn_id IN ({marks}) GROUP BY h ORDER BY h"
        );
        // Only "?" placeholders are interpolated.
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(since);
        for id in ids {
            q = q.bind(id);
        }
        let rows = q.fetch_all(&self.pool).await?;
        rows.into_iter().map(|r| Ok((r.try_get(0)?, r.try_get(1)?))).collect()
    }

    /// Drops samples older than `before` (unix seconds).
    pub async fn prune_health_samples(&self, before: i64) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM health_samples WHERE ts < ?").bind(before).execute(&self.pool).await?.rows_affected())
    }

    /// Adds an entry; returns its id (snapshots for «Annulla» point to it).
    pub async fn add_prod_log(&self, conn_id: &str, conn_name: &str, action: &str, detail: &str, error: Option<&str>) -> Result<i64> {
        let id = sqlx::query("INSERT INTO prod_log (conn_id, conn_name, action, detail, error) VALUES (?, ?, ?, ?, ?)")
            .bind(conn_id)
            .bind(conn_name)
            .bind(action)
            .bind(redact_secrets(detail).as_ref())
            .bind(error.map(|e| redact_secrets(e).into_owned()))
            .execute(&self.pool)
            .await?
            .last_insert_rowid();
        sqlx::query("DELETE FROM prod_log WHERE at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-180 days')").execute(&self.pool).await?;
        sqlx::query("DELETE FROM prod_snapshots WHERE created < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-30 days')").execute(&self.pool).await?;
        Ok(id)
    }

    pub async fn add_snapshot(&self, log_id: i64, conn_id: &str, s: &crate::drivers::snapshot::Snapshot) -> Result<i64> {
        Ok(sqlx::query("INSERT INTO prod_snapshots (log_id, conn_id, data) VALUES (?, ?, ?)")
            .bind(log_id)
            .bind(conn_id)
            .bind(serde_json::to_string(s)?)
            .execute(&self.pool)
            .await?
            .last_insert_rowid())
    }

    /// Snapshots of a production log entry.
    pub async fn snapshots_of(&self, log_id: i64) -> Result<Vec<SnapshotRow>> {
        let rows = sqlx::query("SELECT id, conn_id, data, restored_at FROM prod_snapshots WHERE log_id = ? ORDER BY id").bind(log_id).fetch_all(&self.pool).await?;
        rows.into_iter()
            .map(|r| Ok(SnapshotRow { id: r.try_get(0)?, conn_id: r.try_get(1)?, snapshot: serde_json::from_str(&r.try_get::<String, _>(2)?)?, restored_at: r.try_get(3)? }))
            .collect()
    }

    pub async fn snapshot(&self, id: i64) -> Result<SnapshotRow> {
        let r = sqlx::query("SELECT id, conn_id, data, restored_at FROM prod_snapshots WHERE id = ?").bind(id).fetch_optional(&self.pool).await?.context("copia delle righe non trovata (più vecchia di 30 giorni?)")?;
        Ok(SnapshotRow { id: r.try_get(0)?, conn_id: r.try_get(1)?, snapshot: serde_json::from_str(&r.try_get::<String, _>(2)?)?, restored_at: r.try_get(3)? })
    }

    pub async fn mark_restored(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE prod_snapshots SET restored_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Entries of some ids between two ISO 8601 UTC instants, newest first.
    pub async fn prod_log_between(&self, ids: &[String], from: &str, to: &str, limit: i64) -> Result<Vec<ProdLogEntry>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let marks = vec!["?"; ids.len()].join(", ");
        // Only "?" placeholders are interpolated.
        let sql = format!("SELECT id, at, conn_id, conn_name, action, detail, error, (SELECT COUNT(*) FROM prod_snapshots s WHERE s.log_id = prod_log.id) FROM prod_log WHERE at >= ? AND at <= ? AND conn_id IN ({marks}) ORDER BY at DESC LIMIT ?");
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(from).bind(to);
        for id in ids {
            q = q.bind(id);
        }
        let rows = q.bind(limit).fetch_all(&self.pool).await?;
        let v: Vec<ProdLogEntry> = rows
            .into_iter()
            .map(|r| Ok(ProdLogEntry { id: r.try_get(0)?, at: r.try_get(1)?, conn_id: r.try_get(2)?, conn_name: r.try_get(3)?, action: r.try_get(4)?, detail: r.try_get(5)?, error: r.try_get(6)?, snapshots: r.try_get(7)? }))
            .collect::<Result<_>>()?;
        Ok(v)
    }

    /// Newest first; `conn_id` and `search` (in name, action, detail) optional.
    pub async fn list_prod_log(&self, conn_id: Option<&str>, search: &str, limit: i64) -> Result<Vec<ProdLogEntry>> {
        let like = format!("%{}%", search.trim());
        let rows = sqlx::query(
            "SELECT id, at, conn_id, conn_name, action, detail, error, (SELECT COUNT(*) FROM prod_snapshots s WHERE s.log_id = prod_log.id) FROM prod_log \
             WHERE (? IS NULL OR conn_id = ?) AND (conn_name LIKE ? OR action LIKE ? OR detail LIKE ?) ORDER BY id DESC LIMIT ?",
        )
        .bind(conn_id)
        .bind(conn_id)
        .bind(&like)
        .bind(&like)
        .bind(&like)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(ProdLogEntry {
                    id: r.try_get(0)?,
                    at: r.try_get(1)?,
                    conn_id: r.try_get(2)?,
                    conn_name: r.try_get(3)?,
                    action: r.try_get(4)?,
                    detail: r.try_get(5)?,
                    error: r.try_get(6)?,
                    snapshots: r.try_get(7)?,
                })
            })
            .collect()
    }

    /// A call to an MCP server (arguments, error and preview without secrets; the preview cut).
    pub async fn add_mcp_call(&self, c: &McpCallNew<'_>) -> Result<()> {
        let preview = c.preview.map(|p| {
            let p = redact_secrets(p);
            if p.chars().count() > 500 { format!("{}…", p.chars().take(500).collect::<String>()) } else { p.into_owned() }
        });
        sqlx::query("INSERT INTO mcp_calls (server_id, server_name, tool, origin, args, ok, error, ms, preview) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(c.server_id)
            .bind(c.server_name)
            .bind(c.tool)
            .bind(c.origin)
            .bind(redact_secrets(c.args).as_ref())
            .bind(c.ok)
            .bind(c.error.map(|e| redact_secrets(e).into_owned()))
            .bind(c.ms)
            .bind(preview)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM mcp_calls WHERE at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-90 days')").execute(&self.pool).await?;
        Ok(())
    }

    /// Newest first, `limit` older than `before` (id) when given; by server and text in tool, origin, arguments, error.
    pub async fn list_mcp_calls(&self, server_id: Option<&str>, search: &str, before: Option<i64>, limit: i64) -> Result<Vec<McpCall>> {
        let like = format!("%{}%", search.trim());
        let rows = sqlx::query(
            "SELECT id, at, server_id, server_name, tool, origin, args, ok, error, ms, preview FROM mcp_calls              WHERE (? IS NULL OR server_id = ?) AND (? IS NULL OR id < ?) AND (tool LIKE ? OR origin LIKE ? OR args LIKE ? OR IFNULL(error, '') LIKE ?) ORDER BY id DESC LIMIT ?",
        )
        .bind(server_id)
        .bind(server_id)
        .bind(before)
        .bind(before)
        .bind(&like)
        .bind(&like)
        .bind(&like)
        .bind(&like)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(McpCall {
                    id: r.try_get(0)?,
                    at: r.try_get(1)?,
                    server_id: r.try_get(2)?,
                    server_name: r.try_get(3)?,
                    tool: r.try_get(4)?,
                    origin: r.try_get(5)?,
                    args: r.try_get(6)?,
                    ok: r.try_get::<i64, _>(7)? != 0,
                    error: r.try_get(8)?,
                    ms: r.try_get(9)?,
                    preview: r.try_get(10)?,
                })
            })
            .collect()
    }

    pub async fn clear_mcp_calls(&self, server_id: Option<&str>) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM mcp_calls WHERE (? IS NULL OR server_id = ?)").bind(server_id).bind(server_id).execute(&self.pool).await?.rows_affected())
    }

    pub async fn clear_prod_log(&self) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM prod_log").execute(&self.pool).await?.rows_affected())
    }

    /// Removes the versions of one file, or of all files when `path` is None.
    pub async fn clear_file_versions(&self, fs_id: Option<&str>, path: Option<&str>) -> Result<u64> {
        let r = match (fs_id, path) {
            (Some(f), Some(p)) => sqlx::query("DELETE FROM file_history WHERE fs_id = ? AND path = ?").bind(f).bind(p).execute(&self.pool).await?,
            _ => sqlx::query("DELETE FROM file_history").execute(&self.pool).await?,
        };
        Ok(r.rows_affected())
    }
}

/// One run of a procedure on one server. `data`: params, steps and report, secrets masked.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcedureRunRow {
    pub id: String,
    pub procedure_id: String,
    pub procedure_version: String,
    pub title: String,
    pub repo_sha: Option<String>,
    pub dirty: bool,
    pub server_id: String,
    pub server_name: String,
    pub production: bool,
    /// ISO 8601 UTC.
    pub started_at: String,
    pub ended_at: Option<String>,
    /// running | waiting | ok | failed | cancelled | interrupted
    pub status: String,
    pub data: serde_json::Value,
}

/// A call to an MCP server, as it is recorded.
pub struct McpCallNew<'a> {
    pub server_id: &'a str,
    pub server_name: &'a str,
    pub tool: &'a str,
    pub origin: &'a str,
    pub args: &'a str,
    pub ok: bool,
    pub error: Option<&'a str>,
    pub ms: Option<i64>,
    pub preview: Option<&'a str>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpCall {
    pub id: i64,
    pub at: String,
    pub server_id: String,
    pub server_name: String,
    pub tool: String,
    pub origin: String,
    pub args: String,
    pub ok: bool,
    pub error: Option<String>,
    pub ms: Option<i64>,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProdLogEntry {
    pub id: i64,
    /// ISO 8601 UTC.
    pub at: String,
    pub conn_id: String,
    pub conn_name: String,
    pub action: String,
    pub detail: String,
    pub error: Option<String>,
    /// Copies of the rows before the change («Annulla»).
    pub snapshots: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotRow {
    pub id: i64,
    pub conn_id: String,
    pub snapshot: crate::drivers::snapshot::Snapshot,
    pub restored_at: Option<String>,
}

/// One background health check, reduced to the numbers worth charting.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HealthSample {
    /// Unix seconds.
    pub ts: i64,
    /// "ok" | "warn" | "bad".
    pub level: String,
    pub latency_ms: Option<i64>,
    pub disk_pct: Option<f64>,
    pub load_per_cpu: Option<f64>,
    pub mem_avail_pct: Option<f64>,
    pub redis_mem_pct: Option<f64>,
    pub jobs_pending: Option<i64>,
    pub failed_24h: Option<i64>,
}

/// Investigations: the record as JSON (see `mcp::investigate`), the screenshots apart.
impl Store {
    pub async fn put_investigation(&self, id: &str, server_id: &str, data: &serde_json::Value) -> Result<()> {
        sqlx::query("INSERT INTO investigations (id, server_id, data) VALUES (?, ?, ?) ON CONFLICT(id) DO UPDATE SET server_id = excluded.server_id, data = excluded.data, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')")
            .bind(id)
            .bind(server_id)
            .bind(data.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_investigation(&self, id: &str) -> Result<serde_json::Value> {
        let row = sqlx::query("SELECT data FROM investigations WHERE id = ?").bind(id).fetch_optional(&self.pool).await?.context("indagine non trovata")?;
        Ok(serde_json::from_str(&row.get::<String, _>(0))?)
    }

    /// Newest first.
    pub async fn list_investigations(&self, server_id: Option<&str>) -> Result<Vec<serde_json::Value>> {
        let rows = sqlx::query("SELECT data FROM investigations WHERE (? IS NULL OR server_id = ?) ORDER BY updated_at DESC LIMIT 5000")
            .bind(server_id)
            .bind(server_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().filter_map(|r| serde_json::from_str(&r.get::<String, _>(0)).ok()).collect())
    }

    pub async fn delete_investigation(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM investigations WHERE id = ?").bind(id).execute(&self.pool).await?;
        sqlx::query("DELETE FROM investigation_images WHERE inv_id = ?").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Replaces the screenshots: (name, mime, bytes) in order.
    pub async fn set_investigation_images(&self, id: &str, images: &[(String, String, Vec<u8>)]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM investigation_images WHERE inv_id = ?").bind(id).execute(&mut *tx).await?;
        for (n, (name, mime, data)) in images.iter().enumerate() {
            sqlx::query("INSERT INTO investigation_images (inv_id, n, name, mime, data) VALUES (?, ?, ?, ?, ?)")
                .bind(id)
                .bind(n as i64)
                .bind(name)
                .bind(mime)
                .bind(data)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn investigation_images(&self, id: &str) -> Result<Vec<(String, String, Vec<u8>)>> {
        let rows = sqlx::query("SELECT name, mime, data FROM investigation_images WHERE inv_id = ? ORDER BY n").bind(id).fetch_all(&self.pool).await?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect())
    }
}

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    pub id: i64,
    /// ISO 8601 UTC.
    pub saved_at: String,
    pub size: i64,
}

/// A saved copy (quick or mapped): `data` is the frontend's description of it (source,
/// target, request, last run), stored as JSON.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CopyProfile {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub data: serde_json::Value,
    #[serde(default)]
    pub updated_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SecretsInput, SshAuth};

    /// Exactly what the frontend's `emptyConnection()` sends, plus edits.
    const FROM_JS: &str = r#"{
        "id": "", "name": "globex", "kind": "mysql", "group": "globex", "color": null,
        "production": true, "tags": ["sinlog"], "host": "127.0.0.1", "port": 3306,
        "username": "sinlog", "database": "", "sqlitePath": null, "redisDb": 0,
        "ssh": { "host": "sinlog-globex", "port": 22, "user": "dev", "auth": { "type": "agent" } },
        "notes": ""
    }"#;

    /// The columns added after the tables: the second launch finds them already there.
    #[tokio::test]
    async fn opens_again_after_the_added_columns() {
        let dir = std::env::temp_dir().join(format!("connector-store-reopen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("connector.db");
        let a = Store::open(&path).await.unwrap();
        a.pool().close().await;
        let b = Store::open(&path).await.unwrap();
        sqlx::query("SELECT relevance, relevance_at FROM news_items").fetch_all(b.pool()).await.unwrap();
        sqlx::query("SELECT auto FROM news_digests").fetch_all(b.pool()).await.unwrap();
        sqlx::query("SELECT url_key, text, removed, cleaned_at, source_hash FROM news_articles").fetch_all(b.pool()).await.unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn js_contract() {
        let c: ConnectionConfig = serde_json::from_str(FROM_JS).unwrap();
        assert_eq!(c.ssh.as_ref().unwrap().auth, SshAuth::Agent);
        let k: ConnectionConfig = serde_json::from_str(
            &FROM_JS.replace(r#"{ "type": "agent" }"#, r#"{ "type": "key", "path": "~/.ssh/id_ed25519" }"#),
        )
        .unwrap();
        assert!(matches!(k.ssh.unwrap().auth, SshAuth::Key { path } if path == "~/.ssh/id_ed25519"));
        let s: SecretsInput = serde_json::from_str("{}").unwrap();
        assert!(s.db_password.is_none() && s.ssh_secret.is_none());
        let s: SecretsInput = serde_json::from_str(r#"{"dbPassword":"x"}"#).unwrap();
        assert_eq!(s.db_password.as_deref(), Some("x"));
        // Serialized back with camelCase keys the frontend expects.
        let out = serde_json::to_value(&c).unwrap();
        assert!(out.get("sqlitePath").is_some() && out.get("redisDb").is_some());
    }

    #[tokio::test]
    async fn mqtt_sent_keeps_last_50_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("connector-mqtt-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        for i in 0..60 {
            store.add_mqtt_sent("b1", &serde_json::json!({"topic": "t", "payload": format!("{i}")})).await.unwrap();
        }
        store.add_mqtt_sent("b1", &serde_json::json!({"topic": "t", "payload": "20"})).await.unwrap();
        store.add_mqtt_sent("b2", &serde_json::json!({"topic": "x", "payload": "y"})).await.unwrap();
        let sent = store.list_mqtt("b1", "sent").await.unwrap();
        assert_eq!(sent.len(), 50);
        assert_eq!(sent[0].data["payload"], "20");
        assert_eq!(sent[1].data["payload"], "59");
        assert_eq!(sent.iter().filter(|s| s.data["payload"] == "20").count(), 1);
        // Too big: not kept.
        store.add_mqtt_sent("b1", &serde_json::json!({"topic": "t", "payload": "x".repeat(MQTT_SENT_MAX_BYTES)})).await.unwrap();
        assert_eq!(store.list_mqtt("b1", "sent").await.unwrap()[0].data["payload"], "20");
        // Templates: global ones are listed for every broker.
        store.upsert_mqtt(MqttItem { id: String::new(), conn_id: None, kind: "template".into(), data: serde_json::json!({"name": "ping"}), updated_at: String::new() }).await.unwrap();
        assert_eq!(store.list_mqtt("b2", "template").await.unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn quick_commands_crud() {
        let dir = std::env::temp_dir().join(format!("connector-quick-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        let g = store.upsert_quick(QuickCommand { id: String::new(), conn_id: None, name: "Disco".into(), command: "df -h".into(), updated_at: String::new() }).await.unwrap();
        store.upsert_quick(QuickCommand { id: String::new(), conn_id: Some("c1".into()), name: "Log".into(), command: "tail -f {app}/storage/logs/laravel.log".into(), updated_at: String::new() }).await.unwrap();
        assert_eq!(store.list_quick(Some("c1")).await.unwrap().len(), 2);
        assert_eq!(store.list_quick(Some("c2")).await.unwrap().len(), 1);
        store.delete_quick(&g.id).await.unwrap();
        assert_eq!(store.list_quick(Some("c2")).await.unwrap().len(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn file_history() {
        let dir = std::env::temp_dir().join(format!("connector-history-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        store.add_file_version("f1", "/a/.env", "v1").await.unwrap();
        store.add_file_version("f1", "/a/.env", "v1").await.unwrap(); // same as last: skipped
        store.add_file_version("f1", "/a/.env", "v2").await.unwrap();
        store.add_file_version("f1", "/b", "x").await.unwrap();
        let l = store.list_file_versions("f1", "/a/.env").await.unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(store.read_file_version(l[0].id).await.unwrap(), "v2");
        assert!(l[0].saved_at.ends_with('Z'));
        for i in 0..40 {
            store.add_file_version("f1", "/a/.env", &format!("n{i}")).await.unwrap();
        }
        let l = store.list_file_versions("f1", "/a/.env").await.unwrap();
        assert_eq!(l.len(), 30);
        assert_eq!(store.read_file_version(l[0].id).await.unwrap(), "n39");
        assert_eq!(store.clear_file_versions(Some("f1"), Some("/a/.env")).await.unwrap(), 30);
        assert_eq!(store.list_file_versions("f1", "/b").await.unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn copy_profiles_crud() {
        let dir = std::env::temp_dir().join(format!("connector-profiles-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        let data = serde_json::json!({ "kind": "quick", "sourceId": "a", "targetId": "b", "request": { "items": [{ "sourceTable": "t" }] } });
        let p = store.upsert_profile(CopyProfile { id: String::new(), name: "Anagrafiche".into(), data: data.clone(), updated_at: String::new() }).await.unwrap();
        assert!(!p.id.is_empty());
        let mut q = p.clone();
        q.name = "anagrafiche PROD → staging".into();
        q.data["lastRun"] = serde_json::json!({ "ok": true, "rows": 12 });
        store.upsert_profile(q).await.unwrap();
        let list = store.list_profiles().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "anagrafiche PROD → staging");
        assert_eq!(list[0].data["lastRun"]["rows"], 12);
        assert_eq!(list[0].data["request"], data["request"]);
        store.delete_profile(&p.id).await.unwrap();
        assert!(store.list_profiles().await.unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn store_roundtrip() {
        let dir = std::env::temp_dir().join(format!("connector store {}", uuid::Uuid::new_v4()));
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        let mut c: ConnectionConfig = serde_json::from_str(FROM_JS).unwrap();
        c.id = "a".into();
        store.upsert(&c).await.unwrap();
        c.name = "renamed".into();
        store.upsert(&c).await.unwrap();
        let all = store.list().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(store.get("a").await.unwrap().name, "renamed");
        store.delete("a").await.unwrap();
        assert!(store.get("a").await.is_err());

        // History: newest first, duplicates bumped, pruned per connection.
        store.add_history("c1", "SELECT 1", None, 5, 1, None).await.unwrap();
        store.add_history("c1", "SELECT 2", Some("db"), 5, 1, Some("boom")).await.unwrap();
        store.add_history("c1", " SELECT 1 ", None, 7, 1, None).await.unwrap();
        store.add_history("c2", "SELECT 9", None, 1, 1, None).await.unwrap();
        let h = store.list_history("c1", "", 50).await.unwrap();
        assert_eq!(h.iter().map(|e| e.sql.as_str()).collect::<Vec<_>>(), ["SELECT 1", "SELECT 2"]);
        assert_eq!(h[1].error.as_deref(), Some("boom"));
        assert_eq!(store.list_history("c1", "2", 50).await.unwrap().len(), 1);
        for i in 0..1005 {
            store.add_history("c3", &format!("SELECT {i}"), None, 0, 0, None).await.unwrap();
        }
        assert_eq!(store.list_history("c3", "", 5000).await.unwrap().len(), 1000);
        store.clear_history("c1").await.unwrap();
        assert!(store.list_history("c1", "", 50).await.unwrap().is_empty());

        // Health samples: per connection, oldest first, pruned by age.
        for ts in [100, 200, 300] {
            store.add_health_sample("h1", &HealthSample { ts, level: "ok".into(), disk_pct: Some(ts as f64 / 10.0), ..Default::default() }).await.unwrap();
        }
        store.add_health_sample("h2", &HealthSample { ts: 150, level: "bad".into(), ..Default::default() }).await.unwrap();
        let hs = store.health_samples("h1", 150).await.unwrap();
        assert_eq!(hs.iter().map(|s| s.ts).collect::<Vec<_>>(), [200, 300]);
        assert_eq!(hs[1].disk_pct, Some(30.0));
        assert_eq!(store.prune_health_samples(250).await.unwrap(), 3);

        // Production log: newest first, filters, passwords hidden.
        store.add_prod_log("p1", "Cliente A", "SQL", "UPDATE users SET a = 1", None).await.unwrap();
        store.add_prod_log("p2", "Cliente B", "File salvato", "/var/www/.env", Some("permesso negato")).await.unwrap();
        store.add_prod_log("p1", "Cliente A", "SQL", "ALTER USER x IDENTIFIED BY 'segreta'", None).await.unwrap();
        let all = store.list_prod_log(None, "", 50).await.unwrap();
        assert_eq!(all.len(), 3);
        assert!(!all[0].detail.contains("segreta"), "{}", all[0].detail);
        assert_eq!(store.list_prod_log(Some("p2"), "", 50).await.unwrap()[0].error.as_deref(), Some("permesso negato"));
        assert_eq!(store.list_prod_log(None, "users", 50).await.unwrap().len(), 1);
        assert_eq!(store.clear_prod_log().await.unwrap(), 3);
        assert_eq!(store.health_samples("h1", 0).await.unwrap().len(), 1);

        // Credentials typed in a query never reach the history (nor its error message).
        store
            .add_history("c4", "ALTER USER app IDENTIFIED BY 'S3cr3t'", None, 1, 0, Some("near 'IDENTIFIED BY 'S3cr3t' at line 1"))
            .await
            .unwrap();
        let h = store.list_history("c4", "", 5).await.unwrap();
        assert_eq!(h[0].sql, "ALTER USER app IDENTIFIED BY '••••'");
        assert!(!h[0].error.as_deref().unwrap().contains("S3cr3t"), "{:?}", h[0].error);
        // Entries saved before redaction existed are cleaned when the store opens.
        sqlx::query("INSERT INTO query_history (conn_id, sql) VALUES ('c5', ?)")
            .bind("CREATE ROLE r LOGIN PASSWORD 'old'")
            .execute(&store.pool)
            .await
            .unwrap();
        let reopened = Store::open(&dir.join("app.db")).await.unwrap();
        assert_eq!(reopened.list_history("c5", "", 5).await.unwrap()[0].sql, "CREATE ROLE r LOGIN PASSWORD '••••'");

        // Saved queries: per connection + global.
        let g = store.upsert_saved(SavedQuery { id: String::new(), conn_id: None, name: "falliti".into(), sql: "SELECT 1".into(), updated_at: String::new() }).await.unwrap();
        store.upsert_saved(SavedQuery { id: String::new(), conn_id: Some("c1".into()), name: "Mia".into(), sql: "SELECT 2".into(), updated_at: String::new() }).await.unwrap();
        assert_eq!(store.list_saved(Some("c1")).await.unwrap().len(), 2);
        assert_eq!(store.list_saved(Some("c2")).await.unwrap().len(), 1);
        assert_eq!(store.list_saved(None).await.unwrap().len(), 2);
        store.upsert_saved(SavedQuery { name: "falliti 24h".into(), ..g.clone() }).await.unwrap();
        assert!(store.list_saved(Some("c2")).await.unwrap().iter().any(|q| q.name == "falliti 24h"));
        store.delete_saved(&g.id).await.unwrap();
        assert!(store.list_saved(Some("c2")).await.unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
