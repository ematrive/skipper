//! Starting an agent on the server with Skipper's MCP already configured, for this session
//! only: nothing is added to the agent's own configuration files.
//!
//! The token goes in a 600 file under ~/.cache/skipper (written through stdin, never on a
//! command line) and is read by the launch command into CONNECTOR_MCP_TOKEN; the files are
//! removed when the session ends.
use anyhow::{bail, Result};
use serde::Serialize;

use super::secrets::{self, Project};
use crate::ssh::SshSession;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    /// `opencode` | `codex` | `claude`.
    pub agent: String,
    /// First line of `--version`; None = not found on the server.
    pub version: Option<String>,
    /// Latest release (npm registry, read from this Mac); None = unknown (offline).
    pub latest: Option<String>,
    /// The installed version is older than `latest`.
    pub outdated: bool,
    /// Official command that installs it (typed in a terminal, run by the user).
    pub install: String,
    /// … and the one that updates it.
    pub update: String,
}

pub const AGENTS: &[(&str, &str)] = &[("opencode", "OpenCode"), ("codex", "Codex"), ("claude", "Claude Code")];

/// Folders where the agents usually live, for a non-interactive shell's PATH.
const EXTRA_PATH: &str = "$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.npm-global/bin:$HOME/.bun/bin:$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin";

/// PATH of a non-interactive shell with the usual agent folders (nvm included), exported.
fn path_setup() -> String {
    format!("PATH=\"$PATH:{EXTRA_PATH}\"; for d in \"$HOME\"/.nvm/versions/node/*/bin; do [ -d \"$d\" ] && PATH=\"$PATH:$d\"; done; export PATH;")
}

/// A Unix user name for `sudo -u` (the dedicated agents' user).
pub fn valid_user(u: &str) -> bool {
    !u.is_empty() && u.len() <= 32 && u.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_') && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// `script` for `sh`, run as the agents' user (sudo without password, its own HOME) when given.
pub fn as_user(script: &str, user: Option<&str>) -> String {
    match user {
        Some(u) => format!("sudo -n -H -u {} sh -c {}", sh_quote(u), sh_quote(script)),
        None => format!("sh -c {}", sh_quote(script)),
    }
}

/// Explains a refused `sudo -u` (no rule for the SSH user).
fn sudo_hint(stderr: &str, user: Option<&str>) -> Option<String> {
    let u = user?;
    (stderr.contains("password is required") || stderr.contains("not allowed") || stderr.contains("unknown user") || stderr.contains("sudo:")).then(|| {
        format!(
            "l'utente SSH non può diventare «{u}» senza password ({}). Sul server serve: l'utente «{u}» e una regola in /etc/sudoers.d, per esempio «deploy ALL=({u}) NOPASSWD: ALL» (con l'utente SSH al posto di deploy)",
            stderr.lines().next().unwrap_or("").trim()
        )
    })
}

/// Which agents are installed on the server (for `run_as`, the agents' user), with their version.
pub async fn detect(ssh: &SshSession, run_as: Option<&str>) -> Result<Vec<DetectedAgent>> {
    let names = AGENTS.iter().map(|(a, _)| *a).collect::<Vec<_>>().join(" ");
    // nvm installs global npm packages under its current node.
    let script = format!("{} for a in {names}; do if command -v $a >/dev/null 2>&1; then printf '%s\\t%s\\n' $a \"$($a --version 2>/dev/null | head -n 1)\"; fi; done", path_setup());
    let out = ssh.exec(&as_user(&script, run_as)).await?;
    if out.exit_code != Some(0)
        && let Some(h) = sudo_hint(&out.stderr, run_as)
    {
        bail!(h);
    }
    let found: Vec<(&str, Option<String>)> = AGENTS
        .iter()
        .map(|(a, _)| (*a, out.stdout.lines().find_map(|l| l.split_once('\t').filter(|(n, _)| n == a).map(|(_, v)| v.trim().to_string())).filter(|v| !v.is_empty())))
        .collect();
    // The registry is asked for all the agents at once (5 s at most when offline).
    let latest_all = futures::future::join_all(found.iter().map(|(a, v)| latest(a, v.as_deref()))).await;
    let mut v = vec![];
    for ((a, version), latest) in found.into_iter().zip(latest_all) {
        let outdated = match (version.as_deref().and_then(semver), latest.as_deref().and_then(semver)) {
            (Some(have), Some(last)) => have < last,
            _ => false,
        };
        // With the agents' user, installs and updates go to its home.
        let for_user = |c: String| match run_as {
            Some(u) => format!("sudo -H -u {} -i sh -c {}", sh_quote(u), sh_quote(&c)),
            None => c,
        };
        v.push(DetectedAgent { agent: a.to_string(), install: for_user(install_command(a).into()), update: for_user(update_command(a, version.as_deref())), version, latest, outdated });
    }
    Ok(v)
}

/// npm package that tracks an agent's releases (OpenCode 2 has its own).
fn package(agent: &str, version: Option<&str>) -> &'static str {
    match agent {
        "opencode" if major(version) == Some(1) => "opencode-ai",
        "opencode" => "@opencode/cli",
        "codex" => "@openai/codex",
        _ => "@anthropic-ai/claude-code",
    }
}

