//! The Claude Code plugin of «Accesso da Claude Code»: a local marketplace written in the app's
//! data folder, with the MCP server (port and token as the plugin's options, the token kept by
//! Claude Code in its secure storage) and the skills that tell Claude Code when to use Skipper.
//! A plugin from a local folder does not update by itself: a new Skipper writes it again and
//! runs `claude plugin update` (see `external::plugin_refresh`).
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

/// Name of the marketplace and of the plugin (`skipper@skipper`).
pub const NAME: &str = "skipper";
pub const ID: &str = "skipper@skipper";

/// The hook script: hands each event to Skipper's `/hook` (see `crate::claude_sessions`).
const HOOK: &str = include_str!("plugin/hook.sh");
/// Seconds the script waits for Skipper: short for the events that only report a state, long
/// for PreToolUse, which may wait for the user's approval in Skipper.
const HOOK_WAIT: u32 = 5;
const HOOK_WAIT_TOOL: u32 = 590;

const SKILLS: &[(&str, &str)] = &[("skipper", include_str!("plugin/skipper.md")), ("come-si-fa", include_str!("plugin/come-si-fa.md")), ("indagine", include_str!("plugin/indagine.md"))];

/// For the sessions Skipper starts on this Mac (brave, fleet, procedures): the plugin off. Their
/// `--strict-mcp-config` already leaves its MCP server out, but its skills would still load and
/// point Claude to tools that session does not have.
pub fn off() -> serde_json::Value {
    json!({ ID: false })
}

/// Folder of the marketplace.
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("claude-plugin")
}

/// The production hosts the hook asks about when Skipper does not answer (`prodguard::write_hosts`).
pub fn hosts_file(root: &Path) -> PathBuf {
    root.join("prod-hosts.txt")
}

/// `hooks/hooks.json`: the session events run in the background (`async`, Claude Code does not
/// wait), PreToolUse of Bash waits for Skipper's answer (the production check).
fn hooks() -> serde_json::Value {
    // In the background nothing is printed; PreToolUse prints Skipper's decision ("decide").
    let cmd = |wait: u32, background: bool| {
        let mut h = json!({ "type": "command", "command": "${CLAUDE_PLUGIN_ROOT}/hooks/skipper-hook", "args": [wait.to_string(), if background { "report" } else { "decide" }], "timeout": wait + 10 });
        if background {
            h["async"] = json!(true);
        }
        h
    };
    let background = json!([{ "hooks": [cmd(HOOK_WAIT, true)] }]);
    json!({
        "hooks": {
            "SessionStart": background,
            "UserPromptSubmit": background,
            "Notification": background,
            "PostToolUse": background,
            "Stop": background,
            "SessionEnd": background,
            "PreToolUse": [{ "matcher": "Bash", "hooks": [cmd(HOOK_WAIT_TOOL, false)] }],
        }
    })
}

fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).with_context(|| format!("cartella {}", p.display()))?;
    }
    std::fs::write(path, text).with_context(|| format!("scrittura di {}", path.display()))
}

