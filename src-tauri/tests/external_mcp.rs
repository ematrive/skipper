//! «Accesso da Claude Code»: the endpoint on its own port answers only Claude Code on this Mac
//! with its token, with the read-only tools of «Agente su tutti i server» (no SSH needed here).
use std::sync::Arc;

use connector_lib::manager::AppState;
use connector_lib::model::ServerConfig;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;
use serde_json::{json, Value};

async fn post(port: u16, token: &str, extra: &[(&str, &str)], body: Value) -> (u16, Value) {
    let mut r = reqwest::Client::new().post(format!("http://127.0.0.1:{port}/mcp")).header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
    for (k, v) in extra {
        r = r.header(*k, *v);
    }
    let resp = r.body(body.to_string()).send().await.unwrap();
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

#[tokio::test]
async fn external_endpoint() {
    let dir = std::env::temp_dir().join(format!("connector-ext-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let srv: ServerConfig = serde_json::from_value(json!({ "id": "s", "name": "cliente-uno", "group": "g", "agents": true, "ssh": { "host": "127.0.0.1", "port": 22, "user": "x", "auth": { "type": "agent" } } })).unwrap();
    store.upsert_server(&srv).await.unwrap();
    let state = Arc::new(AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew)));
    let port = state.agents.external_start_with(state.clone(), 0, "segreto".into()).await.unwrap();

    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}});
    let (st, r) = post(port, "segreto", &[], init.clone()).await;
    assert_eq!(st, 200, "{r}");
    assert!(r["result"]["instructions"].as_str().unwrap().contains("cliente-uno"), "{r}");

    let (st, r) = post(port, "segreto", &[], json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    assert_eq!(st, 200);
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"servers") && names.contains(&"db_query"), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("propose") || *n == "shell_exec"), "{names:?}");

    let (_, r) = post(port, "segreto", &[], json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "servers", "arguments": {}}})).await;
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("cliente-uno"), "{r}");

    // The manual, the interface, «Questo Mac»: always there.
    assert!(names.contains(&"manual_search") && names.contains(&"type_command") && names.contains(&"open_text"), "{names:?}");
    assert!(!names.contains(&"terminal_read"), "context only when allowed: {names:?}");
    let call = |id: u64, name: &str, args: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let text = |r: &Value| r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string();
    let (_, r) = post(port, "segreto", &[], call(4, "manual_search", json!({ "query": "tunnel duplica" }))).await;
    assert!(r["result"]["isError"] == false && text(&r).contains("tunnel"), "{r}");
    let (_, r) = post(port, "segreto", &[], call(5, "type_command", json!({ "server": "Questo Mac", "command": "du -sh ~" }))).await;
    assert!(r["result"]["isError"] == false && text(&r).contains("senza Invio"), "{r}");
    let (_, r) = post(port, "segreto", &[], call(6, "type_command", json!({ "server": "Questo Mac", "command": "ls\nrm -rf ~" }))).await;
    assert_eq!(r["result"]["isError"], true, "never two lines: {r}");
    let (_, r) = post(port, "segreto", &[], call(7, "terminal_read", json!({ "id": "x" }))).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("Impostazioni"), "{r}");
    let (_, r) = post(port, "segreto", &[], call(8, "propose_sql", json!({ "server": "cliente-uno", "resource": "db", "sql": "DELETE FROM t WHERE id = 1", "reason": "prova" }))).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("non sono consentite"), "{r}");

    // Switched on in the settings: listed at once (no restart of the endpoint).
    let mut s = connector_lib::mcp::external::load(&state.store).await;
    s.context = true;
    s.propose = true;
    connector_lib::mcp::external::save(&state.store, &s).await.unwrap();
    let (_, r) = post(port, "segreto", &[], json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list"})).await;
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"terminal_read") && names.contains(&"propose_sql") && !names.contains(&"shell_exec"), "{names:?}");
    // Allowed now: it fails further on (no SSH here), not on the setting.
    let (_, r) = post(port, "segreto", &[], call(10, "propose_sql", json!({ "server": "cliente-uno", "resource": "db", "sql": "DELETE FROM t WHERE id = 1", "reason": "prova" }))).await;
    assert!(!text(&r).contains("non sono consentite"), "{r}");
    let (_, r) = post(port, "segreto", &[], call(11, "shell_exec", json!({ "server": "cliente-uno", "command": "ls" }))).await;
    assert_eq!(r["result"]["isError"], true, "never a shell: {r}");

    // Wrong token, a browser, a rebinding DNS name.
    assert_eq!(post(port, "altro", &[], init.clone()).await.0, 401);
    assert_eq!(post(port, "segreto", &[("origin", "https://evil.example")], init.clone()).await.0, 403);
    assert_eq!(post(port, "segreto", &[("host", "evil.example")], init.clone()).await.0, 403);
    // The token of the external endpoint is not a session token of the other endpoint, and vice versa.
    assert!(state.agents.list(None).is_empty());
}

