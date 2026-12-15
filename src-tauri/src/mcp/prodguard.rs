//! «Controllo dei comandi di produzione»: the PreToolUse hook of the `skipper` plugin hands every
//! Bash command of Claude Code on this Mac to Skipper (`crate::claude_sessions::hook`). When the
//! command reaches a production server with `ssh`, `scp`, `rsync` or `sftp` (also through an
//! alias of `~/.ssh/config`), the user approves it in Skipper and it goes to the production log.
//! A safety net, not a barrier: a target built at run time (variables, scripts) is not seen, and
//! with Skipper closed nothing is checked.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::propose::{self, PreviewItem, Proposal};
use super::Host;

/// Who asks, in the dialog and in the production log (`AGENT_NAMES` in `src/lib/api.ts`).
const AGENT: &str = "Claude Code esterno";
const SSH_CACHE: Duration = Duration::from_secs(300);
/// How long the user has to answer: less than the hook waits (`plugin::HOOK_WAIT_TOOL`), so the
/// answer always arrives; then Claude Code asks in its own terminal.
const ANSWER: Duration = Duration::from_secs(540);

/// A word of the command line, quotes removed (no expansion: `$X` stays as it is).
fn words(segment: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    let mut chars = segment.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                any = true;
            }
            (None, '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    any = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The simple commands of a command line: split on `;`, `&`, `|`, newlines, parentheses and
/// backticks (outside quotes), so `cd x && ssh prod` or `$(ssh prod cat f)` are both seen.
fn segments(command: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in command.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                cur.push(c);
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                cur.push(c);
            }
            (None, ';' | '&' | '|' | '\n' | '(' | ')' | '`') => out.push(std::mem::take(&mut cur)),
            (None, c) => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// `user@host`, `ssh://user@host:22`, `[::1]` → `host`.
fn host_of(target: &str) -> Option<String> {
    let t = target.strip_prefix("ssh://").unwrap_or(target);
    let t = t.rsplit_once('@').map(|(_, h)| h).unwrap_or(t);
    let h = if let Some(rest) = t.strip_prefix('[') { rest.split(']').next().unwrap_or("") } else { t.split([':', '/']).next().unwrap_or("") };
    let h = h.trim().to_ascii_lowercase();
    (!h.is_empty() && !h.starts_with('-') && !h.contains('$')).then_some(h)
}

/// Options of ssh (and scp, sftp) followed by a value.
const SSH_ARG: &str = "BbcDEeFIiJLlmOoPpQRSWw";

/// The remote hosts a command line reaches with ssh, scp, sftp, rsync (or mosh, autossh).
pub fn targets(command: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    targets_into(command, &mut out, 0);
    out
}

/// Options of the wrappers that take a value (`sudo -u www`, `timeout -k 5 30`, `sshpass -p x`).
fn wrapper_arg(wrapper: &str, opt: &str) -> bool {
    match wrapper {
        "sudo" | "doas" => matches!(opt, "-u" | "-g" | "-C" | "-D" | "-h" | "-p" | "-r" | "-t" | "-U"),
        "env" => matches!(opt, "-u" | "-C" | "-S"),
        "nice" => opt == "-n",
        "timeout" => matches!(opt, "-s" | "-k"),
        "sshpass" => matches!(opt, "-p" | "-f" | "-d" | "-P"),
        "xargs" => matches!(opt, "-I" | "-n" | "-P" | "-L" | "-d" | "-E" | "-s" | "-a"),
        _ => false,
    }
}

fn targets_into(command: &str, out: &mut Vec<String>, depth: u8) {
    for seg in segments(command) {
        let w = words(&seg);
        let mut i = 0;
        // Leading assignments, shell keywords and wrappers with their options:
        // `FOO=1 sudo -E timeout 30 ssh …`, `if ssh …`, `! ssh …`, `bash -c 'ssh …'`.
        let mut inner: Option<String> = None;
        while let Some(x) = w.get(i) {
            let name = x.rsplit('/').next().unwrap_or(x);
            let assignment = x.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            if assignment || matches!(name, "if" | "then" | "do" | "else" | "elif" | "while" | "until" | "!" | "{" | "time" | "nohup" | "exec" | "command" | "builtin") {
                i += 1;
            } else if matches!(name, "sudo" | "doas" | "env" | "nice" | "timeout" | "sshpass" | "xargs") {
                i += 1;
                while let Some(o) = w.get(i).filter(|o| o.starts_with('-')) {
                    i += if wrapper_arg(name, o) { 2 } else { 1 };
                }
                // `timeout 30 ssh …`: the duration.
                if name == "timeout" && w.get(i).is_some_and(|d| d.starts_with(|c: char| c.is_ascii_digit())) {
                    i += 1;
                }
            } else if matches!(name, "bash" | "sh" | "zsh" | "dash" | "ksh") {
                // `bash -c '…'`, `sh -lc "…"`: the script is a command line of its own.
                let mut j = i + 1;
                while let Some(o) = w.get(j).filter(|o| o.starts_with('-') && !o.starts_with("--")) {
                    j += 1;
                    if o.contains('c') {
                        inner = w.get(j).cloned();
                        break;
                    }
                }
                i = w.len();
            } else {
                break;
            }
        }
        if let Some(script) = inner {
            if depth < 3 {
                targets_into(&script, out, depth + 1);
            }
            continue;
        }
        let Some(cmd) = w.get(i) else { continue };
        let cmd = cmd.rsplit('/').next().unwrap_or(cmd).to_string();
        let args: Vec<String> = w[i + 1..].to_vec();
        let mut push = |h: Option<String>| {
            if let Some(h) = h
                && !out.contains(&h) {
                    out.push(h);
                }
        };
        match cmd.as_str() {
            "ssh" | "mosh" | "autossh" => {
                let mut i = 0;
                while i < args.len() {
                    let a = &args[i];
                    if a == "--" {
                        push(args.get(i + 1).and_then(|t| host_of(t)));
                        break;
                    }
                    if let Some(opts) = a.strip_prefix('-').filter(|o| !o.is_empty() && !o.starts_with('-')) {
                        // `-p22` carries its value; `-p 22` takes the next word; `-J a,b` are jump hosts.
                        let first_with_arg = opts.char_indices().find(|(_, c)| SSH_ARG.contains(*c));
                        if let Some((pos, c)) = first_with_arg {
                            let inline = &opts[pos + 1..];
                            let value = if inline.is_empty() {
                                i += 1;
                                args.get(i).cloned()
                            } else {
                                Some(inline.to_string())
                            };
                            if c == 'J' {
                                for j in value.unwrap_or_default().split(',') {
                                    push(host_of(j));
                                }
                            }
                        }
                        i += 1;
                        continue;
                    }
                    if a.starts_with("--") {
                        i += 1;
                        continue;
                    }
                    push(host_of(a));
                    break;
                }
            }
            "scp" | "sftp" | "rsync" => {
                let mut i = 0;
                while i < args.len() {
                    let a = &args[i];
                    if a.starts_with('-') {
                        let takes = if cmd == "rsync" { matches!(a.as_str(), "-e" | "--rsh" | "-f" | "--filter" | "--exclude" | "--include" | "-T" | "--temp-dir") } else { a.strip_prefix('-').is_some_and(|o| o.len() == 1 && SSH_ARG.contains(o)) };
                        if takes {
                            i += 1;
                        }
                        i += 1;
                        continue;
                    }
                    // `host:path`, `user@host:path`, `host::module`; not `./a:b` nor `/x:y`.
                    if let Some((head, _)) = a.split_once(':') {
                        if !head.is_empty() && !head.contains('/') {
                            push(host_of(head));
                        }
                    } else if cmd == "sftp" {
                        push(host_of(a));
                    } else if a.starts_with("rsync://") {
                        push(host_of(a.trim_start_matches("rsync://")));
                    }
                    i += 1;
                }
            }
            _ => {}
        }
    }
}

/// Alias → (real host name, when it was read).
type Resolved = HashMap<String, (Option<String>, Instant)>;
static RESOLVED: LazyLock<Mutex<Resolved>> = LazyLock::new(Default::default);

/// The real host name of an alias of `~/.ssh/config` (`ssh -G`, which only reads the configuration).
async fn resolve(alias: &str) -> Option<String> {
    if let Some((h, at)) = RESOLVED.lock().unwrap().get(alias)
        && at.elapsed() < SSH_CACHE {
            return h.clone();
        }
    let out = tokio::time::timeout(Duration::from_secs(3), tokio::process::Command::new("ssh").arg("-G").arg("--").arg(alias).env("LC_ALL", "C").kill_on_drop(true).output()).await.ok().and_then(|r| r.ok());
    let host = out.filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("hostname ").map(|h| h.trim().to_ascii_lowercase())));
    RESOLVED.lock().unwrap().insert(alias.to_string(), (host.clone(), Instant::now()));
    host
}

