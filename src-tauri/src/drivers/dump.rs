//! Dump / restore with the native tools (mysqldump, pg_dump, mysql, psql), run on the
//! SSH server (optionally inside a Docker container) or locally without SSH.
//!
//! The DB password never appears on a command line: it is the first line of stdin,
//! read into MYSQL_PWD / PGPASSWORD by the shell, and `docker exec -e VAR` (without a
//! value) copies it from the environment.
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use super::OpenConnection;
use crate::jobs::Progress;
use crate::model::{ConnectionConfig, DbKind, ResolvedSecrets};
use crate::ssh::{local_exec_stream, SshPool, StreamExit};

const FAIL_MARK: &str = "__CONNECTOR_FAIL__";

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DumpMode {
    #[default]
    Full,
    SchemaOnly,
    DataOnly,
}

/// Output file format. SQL is always gzip-compressed on the wire; `Sql` is
/// decompressed locally while writing.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DumpFormat {
    #[default]
    SqlGz,
    Sql,
    /// .zip with one CSV per table (data only).
    CsvZip,
    /// .zip with one JSON array per table (data only).
    JsonZip,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DumpRequest {
    #[serde(default)]
    pub format: DumpFormat,
    /// CSV field separator.
    #[serde(default)]
    pub separator: Option<String>,
    /// MySQL database / Postgres schema (Postgres dumps the configured database).
    pub schema: String,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub mode: DumpMode,
    /// Run the tool inside this Docker container on the server (e.g. "mysql").
    pub container: Option<String>,
    #[serde(default)]
    pub routines: bool,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRequest {
    pub schema: String,
    pub container: Option<String>,
    pub path: String,
}

/// POSIX single-quote escaping.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn join(args: &[String]) -> String {
    args.iter().map(|a| sh_quote(a)).collect::<Vec<_>>().join(" ")
}

fn container(c: &Option<String>) -> Option<&str> {
    c.as_deref().map(str::trim).filter(|c| !c.is_empty())
}

/// Host/port the tool connects to: inside a container the server is local to it.
fn endpoint(cfg: &ConnectionConfig, in_docker: bool) -> (String, u16) {
    if in_docker {
        return ("127.0.0.1".into(), cfg.kind.default_port());
    }
    let host = if cfg.host.is_empty() { "127.0.0.1".into() } else { cfg.host.clone() };
    let port = if cfg.port == 0 { cfg.kind.default_port() } else { cfg.port };
    (host, port)
}

fn pw_var(kind: DbKind) -> &'static str {
    if kind == DbKind::Postgres { "PGPASSWORD" } else { "MYSQL_PWD" }
}

/// Wraps the tool script so it runs in the container (or directly).
fn runner(kind: DbKind, container: Option<&str>, script: &str, stdin: bool, tag: &str) -> String {
    match container {
        // The PID file lets a second exec stop the tool if the client goes away:
        // closing the docker CLI does not stop a process started with `docker exec`.
        Some(c) => {
            let script = format!("echo $$ > /tmp/{tag}.pid; {script}");
            format!("docker exec {}-e {} {} sh -c {}", if stdin { "-i " } else { "" }, pw_var(kind), sh_quote(c), sh_quote(&script))
        }
        None => format!("sh -c {}", sh_quote(script)),
    }
}

/// Shell snippet that puts the path of `tool` in `$T`: PATH first, then the folders
/// where the packages install it without linking it in PATH (Debian/Ubuntu
/// /usr/lib/postgresql/N/bin, RHEL /usr/pgsql-N/bin), newest version first. If it is
/// missing it exits with 127 and says what to do, instead of `sh: exec: psql: not found`.
fn find_tool(tool: &str, in_docker: bool) -> String {
    let dirs: &[&str] = if tool.starts_with("pg_") || tool == "psql" {
        &["/usr/lib/postgresql/*/bin", "/usr/pgsql-*/bin", "/usr/local/pgsql/bin"]
    } else {
        &["/usr/local/mysql/bin"]
    };
    let cands = dirs.iter().map(|d| format!("{d}/{tool}")).collect::<Vec<_>>().join(" ");
    let hint = if in_docker {
        "il container non ha il client: indica quello del database".to_string()
    } else {
        let pkg = if tool.starts_with("pg_") || tool == "psql" { "postgresql-client" } else { "il client MySQL/MariaDB" };
        format!("installa {pkg} sul server oppure, se il database gira in Docker, indica il container nel campo «Container Docker»")
    };
    let msg = format!("{tool} non trovato{}: {hint}", if in_docker { " nel container" } else { "" });
    format!(
        "T=$(command -v {tool} 2>/dev/null); if [ -z \"$T\" ]; then b=-1; for c in {cands}; do [ -x \"$c\" ] || continue; v=${{c%/bin/*}}; v=${{v##*[/-]}}; v=${{v%%.*}}; case $v in ''|*[!0-9]*) v=0;; esac; if [ \"$v\" -gt \"$b\" ]; then b=$v; T=$c; fi; done; fi; [ -n \"$T\" ] || {{ echo {} >&2; exit 127; }}; ",
        sh_quote(&msg)
    )
}

