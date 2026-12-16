//! «Backup e migrazione»: everything needed to move Skipper to another Mac in one file, encrypted
//! with a passphrase chosen at export (Argon2id + AES-256-GCM, as the team archive).
//!
//! Inside: a copy of connector.db without the history and telemetry of this Mac, every secret of
//! the vault (decrypted here, re-encrypted with the passphrase: the vault's own key stays in this
//! Mac's keychain), and the interface preferences (localStorage, passed by the interface).
//!
//! Restore replaces everything: the secrets at once (into the vault of the Mac that restores, the
//! previous file kept as `secrets.vault.pre-restore`), the database at the next start (it cannot
//! be swapped while open: `restore-pending/`, see `apply_pending`), the preferences by the
//! interface after that start (`backup_take_ui`).
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqlitePool};
use sqlx::{Connection, Row};
use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use crate::team::crypto::{self, KdfParams, Sealed};

const FORMAT: u32 = 1;
const AAD: &[u8] = b"skipper-backup-1";
const DB: &str = "connector.db";
const PENDING: &str = "restore-pending";
const UI: &str = "ui.json";
pub const MIN_PASSPHRASE: usize = 10;

/// Left out: history and telemetry of this Mac.
const SKIP_TABLES: &[&str] = &[
    "query_history",
    "api_history",
    "procedure_runs",
    "investigations",
    "investigation_images",
    "prod_log",
    "prod_snapshots",
    "file_history",
    "health_samples",
    "netconn",
    "netquality",
];
/// Settings that describe this Mac, not the user's choices (the network block's rules applied
/// here as root, Docker found on the servers from here).
const SKIP_SETTINGS: &[&str] = &["netblock.applied", "docker.detected"];
/// Kept from the Mac that restores: what root applied on it is still there.
const KEEP_LOCAL_SETTINGS: &[&str] = &["netblock.applied"];

#[derive(Serialize, Deserialize, Debug)]
struct Envelope {
    format: u32,
    app: String,
    version: String,
    created: String,
    kdf: KdfParams,
    sealed: Sealed,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Payload {
    /// connector.db, base64.
    db: String,
    secrets: BTreeMap<String, String>,
    checked: BTreeSet<String>,
    ui: BTreeMap<String, String>,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub servers: i64,
    pub resources: i64,
    pub web_pages: i64,
    pub logins: i64,
    pub notes: i64,
    pub secrets: usize,
    pub ui_keys: usize,
    pub version: String,
    pub created: String,
    /// What will not work at once on this Mac (SSH key files, SQLite files, procedures folder).
    pub warnings: Vec<String>,
}

// ---------- The file ----------

fn seal_payload(p: &Payload, passphrase: &str, kdf: KdfParams) -> Result<Vec<u8>> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        bail!("la passphrase deve avere almeno {MIN_PASSPHRASE} caratteri");
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&serde_json::to_vec(p)?)?;
    let plain = gz.finish()?;
    let key = crypto::derive(passphrase, &kdf)?;
    let sealed = crypto::seal(&key, AAD, &plain)?;
    let env = Envelope { format: FORMAT, app: "Skipper".into(), version: env!("CARGO_PKG_VERSION").into(), created: chrono::Local::now().to_rfc3339(), kdf, sealed };
    Ok(serde_json::to_vec(&env)?)
}

fn open_payload(raw: &[u8], passphrase: &str) -> Result<(Envelope, Payload)> {
    let env: Envelope = serde_json::from_slice(raw).map_err(|_| anyhow!("non è un backup di Skipper"))?;
    if env.format != FORMAT {
        bail!("formato del backup non supportato ({}): aggiorna Skipper", env.format);
    }
    if crate::team::update::newer(&env.version, env!("CARGO_PKG_VERSION")) {
        bail!("il backup viene da Skipper {}, più recente di questo ({}): aggiorna prima Skipper", env.version, env!("CARGO_PKG_VERSION"));
    }
    let key = crypto::derive(passphrase, &env.kdf)?;
    let plain = crypto::open(&key, AAD, &env.sealed).map_err(|_| anyhow!("passphrase sbagliata, o file danneggiato"))?;
    let mut json = Vec::new();
    flate2::read::GzDecoder::new(&plain[..]).read_to_end(&mut json).context("backup danneggiato")?;
    let p = serde_json::from_slice(&json).context("contenuto del backup non valido")?;
    Ok((env, p))
}