/// The production server a host (or its alias) belongs to.
fn server_of<'a>(servers: &'a [crate::model::ServerConfig], names: &[String]) -> Option<&'a crate::model::ServerConfig> {
    servers.iter().filter(|s| s.production).find(|s| {
        let mut own: Vec<String> = vec![s.name.trim().to_ascii_lowercase()];
        if let Some(ssh) = &s.ssh {
            own.push(ssh.host.trim().to_ascii_lowercase());
        }
        if let Some(p) = &s.netbird_peer {
            own.push(p.trim().to_ascii_lowercase());
        }
        own.retain(|x| !x.is_empty());
        names.iter().any(|n| own.contains(n))
    })
}

/// The names of the production servers (name, SSH host, NetBird peer), one per line, for the hook
/// when Skipper is closed or does not answer: a command that names one asks in Claude Code. Only
/// names that look like hosts; empty with the check off. Written in the plugin's folder `root`.
pub async fn write_hosts(store: &crate::store::Store, root: &std::path::Path) -> anyhow::Result<()> {
    let mut names: Vec<String> = vec![];
    if super::external::load(store).await.prod_guard {
        for s in store.list_servers().await?.into_iter().filter(|s| s.production) {
            names.push(s.name.trim().to_ascii_lowercase());
            names.extend(s.ssh.as_ref().map(|x| x.host.trim().to_ascii_lowercase()));
            names.extend(s.netbird_peer.as_ref().map(|x| x.trim().to_ascii_lowercase()));
        }
    }
    names.retain(|n| host_like(n));
    names.sort();
    names.dedup();
    let path = super::plugin::hosts_file(root);
    let text = names.iter().map(|n| format!("{n}\n")).collect::<String>();
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        std::fs::create_dir_all(root)?;
        std::fs::write(&path, text)?;
    }
    Ok(())
}