fn database(cfg: &ConnectionConfig, schema: &str) -> Result<String> {
    let db = match cfg.kind {
        DbKind::Mysql => schema.to_string(),
        _ => cfg.database.clone().unwrap_or_default(),
    };
    if db.is_empty() {
        bail!("database non specificato");
    }
    Ok(db)
}

/// Postgres connections may leave the database empty: the driver then connects to the
/// one named like the user. The external tools need it explicitly, so ask the server.
async fn tool_config(open: &OpenConnection) -> Result<std::borrow::Cow<'_, ConnectionConfig>> {
    let cfg = &open.config;
    if cfg.kind != DbKind::Postgres || cfg.database.as_deref().is_some_and(|d| !d.is_empty()) {
        return Ok(std::borrow::Cow::Borrowed(cfg));
    }
    let super::DbHandle::Postgres(pg) = &open.handle else { bail!("connessione non PostgreSQL") };
    let db: String = sqlx::query_scalar("SELECT current_database()::text").fetch_one(pg).await.context("lettura del database corrente")?;
    let mut c = cfg.clone();
    c.database = Some(db);
    Ok(std::borrow::Cow::Owned(c))
}

pub fn dump_command(cfg: &ConnectionConfig, req: &DumpRequest, tag: &str) -> Result<String> {
    let c = container(&req.container);
    let (host, port) = endpoint(cfg, c.is_some());
    let db = database(cfg, &req.schema)?;
    let script = match cfg.kind {
        DbKind::Mysql => {
            let mut a: Vec<String> = [
                "--single-transaction",
                "--quick",
                "--no-tablespaces",
                "--hex-blob",
                "--default-character-set=utf8mb4",
            ]
            .map(String::from)
            .to_vec();
            if req.routines {
                a.push("--routines".into());
            }
            match req.mode {
                DumpMode::Full => {}
                DumpMode::SchemaOnly => a.push("--no-data".into()),
                DumpMode::DataOnly => a.extend(["--no-create-info".into(), "--skip-triggers".into()]),
            }
            a.extend(["-h".into(), host, "-P".into(), port.to_string(), "-u".into(), cfg.username.clone(), db]);
            a.extend(req.tables.iter().cloned());
            // GTID statements break restores onto other servers; MariaDB's client lacks the flag.
            format!(
                "{}G=; case \"$(\"$T\" --help 2>/dev/null)\" in *--set-gtid-purged*) G=--set-gtid-purged=OFF;; esac; exec \"$T\" $G {}",
                find_tool("mysqldump", c.is_some()),
                join(&a)
            )
        }
        DbKind::Postgres => {
            let mut a: Vec<String> = vec!["--no-owner".into(), "--no-privileges".into()];
            match req.mode {
                DumpMode::Full => {}
                DumpMode::SchemaOnly => a.push("--schema-only".into()),
                DumpMode::DataOnly => a.push("--data-only".into()),
            }
            if req.tables.is_empty() {
                if !req.schema.is_empty() {
                    a.extend(["-n".into(), format!("\"{}\"", req.schema.replace('"', "\"\""))]);
                }
            } else {
                for t in &req.tables {
                    a.extend(["-t".into(), format!("\"{}\".\"{}\"", req.schema.replace('"', "\"\""), t.replace('"', "\"\""))]);
                }
            }
            a.extend(["-h".into(), host, "-p".into(), port.to_string(), "-U".into(), cfg.username.clone(), "-d".into(), db]);
            format!("{}exec \"$T\" {}", find_tool("pg_dump", c.is_some()), join(&a))
        }
        _ => bail!("dump con strumenti esterni non disponibile per {:?}", cfg.kind),
    };
    let var = pw_var(cfg.kind);
    Ok(format!(
        "IFS= read -r {var}; export {var}; {{ {} || echo \"{FAIL_MARK} $?\" >&2; }} | gzip -c",
        runner(cfg.kind, c, &script, false, tag)
    ))
}