fn write_private(path: &Path, body: &[u8]) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        o.mode(0o600);
        let mut f = o.open(&tmp).with_context(|| format!("scrittura di {}", tmp.display()))?;
        f.write_all(body)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("scrittura di {}", path.display()))?;
    Ok(())
}

// ---------- The database ----------

/// A temporary file removed when dropped.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temp_in(dir: &Path) -> TempFile {
    TempFile(dir.join(format!("backup-{}.db", uuid::Uuid::new_v4())))
}

async fn connect(path: &Path) -> Result<SqliteConnection> {
    SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path)).await.with_context(|| format!("apertura di {}", path.display()))
}

/// connector.db as it is now, without history, telemetry and the settings of this Mac.
async fn snapshot_db(pool: &SqlitePool, dir: &Path) -> Result<Vec<u8>> {
    let tmp = temp_in(dir);
    sqlx::query("VACUUM INTO ?").bind(tmp.0.to_string_lossy().into_owned()).execute(pool).await.context("copia del DB locale")?;
    let mut c = connect(&tmp.0).await?;
    let tables: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table'").fetch_all(&mut c).await?;
    for t in SKIP_TABLES.iter().filter(|t| tables.iter().any(|x| x == *t)) {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {t}"))).execute(&mut c).await?;
    }
    for k in SKIP_SETTINGS {
        sqlx::query("DELETE FROM settings WHERE key = ?").bind(*k).execute(&mut c).await?;
    }
    sqlx::query("VACUUM").execute(&mut c).await?;
    c.close().await?;
    Ok(std::fs::read(&tmp.0)?)
}

async fn count(c: &mut SqliteConnection, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}"))).fetch_one(c).await.unwrap_or(0)
}

/// Counts and what is missing on this Mac, from a backup's database.
async fn summarize(db: &[u8], dir: &Path) -> Result<Summary> {
    let tmp = temp_in(dir);
    std::fs::write(&tmp.0, db)?;
    let mut c = connect(&tmp.0).await?;
    let mut s = Summary { servers: count(&mut c, "servers").await, resources: count(&mut c, "connections").await, web_pages: count(&mut c, "web_pages").await, logins: count(&mut c, "logins").await, notes: count(&mut c, "notes").await, ..Default::default() };

    let exists = |p: &str| crate::ssh::expand_tilde(p).exists();
    let mut keys: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in sqlx::query("SELECT data FROM servers").fetch_all(&mut c).await? {
        let v: serde_json::Value = serde_json::from_str(row.get::<&str, _>(0)).unwrap_or_default();
        if let Some(path) = v["ssh"]["auth"]["path"].as_str().filter(|_| v["ssh"]["auth"]["type"] == "key")
            && !path.is_empty()
            && !exists(path)
        {
            keys.entry(path.to_string()).or_default().push(v["name"].as_str().unwrap_or("?").to_string());
        }
    }
    for (path, names) in keys {
        s.warnings.push(format!("Chiave SSH {path} non trovata su questo Mac (server {}): copiala nello stesso percorso.", names.join(", ")));
    }
    for row in sqlx::query("SELECT data FROM connections").fetch_all(&mut c).await? {
        let v: serde_json::Value = serde_json::from_str(row.get::<&str, _>(0)).unwrap_or_default();
        if let Some(path) = v["sqlitePath"].as_str().filter(|p| !p.is_empty() && !exists(p)) {
            s.warnings.push(format!("File SQLite {path} non trovato (risorsa {}).", v["name"].as_str().unwrap_or("?")));
        }
    }
    let repo: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'procedures.repo'").fetch_optional(&mut c).await?;
    if let Some(dir) = repo.and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok()).and_then(|v| v["dir"].as_str().map(str::to_string)).filter(|d| !d.is_empty() && !exists(d)) {
        s.warnings.push(format!("Cartella delle procedure {dir} non trovata: Procedure la clona di nuovo alla prima apertura (serve l'accesso al repository)."));
    }
    c.close().await?;
    Ok(s)
}