/// Latest version of an agent, from the npm registry (cached for an hour; None offline).
async fn latest(agent: &str, version: Option<&str>) -> Option<String> {
    crate::npm::latest(package(agent, version)).await
}

use crate::npm::semver;

/// The official installers (they need internet on the server).
pub fn install_command(agent: &str) -> &'static str {
    match agent {
        "opencode" => "curl -fsSL https://opencode.ai/v2/install | bash",
        "codex" => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        _ => "curl -fsSL https://claude.ai/install.sh | bash",
    }
}

pub fn update_command(agent: &str, version: Option<&str>) -> String {
    match agent {
        "opencode" if major(version) == Some(1) => "opencode upgrade".into(),
        "opencode" => install_command(agent).into(),
        // Installed with npm: updated with npm (the installer would add a second copy).
        "codex" => format!("if npm ls -g @openai/codex >/dev/null 2>&1; then npm install -g @openai/codex@latest; else {}; fi", install_command(agent)),
        _ => "claude update".into(),
    }
}

/// Claude Code's settings for a session: Skipper's tools allowed (changes have their own
/// approval in Skipper), files with secrets and commands that print credentials denied.
fn claude_settings(project: &Project) -> serde_json::Value {
    let mut deny: Vec<String> = secrets::patterns(project).iter().map(|g| format!("Read(**/{})", g.trim_start_matches("*/"))).collect();
    deny.sort();
    deny.dedup();
    for h in ["~/.ssh/**", "~/.aws/**", "~/.composer/auth.json", "~/.config/composer/auth.json", "~/.git-credentials", "~/.my.cnf", "~/.pgpass", "~/.npmrc"] {
        deny.push(format!("Read({h})"));
    }
    for c in ["env", "env:*", "printenv:*", "set", "export -p", "php artisan tinker:*", "php artisan config:show:*", "php artisan env:decrypt:*"] {
        deny.push(format!("Bash({c})"));
    }
    serde_json::json!({ "permissions": { "allow": ["mcp__connector__*"], "deny": deny } })
}