pub fn restore_command(cfg: &ConnectionConfig, req: &RestoreRequest, gz: bool, tag: &str) -> Result<String> {
    let c = container(&req.container);
    let (host, port) = endpoint(cfg, c.is_some());
    let db = database(cfg, &req.schema)?;
    let script = match cfg.kind {
        DbKind::Mysql => {
            let a = vec![
                "--default-character-set=utf8mb4".into(),
                "-h".into(),
                host,
                "-P".into(),
                port.to_string(),
                "-u".into(),
                cfg.username.clone(),
                db,
            ];
            format!("{}exec \"$T\" {}", find_tool("mysql", c.is_some()), join(&a))
        }
        DbKind::Postgres => {
            let a = vec![
                "-X".into(),
                "-q".into(),
                "-v".into(),
                "ON_ERROR_STOP=1".into(),
                "-h".into(),
                host,
                "-p".into(),
                port.to_string(),
                "-U".into(),
                cfg.username.clone(),
                "-d".into(),
                db,
            ];
            format!("{}exec \"$T\" {}", find_tool("psql", c.is_some()), join(&a))
        }
        _ => bail!("ripristino non disponibile per {:?}", cfg.kind),
    };
    let var = pw_var(cfg.kind);
    let decomp = if gz { "gzip -dc" } else { "cat" };
    Ok(format!(
        "IFS= read -r {var}; export {var}; {{ {decomp} || echo \"{FAIL_MARK} input\" >&2; }} | {}",
        runner(cfg.kind, c, &script, true, tag)
    ))
}

async fn run_stream<R, F>(
    pool: &SshPool,
    open: &OpenConnection,
    cmd: &str,
    stdin: R,
    sink: F,
    cancel: &CancellationToken,
) -> Result<StreamExit>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    F: FnMut(&[u8]) -> Result<()>,
{
    match &open.ssh {
        Some(t) => pool.get(t).await?.exec_stream(cmd, stdin, sink, cancel).await,
        None => local_exec_stream(cmd, stdin, sink, cancel).await,
    }
}