// ---------- Secrets ----------

/// Every secret Skipper may hold, read once so that the ones still in the old keychain (never
/// needed since the vault came) move into the vault before it is copied.
async fn migrate_all(pool: &SqlitePool) -> Result<()> {
    let ids = |table: &str| sqlx::AssertSqlSafe(format!("SELECT id FROM {table}"));
    let mut accounts: Vec<(String, String)> = vec![];
    for id in sqlx::query_scalar::<_, String>(ids("servers")).fetch_all(pool).await? {
        accounts.push((id.clone(), crate::secrets::SSH_SECRET.into()));
        accounts.push((id, crate::sinlog::units::SUDO_SECRET.into()));
    }
    for id in sqlx::query_scalar::<_, String>(ids("connections")).fetch_all(pool).await? {
        accounts.push((id, crate::secrets::DB_PASSWORD.into()));
    }
    for id in sqlx::query_scalar::<_, String>(ids("logins")).fetch_all(pool).await? {
        accounts.push((id.clone(), "pw".into()));
        accounts.push((id, "note".into()));
    }
    for row in sqlx::query("SELECT id, data FROM api_items").fetch_all(pool).await? {
        let (id, data): (String, String) = (row.get(0), row.get(1));
        let v: serde_json::Value = serde_json::from_str(&data).unwrap_or_default();
        if v["oauth"].is_object() {
            accounts.extend(crate::oauth::KINDS.iter().map(|k| (id.clone(), k.to_string())));
        }
        for var in v["vars"].as_array().into_iter().flatten().filter(|x| x["secret"] == true) {
            if let Some(k) = var["key"].as_str().map(str::trim).filter(|k| !k.is_empty()) {
                accounts.push((id.clone(), crate::api::secret_kind(k)));
            }
        }
    }
    for (a, k) in [("team", "key"), ("team", "ssh"), ("monitor", "ntfy"), ("monitor", "netbird"), ("monitor", "gchat"), ("google", "client"), ("google", "token"), ("connector-mcp", "token")] {
        accounts.push((a.into(), k.into()));
    }
    for (id, kind) in accounts {
        crate::secrets::get(&id, &kind).await.with_context(|| format!("lettura della password {id}:{kind}"))?;
    }
    Ok(())
}

async fn vault() -> Result<std::sync::Arc<crate::vault::Vault>> {
    crate::vault::get().await.ok_or_else(|| anyhow!("la cassaforte delle password non è disponibile (chiave nel portachiavi non letta): riavvia Skipper e riprova"))
}

// ---------- Restore at startup ----------

fn data_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_data_dir().context("cartella dati")
}

async fn read_settings(path: &Path, keys: &[&str]) -> Vec<(String, String)> {
    let Ok(mut c) = connect(path).await else { return vec![] };
    let mut out = vec![];
    for k in keys {
        if let Ok(Some(v)) = sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?").bind(*k).fetch_optional(&mut c).await {
            out.push((k.to_string(), v));
        }
    }
    let _ = c.close().await;
    out
}

/// At startup, before the database is opened: a restored database takes the place of the current
/// one (kept as `connector.db.pre-restore`).
pub async fn apply_pending(dir: &Path) {
    let new = dir.join(PENDING).join(DB);
    if !new.exists() {
        return;
    }
    let cur = dir.join(DB);
    let keep = if cur.exists() { read_settings(&cur, KEEP_LOCAL_SETTINGS).await } else { vec![] };
    let aside = |suffix: &str| {
        let from = dir.join(format!("{DB}{suffix}"));
        let to = dir.join(format!("{DB}.pre-restore{suffix}"));
        let _ = std::fs::remove_file(&to);
        if from.exists()
            && let Err(e) = std::fs::rename(&from, &to)
        {
            log::error!("ripristino: {} non spostato: {e}", from.display());
        }
    };
    for s in ["", "-wal", "-shm", "-journal"] {
        aside(s);
    }
    if let Err(e) = std::fs::rename(&new, &cur) {
        log::error!("ripristino del DB non riuscito: {e}");
        return;
    }
    if !keep.is_empty()
        && let Ok(mut c) = connect(&cur).await
    {
        for (k, v) in keep {
            let _ = sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)").bind(k).bind(v).execute(&mut c).await;
        }
        let _ = c.close().await;
    }
    log::info!("ripristino: DB del backup in uso, il precedente è {DB}.pre-restore");
}