/// OpenCode's configuration for a Skipper session (see `prepare`): Skipper's MCP server,
/// and permissions: no file edits of its own (changes go through `propose_file`), shell commands
/// asked except plain reads, files and commands that reveal secrets denied.
fn opencode_config(url: &str, version: Option<&str>, project: &Project) -> serde_json::Value {
    use serde_json::json;
    let auth = json!({ "Authorization": "Bearer {env:CONNECTOR_MCP_TOKEN}" });
    let secret_files = secrets::patterns(project);
    if major(version).is_some_and(|m| m >= 2) {
        // Ordered rules, the last match wins: broad first, exceptions after, denials last.
        let rule = |action: &str, resource: &str, effect: &str| json!({ "action": action, "resource": resource, "effect": effect });
        // Reading the project stays free (as OpenCode's defaults), files with secrets excepted below.
        let mut rules = vec![rule("read", "*", "allow"), rule("glob", "*", "allow"), rule("grep", "*", "allow"), rule("edit", "*", "deny"), rule("shell", "*", "ask")];
        rules.extend(secrets::SHELL_ALLOW.iter().map(|c| rule("shell", c, "allow")));
        rules.extend(secrets::SHELL_DENY.iter().map(|c| rule("shell", c, "deny")));
        rules.extend(secret_files.iter().map(|g| rule("read", g, "deny")));
        json!({
            "mcp": { "servers": { "connector": { "type": "remote", "url": url, "oauth": false, "codemode": false, "timeout": { "execution": 900000 }, "headers": auth } } },
            "permissions": rules,
        })
    } else {
        // 1.x: a map of patterns (its keys come out sorted, and how 1.x picks among several
        // matches is not certain): no `allow` for commands that print a file's content, so no
        // allow can shadow a deny; those stay on «ask». No `read` key (not in every 1.x).
        let _ = secret_files;
        let mut bash = serde_json::Map::new();
        bash.insert("*".into(), json!("ask"));
        for c in secrets::SHELL_ALLOW.iter().filter(|c| !secrets::PRINTS_FILES.iter().any(|p| c.starts_with(p))) {
            bash.insert(c.to_string(), json!("allow"));
        }
        for c in secrets::SHELL_DENY {
            bash.insert(c.to_string(), json!("deny"));
        }
        json!({
            "mcp": { "connector": { "type": "remote", "url": url, "enabled": true, "oauth": false, "timeout": 900000, "headers": auth } },
            "permission": { "edit": "deny", "bash": bash },
        })
    }
}

/// Major version in "opencode 1.2.3" / "2.2.6" / "codex-cli 0.46.0".
fn major(version: Option<&str>) -> Option<u32> {
    version?.split(|c: char| !c.is_ascii_digit() && c != '.').find(|w| w.contains('.'))?.split('.').next()?.parse().ok()
}

pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The files of a session on the server, relative to $HOME.
pub fn base(session_id: &str) -> String {
    format!(".cache/{}/agent-{}", crate::localenv::CACHE_DIR, &session_id[..8.min(session_id.len())])
}