/// stderr minus the failure marker and well-known noise.
fn warnings(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|l| !l.contains(FAIL_MARK) && !l.contains("Using a password") && !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_exit(exit: &StreamExit, what: &str) -> Result<()> {
    // No exit status = transport dropped or process killed: the output is incomplete.
    if exit.exit_code.is_none() {
        let w = warnings(&exit.stderr);
        bail!("{what} interrotto: connessione chiusa prima della fine{}", if w.is_empty() { String::new() } else { format!(":\n{w}") });
    }
    if exit.stderr.contains(FAIL_MARK) || exit.exit_code != Some(0) {
        let w = warnings(&exit.stderr);
        let code = exit.exit_code.map_or("?".to_string(), |c| c.to_string());
        bail!("{what} non riuscito (codice {code}){}", if w.is_empty() { String::new() } else { format!(":\n{w}") });
    }
    Ok(())
}

/// Stops (on failure/cancel) the tool started in `container` and removes its PID file.
pub fn container_cleanup_command(container: &str, tag: &str, kill: bool) -> String {
    let script = if kill {
        format!("p=$(cat /tmp/{tag}.pid 2>/dev/null) && kill $p 2>/dev/null; rm -f /tmp/{tag}.pid")
    } else {
        format!("rm -f /tmp/{tag}.pid")
    };
    format!("docker exec {} sh -c {}", sh_quote(container), sh_quote(&script))
}

async fn container_cleanup(pool: &SshPool, open: &OpenConnection, container: Option<&str>, tag: &str, kill: bool) {
    let Some(c) = container else { return };
    let cmd = container_cleanup_command(c, tag, kill);
    let never = CancellationToken::new();
    let fut = run_stream(pool, open, &cmd, tokio::io::empty(), |_| Ok(()), &never);
    let _ = tokio::time::timeout(Duration::from_secs(15), fut).await;
}

fn new_tag() -> String {
    format!("skipper-{}", uuid::Uuid::new_v4().simple())
}

/// Dump destination: the gzip stream as received, or decompressed on the fly.
enum Out {
    Raw(std::io::BufWriter<std::fs::File>),
    Gunzip(flate2::write::GzDecoder<std::io::BufWriter<std::fs::File>>),
}

impl Out {
    fn write_all(&mut self, b: &[u8]) -> std::io::Result<()> {
        match self {
            Out::Raw(w) => w.write_all(b),
            Out::Gunzip(w) => w.write_all(b),
        }
    }
    /// Flushes; for the decompressor also checks the gzip trailer (CRC + length).
    fn finish(&mut self) -> std::io::Result<()> {
        match self {
            Out::Raw(w) => w.flush(),
            Out::Gunzip(w) => {
                w.try_finish()?;
                w.get_mut().flush()
            }
        }
    }
}

fn part_path(path: &std::path::Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// Dumps to `req.path` (gzip SQL, or a SQLite file copy). Returns warnings.
pub async fn dump(
    pool: &SshPool,
    open: &OpenConnection,
    secrets: &ResolvedSecrets,
    req: &DumpRequest,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<String> {
    let path = PathBuf::from(&req.path);
    let part = part_path(&path);
    if open.config.kind == DbKind::Sqlite {
        // Consistent snapshot even while the file is in use.
        let super::DbHandle::Sqlite(pool) = &open.handle else { bail!("connessione non SQLite") };
        let _ = std::fs::remove_file(&part);
        sqlx::query("VACUUM INTO ?").bind(part.to_string_lossy().into_owned()).execute(pool).await?;
        std::fs::rename(&part, &path)?;
        p.bytes = std::fs::metadata(&path)?.len();
        return Ok(String::new());
    }
    let tag = new_tag();
    let cmd = dump_command(&*tool_config(open).await?, req, &tag)?;
    let raw = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&part).with_context(|| format!("creazione {}", part.display()))?);
    let mut file = if req.format == DumpFormat::Sql { Out::Gunzip(flate2::write::GzDecoder::new(raw)) } else { Out::Raw(raw) };
    let stdin = std::io::Cursor::new(format!("{}\n", secrets.db_password.clone().unwrap_or_default()).into_bytes());
    let result = run_stream(
        pool,
        open,
        &cmd,
        stdin,
        |chunk| {
            file.write_all(chunk)?;
            p.bytes += chunk.len() as u64;
            p.tick();
            Ok(())
        },
        &cancel,
    )
    .await
    .and_then(|exit| {
        check_exit(&exit, "dump")?;
        file.finish()?;
        if p.bytes < 20 {
            bail!("dump vuoto{}", {
                let w = warnings(&exit.stderr);
                if w.is_empty() { String::new() } else { format!(":\n{w}") }
            });
        }
        Ok(warnings(&exit.stderr))
    });
    drop(file);
    container_cleanup(pool, open, container(&req.container), &tag, result.is_err()).await;
    match result {
        Ok(w) => {
            std::fs::rename(&part, &path)?;
            Ok(w)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Feeds a .sql or .sql.gz file to mysql/psql. Returns warnings.
pub async fn restore(
    pool: &SshPool,
    open: &OpenConnection,
    secrets: &ResolvedSecrets,
    req: &RestoreRequest,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<String> {
    if open.config.kind == DbKind::Sqlite {
        bail!("per SQLite sostituisci il file del database con la copia");
    }
    let mut f = tokio::fs::File::open(&req.path).await.with_context(|| format!("apertura {}", req.path))?;
    let size = f.metadata().await?.len();
    let mut magic = [0u8; 2];
    let n = f.read(&mut magic).await?;
    let gz = n == 2 && magic == [0x1f, 0x8b];
    let f = tokio::fs::File::open(&req.path).await?;
    let tag = new_tag();
    let cmd = restore_command(&*tool_config(open).await?, req, gz, &tag)?;
    let r = restore_inner(pool, open, secrets, f, size, &cmd, cancel, p).await;
    container_cleanup(pool, open, container(&req.container), &tag, r.is_err()).await;
    r
}

#[allow(clippy::too_many_arguments)]
async fn restore_inner(
    pool: &SshPool,
    open: &OpenConnection,
    secrets: &ResolvedSecrets,
    f: tokio::fs::File,
    size: u64,
    cmd: &str,
    cancel: CancellationToken,
    p: &mut Progress,
) -> Result<String> {

    let sent = Arc::new(AtomicU64::new(0));
    let counting = CountingReader { inner: f, n: sent.clone() };
    let pw = std::io::Cursor::new(format!("{}\n", secrets.db_password.clone().unwrap_or_default()).into_bytes());
    let stdin = tokio::io::AsyncReadExt::chain(pw, counting);

    p.total = Some(size);
    let mut output = Vec::new();
    let exit = {
    let fut = run_stream(
        pool,
        open,
        cmd,
        stdin,
        |chunk| {
            if output.len() < 64 * 1024 {
                output.extend_from_slice(chunk);
            }
            Ok(())
        },
        &cancel,
    );
    tokio::pin!(fut);
    let mut tick = tokio::time::interval(Duration::from_millis(300));
    loop {
        tokio::select! {
            r = &mut fut => break r?,
            _ = tick.tick() => {
                p.bytes = sent.load(Ordering::Relaxed);
                p.send(None);
            }
        }
    }
    };
    p.bytes = sent.load(Ordering::Relaxed);
    check_exit(&exit, "ripristino")?;
    let mut w = warnings(&exit.stderr);
    let out = String::from_utf8_lossy(&output);
    if !out.trim().is_empty() {
        w = format!("{w}\n{}", out.trim()).trim().to_string();
    }
    Ok(w)
}

struct CountingReader<R> {
    inner: R,
    n: Arc<AtomicU64>,
}

impl<R: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for CountingReader<R> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = (buf.filled().len() - before) as u64;
        self.n.fetch_add(n, Ordering::Relaxed);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(kind: DbKind) -> ConnectionConfig {
        ConnectionConfig {
            id: "x".into(),
            server_id: String::new(),
            server_name: String::new(),
            name: "x".into(),
            kind,
            group: String::new(),
            color: None,
            production: false,
            tags: vec![],
            host: "db".into(),
            port: 0,
            username: "o'neil".into(),
            database: Some("app".into()),
            sqlite_path: None,
            redis_db: None,
            tls_insecure: None,
            ssh: None,
            notes: String::new(),
        app_path: None,
        start_path: None,
        s3: None,
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
        }
    }

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("a'b"), "'a'\"'\"'b'");
    }

    #[test]
    fn mysql_docker_dump() {
        let req = DumpRequest {
            format: DumpFormat::SqlGz,
            separator: None,
            schema: "sin log".into(),
            tables: vec!["jobs".into()],
            mode: DumpMode::DataOnly,
            container: Some("mysql".into()),
            routines: true,
            path: String::new(),
        };
        let c = dump_command(&cfg(DbKind::Mysql), &req, "tag1").unwrap();
        assert!(c.starts_with("IFS= read -r MYSQL_PWD; export MYSQL_PWD; { docker exec -e MYSQL_PWD 'mysql' sh -c "), "{c}");
        assert!(c.ends_with("| gzip -c"));
        // Inside the container the tool talks to the local server.
        assert!(c.contains("'\"'\"'127.0.0.1'\"'\"'"), "{c}");
        assert!(c.contains("--no-create-info"));
        assert!(!c.contains("-i "));
        assert!(c.contains("echo $$ > /tmp/tag1.pid"));
    }

    #[test]
    fn missing_exit_status_is_failure() {
        let exit = |code: Option<u32>, err: &str| StreamExit { stderr: err.into(), exit_code: code };
        assert!(check_exit(&exit(Some(0), ""), "dump").is_ok());
        assert!(check_exit(&exit(None, ""), "dump").is_err());
        assert!(check_exit(&exit(Some(2), ""), "dump").is_err());
        assert!(check_exit(&exit(Some(0), "__CONNECTOR_FAIL__ 1"), "dump").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn tool_lookup_runs_in_sh() {
        let run = |path: &str| {
            let script = format!("{}echo \"$T\"", find_tool("psql", false));
            std::process::Command::new("/bin/sh").arg("-c").arg(script).env("PATH", path).output().unwrap()
        };
        // Missing: exit 127 with an explanation instead of «exec: psql: not found». Not where a
        // PostgreSQL is installed in the fixed folders (the GitHub runners have one).
        if !std::path::Path::new("/usr/lib/postgresql").exists() {
            let out = run("/nonexistent");
            assert_eq!(out.status.code(), Some(127));
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains("psql non trovato") && err.contains("Container Docker"), "{err}");
        }
        // On PATH: used as is.
        let dir = std::env::temp_dir().join(format!("connector-psql-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("psql");
        std::fs::write(&fake, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = run(&dir.to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), fake.to_string_lossy());
    }

    #[test]
    fn pg_restore_direct() {
        let req = RestoreRequest { schema: "public".into(), container: None, path: String::new() };
        let c = restore_command(&cfg(DbKind::Postgres), &req, true, "tag1").unwrap();
        assert!(c.starts_with("IFS= read -r PGPASSWORD; export PGPASSWORD; { gzip -dc ||"), "{c}");
        assert!(c.contains("ON_ERROR_STOP=1"));
        assert!(c.contains("app"));
    }
}