/// Writes (again) the marketplace with the plugin of this version of Skipper.
pub fn write_all(root: &Path, version: &str) -> Result<()> {
    write(
        &root.join(".claude-plugin/marketplace.json"),
        &serde_json::to_string_pretty(&json!({
            "name": NAME,
            "owner": { "name": "Skipper" },
            "plugins": [{ "name": NAME, "source": "./plugins/skipper", "description": "Skipper in Claude Code: la guida dell'app, i server dei clienti in lettura, query, comandi e testi passati all'utente in Skipper." }],
        }))?,
    )?;
    let p = root.join("plugins/skipper");
    write(
        &p.join(".claude-plugin/plugin.json"),
        &serde_json::to_string_pretty(&json!({
            "name": NAME,
            "version": version,
            "description": "Skipper in Claude Code: la guida dell'app, i server dei clienti in lettura, query, comandi e testi passati all'utente in Skipper. Funziona mentre Skipper è aperto.",
            "author": { "name": "Skipper" },
            "userConfig": {
                "port": { "type": "string", "title": "Porta di Skipper", "description": "Porta su 127.0.0.1 di «Accesso da Claude Code» (Impostazioni di Skipper).", "default": super::external::DEFAULT_PORT.to_string() },
                "token": { "type": "string", "title": "Token di Skipper", "description": "Lo imposta Skipper con «Aggiungi a Claude Code».", "sensitive": true },
                "key": { "type": "string", "title": "Chiave delle risposte di Skipper", "description": "La imposta Skipper con «Aggiungi a Claude Code»: l'hook la usa per riconoscere le risposte di Skipper.", "sensitive": true },
            },
        }))?,
    )?;
    write(
        &p.join(".mcp.json"),
        &serde_json::to_string_pretty(&json!({
            "mcpServers": { NAME: { "type": "http", "url": "http://127.0.0.1:${user_config.port}/mcp", "headers": { "Authorization": "Bearer ${user_config.token}" } } }
        }))?,
    )?;
    for (name, text) in SKILLS {
        write(&p.join(format!("skills/{name}/SKILL.md")), text)?;
    }
    write(&p.join("hooks/hooks.json"), &serde_json::to_string_pretty(&hooks())?)?;
    let script = p.join("hooks/skipper-hook");
    // The list of the production hosts stays in Skipper's folder (Claude Code copies the plugin
    // elsewhere): its path goes in the script.
    write(&script, &HOOK.replace("@PROD_HOSTS@", &super::launch::sh_quote(&hosts_file(root).to_string_lossy())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).with_context(|| format!("permessi di {}", script.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_marketplace_plugin_and_skills() {
        // SKIPPER_PLUGIN_OUT: kept there, to check it with `claude plugin validate`.
        let keep = std::env::var("SKIPPER_PLUGIN_OUT").ok();
        let root = keep.clone().map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("skipper-plugin-{}", uuid::Uuid::new_v4())));
        write_all(&root, "9.9.9").unwrap();
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join(".claude-plugin/marketplace.json")).unwrap()).unwrap();
        assert_eq!(m["plugins"][0]["source"], "./plugins/skipper");
        let p: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("plugins/skipper/.claude-plugin/plugin.json")).unwrap()).unwrap();
        assert_eq!(p["version"], "9.9.9");
        assert_eq!(p["userConfig"]["token"]["sensitive"], true);
        let mcp = std::fs::read_to_string(root.join("plugins/skipper/.mcp.json")).unwrap();
        assert!(mcp.contains("${user_config.token}") && mcp.contains("${user_config.port}"));
        for (name, text) in SKILLS {
            assert!(text.starts_with("---\nname: ") && text.contains("\ndescription: "), "{name}");
            assert!(root.join(format!("plugins/skipper/skills/{name}/SKILL.md")).exists());
        }
        let h: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("plugins/skipper/hooks/hooks.json")).unwrap()).unwrap();
        assert_eq!(h["hooks"]["PreToolUse"][0]["matcher"], "Bash");
        assert!(h["hooks"]["PreToolUse"][0]["hooks"][0].get("async").is_none());
        assert_eq!(h["hooks"]["Stop"][0]["hooks"][0]["async"], true);
        assert_eq!(h["hooks"]["PreToolUse"][0]["hooks"][0]["args"][1], "decide");
        assert_eq!(h["hooks"]["Stop"][0]["hooks"][0]["args"][1], "report");
        assert_eq!(h["hooks"]["Stop"][0]["hooks"][0]["command"], "${CLAUDE_PLUGIN_ROOT}/hooks/skipper-hook");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(root.join("plugins/skipper/hooks/skipper-hook")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert_eq!(p["userConfig"]["key"]["sensitive"], true);
        let script = std::fs::read_to_string(root.join("plugins/skipper/hooks/skipper-hook")).unwrap();
        assert!(!script.contains("@PROD_HOSTS@") && script.contains("prod-hosts.txt"));
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(root);
        }
    }

    /// A one-shot `/hook` server: answers `body`, signed with `key` (None: no proof).
    async fn fake_skipper(body: &'static str, key: Option<&'static str>) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = l.accept().await.unwrap();
            let mut req = vec![];
            let mut buf = [0u8; 4096];
            // Headers and the body (Content-Length) of curl's request.
            loop {
                let n = c.read(&mut buf).await.unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if req.len() >= end + 4 + len || n == 0 {
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&req).to_string();
            let nonce = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("x-skipper-nonce:").map(|v| v.trim().to_string())).unwrap_or_default();
            let proof = key.map(|k| format!("X-Skipper-Proof: {}\r\n", super::super::external::hook_proof(k, &nonce, body.as_bytes()))).unwrap_or_default();
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{proof}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        });
        port
    }

    /// Runs the hook script as Claude Code does for PreToolUse; its output.
    async fn run_hook(root: &Path, port: u16, key: &str, command: &str) -> String {
        let ev = json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": { "command": command } }).to_string();
        let mut child = tokio::process::Command::new("sh")
            .arg(root.join("plugins/skipper/hooks/skipper-hook"))
            .args(["5", "decide"])
            .env("CLAUDE_PLUGIN_OPTION_PORT", port.to_string())
            .env("CLAUDE_PLUGIN_OPTION_TOKEN", "t")
            .env("CLAUDE_PLUGIN_OPTION_KEY", key)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use tokio::io::AsyncWriteExt;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(ev.as_bytes()).await.unwrap();
        drop(stdin);
        let out = child.wait_with_output().await.unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[tokio::test]
    async fn hook_trusts_only_signed_answers() {
        let has = |p: &str| std::process::Command::new("sh").arg("-c").arg(format!("command -v {p}")).output().is_ok_and(|o| o.status.success());
        if !has("curl") || !has("perl") {
            eprintln!("curl o perl mancanti: test saltato");
            return;
        }
        let root = std::env::temp_dir().join(format!("skipper-hook-{}", uuid::Uuid::new_v4()));
        write_all(&root, "9.9.9").unwrap();
        std::fs::write(hosts_file(&root), "prod-db.example\n").unwrap();
        let allow = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow"}}"#;
        // Skipper's answer, signed with the key the plugin has: printed.
        let port = fake_skipper(allow, Some("chiave")).await;
        assert_eq!(run_hook(&root, port, "chiave", "ls").await, allow);
        // Another program on the port (no proof, or a proof with another key): dropped.
        let port = fake_skipper(allow, None).await;
        assert_eq!(run_hook(&root, port, "chiave", "ls").await, "");
        let port = fake_skipper(allow, Some("altra")).await;
        let out = run_hook(&root, port, "chiave", "ssh prod-db.example uptime").await;
        assert!(out.contains(r#""permissionDecision":"ask""#) && out.contains("non è firmata"), "{out}");
        // Skipper closed: a production server asks in Claude Code, the rest goes on.
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let out = run_hook(&root, closed, "chiave", "ssh PROD-DB.example uptime").await;
        assert!(out.contains(r#""permissionDecision":"ask""#) && out.contains("non risponde"), "{out}");
        assert_eq!(run_hook(&root, closed, "chiave", "ssh test-db.example uptime").await, "");
        // A plugin still without the key (configured by 1.46): the answer as it is.
        let port = fake_skipper(allow, None).await;
        assert_eq!(run_hook(&root, port, "", "ls").await, allow);
        let _ = std::fs::remove_dir_all(root);
    }
}
