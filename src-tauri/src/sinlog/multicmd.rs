//! The same shell command on the SSH servers of several connections (output collected, not interactive).
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::manager::AppState;

/// Bytes kept of stdout and stderr each (the end, where errors usually are).
const MAX_OUT: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecResult {
    pub id: String,
    pub name: String,
    /// The command as run (`{app}` expanded).
    pub command: String,
    pub exit_code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub elapsed_ms: u128,
    pub error: Option<String>,
}

/// `{app}` → the connection's Laravel path, "." when unset (same rule as the terminal quick commands).
pub fn expand(command: &str, app_path: Option<&str>) -> String {
    let app = app_path.map(|p| p.trim().trim_end_matches('/')).filter(|p| !p.is_empty()).unwrap_or(".");
    command.replace("{app}", app)
}

/// `{app:nome}` → the folder of the server's app with that name (case ignored); an app the
/// server doesn't have is an error, so the command doesn't run in the wrong place.
pub fn expand_named(command: &str, apps: &[crate::model::LaravelAppDef]) -> anyhow::Result<String> {
    let mut out = String::new();
    let mut rest = command;
    while let Some(i) = rest.find("{app:") {
        let Some(j) = rest[i..].find('}') else { break };
        let name = rest[i + 5..i + j].trim();
        let Some(a) = apps.iter().find(|a| a.name.eq_ignore_ascii_case(name)) else {
            let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
            anyhow::bail!("nessuna app Laravel «{name}» su questo server (app: {})", if names.is_empty() { "nessuna".to_string() } else { names.join(", ") });
        };
        out.push_str(&rest[..i]);
        out.push_str(&a.path);
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Keeps the last `max` bytes on a char boundary.
pub fn tail(s: String, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut start = s.len() - max;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    (s[start..].to_string(), true)
}

async fn exec_one(state: &AppState, id: String, command: &str, timeout: Duration) -> ExecResult {
    let t = Instant::now();
    let mut r = ExecResult {
        id: id.clone(),
        name: id.clone(),
        command: command.to_string(),
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        truncated: false,
        elapsed_ms: 0,
        error: None,
    };
    let run = async {
        let (config, target) = state.ssh_target(&id).await?;
        r.name = config.label();
        r.command = expand(command, config.app_path.as_deref());
        if r.command.contains("{app:") {
            let server = state.store.get_server(if config.server_id.is_empty() { &config.id } else { &config.server_id }).await?;
            let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
            r.command = expand_named(&r.command, &server.laravel_apps(&resources))?;
        }
        state.ssh.get(&target).await?.exec(&r.command).await
    };
    match tokio::time::timeout(timeout, run).await {
        Ok(Ok(out)) => {
            let (o, t1) = tail(out.stdout, MAX_OUT);
            let (e, t2) = tail(out.stderr, MAX_OUT);
            r.stdout = o;
            r.stderr = e;
            r.truncated = t1 || t2;
            r.exit_code = out.exit_code;
        }
        Ok(Err(e)) => r.error = Some(format!("{e:#}")),
        Err(_) => r.error = Some(format!("interrotto dopo {} s (i comandi che non finiscono, come tail -f, vanno lanciati nel terminale)", timeout.as_secs())),
    }
    r.elapsed_ms = t.elapsed().as_millis();
    r
}

/// Runs `command` on every connection, 4 at a time; results in the order of `ids`.
pub async fn multi_exec(state: &AppState, ids: Vec<String>, command: String, timeout_secs: u64) -> Vec<ExecResult> {
    use futures::StreamExt;
    let timeout = Duration::from_secs(timeout_secs.clamp(5, 600));
    let jobs: Vec<_> = ids.into_iter().map(|id| exec_one(state, id, &command, timeout)).collect();
    futures::stream::iter(jobs).buffered(4).collect().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_app() {
        assert_eq!(expand("php {app}/artisan queue:restart", Some("/var/www/sinlog/")), "php /var/www/sinlog/artisan queue:restart");
        assert_eq!(expand("ls {app}", None), "ls .");
        assert_eq!(expand("ls {app}", Some("  ")), "ls .");
    }

    #[test]
    fn tail_keeps_the_end() {
        assert_eq!(tail("abcdef".into(), 10), ("abcdef".to_string(), false));
        assert_eq!(tail("abcdef".into(), 3), ("def".to_string(), true));
        // Never splits a multi-byte char.
        assert_eq!(tail("aèb".into(), 2), ("b".to_string(), true));
    }
}