// ---------- Commands ----------

#[tauri::command]
pub async fn backup_export(app: AppHandle, state: State<'_, AppState>, path: String, passphrase: String, ui: BTreeMap<String, String>) -> CmdResult<Summary> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(AppError::other(format!("la passphrase deve avere almeno {MIN_PASSPHRASE} caratteri")));
    }
    // It holds every password: Touch ID (or the Mac's password) as to see one.
    crate::auth::confirm("esportare il backup di Skipper, password comprese".into()).await?;
    let pool = state.store.pool();
    // The vault first: without it every secret would be a keychain prompt of its own.
    let vt = vault().await?;
    migrate_all(pool).await?;
    let (secrets, checked) = tokio::task::spawn_blocking(move || vt.export()).await.map_err(|e| anyhow!("{e}"))??;
    let dir = data_dir(&app)?;
    let db = snapshot_db(pool, &dir).await?;
    let mut summary = summarize(&db, &dir).await?;
    summary.secrets = secrets.len();
    summary.ui_keys = ui.len();
    summary.version = env!("CARGO_PKG_VERSION").into();
    let payload = Payload { db: B64.encode(&db), secrets, checked, ui };
    let body = tokio::task::spawn_blocking(move || seal_payload(&payload, &passphrase, KdfParams::default_new()?)).await.map_err(|e| anyhow!("{e}"))??;
    write_private(Path::new(&path), &body)?;
    Ok(summary)
}

async fn read_backup(path: String, passphrase: String) -> Result<(Envelope, Payload)> {
    let raw = tokio::fs::read(&path).await.with_context(|| format!("lettura di {path}"))?;
    tokio::task::spawn_blocking(move || open_payload(&raw, &passphrase)).await.map_err(|e| anyhow!("{e}"))?
}

/// What a backup holds and what will be missing on this Mac; changes nothing.
#[tauri::command]
pub async fn backup_inspect(app: AppHandle, path: String, passphrase: String) -> CmdResult<Summary> {
    let (env, p) = read_backup(path, passphrase).await?;
    let db = B64.decode(&p.db).context("backup danneggiato")?;
    let mut s = summarize(&db, &data_dir(&app)?).await?;
    s.secrets = p.secrets.len();
    s.ui_keys = p.ui.len();
    s.version = env.version;
    s.created = env.created;
    Ok(s)
}

/// Replaces everything with the backup: the secrets now, the database at the next start
/// (`backup_relaunch`), the preferences right after it (`backup_take_ui`).
#[tauri::command]
pub async fn backup_restore(app: AppHandle, path: String, passphrase: String) -> CmdResult<()> {
    let (_, p) = read_backup(path, passphrase).await?;
    let db = B64.decode(&p.db).context("backup danneggiato")?;
    let dir = data_dir(&app)?;
    let vt = vault().await?;
    tokio::task::spawn_blocking(move || stage_restore(&dir, &vt, p, &db)).await.map_err(|e| anyhow!("{e}"))??;
    crate::secrets::forget_cache();
    Ok(())
}

/// The database and the preferences into `restore-pending/`, the secrets into the vault (the
/// current file kept as `.pre-restore`). On error nothing stays pending.
fn stage_restore(dir: &Path, vt: &crate::vault::Vault, p: Payload, db: &[u8]) -> Result<()> {
    let pending = dir.join(PENDING);
    std::fs::create_dir_all(&pending).context("cartella del ripristino")?;
    let staged = (|| -> Result<()> {
        write_private(&pending.join(UI), &serde_json::to_vec(&p.ui)?)?;
        write_private(&pending.join(DB), db)?;
        let cur = vt.path();
        if cur.exists() {
            std::fs::copy(cur, cur.with_extension("vault.pre-restore")).context("copia della cassaforte attuale")?;
        }
        vt.replace_all(p.secrets, p.checked)
    })();
    if staged.is_err() {
        let _ = std::fs::remove_dir_all(&pending);
    }
    staged
}