/// By hand, with the real Claude Code: `CONNECTOR_EXT_PORT=47899 cargo test --test external_mcp serve_for_claude -- --ignored`
/// keeps the endpoint up (token «prova») for 2 minutes.
#[tokio::test]
#[ignore]
async fn serve_for_claude() {
    let port: u16 = std::env::var("CONNECTOR_EXT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(47899);
    let dir = std::env::temp_dir().join(format!("connector-ext-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let srv: ServerConfig = serde_json::from_value(json!({ "id": "s", "name": "cliente-uno", "group": "g", "agents": true, "ssh": { "host": "127.0.0.1", "port": 22, "user": "x", "auth": { "type": "agent" } } })).unwrap();
    store.upsert_server(&srv).await.unwrap();
    let state = Arc::new(AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew)));
    state.agents.external_start_with(state.clone(), port, "prova".into()).await.unwrap();
    println!("{}", connector_lib::mcp::external::command(port, "prova"));
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
}

/// A proposal from Claude Code through the external endpoint, against dev/ sshd (CONNECTOR_IT=1):
/// refused, then approved and written; a third one is dropped when the endpoint stops.
#[tokio::test]
async fn proposals_through_the_external_endpoint() {
    use connector_lib::mcp::propose::Decision;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-ext-prop-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let app = format!("/tmp/ext-app-{}", uuid::Uuid::new_v4().simple());
    let key = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let srv: ServerConfig = serde_json::from_value(json!({
        "id": "srvx", "name": "cliente-due", "group": "g", "agents": true, "appPath": format!("{app}/"),
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key } }
    }))
    .unwrap();
    store.upsert_server(&srv).await.unwrap();
    let state = Arc::new(AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew)));
    let (_, target) = state.ssh_target("srvx").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    let o = ssh.exec(&format!("mkdir -p {app}/app && cd {app} && git init -q && touch artisan && printf '<?php\\nreturn \"old\";\\n' > app/Order.php && git add -A && git -c user.email=t@t -c user.name=t commit -qm init")).await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");
    let mut s = connector_lib::mcp::external::load(&state.store).await;
    s.propose = true;
    connector_lib::mcp::external::save(&state.store, &s).await.unwrap();
    let port = state.agents.external_start_with(state.clone(), 0, "segreto".into()).await.unwrap();

    let propose = |old: &str, new: &str| {
        let args = json!({ "server": "cliente-due", "files": [{ "path": "app/Order.php", "edits": [{ "old": format!("\"{old}\""), "new": format!("\"{new}\"") }] }], "reason": "prova" });
        tokio::spawn(async move { post(port, "segreto", &[], json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "propose_file", "arguments": args}})).await.1 })
    };
    let pending = || async {
        for _ in 0..200 {
            if let Some(p) = state.agents.pending().into_iter().next() {
                return p;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("no proposal");
    };
    let decide = |id: &str, approve: bool| state.agents.decide(id, Decision { approve, sql: None, reason: (!approve).then(|| "non ora".into()), files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
    let text = |r: &Value| r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string();

    let call = propose("old", "new");
    let p = pending().await;
    assert_eq!(p.agent, "Claude Code esterno", "who proposes, in the dialog");
    decide(&p.id, false);
    let r = call.await.unwrap();
    assert!(text(&r).contains("RIFIUTATO") && text(&r).contains("non ora"), "{r}");
    assert!(ssh.exec(&format!("cat {app}/app/Order.php")).await.unwrap().stdout.contains("\"old\""));

    let call = propose("old", "new");
    let p = pending().await;
    decide(&p.id, true);
    let r = call.await.unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(ssh.exec(&format!("cat {app}/app/Order.php")).await.unwrap().stdout.contains("\"new\""), "{r}");

    // Waiting when the endpoint stops (switched off, a new token): dropped.
    let _call = propose("new", "newer");
    let _ = pending().await;
    let st = state.agents.external_apply(state.clone()).await;
    assert!(!st.listening);
    assert!(state.agents.pending().is_empty(), "the proposal waiting is gone");
    let _ = ssh.exec(&format!("rm -rf {app}")).await;
}

async fn hook(port: u16, token: &str, extra: &[(&str, &str)], body: Value) -> (u16, Value) {
    let mut r = reqwest::Client::new().post(format!("http://127.0.0.1:{port}/hook")).header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
    for (k, v) in extra {
        r = r.header(*k, *v);
    }
    let resp = r.body(body.to_string()).send().await.unwrap();
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The plugin's hooks: sessions of Claude Code, and Bash commands towards production waiting for the user.
#[tokio::test]
async fn hook_endpoint() {
    let dir = std::env::temp_dir().join(format!("connector-hook-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let prod: ServerConfig = serde_json::from_value(json!({ "id": "p", "name": "cliente-prod", "group": "g", "production": true, "ssh": { "host": "10.99.0.7", "port": 22, "user": "x", "auth": { "type": "agent" } } })).unwrap();
    let test: ServerConfig = serde_json::from_value(json!({ "id": "t", "name": "cliente-test", "group": "g", "ssh": { "host": "10.99.0.8", "port": 22, "user": "x", "auth": { "type": "agent" } } })).unwrap();
    store.upsert_server(&prod).await.unwrap();
    store.upsert_server(&test).await.unwrap();
    let state = Arc::new(AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew)));
    let port = state.agents.external_start_with(state.clone(), 0, "segreto".into()).await.unwrap();
    let ev = |name: &str, extra: Value| {
        let mut v = json!({ "session_id": "hook-test-1", "cwd": "/Users/x/projects/app", "hook_event_name": name });
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    };

    assert_eq!(hook(port, "altro", &[], ev("SessionStart", json!({}))).await.0, 401);
    assert_eq!(hook(port, "segreto", &[("origin", "https://evil.example")], ev("SessionStart", json!({}))).await.0, 403);

    let (st, r) = hook(port, "segreto", &[], ev("SessionStart", json!({}))).await;
    assert_eq!((st, r), (200, json!({})));
    hook(port, "segreto", &[], ev("UserPromptSubmit", json!({ "prompt": "sistema il login" }))).await;
    let s = connector_lib::claude_sessions::list().into_iter().find(|s| s.id == "hook-test-1").unwrap();
    assert_eq!(s.project, "app");
    assert_eq!(s.title.as_deref(), Some("sistema il login"));

    // Not towards production: no decision, at once.
    let bash = |cmd: &str| ev("PreToolUse", json!({ "tool_name": "Bash", "tool_input": { "command": cmd } }));
    assert_eq!(hook(port, "segreto", &[], bash("ls -la && ssh 10.99.0.8 uptime")).await.1, json!({}));

    // Towards production: waits for the user, who approves, then rejects.
    for approve in [true, false] {
        let st2 = state.clone();
        let answer = tokio::spawn(async move {
            for _ in 0..100 {
                if let Some(p) = st2.agents.pending().into_iter().find(|p| p.kind == "prodguard") {
                    assert_eq!(p.server_name, "cliente-prod");
                    let d: connector_lib::mcp::propose::Decision = serde_json::from_value(json!({ "approve": approve, "reason": "non ora" })).unwrap();
                    st2.agents.decide(&p.id, d).unwrap();
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("nessuna proposta");
        });
        let (_, r) = hook(port, "segreto", &[], bash("cd /srv && ssh deploy@10.99.0.7 'php artisan migrate'")).await;
        answer.await.unwrap();
        let out = &r["hookSpecificOutput"];
        assert_eq!(out["permissionDecision"], if approve { "allow" } else { "deny" }, "{r}");
        if !approve {
            assert!(out["permissionDecisionReason"].as_str().unwrap().contains("non ora"), "{r}");
        }
    }
    let log = state.store.list_prod_log(None, "", 10).await.unwrap();
    assert!(log.iter().any(|l| l.action.contains("Claude Code (Mac): comando consentito")), "{log:?}");

    // Switched off: no decision.
    let mut s = connector_lib::mcp::external::load(&state.store).await;
    s.prod_guard = false;
    connector_lib::mcp::external::save(&state.store, &s).await.unwrap();
    assert_eq!(hook(port, "segreto", &[], bash("ssh 10.99.0.7 uptime")).await.1, json!({}));

    hook(port, "segreto", &[], ev("SessionEnd", json!({}))).await;
    assert!(!connector_lib::claude_sessions::list().iter().any(|s| s.id == "hook-test-1"));
}