/// Writes the token on the server; returns the command to type in a
/// terminal, starting in `app_dir` when given.
#[allow(clippy::too_many_arguments)]
pub async fn prepare(ssh: &SshSession, session_id: &str, token: &str, remote_port: u32, agent: &str, version: Option<&str>, app_dir: Option<&str>, project: &Project, run_as: Option<&str>) -> Result<String> {
    let b = base(session_id);
    let url = format!("http://127.0.0.1:{remote_port}/mcp");
    let w = ssh.exec_input(&as_user(&format!("umask 077 && mkdir -p \"$HOME/.cache/{}\" && cat > \"$HOME/{b}.token\"", crate::localenv::CACHE_DIR), run_as), Some(token.as_bytes())).await?;
    if w.exit_code != Some(0) {
        bail!("impossibile scrivere il token sul server: {}", sudo_hint(&w.stderr, run_as).unwrap_or_else(|| w.stderr.trim().to_string()));
    }
    let token_env = format!("CONNECTOR_MCP_TOKEN=\"$(cat \"$HOME/{b}.token\")\"");
    let cmd = match agent {
        "opencode" => {
            // OPENCODE_CONFIG_CONTENT: read (with {env:…} substitution) by 1.x and 2.x alike; 2.x
            // no longer reads OPENCODE_CONFIG. No secret here: the token stays in the environment.
            // 2.x: the native `mcp.servers` shape, with Code Mode off so the tools are offered to
            // the model directly (with it on they are reachable only from inside `execute`).
            // 1.x: `mcp.<name>`. Requests time out after 5 s by default: a query may take 30 s, a proposal waits up to 10 min for the user.
            // The configuration (~100 rules) goes in a 600 file, read by the command: a short line
            // to type in the terminal (a tty line holds at most 4095 bytes).
            let config = opencode_config(&url, version, project);
            let w = ssh.exec_input(&as_user(&format!("umask 077 && cat > \"$HOME/{b}.json\""), run_as), Some(config.to_string().as_bytes())).await?;
            if w.exit_code != Some(0) {
                bail!("impossibile scrivere la configurazione sul server: {}", w.stderr.trim());
            }
            // 2.x talks to a shared background service started earlier, with its own environment
            // and config: --standalone runs a private server that inherits ours.
            let standalone = if major(version).is_some_and(|m| m >= 2) { " --standalone" } else { "" };
            format!("{token_env} OPENCODE_CONFIG_CONTENT=\"$(cat \"$HOME/{b}.json\")\" opencode{standalone}")
        }
        // HTTP servers needed the rmcp client flag in older versions (ignored by newer ones).
        // Read-only sandbox: its own file edits and writing commands need the user's approval
        // in the terminal (Codex has no per-file read rules: secrets rely on the instructions).
        "codex" => format!(
            "{token_env} codex -c experimental_use_rmcp_client=true -c {} -c {} -c mcp_servers.connector.tool_timeout_sec=900 -c sandbox_mode='\"read-only\"' -c approval_policy='\"on-request\"'",
            sh_quote(&format!("mcp_servers.connector.url=\"{url}\"")),
            sh_quote("mcp_servers.connector.bearer_token_env_var=\"CONNECTOR_MCP_TOKEN\""),
        ),
        "claude" => {
            // The MCP server (with the token: `${VAR}` in --mcp-config is not guaranteed) and the
            // permissions in 600 files of the session; nothing in ~/.claude is touched.
            let mcp = serde_json::json!({ "mcpServers": { "connector": { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {token}") } } } });
            for (ext, v) in [("mcp.json", mcp), ("settings.json", claude_settings(project))] {
                let w = ssh.exec_input(&as_user(&format!("umask 077 && cat > \"$HOME/{b}.{ext}\""), run_as), Some(v.to_string().as_bytes())).await?;
                if w.exit_code != Some(0) {
                    bail!("impossibile scrivere la configurazione sul server: {}", w.stderr.trim());
                }
            }
            // A proposal waits up to 10 minutes: both the call and the idle timeout (5 min by
            // default for network servers) are raised.
            format!(
                "MCP_TOOL_TIMEOUT=900000 CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT=900000 claude --strict-mcp-config --mcp-config \"$HOME/{b}.mcp.json\" --settings \"$HOME/{b}.settings.json\" --disallowedTools Edit Write NotebookEdit"
            )
        }
        _ => bail!("agente sconosciuto: {agent}"),
    };
    let cmd = match app_dir.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("cd {} && {cmd}", sh_quote(d.trim_end_matches('/'))),
        None => cmd,
    };
    // The dedicated user: its own HOME (session files, agent installs), its own permissions on the app.
    Ok(match run_as {
        Some(u) => format!("sudo -n -H -u {} sh -c {}", sh_quote(u), sh_quote(&format!("{} {cmd}", path_setup()))),
        None => cmd,
    })
}

/// Brave mode: Claude Code on this Mac, in an empty folder of its own (no project CLAUDE.md or
/// settings picked up), with Skipper as its only MCP server and no built-in tool that reads
/// or runs anything on the Mac (only web search). Returns the folder and the command.
pub fn prepare_local(session_id: &str, token: &str, url: &str, server: &str, sudo: bool) -> Result<(std::path::PathBuf, String)> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::localenv::CACHE_DIR);
    let dir = base.join(format!("brave-{}", &session_id[..8.min(session_id.len())]));
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let mcp = serde_json::json!({ "mcpServers": { "connector": { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {token}") } } } });
    // Skipper asks the user for every command that is not a plain read: no second prompt here.
    let settings = serde_json::json!({ "permissions": { "allow": ["mcp__connector__*"] }, "enabledPlugins": super::plugin::off() });
    let brief = format!(
        "# Server «{server}» tramite Skipper\n\nQuesta cartella è vuota di proposito: lavori sul server «{server}», non su questo Mac.\n\n\
         - I comandi sul server si lanciano solo con lo strumento MCP `shell_exec` di Skipper; non hai una shell locale.\n\
         - sudo senza password (modalità brave) {} all'avvio; l'utente può accenderlo o spegnerlo in ogni momento: ogni risultato di `shell_exec` comincia con lo stato attuale di sudo, fidati di quella riga. Usa sempre `sudo -n`.\n\
         - I comandi che l'utente scrive con `!` girano su QUESTO MAC, non sul server: il loro output (per esempio sudo che chiede la password) non dice nulla del server né della modalità brave. Diglielo e, se ha senso, rilancia il comando sul server con `shell_exec`.\n\
         - Ogni comando che non è una semplice lettura va approvato dall'utente in Skipper, e tutto viene registrato.\n\
         - Database, Redis, MQTT e InfluxDB del server: strumenti `resources`, `db_query`… di Skipper.\n\
         - A lavoro finito (o quando l'utente chiede il rapporto) scrivi un breve riassunto per il cliente con `intervention_summary`.\n",
        if sudo { "era attivo" } else { "era spento" }
    );
    for (name, body) in [("mcp.json", mcp.to_string()), ("settings.json", settings.to_string()), ("CLAUDE.md", brief)] {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dir.join(name))?;
        f.write_all(body.as_bytes())?;
    }
    let d = dir.to_string_lossy();
    let q = |name: &str| sh_quote(&format!("{d}/{name}"));
    let command = format!(
        "cd {} && MCP_TOOL_TIMEOUT=900000 CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT=900000 claude --strict-mcp-config --mcp-config {} --settings {} --tools WebSearch",
        sh_quote(&d),
        q("mcp.json"),
        q("settings.json")
    );
    Ok((dir, command))
}

/// «Agente su tutti i server»: like `prepare_local`, with a brief about the servers and only Skipper's read tools.
pub fn prepare_fleet(session_id: &str, token: &str, url: &str, servers: &[crate::model::ServerConfig]) -> Result<(std::path::PathBuf, String)> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::localenv::CACHE_DIR);
    let dir = base.join(format!("flotta-{}", &session_id[..8.min(session_id.len())]));
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let mcp = serde_json::json!({ "mcpServers": { "connector": { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {token}") } } } });
    // Every tool of this session only reads: no prompt for each call.
    let settings = serde_json::json!({ "permissions": { "allow": ["mcp__connector__*"] }, "enabledPlugins": super::plugin::off() });
    let list = servers.iter().map(|s| format!("- {}{}{}", s.name, if s.group.is_empty() { String::new() } else { format!(" ({})", s.group) }, if s.production { ", produzione" } else { "" })).collect::<Vec<_>>().join("\n");
    let brief = format!(
        "# Tutti i server tramite Skipper, in sola lettura\n\nQuesta cartella è vuota di proposito: lavori sui server dei clienti attraverso Skipper, non su questo Mac.\n\n\
         - Chiama prima lo strumento `servers`; ogni altro strumento vuole il nome del server in `server`.\n\
         - Solo letture: database, Redis, code, log, errori Laravel, stato degli host, commit, storia del monitoraggio. Niente shell e niente modifiche.\n\
         - Quasi tutti sono di produzione: query selettive (WHERE, LIMIT, intervalli di tempo), e non interrogare tutti i server se la domanda non lo richiede.\n\
         - I dati personali arrivano mascherati con •••.\n\nServer disponibili:\n{list}\n"
    );
    for (name, body) in [("mcp.json", mcp.to_string()), ("settings.json", settings.to_string()), ("CLAUDE.md", brief)] {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dir.join(name))?;
        f.write_all(body.as_bytes())?;
    }
    let d = dir.to_string_lossy();
    let q = |name: &str| sh_quote(&format!("{d}/{name}"));
    let command = format!(
        "cd {} && MCP_TOOL_TIMEOUT=900000 CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT=900000 claude --strict-mcp-config --mcp-config {} --settings {} --tools WebSearch",
        sh_quote(&d),
        q("mcp.json"),
        q("settings.json")
    );
    Ok((dir, command))
}

/// Removes the session's files from the server.
pub async fn cleanup(ssh: &SshSession, session_id: &str, run_as: Option<&str>) {
    let b = base(session_id);
    let _ = ssh.exec(&as_user(&format!("rm -rf \"$HOME/{b}.token\" \"$HOME/{b}.json\" \"$HOME/{b}.mcp.json\" \"$HOME/{b}.settings.json\" \"$HOME/{b}-indagine\""), run_as)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_user() {
        assert!(valid_user("agente") && valid_user("_ag-1") && !valid_user("Agente") && !valid_user("a b") && !valid_user("x;rm") && !valid_user(""));
        assert_eq!(as_user("echo $HOME", None), "sh -c 'echo $HOME'");
        assert_eq!(as_user("echo $HOME", Some("agente")), "sudo -n -H -u 'agente' sh -c 'echo $HOME'");
        assert!(sudo_hint("sudo: a password is required", Some("agente")).unwrap().contains("NOPASSWD"));
        assert!(sudo_hint("sudo: a password is required", None).is_none());
    }

    #[test]
    fn claude_and_updates() {
        assert_eq!(semver("2.1.319 (Claude Code)"), Some(vec![2, 1, 319]));
        assert_eq!(semver("opencode v2.2.5"), Some(vec![2, 2, 5]));
        assert_eq!(semver("codex-cli 0.46.0"), Some(vec![0, 46, 0]));
        assert!(semver("2.2.5") < semver("2.2.6") && semver("2.2.10") > semver("2.2.9"));
        assert_eq!(package("opencode", Some("1.19.5")), "opencode-ai");
        assert_eq!(package("opencode", Some("v2.2.5")), "@opencode/cli");
        assert_eq!(update_command("opencode", Some("1.19.5")), "opencode upgrade");
        assert!(update_command("codex", None).contains("npm install -g @openai/codex@latest"));
        let st = claude_settings(&Project { laravel: true, ..Default::default() });
        let deny: Vec<&str> = st["permissions"]["deny"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        for d in ["Read(**/.env)", "Read(**/.env.*)", "Read(**/auth.json)", "Read(**/bootstrap/cache/config.php)", "Read(~/.ssh/**)", "Bash(php artisan tinker:*)", "Bash(printenv:*)"] {
            assert!(deny.contains(&d), "{d} missing: {deny:?}");
        }
        assert_eq!(st["permissions"]["allow"][0], "mcp__connector__*");
    }

    #[test]
    fn versions() {
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(major(Some("2.2.6")), Some(2));
        assert_eq!(major(Some("opencode 1.19.5")), Some(1));
        assert_eq!(major(Some("codex-cli 0.46.0")), Some(0));
        assert_eq!(major(None), None);
        let lv = Project { laravel: true, ..Default::default() };
        let v2 = opencode_config("http://x/mcp", Some("2.2.6"), &lv);
        let rules = v2["permissions"].as_array().unwrap();
        let last = |action: &str, res: &str| rules.iter().rev().find(|r| r["action"] == action && secrets::glob(r["resource"].as_str().unwrap(), res)).map(|r| r["effect"].as_str().unwrap().to_string());
        assert_eq!(last("edit", "app/X.php").as_deref(), Some("deny"));
        assert_eq!(last("shell", "cat .env").as_deref(), Some("deny"));
        assert_eq!(last("shell", "cat app/Models/Order.php").as_deref(), Some("allow"));
        assert_eq!(last("shell", "sed -i s/a/b/ app/X.php").as_deref(), Some("ask"));
        assert_eq!(last("shell", "php artisan tinker").as_deref(), Some("deny"));
        assert_eq!(last("read", "bootstrap/cache/config.php").as_deref(), Some("deny"));
        assert_eq!(v2["mcp"]["servers"]["connector"]["codemode"], false);
        assert_eq!(v2["mcp"]["servers"]["connector"]["timeout"]["execution"], 900000);
        let v1 = opencode_config("http://x/mcp", Some("1.19.5"), &lv);
        assert_eq!(v1["mcp"]["connector"]["enabled"], true);
        assert_eq!(v1["permission"]["edit"], "deny");
        let bash = v1["permission"]["bash"].as_object().unwrap();
        assert_eq!(bash["*.env*"], "deny");
        assert!(v1["permission"].get("read").is_none(), "not every 1.x knows it");
        // Whatever the order 1.x applies, no allow matches a command that reads .env.
        for cmd in ["cat .env", "grep DB_ .env", "tail -n 5 .env", "head .env", "less .env"] {
            assert!(!bash.iter().any(|(k, v)| v == "allow" && secrets::glob(k, cmd)), "{cmd}");
        }
        assert_eq!(bash["git status *"], "allow");
        assert_eq!(last("read", "app/Models/Order.php").as_deref(), Some("allow"));
        assert!(v1["mcp"]["connector"].get("codemode").is_none(), "1.x rejects unknown keys");
    }
}