/// The preferences of a restore, once its database is in use (then its folder goes away).
fn take_ui(dir: &Path) -> Result<Option<BTreeMap<String, String>>> {
    let pending = dir.join(PENDING);
    let ui = pending.join(UI);
    if !ui.exists() || pending.join(DB).exists() {
        return Ok(None);
    }
    let v = serde_json::from_slice(&std::fs::read(&ui).context("preferenze del backup")?).context("preferenze del backup")?;
    let _ = std::fs::remove_dir_all(&pending);
    Ok(Some(v))
}

#[tauri::command]
pub async fn backup_relaunch(app: AppHandle) -> CmdResult<()> {
    crate::relaunch::relaunch(&app);
    Ok(())
}

/// The preferences of a restored backup, once (then the folder of the restore goes away).
#[tauri::command]
pub async fn backup_take_ui(app: AppHandle) -> CmdResult<Option<BTreeMap<String, String>>> {
    Ok(take_ui(&data_dir(&app)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("backup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn kdf() -> KdfParams {
        KdfParams::new(1024, 1, 1).unwrap()
    }

    #[test]
    fn seal_open_and_wrong_passphrase() {
        let mut p = Payload { db: B64.encode(b"db"), ..Default::default() };
        p.secrets.insert("s1:ssh".into(), "segreto".into());
        p.checked.insert("s2:ssh".into());
        p.ui.insert("connector:settings".into(), "{}".into());
        let raw = seal_payload(&p, "passphrase lunga", kdf()).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("segreto"), "encrypted");
        let (env, back) = open_payload(&raw, "passphrase lunga").unwrap();
        assert_eq!(back, p);
        assert_eq!(env.version, env!("CARGO_PKG_VERSION"));
        assert!(open_payload(&raw, "un'altra passphrase").unwrap_err().to_string().contains("passphrase sbagliata"));
        assert!(seal_payload(&p, "corta", kdf()).is_err());
        assert!(open_payload(b"{}", "x").is_err());
    }

    fn vault_key(b: u8) -> crate::team::crypto::TeamKey {
        crate::team::crypto::TeamKey::from_b64(&B64.encode([b; 32])).unwrap()
    }

    #[tokio::test]
    async fn export_then_restore_on_another_mac() {
        // This Mac: a server with its password in the vault, a preference, some history.
        let here = dir();
        let store = crate::store::Store::open(&here.join(DB)).await.unwrap();
        sqlx::query("INSERT INTO servers (id, data) VALUES ('s1', '{\"id\":\"s1\",\"name\":\"Initech\"}')").execute(store.pool()).await.unwrap();
        let mine = crate::vault::Vault::open(here.join("secrets.vault"), vault_key(1)).unwrap();
        mine.set("s1:ssh", "segreto").unwrap();
        let (secrets, checked) = mine.export().unwrap();
        let db = snapshot_db(store.pool(), &here).await.unwrap();
        let ui = BTreeMap::from([("connector:settings".to_string(), "{\"pinned\":[\"s1#terminal\"]}".to_string())]);
        let raw = seal_payload(&Payload { db: B64.encode(&db), secrets, checked, ui: ui.clone() }, "passphrase lunga", kdf()).unwrap();

        // The new Mac: its own vault key, an old password that must go.
        let there = dir();
        let theirs = crate::vault::Vault::open(there.join("secrets.vault"), vault_key(2)).unwrap();
        theirs.set("old:db", "vecchia").unwrap();
        let (_, p) = open_payload(&raw, "passphrase lunga").unwrap();
        let db = B64.decode(&p.db).unwrap();
        stage_restore(&there, &theirs, p, &db).unwrap();
        assert!(there.join("secrets.vault.pre-restore").exists());
        let v = crate::vault::Vault::open(there.join("secrets.vault"), vault_key(2)).unwrap();
        assert_eq!(v.lookup("s1:ssh"), crate::vault::Lookup::Found("segreto".into()));
        assert_eq!(v.lookup("old:db"), crate::vault::Lookup::Absent);
        // Preferences only once the database is in use.
        assert_eq!(take_ui(&there).unwrap(), None);
        apply_pending(&there).await;
        assert_eq!(take_ui(&there).unwrap(), Some(ui));
        assert!(!there.join(PENDING).exists());
        assert_eq!(take_ui(&there).unwrap(), None);
        let mut c = connect(&there.join(DB)).await.unwrap();
        assert_eq!(count(&mut c, "servers").await, 1);
        c.close().await.unwrap();
    }

    #[test]
    fn failed_restore_leaves_nothing_pending() {
        let there = dir();
        // A vault whose key does not open its file: replace_all fails.
        crate::vault::Vault::open(there.join("secrets.vault"), vault_key(3)).unwrap().set("a:db", "x").unwrap();
        let wrong = crate::vault::Vault::open(there.join("other.vault"), vault_key(4)).unwrap();
        std::fs::copy(there.join("secrets.vault"), there.join("other.vault")).unwrap();
        assert!(stage_restore(&there, &wrong, Payload::default(), b"db").is_err());
        assert!(!there.join(PENDING).exists());
    }

    #[test]
    fn newer_backup_refused() {
        let p = Payload::default();
        let raw = seal_payload(&p, "passphrase lunga", kdf()).unwrap();
        let mut env: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        env["version"] = "999.0.0".into();
        let err = open_payload(&serde_json::to_vec(&env).unwrap(), "passphrase lunga").unwrap_err().to_string();
        assert!(err.contains("più recente"), "{err}");
    }

    #[tokio::test]
    async fn snapshot_leaves_out_history_and_restore_swaps_at_start() {
        let d = dir();
        let store = crate::store::Store::open(&d.join(DB)).await.unwrap();
        let pool = store.pool();
        sqlx::query("INSERT INTO servers (id, data) VALUES ('s1', ?)")
            .bind(r#"{"id":"s1","name":"Initech","ssh":{"host":"h","port":22,"user":"u","auth":{"type":"key","path":"/non/esiste/id_ed25519"}}}"#)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO settings (key, value) VALUES ('netblock.applied', 'qui'), ('team', 'tenuto')").execute(pool).await.unwrap();
        sqlx::query("INSERT INTO query_history (conn_id, sql) VALUES ('c', 'select 1')").execute(pool).await.unwrap();
        let db = snapshot_db(pool, &d).await.unwrap();
        let s = summarize(&db, &d).await.unwrap();
        assert_eq!(s.servers, 1);
        assert!(s.warnings.iter().any(|w| w.contains("/non/esiste/id_ed25519") && w.contains("Initech")), "{:?}", s.warnings);
        let tmp = temp_in(&d);
        std::fs::write(&tmp.0, &db).unwrap();
        let mut c = connect(&tmp.0).await.unwrap();
        assert_eq!(count(&mut c, "query_history").await, 0);
        let kept: Vec<String> = sqlx::query_scalar("SELECT key FROM settings ORDER BY key").fetch_all(&mut c).await.unwrap();
        assert_eq!(kept, vec!["team".to_string()]);
        c.close().await.unwrap();
        drop(tmp);
        // No temporary files left behind.
        assert!(std::fs::read_dir(&d).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with("backup-")));

        // Another Mac: its own netblock state stays, everything else comes from the backup.
        let other = dir();
        let theirs = crate::store::Store::open(&other.join(DB)).await.unwrap();
        sqlx::query("INSERT INTO settings (key, value) VALUES ('netblock.applied', 'loro'), ('team', 'loro')").execute(theirs.pool()).await.unwrap();
        theirs.pool().close().await;
        std::fs::create_dir_all(other.join(PENDING)).unwrap();
        std::fs::write(other.join(PENDING).join(DB), &db).unwrap();
        apply_pending(&other).await;
        assert!(other.join(format!("{DB}.pre-restore")).exists());
        assert!(!other.join(PENDING).join(DB).exists());
        let mut c = connect(&other.join(DB)).await.unwrap();
        let get = |k: &'static str| sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?").bind(k);
        assert_eq!(get("team").fetch_one(&mut c).await.unwrap(), "tenuto");
        assert_eq!(get("netblock.applied").fetch_one(&mut c).await.unwrap(), "loro");
        assert_eq!(count(&mut c, "servers").await, 1);
        c.close().await.unwrap();
        // Nothing pending: nothing happens.
        apply_pending(&other).await;
        assert!(other.join(DB).exists());
    }
}