/// A word the hook can look for in the command (`grep -w`): at least 3 characters, no spaces.
fn host_like(n: &str) -> bool {
    n.len() >= 3 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')) && n.chars().any(|c| c.is_ascii_alphabetic() || c == '.')
}

/// The production server a Bash command reaches, when the check is on.
pub async fn find<H: Host>(host: &H, command: &str) -> Option<crate::model::ServerConfig> {
    if !super::external::load(&host.state().store).await.prod_guard {
        return None;
    }
    let hosts = targets(command);
    if hosts.is_empty() {
        return None;
    }
    let servers = host.state().store.list_servers().await.ok()?;
    if !servers.iter().any(|s| s.production) {
        return None;
    }
    for h in &hosts {
        let mut names = vec![h.clone()];
        if let Some(real) = resolve(h).await
            && &real != h {
                names.push(real);
            }
        if let Some(s) = server_of(&servers, &names) {
            return Some(s.clone());
        }
    }
    None
}

/// The user's decision in Skipper, as the PreToolUse output for Claude Code.
pub async fn ask<H: Host>(host: &H, server: &crate::model::ServerConfig, command: &str, cwd: &str) -> Value {
    let session = host.state().agents.external_session_id().await.unwrap_or_else(|| "flotta-esterno".into());
    let proposal = Proposal {
        id: uuid::Uuid::new_v4().to_string(),
        session,
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        production: true,
        agent: AGENT.into(),
        resource: "Comando di Claude Code sul Mac".into(),
        resource_id: server.id.clone(),
        db_kind: None,
        kind: "prodguard".into(),
        reason: String::new(),
        schema: (!cwd.is_empty()).then(|| cwd.to_string()),
        db: None,
        items: vec![PreviewItem { text: command.to_string(), count: None, before: None, note: None }],
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let log = |action: &'static str, error: Option<String>| {
        let (id, name, detail) = (server.id.clone(), server.name.clone(), format!("{command}\nCartella: {cwd}"));
        async move {
            let _ = host.state().store.add_prod_log(&id, &name, &format!("Claude Code (Mac): {action}"), &detail, error.as_deref()).await;
        }
    };
    match propose::wait_for(host, &proposal, ANSWER).await {
        Ok(d) if d.approve => {
            log("comando consentito", None).await;
            json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "allow", "permissionDecisionReason": format!("Consentito in Skipper (server di produzione «{}»)", server.name) } })
        }
        Ok(d) => {
            // A message («Rispondi…») is not a rejection, but «deny» is the only way for the model to read it.
            let n = propose::not_approved(&d, "", &format!("il comando sul server di produzione «{}» NON è stato eseguito", server.name));
            log(if n.reply { "messaggio dell'utente senza decidere" } else { "comando rifiutato" }, n.why.clone()).await;
            let reason = if n.reply { n.text } else { format!("L'utente ha rifiutato in Skipper il comando sul server di produzione «{}»{}. Non eseguirlo e non aggirarlo con un altro comando: chiedi all'utente come procedere.", server.name, n.why.map(|r| format!(": {r}")).unwrap_or_default()) };
            json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason } })
        }
        Err(text) => {
            log("comando senza risposta in Skipper", Some(text)).await;
            json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": format!("Comando sul server di produzione «{}»: nessuna risposta in Skipper", server.name) } })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_hosts() {
        assert_eq!(targets("ssh prod1 uptime"), ["prod1"]);
        assert_eq!(targets("ssh -p 2222 -i ~/.ssh/k deploy@app.example.com 'sudo systemctl restart php'"), ["app.example.com"]);
        assert_eq!(targets("ssh -p2222 -o StrictHostKeyChecking=no ssh://root@10.0.0.5:22"), ["10.0.0.5"]);
        assert_eq!(targets("ssh -J bastion,jump2 db1 ls"), ["bastion", "jump2", "db1"]);
        assert_eq!(targets("cd /tmp && FOO=1 sudo -E ssh prod cat /etc/hosts | grep x"), ["prod"]);
        assert_eq!(targets("echo $(ssh prod hostname)"), ["prod"]);
        assert_eq!(targets("scp -P 22 ./dump.sql user@prod:/tmp/ && rsync -avz -e 'ssh -p 22' dist/ www@web1:/srv/app/"), ["prod", "web1"]);
        assert_eq!(targets("rsync -a backup::module/ ./local/"), ["backup"]);
        assert_eq!(targets("sftp deploy@files.example.com"), ["files.example.com"]);
        assert_eq!(targets("/usr/bin/ssh [fe80::1] ls"), ["fe80::1"]);
        assert_eq!(targets("timeout 30 ssh prod uptime"), ["prod"]);
        assert_eq!(targets("timeout -k 5 30s ssh prod uptime"), ["prod"]);
        assert_eq!(targets("sshpass -p segreto ssh deploy@prod ls"), ["prod"]);
        assert_eq!(targets("sudo -u www ssh prod ls"), ["prod"]);
        assert_eq!(targets("if ssh prod test -f /x; then echo si; fi"), ["prod"]);
        assert_eq!(targets("for h in a b; do ssh prod ls; done"), ["prod"]);
        assert_eq!(targets("! ssh prod true"), ["prod"]);
        assert_eq!(targets("bash -c 'ssh prod uptime'"), ["prod"]);
        assert_eq!(targets("bash -lc \"cd /srv && rsync -a x/ web1:/srv/\""), ["web1"]);
        assert_eq!(targets("echo a | xargs -I{} ssh prod rm {}"), ["prod"]);
    }

    #[test]
    fn ignores_what_is_not_remote() {
        assert!(targets("git push origin main").is_empty());
        assert!(targets("echo 'ssh prod' > notes.txt").is_empty());
        assert!(targets("cp ./a:b /tmp/x:y").is_empty());
        assert!(targets("scp ./a /tmp/b").is_empty());
        assert!(targets("ssh $HOST uptime").is_empty());
        assert!(targets("grep -r ssh src/").is_empty());
        assert!(targets("ssh-keygen -t ed25519").is_empty());
    }

    #[test]
    fn matches_production_servers_only() {
        let mk = |id: &str, name: &str, host: &str, production: bool| crate::model::ServerConfig {
            id: id.into(),
            name: name.into(),
            production,
            ssh: Some(crate::model::SshConfig { host: host.into(), port: 22, user: "u".into(), auth: crate::model::SshAuth::Agent }),
            ..Default::default()
        };
        let servers = vec![mk("a", "Cliente Uno", "10.0.0.5", true), mk("b", "staging", "10.0.0.6", false)];
        assert_eq!(server_of(&servers, &["10.0.0.5".into()]).map(|s| s.id.as_str()), Some("a"));
        assert_eq!(server_of(&servers, &["cliente uno".into()]).map(|s| s.id.as_str()), Some("a"));
        assert!(server_of(&servers, &["10.0.0.6".into()]).is_none());
        assert!(server_of(&servers, &["other".into()]).is_none());
    }
}
