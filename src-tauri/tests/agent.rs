//! Agents (MCP) against dev/ sshd (127.0.0.1:2222). CONNECTOR_IT=1.
use std::path::PathBuf;

use connector_lib::model::ServerConfig;
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn server(key: &str) -> ServerConfig {
    serde_json::from_value(serde_json::json!({
        "id": "srv", "name": "srv", "group": "test", "appPath": "/srv/app/",
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key } }
    }))
    .unwrap()
}

fn key() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap().to_string_lossy().into_owned()
}

#[tokio::test]
async fn remote_forward_reaches_the_mac() {
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    // A local "service": answers every connection with a greeting and what it received.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let _ = s.write_all(format!("mac:{}", String::from_utf8_lossy(&buf[..n]).trim()).as_bytes()).await;
            });
        }
    });
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let target = SshTarget { config: server(&key()).ssh.unwrap(), secret: None, forward_agent: false };
    let session = pool.get(&target).await.unwrap();
    let port = session.forward_remote(local).await.unwrap();
    assert!(port > 0);
    eprintln!("remote port {port}");
    let out = session.exec(&format!("echo hello | nc -w 3 127.0.0.1 {port}")).await.unwrap();
    assert_eq!(out.stdout.trim(), "mac:hello", "{out:?}");
    // Twice: every connection is forwarded.
    let out = session.exec(&format!("echo again | nc -w 3 127.0.0.1 {port}")).await.unwrap();
    assert_eq!(out.stdout.trim(), "mac:again", "{out:?}");
    session.cancel_forward(port).await;
    let out = session.exec(&format!("echo x | nc -w 2 127.0.0.1 {port}; echo rc=$?")).await.unwrap();
    assert!(!out.stdout.contains("mac:"), "port still open after cancel: {out:?}");
}

mod mcp {
    use super::*;
    use connector_lib::manager::AppState;
    use connector_lib::model::{ConnectionConfig, DbKind};
    use connector_lib::ssh::SshSession;
    use connector_lib::store::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;

    fn resource(id: &str, name: &str, kind: DbKind, host: &str, user: &str) -> ConnectionConfig {
        serde_json::from_value(json!({
            "id": id, "serverId": "srv", "name": name, "kind": kind, "host": host, "port": 0, "username": user,
            "database": "sinlog", "redisDb": 0
        }))
        .unwrap()
    }

    /// A JSON-RPC call made FROM the server (inside the sshd container) through the forwarded port.
    async fn call(ssh: &SshSession, port: u32, token: &str, body: Value) -> (Option<Value>, String) {
        let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let cmd = format!(
            "wget -q -S -O - --header {} --header 'Content-Type: application/json' --header 'Accept: application/json, text/event-stream' --post-data {} http://127.0.0.1:{port}/mcp",
            q(&format!("Authorization: Bearer {token}")),
            q(&body.to_string())
        );
        let out = ssh.exec(&cmd).await.unwrap();
        (serde_json::from_str(out.stdout.trim()).ok(), out.stderr)
    }

    async fn tool(ssh: &SshSession, port: u32, token: &str, name: &str, args: Value) -> (bool, String) {
        let (r, err) = call(ssh, port, token, json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": args}})).await;
        let r = r.unwrap_or_else(|| panic!("{name}: no JSON reply: {err}"));
        let res = &r["result"];
        (res["isError"].as_bool().unwrap_or(true), res["content"][0]["text"].as_str().unwrap_or("").to_string())
    }

    #[tokio::test]
    async fn tools_through_the_tunnel() {
        if std::env::var("CONNECTOR_IT").is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("connector-agent-{}", uuid::Uuid::new_v4()));
        let store = Store::open(&dir.join("app.db")).await.unwrap();
        let mut srv = server(&key());
        srv.production = true;
        srv.agents = true;
        store.upsert_server(&srv).await.unwrap();
        let my_id = format!("my-{}", uuid::Uuid::new_v4());
        let rd_id = format!("rd-{}", uuid::Uuid::new_v4());
        // SinLog v6: the app database is PostgreSQL.
        store.upsert(&resource(&my_id, "Database", DbKind::Postgres, "postgres", "sinlog")).await.unwrap();
        store.upsert(&resource(&rd_id, "Cache", DbKind::Redis, "redis", "")).await.unwrap();
        let mut hidden = resource("hidden", "Nascosta", DbKind::Postgres, "postgres", "sinlog");
        hidden.agent = Some(connector_lib::model::AgentOptions { enabled: false, ..Default::default() });
        store.upsert(&hidden).await.unwrap();
        let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
        let state = Arc::new(AppState::new(store, pool.clone()));
        // The keychain may be unavailable here: the resources are opened with their password.
        for (id, pw) in [(&my_id, "sinlogpw"), (&rd_id, "redispw")] {
            let cfg = state.store.get(id).await.unwrap();
            let open = connector_lib::drivers::open(pool.clone(), cfg, connector_lib::model::ResolvedSecrets { db_password: Some(pw.into()), ssh_secret: None }).await.unwrap();
            state.open.write().await.insert(id.clone(), Arc::new(open));
        }
        // The Laravel queue tables of the app (the dev PostgreSQL has no seed).
        {
            let pg = state.get_open(&my_id).await.unwrap();
            for q in [
                "CREATE TABLE IF NOT EXISTS jobs (id BIGSERIAL PRIMARY KEY, queue VARCHAR(255) NOT NULL, payload TEXT NOT NULL, attempts SMALLINT NOT NULL, reserved_at INTEGER NULL, available_at INTEGER NOT NULL, created_at INTEGER NOT NULL)",
                "CREATE TABLE IF NOT EXISTS failed_jobs (id BIGSERIAL PRIMARY KEY, uuid VARCHAR(255) UNIQUE, connection TEXT NOT NULL, queue TEXT NOT NULL, payload TEXT NOT NULL, exception TEXT NOT NULL, failed_at TIMESTAMP(0) NOT NULL DEFAULT CURRENT_TIMESTAMP)",
            ] {
                let o = pg.run_query("setup", None, q.into(), 1, "setup").await.unwrap();
                assert!(o.error.is_none(), "{o:?}");
            }
        }
        let start = state.agents.start(state.clone(), "srv", "codex", false, None).await.unwrap();
        let (_, target) = state.ssh_target("srv").await.unwrap();
        let ssh = state.ssh.get(&target).await.unwrap();
        let (port, token) = (start.remote_port, start.token.clone());

        // Handshake.
        let (r, err) = call(&ssh, port, &token, json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}})).await;
        let r = r.unwrap_or_else(|| panic!("initialize: {err}"));
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(r["result"]["instructions"].as_str().unwrap().contains("«Database»"), "{r}");
        assert_eq!(state.agents.list(Some("srv"))[0].client.as_deref(), Some("t 1"), "connection recorded");
        let (r, _) = call(&ssh, port, &token, json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "connector://resources"}})).await;
        assert!(r.as_ref().unwrap()["result"]["contents"][0]["text"].as_str().unwrap().contains("Database"), "{r:?}");
        let (r, _) = call(&ssh, port, &token, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
        let names: Vec<&str> = r.as_ref().unwrap()["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"db_query") && names.contains(&"redis_get") && names.contains(&"mqtt_listen"), "{names:?}");
        assert!(!names.contains(&"shell_exec"), "shell only for brave sessions on the Mac");
        let (e, t) = tool(&ssh, port, &token, "shell_exec", json!({"command": "id", "reason": "x"})).await;
        assert!(e && t.contains("solo per Claude Code"), "{t}");
        // A notification: accepted, no body.
        let (r, err) = call(&ssh, port, &token, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await;
        assert!(r.is_none() && err.contains("202"), "{err}");

        // Resources: the hidden one is not offered.
        let (e, t) = tool(&ssh, port, &token, "resources", json!({})).await;
        assert!(!e && t.contains("Database") && t.contains("Cache") && !t.contains("Nascosta"), "{t}");

        // SQL: reads, masking by column name, refusals.
        let (e, t) = tool(&ssh, port, &token, "db_query", json!({"resource": "Database", "sql": "SELECT 'mario.rossi@example.it' AS email, 'Mario' AS nome, 42 AS n"})).await;
        assert!(!e, "{t}");
        assert!(t.contains("m•••@e•••.it") && t.contains("Mario") && !t.contains("mario.rossi"), "{t}");
        let (e, t) = tool(&ssh, port, &token, "db_query", json!({"resource": "Database", "sql": "DELETE FROM jobs"})).await;
        assert!(e && t.contains("lettura"), "{t}");
        let (e, t) = tool(&ssh, port, &token, "db_query", json!({"resource": "Database", "sql": "SELECT 1; DROP TABLE jobs"})).await;
        assert!(e, "{t}");
        let (e, t) = tool(&ssh, port, &token, "db_schema", json!({"resource": "Database"})).await;
        assert!(!e && t.contains("failed_jobs"), "{t}");
        let (e, t) = tool(&ssh, port, &token, "db_schema", json!({"resource": "database", "table": "failed_jobs"})).await;
        assert!(!e && t.contains("exception"), "{t}");
        let (e, t) = tool(&ssh, port, &token, "laravel_failed_jobs", json!({"resource": "Database", "limit": 2})).await;
        assert!(!e && t.contains("\"total\""), "{t}");
        let (e, t) = tool(&ssh, port, &token, "db_query", json!({"resource": "Nascosta", "sql": "SELECT 1"})).await;
        assert!(e && t.contains("non disponibile"), "{t}");

        // Redis.
        let (e, t) = tool(&ssh, port, &token, "redis_scan", json!({"resource": "Cache", "pattern": "*"})).await;
        assert!(!e, "{t}");
        let (e, t) = tool(&ssh, port, &token, "redis_info", json!({"resource": "Cache"})).await;
        assert!(!e && t.contains("redis_version"), "{t}");
        let (e, _) = tool(&ssh, port, &token, "redis_get", json!({"resource": "Database", "key": "x"})).await;
        assert!(e, "redis tool on a SQL resource");

        // Production log has the calls.
        let log = state.store.list_prod_log(Some("srv"), "", 100).await.unwrap();
        assert!(log.iter().any(|l| l.action.starts_with("Agente") && l.detail.contains("DELETE FROM jobs") && l.error.is_some()), "{log:?}");
        assert!(state.agents.list(Some("srv"))[0].calls.len() >= 10);

        // A real MCP client (official TypeScript SDK, the transport OpenCode uses), when available.
        if let Ok(script) = std::env::var("CONNECTOR_MCP_CLIENT") {
            let local = state.agents.local_port().await.unwrap();
            let out = tokio::process::Command::new("node").arg(&script).arg(format!("http://127.0.0.1:{local}/mcp")).arg(&token).output().await.unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            eprintln!("{text}{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success() && text.contains("SDK-OK"), "SDK client failed");
            assert!(text.contains("query: false") && text.contains("a•••@b•••.it") && text.contains("refused: true"), "{text}");
        }

        // Proposals: nothing is written until the user decides.
        {
            use connector_lib::mcp::propose::Decision;
            let my = state.get_open(&my_id).await.unwrap();
            let t = format!("agent_t_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
            for q in [format!("CREATE TABLE {t} (id INT PRIMARY KEY, stato VARCHAR(20))"), format!("INSERT INTO {t} VALUES (1, 'aperto'), (2, 'aperto'), (3, 'chiuso')")] {
                let o = my.run_query("setup", None, q, 1, "setup").await.unwrap();
                assert!(o.error.is_none(), "{o:?}");
            }
            let read = |q: String| {
                let my = my.clone();
                async move { my.run_query("chk", None, q, 10, "chk").await.unwrap().results.last().unwrap().rows.clone() }
            };
            // Refused at once: no WHERE.
            let (e, txt) = tool(&ssh, port, &token, "propose_sql", json!({"resource": "Database", "sql": format!("DELETE FROM {t}"), "reason": "pulizia"})).await;
            assert!(e && txt.contains("senza WHERE"), "{txt}");
            assert!(state.agents.pending().is_empty());

            // Approved: the waiting call returns the rows changed.
            let call_bg = |args: Value| {
                let (ssh, token) = (ssh.clone(), token.clone());
                tokio::spawn(async move { tool(&ssh, port, &token, "propose_sql", args).await })
            };
            let wait_pending = || async {
                for _ in 0..100 {
                    if let Some(p) = state.agents.pending().into_iter().next() {
                        return p;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                panic!("no proposal");
            };
            let h = call_bg(json!({"resource": "Database", "sql": format!("UPDATE {t} SET stato = 'evaso' WHERE id = 1"), "reason": "l'ordine 1 è stato spedito"}));
            let p = wait_pending().await;
            assert_eq!(p.items[0].count, Some(1), "{p:?}");
            assert!(p.items[0].before.as_ref().unwrap().to_string().contains("aperto"), "{p:?}");
            assert_eq!(p.reason, "l'ordine 1 è stato spedito");
            assert_eq!(read(format!("SELECT stato FROM {t} WHERE id = 1")).await[0][0].as_deref(), Some("aperto"), "written before approval");
            state.agents.decide(&p.id, Decision { approve: true, sql: None, reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
            let (e, txt) = h.await.unwrap();
            assert!(!e && txt.contains("istruzione 1: 1 righe"), "{txt}");
            assert_eq!(read(format!("SELECT stato FROM {t} WHERE id = 1")).await[0][0].as_deref(), Some("evaso"));

            // Rejected with a reason: nothing changes, the agent reads why.
            let h = call_bg(json!({"resource": "Database", "sql": format!("DELETE FROM {t} WHERE stato = 'chiuso'"), "reason": "righe vecchie"}));
            let p = wait_pending().await;
            state.agents.decide(&p.id, Decision { approve: false, sql: None, reason: Some("servono per lo storico".into()), files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
            let (_, txt) = h.await.unwrap();
            assert!(txt.contains("RIFIUTATO") && txt.contains("servono per lo storico"), "{txt}");
            assert_eq!(read(format!("SELECT COUNT(*) FROM {t}")).await[0][0].as_deref(), Some("3"));

            // Edited by the user: the edited SQL runs (checked again), atomically.
            let h = call_bg(json!({"resource": "Database", "sql": format!("UPDATE {t} SET stato = 'evaso' WHERE stato = 'aperto'"), "reason": "tutti spediti"}));
            let p = wait_pending().await;
            assert_eq!(p.items[0].count, Some(1));
            let bad = state.agents.decide(&p.id, Decision { approve: true, sql: Some(format!("UPDATE {t} SET stato = 'evaso' WHERE id = 2; DROP TABLE {t}")), reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None });
            assert!(bad.unwrap_err().to_string().contains("DROP"), "edited SQL is checked before sending");
            assert_eq!(state.agents.pending().len(), 1, "still waiting after a refused edit");
            state.agents.decide(&p.id, Decision { approve: true, sql: Some(format!("UPDATE {t} SET stato = 'evaso' WHERE id = 2")), reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
            let (e, txt) = h.await.unwrap();
            assert!(!e && txt.contains("con modifiche dell'utente") && txt.contains("id = 2"), "{txt}");
            assert_eq!(read(format!("SELECT stato FROM {t} WHERE id = 2")).await[0][0].as_deref(), Some("evaso"));

            // Redis: DEL of a lock, after approval.
            let rd = state.get_open(&rd_id).await.unwrap();
            let key = format!("agent-test:lock:{}", uuid::Uuid::new_v4().simple());
            rd.redis().unwrap().exec(0, &[b"SET".to_vec(), key.clone().into_bytes(), b"1".to_vec()]).await.unwrap();
            let (ssh2, token2) = (ssh.clone(), token.clone());
            let k2 = key.clone();
            let h = tokio::spawn(async move { tool(&ssh2, port, &token2, "propose_redis", json!({"resource": "Cache", "commands": [["DEL", k2]], "reason": "lock rimasto dopo un crash"})).await });
            let p = wait_pending().await;
            assert!(p.items[0].before.as_ref().unwrap().to_string().contains("string"), "{p:?}");
            state.agents.decide(&p.id, Decision { approve: true, sql: None, reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
            let (e, txt) = h.await.unwrap();
            assert!(!e && txt.contains("\"approved\":true"), "{txt}");
            let r = rd.redis().unwrap().exec(0, &[b"EXISTS".to_vec(), key.into_bytes()]).await.unwrap();
            assert_eq!(serde_json::to_value(&r).unwrap()["v"], 0);
            let (e, txt) = tool(&ssh, port, &token, "propose_redis", json!({"resource": "Cache", "commands": [["FLUSHALL", "x"]], "reason": "x"})).await;
            assert!(e && txt.contains("FLUSHALL"), "{txt}");

            // API: saved requests. GET runs at once (masked, no cookies), POST needs approval.
            {
                use connector_lib::api::{self, ApiItem};
                let http = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let hport = http.local_addr().unwrap().port();
                let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
                let seen2 = seen.clone();
                tokio::spawn(async move {
                    loop {
                        let Ok((mut c, _)) = http.accept().await else { continue };
                        let seen = seen2.clone();
                        tokio::spawn(async move {
                            let mut buf = vec![0u8; 16384];
                            let n = c.read(&mut buf).await.unwrap_or(0);
                            let req = String::from_utf8_lossy(&buf[..n]).to_string();
                            seen.lock().unwrap().push(req.clone());
                            // Path only: a server echoing the query would hand the key back itself.
                            let line = req.lines().next().unwrap_or("").split('?').next().unwrap_or("").to_string();
                            let body = json!({ "richiesta": line, "email": "mario.rossi@example.it" }).to_string();
                            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: laravel_session=segreta\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                            let _ = c.write_all(resp.as_bytes()).await;
                        });
                    }
                });
                let it = |id: &str, kind: &str, data: Value| ApiItem { id: id.into(), server_id: "srv".into(), kind: kind.into(), data, updated_at: String::new() };
                let req = |name: &str, method: &str, url: &str| json!({ "name": name, "parentId": "fa", "sort": 0, "method": method, "url": url, "via": "direct", "headers": [], "params": [], "body": { "type": "none" }, "auth": { "type": "inherit" } });
                let mut hidden = req("Segreta", "GET", "{{base_url}}/x");
                hidden["agents"] = json!(false);
                let mut close = req("Chiudi ordine", "POST", "{{base_url}}/ordini/{ordine}/chiudi");
                close["body"] = json!({ "type": "json", "text": "{}" });
                api::save_items(&state.store, vec![
                    it("fa", "folder", json!({ "name": "Ordini", "parentId": null, "sort": 0, "auth": { "type": "bearer", "token": "{{token}}", "prefix": "" } })),
                    it("ra", "request", req("Stato", "GET", "{{base_url}}/stato")),
                    it("rb", "request", close),
                    it("rc", "request", hidden),
                    it("rd", "request", { let mut k = req("Con chiave", "GET", "{{base_url}}/k"); k["auth"] = json!({ "type": "apikey", "key": "api_key", "value": "{{api_key}}", "inQuery": true }); k }),
                    it("ea", "env", json!({ "name": "Locale", "vars": [{ "key": "base_url", "value": format!("http://127.0.0.1:{hport}"), "enabled": true }, { "key": "token", "value": "tok-123", "enabled": true }, { "key": "api_key", "value": "K-SEGRETA", "enabled": true }] })),
                ]).await.unwrap();
                let (e, t) = tool(&ssh, port, &token, "api_requests", json!({})).await;
                assert!(!e && t.contains("Ordini / Stato") && t.contains("{{base_url}}") && !t.contains("Segreta") && !t.contains("tok-123"), "{t}");
                let (e, t) = tool(&ssh, port, &token, "api_call", json!({ "request": "Stato" })).await;
                assert!(!e && t.contains("\"status\":200") && !t.contains("laravel_session") && !t.contains("mario.rossi@"), "{t}");
                assert!(seen.lock().unwrap().iter().any(|r| r.contains("GET /stato") && r.contains("Bearer tok-123")), "folder auth with the variable");
                let (e, t) = tool(&ssh, port, &token, "api_call", json!({ "request": "Con chiave" })).await;
                assert!(!e && !t.contains("K-SEGRETA") && t.contains("{{api_key}}"), "a key in the query never reaches the agent: {t}");
                assert!(seen.lock().unwrap().iter().any(|r| r.contains("api_key=K-SEGRETA")), "but it is sent");
                let (e, t) = tool(&ssh, port, &token, "api_call", json!({ "request": "Chiudi ordine", "pathParams": { "ordine": 7 } })).await;
                assert!(e && t.contains("propose_api"), "{t}");
                let (e, t) = tool(&ssh, port, &token, "propose_api", json!({ "request": "Chiudi ordine", "reason": "spedito" })).await;
                assert!(e && t.contains("pathParams"), "{t}");
                let (ssh3, token3) = (ssh.clone(), token.clone());
                let h = tokio::spawn(async move { tool(&ssh3, port, &token3, "propose_api", json!({ "request": "Chiudi ordine", "pathParams": { "ordine": 7 }, "body": { "motivo": "spedito" }, "reason": "l'ordine è stato spedito" })).await });
                let p = wait_pending().await;
                assert_eq!(p.kind, "api");
                assert!(p.items[0].text.contains("POST") && p.items[0].text.contains("/ordini/7/chiudi"), "{p:?}");
                assert!(!seen.lock().unwrap().iter().any(|r| r.contains("POST")), "sent before approval");
                state.agents.decide(&p.id, Decision { approve: true, sql: None, reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
                let (e, txt) = h.await.unwrap();
                assert!(!e && txt.contains("Approvata e inviata"), "{txt}");
                assert!(seen.lock().unwrap().iter().any(|r| r.contains("POST /ordini/7/chiudi") && r.contains("spedito")), "approved call sent");
                let hist = api::history(&state.store, "rb").await.unwrap();
                assert!(hist[0].env_name.as_deref().is_some_and(|n| n.contains("agente codex")), "{:?}", hist[0].env_name);
            }

            let _ = my.run_query("setup", None, format!("DROP TABLE {t}"), 1, "drop").await;
            let log = state.store.list_prod_log(None, "", 200).await.unwrap();
            assert!(log.iter().any(|l| l.action.contains("modifica approvata")) && log.iter().any(|l| l.action.contains("proposta rifiutata")), "{log:?}");
        }

        // Wrong token, then the session ends: 401 and the port closes.
        let (r, err) = call(&ssh, port, "nope", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await;
        assert!(r.is_none() && err.contains("401"), "{err}");
        state.agents.end(&state, &start.id, "test").await;
        let (r, _) = call(&ssh, port, &token, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await;
        assert!(r.is_none(), "still answering after the end");

        // Launch: token file + command, removed at the end.
        let l = state.agents.launch(state.clone(), "srv", "opencode", None).await.unwrap();
        assert!(l.command.starts_with("cd '/srv/app' && CONNECTOR_MCP_TOKEN=\"$(cat"), "{}", l.command);
        assert!(l.command.contains("OPENCODE_CONFIG_CONTENT=\"$(cat") && !l.command.contains(&token), "{}", l.command);
        assert!(l.command.len() < 600, "short enough to type in a terminal: {} bytes", l.command.len());
        let json = ssh.exec("cat ~/.cache/skipper/agent-*.json").await.unwrap().stdout;
        assert!(json.contains("Bearer {env:CONNECTOR_MCP_TOKEN}") && json.contains("\"edit\":\"deny\"") && !json.contains(&token), "{json}");
        let files = ssh.exec("ls -l ~/.cache/skipper/").await.unwrap();
        assert!(files.stdout.contains("-rw-------"), "{files:?}");
        // The command works in a real shell: the variables reach the program, the token read from the file.
        let echoed = ssh.exec(&l.command.replace(" opencode", " sh -c 'printf \"%s|%s\" \"$CONNECTOR_MCP_TOKEN\" \"$OPENCODE_CONFIG_CONTENT\"'").replace("cd '/srv/app' && ", "")).await.unwrap();
        let (tok, cfg) = echoed.stdout.split_once('|').unwrap_or_default();
        assert_eq!(tok.len(), 64, "{echoed:?}");
        let cfg: serde_json::Value = serde_json::from_str(cfg).unwrap();
        assert_eq!(cfg["mcp"]["connector"]["timeout"], 900000);
        state.agents.end(&state, &l.id, "test").await;
        let files = ssh.exec(&format!("ls ~/.cache/skipper/ | grep -c agent-{}", &l.id[..8])).await.unwrap();
        assert_eq!(files.stdout.trim(), "0");

        // Claude Code: the MCP server and the permissions in 600 files, read through the flags.
        let l = state.agents.launch(state.clone(), "srv", "claude", None).await.unwrap();
        assert!(l.command.len() < 600 && l.command.contains("--strict-mcp-config") && l.command.contains("--disallowedTools Edit Write NotebookEdit"), "{}", l.command);
        let shell = l.command.replace("cd '/srv/app' && ", "").replace(
            " claude ",
            " sh -c 'printf \"%s|\" \"$MCP_TOOL_TIMEOUT\" \"$CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT\"; cat \"$3\"; printf \"|\"; cat \"$5\"' claude ",
        );
        let out = ssh.exec(&shell).await.unwrap().stdout;
        let parts: Vec<&str> = out.split('|').collect();
        assert_eq!(&parts[..2], &["900000", "900000"], "{out}");
        let mcp: serde_json::Value = serde_json::from_str(parts[2]).unwrap_or_else(|_| panic!("{out}"));
        assert_eq!(mcp["mcpServers"]["connector"]["url"], format!("http://127.0.0.1:{}/mcp", l.remote_port));
        let settings: serde_json::Value = serde_json::from_str(parts[3]).unwrap();
        assert!(settings["permissions"]["deny"].to_string().contains("Read(**/.env)"), "{settings}");
        let perms = ssh.exec(&format!("stat -c %a ~/.cache/skipper/agent-{}.mcp.json", &l.id[..8])).await.unwrap().stdout;
        assert_eq!(perms.trim(), "600");
        // The token in the file works.
        let tok = mcp["mcpServers"]["connector"]["headers"]["Authorization"].as_str().unwrap().trim_start_matches("Bearer ").to_string();
        let (r, _) = call(&ssh, l.remote_port, &tok, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await;
        assert!(r.is_some(), "token of the Claude config accepted");
        state.agents.end(&state, &l.id, "test").await;
        let files = ssh.exec(&format!("ls ~/.cache/skipper/ | grep -c agent-{}", &l.id[..8])).await.unwrap();
        assert_eq!(files.stdout.trim(), "0");
        // Detection: the three agents, with the commands to install them.
        let found = connector_lib::mcp::launch::detect(&ssh, None).await.unwrap();
        assert_eq!(found.iter().map(|d| d.agent.as_str()).collect::<Vec<_>>(), ["opencode", "codex", "claude"]);
        assert!(found.iter().all(|d| d.install.starts_with("curl -fsSL https://")));

        // Agents off on the server: no session.
        let mut off = srv.clone();
        off.agents = false;
        state.store.upsert_server(&off).await.unwrap();
        assert!(state.agents.start(state.clone(), "srv", "codex", false, None).await.is_err());
    }
}

#[tokio::test]
async fn files_proposed_and_changed() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::propose::{Decision, EditedFile};
    use connector_lib::store::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-agent-files-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let app = format!("/tmp/agent-app-{}", uuid::Uuid::new_v4().simple());
    let mut srv = server(&key());
    srv.id = "srvf".into();
    srv.agents = true;
    srv.production = true;
    srv.app_path = Some(format!("{app}/"));
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool.clone()));
    let (_, target) = state.ssh_target("srvf").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    let sh = |c: String| {
        let ssh = ssh.clone();
        async move {
            let o = ssh.exec(&c).await.unwrap();
            assert_eq!(o.exit_code, Some(0), "{c}: {o:?}");
            o.stdout
        }
    };
    sh(format!(
        "mkdir -p {app}/app {app}/ro && cd {app} && git init -q && touch artisan && printf 'APP_KEY=segreto\\n' > .env && printf '.env\\n' > .gitignore \
         && printf '<?php\\nreturn \"old\";\\n' > app/Order.php && chmod 640 app/Order.php && printf '<?php\\n// altro\\n' > app/Other.php \
         && printf 'a\\n' > README && printf 'b\\n' > ro/B.php && mkdir -p public && printf 'PNG\\000\\001\\002' > public/logo.png && cp public/logo.png {app}.logo.orig && git add -A && git -c user.email=t@t -c user.name=t commit -qm init && printf 'local\\n' >> README"
    ))
    .await;

    let start = state.agents.start(state.clone(), "srvf", "opencode", false, None).await.unwrap();
    let info = state.agents.list(Some("srvf")).remove(0);
    assert!(info.git && info.project.as_deref() == Some("Laravel"), "{info:?}");
    let (port, token) = (start.remote_port, start.token.clone());
    let tool = |name: &'static str, args: Value| {
        let (ssh, token) = (ssh.clone(), token.clone());
        tokio::spawn(async move { mcp_tool(&ssh, port, &token, name, args).await })
    };
    let wait_pending = || async {
        for _ in 0..100 {
            if let Some(p) = state.agents.pending().into_iter().next() {
                return p;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("no proposal");
    };
    let decide = |id: &str, approve: bool, files: Option<Vec<EditedFile>>| state.agents.decide(id, Decision { approve, sql: None, reason: (!approve).then(|| "no".into()), files, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
    let order = || sh(format!("cat {app}/app/Order.php"));

    // Refused at once: secrets, outside the folder, dependencies.
    for (path, why) in [(".env", "password"), ("../x.php", ".."), ("vendor/a.php", "vendor"), ("/etc/passwd", "fuori")] {
        let (e, t) = tool("propose_file", json!({"files": [{"path": path, "content": "x"}], "reason": "r"})).await.unwrap();
        assert!(e && t.contains(why), "{path}: {t}");
    }
    let (e, t) = tool("propose_file", json!({"files": [{"path": "app/Order.php", "edits": [{"old": "nope", "new": "x"}]}], "reason": "r"})).await.unwrap();
    assert!(e && t.contains("non c'è"), "{t}");

    // Approved: two files (one new), nothing written before, permissions kept, backup saved.
    let h = tool("propose_file", json!({"files": [{"path": "app/Order.php", "edits": [{"old": "\"old\"", "new": "\"new\""}]}, {"path": "app/New.php", "content": "<?php\n// nuovo\n"}], "reason": "correggo il valore"}));
    let p = wait_pending().await;
    assert_eq!(p.kind, "file");
    assert_eq!(p.items.len(), 2);
    assert!(p.items[0].before.as_ref().unwrap()["old"].as_str().unwrap().contains("old"));
    assert!(order().await.contains("old"), "written before approval");
    decide(&p.id, true, None);
    let (e, t) = h.await.unwrap();
    assert!(!e && t.contains("Approvata") && t.contains("backup"), "{t}");
    assert!(order().await.contains("\"new\""));
    assert!(sh(format!("stat -c %a {app}/app/Order.php")).await.trim() == "640");
    assert!(sh(format!("cat {app}/app/New.php")).await.contains("nuovo"));
    assert!(sh("cat ~/.cache/skipper/backup/agent-*/*/app/Order.php".into()).await.contains("old"));

    // Rejected: nothing changes.
    let h = tool("propose_file", json!({"files": [{"path": "app/Order.php", "edits": [{"old": "\"new\"", "new": "\"bad\""}]}], "reason": "r"}));
    let p = wait_pending().await;
    decide(&p.id, false, None);
    let (_, t) = h.await.unwrap();
    assert!(t.contains("RIFIUTATO"), "{t}");
    assert!(order().await.contains("\"new\""));

    // Edited by the user: the user's text is written, the agent sees the difference.
    let h = tool("propose_file", json!({"files": [{"path": "app/Order.php", "edits": [{"old": "\"new\"", "new": "\"agent\""}]}], "reason": "r"}));
    let p = wait_pending().await;
    decide(&p.id, true, Some(vec![EditedFile { path: "app/Order.php".into(), content: "<?php\nreturn \"user\";\n".into() }]));
    let (e, t) = h.await.unwrap();
    assert!(!e && t.contains("CORRETTO") && t.contains("user"), "{t}");
    assert!(order().await.contains("\"user\""));

    // Changed after the proposal: nothing written.
    let h = tool("propose_file", json!({"files": [{"path": "app/Order.php", "edits": [{"old": "\"user\"", "new": "\"late\""}]}], "reason": "r"}));
    let p = wait_pending().await;
    sh(format!("printf '// altro\\n' >> {app}/app/Order.php")).await;
    decide(&p.id, true, None);
    let (e, t) = h.await.unwrap();
    assert!(e && t.contains("cambiato dopo la proposta"), "{t}");
    assert!(!order().await.contains("late"));

    // All or none: the second file cannot be written, the first goes back.
    sh(format!("chmod 444 {app}/ro/B.php && chmod 555 {app}/ro")).await;
    let before = sh(format!("cat {app}/app/Other.php")).await;
    let h = tool("propose_file", json!({"files": [{"path": "app/Other.php", "content": "<?php\n// cambiato\n"}, {"path": "ro/B.php", "content": "c\n"}], "reason": "r"}));
    let p = wait_pending().await;
    decide(&p.id, true, None);
    let (e, t) = h.await.unwrap();
    assert!(e && t.contains("ripristinati"), "{t}");
    assert_eq!(sh(format!("cat {app}/app/Other.php")).await, before);
    sh(format!("chmod 755 {app}/ro && chmod 644 {app}/ro/B.php")).await;

    // Changed files: Connector's, and one changed from the shell; README was already changed.
    sh(format!("sed -i 's/altro/shell/' {app}/app/Other.php && printf 'x' >> {app}/public/logo.png")).await;
    let changes = state.agents.changes(&state, &start.id).await.unwrap();
    let find = |rel: &str| changes.iter().find(|c| c.rel == rel).unwrap_or_else(|| panic!("{rel} missing: {changes:?}"));
    assert_eq!(find("app/New.php").origin, "connector");
    assert!(find("app/New.php").before.is_none());
    assert_eq!(find("app/Order.php").origin, "outside", "changed again after the approval");
    assert!(find("app/Order.php").before.as_deref().unwrap().contains("old"));
    let other = find("app/Other.php");
    assert!(other.origin == "outside" && other.revertable && other.after.as_deref().unwrap().contains("shell"));
    assert!(!changes.iter().any(|c| c.rel == "README"), "already changed before the session");
    // A tracked binary file: not «new», restored (never deleted).
    let logo = find("public/logo.png");
    assert!(!logo.is_new && logo.before.is_none() && logo.note.as_deref().unwrap_or("").contains("testo"), "{logo:?}");
    state.agents.revert(&state, &start.id, &logo.path).await.unwrap();
    sh(format!("cmp {app}/public/logo.png {app}.logo.orig")).await;
    // Back as they were.
    state.agents.revert(&state, &start.id, &other.path).await.unwrap();
    assert!(sh(format!("cat {app}/app/Other.php")).await.contains("altro"));
    state.agents.revert(&state, &start.id, &find("app/New.php").path).await.unwrap();
    assert!(sh(format!("test -e {app}/app/New.php && echo yes || echo no")).await.contains("no"));
    state.agents.revert(&state, &start.id, &find("app/Order.php").path).await.unwrap();
    assert!(order().await.contains("\"old\""));

    let log = state.store.list_prod_log(None, "", 200).await.unwrap();
    assert!(log.iter().any(|l| l.action.contains("file modificati")) && log.iter().any(|l| l.detail.contains("annullato")), "{log:?}");
    state.agents.end(&state, &start.id, "test").await;
    let _ = ssh.exec(&format!("rm -rf {app} {app}.logo.orig ~/.cache/skipper/backup")).await;
}

#[tokio::test]
async fn investigation_on_all_the_apps() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::investigate::{self, InvestigationInput};
    use connector_lib::model::LaravelAppDef;
    use connector_lib::store::Store;
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-agent-all-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let magazzino = format!("/tmp/skipper-magazzino-{}", uuid::Uuid::new_v4().simple());
    let mut srv = server(&key());
    srv.id = "srva".into();
    srv.agents = true;
    srv.apps = vec![LaravelAppDef { name: "magazzino".into(), path: magazzino.clone() }];
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool.clone()));
    let (_, target) = state.ssh_target("srva").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    ssh.exec(&format!("mkdir -p {magazzino}")).await.unwrap();
    let input = |app: &str| InvestigationInput {
        id: None,
        server_id: "srva".into(),
        title: "Errore".into(),
        text: "Non funziona".into(),
        mask: false,
        sent_text: "Non funziona".into(),
        guide: String::new(),
        status: None,
        outcome: None,
        reply: None,
        tone: None,
        images: None,
        gmail_thread: None,
        request: None,
        app: Some(app.into()),
    };
    // Only the server's apps (or all of them) are accepted.
    assert!(investigate::save(&state, input("/etc")).await.is_err());
    let inv = investigate::save(&state, input("*")).await.unwrap();
    assert_eq!(inv.app, "*");

    let l = state.agents.launch_investigation(state.clone(), &inv.id, "opencode").await.unwrap();
    let msg = l.first_message.clone().unwrap();
    let path = msg.split_whitespace().nth(1).unwrap();
    let brief = ssh.exec(&format!("cat {path}")).await.unwrap().stdout;
    assert!(brief.contains("/srv/app") && brief.contains("TUTTE le app") && brief.contains(&format!("magazzino ({magazzino})")), "{brief}");
    state.agents.end(&state, &l.id, "test").await;
    let _ = ssh.exec(&format!("rm -rf {magazzino}")).await;
}

#[tokio::test]
async fn investigation_brief_on_the_server() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::investigate::{self, ImageInput, InvestigationInput};
    use connector_lib::store::Store;
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-agent-inv-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let mut srv = server(&key());
    srv.id = "srvi".into();
    srv.agents = true;
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool.clone()));
    let text = "Buongiorno, l'ordine ORD-2026-1182 è fermo. Mario, mario.rossi@cliente.it, 333 1234567";
    let png = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"\x89PNG fake");
    let inv = investigate::save(
        &state,
        InvestigationInput {
            id: None,
            server_id: "srvi".into(),
            title: String::new(),
            text: text.into(),
            mask: true,
            sent_text: connector_lib::mcp::mask::free_text(text),
            guide: String::new(),
            status: None,
            outcome: None,
            reply: None,
            tone: None,
            images: Some(vec![ImageInput { name: "errore.png".into(), mime: "image/png".into(), data: format!("data:image/png;base64,{png}") }]),
            gmail_thread: None,
            request: None,
            app: None,
        },
    )
    .await
    .unwrap();
    assert!(inv.title.starts_with("Buongiorno") && inv.images.len() == 1 && inv.status == "aperta", "{inv:?}");

    let l = state.agents.launch_investigation(state.clone(), &inv.id, "opencode").await.unwrap();
    let msg = l.first_message.clone().unwrap();
    assert!(msg.contains("BRIEF.md") && msg.contains("1 screenshot"), "{msg}");
    let (_, target) = state.ssh_target("srvi").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    let path = msg.split_whitespace().nth(1).unwrap();
    let brief = ssh.exec(&format!("cat {path}")).await.unwrap().stdout;
    assert!(brief.contains("ORD-2026-1182") && !brief.contains("mario.rossi") && !brief.contains("1234567"), "{brief}");
    assert!(brief.contains("screenshot-1.png") && brief.contains("Come procedere") && brief.contains("/srv/app"), "{brief}");
    let shot = brief.lines().find(|l| l.contains("screenshot-1.png")).unwrap().trim_start_matches("- ").to_string();
    assert!(ssh.exec(&format!("cat {shot}")).await.unwrap().stdout.ends_with("PNG fake"));
    let perms = ssh.exec(&format!("stat -c %a {}", shot.rsplit_once('/').unwrap().0)).await.unwrap().stdout;
    assert!(perms.trim().ends_with("700"), "{perms}");

    state.agents.end(&state, &l.id, "test").await;
    assert!(ssh.exec(&format!("test -e {path} && echo yes || echo no")).await.unwrap().stdout.contains("no"), "removed at the end");
    let inv = investigate::get(&state, &inv.id).await.unwrap();
    assert!(inv.events.iter().any(|e| e.text.contains("OpenCode avviato")) && inv.events.iter().any(|e| e.text.contains("terminato")), "{:?}", inv.events);
    assert_eq!(investigate::images(&state, &inv.id).await.unwrap()[0].name, "errore.png");
}

/// A tool call from the server through the forwarded port: (isError, text).
async fn mcp_tool(ssh: &connector_lib::ssh::SshSession, port: u32, token: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let body = serde_json::json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let cmd = format!(
        "wget -q -O - --header {} --header 'Content-Type: application/json' --post-data {} http://127.0.0.1:{port}/mcp",
        q(&format!("Authorization: Bearer {token}")),
        q(&body.to_string())
    );
    let out = ssh.exec(&cmd).await.unwrap();
    let r: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_else(|_| panic!("{name}: {out:?}"));
    (r["result"]["isError"].as_bool().unwrap_or(true), r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string())
}

#[tokio::test]
async fn mqtt_messages_for_agents() {
    use connector_lib::model::{ConnectionConfig, DbKind, MqttOptions, ResolvedSecrets};
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let mut cfg: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "mq", "name": "Broker", "kind": DbKind::Mqtt, "host": "mqtt", "port": 1883, "username": "sinlog"
    }))
    .unwrap();
    cfg.ssh = server(&key()).ssh;
    cfg.mqtt = Some(MqttOptions { version: 5, client_id: format!("t-{}", uuid::Uuid::new_v4()), ..Default::default() });
    let pw = || ResolvedSecrets { db_password: Some("mqttpw".into()), ssh_secret: None };
    let publisher = connector_lib::drivers::open(pool.clone(), cfg.clone(), pw()).await.unwrap();
    let topic = format!("agent-test/{}", uuid::Uuid::new_v4().simple());
    publisher.mqtt().unwrap().publish(&format!("{topic}/m1/stato"), br#"{"stato":"fermo","email":"op@x.it"}"#.to_vec(), 1, true, None).await.unwrap();
    publisher.mqtt().unwrap().publish(&format!("{topic}/m2/stato"), b"marcia".to_vec(), 1, true, None).await.unwrap();

    // Retained values only: both machines, quickly.
    let mut c2 = cfg.clone();
    c2.mqtt.as_mut().unwrap().client_id = format!("t-{}", uuid::Uuid::new_v4());
    let reader = connector_lib::drivers::open(pool.clone(), c2, pw()).await.unwrap();
    let msgs = connector_lib::mcp::tools::mqtt_messages(&reader, &format!("{topic}/+/stato"), std::time::Duration::from_secs(2), true).await.unwrap();
    assert_eq!(msgs.len(), 2, "{msgs:?}");
    assert!(msgs.iter().all(|m| m["retain"] == true));
    // Live: a message published while listening.
    let t = topic.clone();
    let p2 = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        publisher.mqtt().unwrap().publish(&format!("{t}/m1/pezzi"), b"12".to_vec(), 0, false, None).await.unwrap();
        publisher
    });
    let live = connector_lib::mcp::tools::mqtt_messages(&reader, &format!("{topic}/m1/#"), std::time::Duration::from_secs(2), false).await.unwrap();
    assert!(live.iter().any(|m| m["topic"].as_str().unwrap().ends_with("/m1/pezzi") && m["payload"] == "12"), "{live:?}");
    // Clean the retained messages.
    let publisher = p2.await.unwrap();
    for m in ["m1", "m2"] {
        publisher.mqtt().unwrap().publish(&format!("{topic}/{m}/stato"), vec![], 1, true, None).await.unwrap();
    }
}

/// Claude Code on this Mac reaches the endpoint directly and runs commands on the
/// server with `shell_exec`; plain reads run at once, the rest wait for the user.
#[tokio::test]
async fn brave_local_session() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::propose::Decision;
    use connector_lib::store::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-brave-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let mut srv = server(&key());
    srv.agents = true;
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool));

    // Brave mode off: Claude Code on the Mac still starts (agents' access is enough), but
    // passwordless sudo cannot be switched on.
    assert!(!srv.brave);
    let e = state.agents.brave_enable(state.clone(), "srv", Some("x"), 15, "prova", Default::default()).await.unwrap_err();
    assert!(e.to_string().contains("modalità brave è spenta"), "{e}");

    // The launch: an empty folder of its own with the session's configuration, removed at the end.
    let l = state.agents.launch_local(state.clone(), "srv", None).await.unwrap();
    assert!(l.command.contains("--strict-mcp-config") && l.command.contains("--tools WebSearch") && l.remote_port == 0, "{}", l.command);
    let folder = l.command.split('\'').nth(1).unwrap().to_string();
    let mcp: Value = serde_json::from_str(&std::fs::read_to_string(format!("{folder}/mcp.json")).unwrap()).unwrap();
    let url = mcp["mcpServers"]["connector"]["url"].as_str().unwrap().to_string();
    let auth = mcp["mcpServers"]["connector"]["headers"]["Authorization"].as_str().unwrap().to_string();
    assert!(url.starts_with("http://127.0.0.1:") && !url.ends_with(":0/mcp"), "{url}");

    let http = reqwest::Client::new();
    let (h2, u2, a2) = (http.clone(), url.clone(), auth.clone());
    let rpc = move |body: Value| {
        let (http, url, auth) = (h2.clone(), u2.clone(), a2.clone());
        async move { serde_json::from_slice::<Value>(&http.post(&url).header("Authorization", auth).header("Content-Type", "application/json").body(body.to_string()).send().await.unwrap().bytes().await.unwrap()).unwrap() }
    };
    let r = rpc(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}})).await;
    assert!(r["result"]["instructions"].as_str().unwrap().contains("NOT on the server"), "{r}");
    let r = rpc(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"shell_exec") && names.contains(&"db_query"), "{names:?}");
    let r2 = rpc.clone();
    let tool = move |command: &str| {
        let rpc = r2.clone();
        let body = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "shell_exec", "arguments": {"command": command, "reason": "prova"}}});
        async move {
            let r = rpc(body).await;
            (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string())
        }
    };
    let pending = |state: Arc<AppState>| async move {
        for _ in 0..100 {
            if let Some(p) = state.agents.pending().into_iter().next() {
                return p;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("no proposal");
    };

    // A plain read runs at once.
    let (e, t) = tool("id -un").await;
    assert!(!e && t.contains("exit code: 0") && t.lines().any(|l| l.trim() == "dev") && t.starts_with("sudo senza password: "), "{t}");
    assert!(state.agents.pending().is_empty());

    // A write waits; the user edits it and opens a 5-minute window.
    let call = tokio::spawn(tool("echo proposto > /tmp/brave-it"));
    let p = pending(state.clone()).await;
    assert_eq!(p.kind, "shell");
    assert_eq!(p.items[0].text, "echo proposto > /tmp/brave-it");
    let decision = Decision { approve: true, sql: None, reason: None, files: None, command: Some("echo corretto > /tmp/brave-it && cat /tmp/brave-it".into()), auto_minutes: Some(5), always: false, secret: None };
    state.agents.decide(&p.id, decision).unwrap();
    let (e, t) = call.await.unwrap();
    assert!(!e && t.contains("CORRETTO") && t.contains("corretto") && !t.contains("proposto\n"), "{t}");
    assert!(state.agents.list(Some("srv"))[0].auto_until.is_some());

    // Inside the window: no question…
    let (e, t) = tokio::time::timeout(std::time::Duration::from_secs(20), tool("cp /tmp/brave-it /tmp/brave-it2")).await.expect("asked inside the window");
    assert!(!e && t.contains("exit code: 0"), "{t}");
    let (e, t) = tokio::time::timeout(std::time::Duration::from_secs(20), tool("rm -f /tmp/brave-it")).await.expect("asked inside the window");
    assert!(!e && t.contains("exit code: 0"), "{t}");
    // … but shell syntax (or an interpreter, sudo, the network) asks every time, without minutes.
    let call = tokio::spawn(tool("cat /tmp/brave-it2 | tr a-z A-Z; rm -f /tmp/brave-it2"));
    let p = pending(state.clone()).await;
    let before = p.items[0].before.clone().unwrap();
    assert!(before["maxAuto"] == 0 && before["noAuto"].as_str().is_some_and(|s| s.contains("sintassi")), "{before}");
    state.agents.decide(&p.id, Decision { approve: true, sql: None, reason: None, files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
    let (e, t) = call.await.unwrap();
    assert!(!e && t.contains("CORRETTO"), "{t}");
    // … except for dangerous commands, which always ask.
    let call = tokio::spawn(tool("sudo -n reboot"));
    let p = pending(state.clone()).await;
    assert!(p.items[0].note.as_deref().unwrap_or("").contains("riavvia"), "{:?}", p.items[0]);
    state.agents.decide(&p.id, Decision { approve: false, sql: None, reason: Some("no".into()), files: None, command: None, auto_minutes: None, always: false, secret: None }).unwrap();
    let (_, t) = call.await.unwrap();
    assert!(t.contains("RIFIUTATO") && t.contains("no"), "{t}");

    // Output masked.
    let (_, t) = tool("echo DB_PASSWORD=segreta123").await;
    assert!(!t.contains("segreta123"), "{t}");

    // Everything recorded, although the server is not production.
    let log = state.store.list_prod_log(Some("srv"), "", 100).await.unwrap();
    assert!(log.iter().any(|e| e.action.starts_with("Brave") && e.detail.contains("id -un")), "{log:?}");
    assert!(log.iter().any(|e| e.detail.contains("approvato con modifiche dell'utente")));
    assert!(log.iter().any(|e| e.action.contains("rifiutato")));

    // The agent's summary ends up in the «rapporto d'intervento», with the commands.
    let r = rpc(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "intervention_summary", "arguments": {"text": "Controllato l'utente; DB_PASSWORD=segreta123"}}})).await;
    assert_eq!(r["result"]["isError"], json!(false), "{r}");
    let rep = connector_lib::mcp::report::build(&state.store, "srv", "Test", None).await.unwrap();
    assert!(rep.summary.as_deref().is_some_and(|s| s.contains("Controllato") && !s.contains("segreta123")), "{:?}", rep.summary);
    assert!(rep.body.contains("| `id -un` | exit 0 | lettura, eseguito subito |") && rep.body.contains("`sudo -n reboot` | non eseguito (rifiutato)") && rep.commands >= 4, "{}", rep.body);

    // The end: token refused, folder removed.
    state.agents.end(&state, &l.id, "test").await;
    assert!(!std::path::Path::new(&folder).exists());
    let r = http.post(&url).header("Authorization", auth.clone()).body(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list"}).to_string()).send().await.unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn host_tools_for_agents() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::investigate::{self, InvestigationInput};
    use connector_lib::store::Store;
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-agent-host-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let app = format!("/tmp/agent-logs-{}", uuid::Uuid::new_v4().simple());
    let mut srv = server(&key());
    srv.id = "srvh".into();
    srv.agents = true;
    srv.app_path = Some(app.clone());
    store.upsert_server(&srv).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool.clone()));
    let (_, target) = state.ssh_target("srvh").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();
    let setup = format!(
        "mkdir -p {app}/storage/logs && cd {app} && touch artisan && git init -q && printf 'a\\n' > README && git add -A && git -c user.email=t@t -c user.name=Tester commit -qm 'Primo rilascio' \
         && printf '%s\\n' '[2026-11-09 10:00:01] production.ERROR: Ordine 12 non trovato per mario.rossi@cliente.it {{\"exception\":\"[object] (App\\\\Exceptions\\\\OrderMissing(code: 0): Ordine at {app}/app/Order.php:42)\"}}' \
            '[2026-11-09 10:05:01] production.ERROR: Ordine 99 non trovato per x@y.it {{\"exception\":\"[object] (App\\\\Exceptions\\\\OrderMissing(code: 0): Ordine at {app}/app/Order.php:42)\"}}' \
            '[2026-11-09 10:06:00] production.INFO: ORD-2026-1182 sincronizzato DB_PASSWORD=segreto' > storage/logs/laravel-2026-11-09.log \
         && printf '%s\\n' '[2026-11-08 09:00:00] production.WARNING: Coda lenta' | gzip > storage/logs/laravel-2026-11-08.log.gz"
    );
    let o = ssh.exec(&setup).await.unwrap();
    assert_eq!(o.exit_code, Some(0), "{o:?}");

    let start = state.agents.start(state.clone(), "srvh", "opencode", false, None).await.unwrap();
    let (port, token) = (start.remote_port, start.token.clone());
    let tool = |name: &'static str, args: serde_json::Value| {
        let (ssh, token) = (ssh.clone(), token.clone());
        async move { mcp_tool(&ssh, port, &token, name, args).await }
    };

    let (e, t) = tool("laravel_errors", serde_json::json!({"days": 62})).await;
    assert!(!e, "{t}");
    let v: serde_json::Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["groups"][0]["count"], 2, "{t}");
    assert!(t.contains("Coda lenta"), "gzipped files too: {t}");
    assert_eq!(v["groups"][0]["class"], "App\\Exceptions\\OrderMissing", "{t}");
    assert!(!t.contains("mario.rossi@cliente.it"), "e-mails masked: {t}");

    let (e, t) = tool("logs_search", serde_json::json!({"source": "laravel", "pattern": "ORD-2026-1182", "days": 62})).await;
    assert!(!e && t.contains("ORD-2026-1182") && !t.contains("segreto"), "{t}");
    let (e, t) = tool("logs_tail", serde_json::json!({"source": "laravel", "lines": 1})).await;
    assert!(!e && t.contains("ORD-2026-1182"), "{t}");
    let (e, t) = tool("logs_search", serde_json::json!({"source": "journal", "pattern": "x"})).await;
    assert!(e && t.contains("unit"), "{t}");

    let (e, t) = tool("git_log", serde_json::json!({"limit": 5})).await;
    assert!(!e && t.contains("Primo rilascio") && t.contains("Tester"), "{t}");
    let (e, t) = tool("host_status", serde_json::json!({})).await;
    assert!(!e && t.contains("\"disks\"") && t.contains("\"services\""), "{t}");
    let (e, t) = tool("health_history", serde_json::json!({})).await;
    assert!(!e && t.contains("nessun campione"), "{t}");
    // Docker (fake docker CLI in dev/sshd): containers without environment, a container's log.
    let (e, t) = tool("docker_status", serde_json::json!({})).await;
    assert!(!e && t.contains("\"shop-web-1\"") && t.contains("\"diskUsage\"") && !t.contains("DB_PASSWORD"), "{t}");
    let (e, t) = tool("docker_logs", serde_json::json!({"container": "shop-web-1", "lines": 2})).await;
    assert!(!e && t.contains("\"lines\":2") && t.contains("shop-web-1 riga 2"), "{t}");
    let (e, t) = tool("docker_logs", serde_json::json!({"container": "x; id"})).await;
    assert!(e && t.contains("non valido"), "{t}");

    // Notes: refused outside an investigation, masked inside.
    let (e, _) = tool("investigation_note", serde_json::json!({"text": "x"})).await;
    assert!(e);
    let inv = investigate::save(
        &state,
        InvestigationInput { id: None, server_id: "srvh".into(), title: "Ordine fermo".into(), text: "t".into(), mask: true, sent_text: "t".into(), guide: String::new(), status: None, outcome: None, reply: None, tone: None, images: None, gmail_thread: None, request: None, app: None },
    )
    .await
    .unwrap();
    state.agents.set_investigation(&start.id, Some(inv.id.clone())).unwrap();
    let (e, t) = tool("investigation_note", serde_json::json!({"text": "Causa: l'ordine 12 manca, segnalato da mario.rossi@cliente.it"})).await;
    assert!(!e, "{t}");
    let inv = investigate::get(&state, &inv.id).await.unwrap();
    let note = inv.events.iter().find(|ev| ev.text.starts_with("Agente:")).expect("note");
    assert!(note.text.contains("ordine 12") && !note.text.contains("mario.rossi@cliente.it"), "{}", note.text);

    // List and read: this server's only; closing with the outcome, masked.
    let (e, t) = tool("investigation_list", serde_json::json!({"status": "aperta", "query": "ordine"})).await;
    assert!(!e && t.contains(&inv.id) && t.contains("\"current\":true"), "{t}");
    let (e, t) = tool("investigation_get", serde_json::json!({"id": inv.id})).await;
    assert!(!e && t.contains("Ordine fermo") && t.contains("Agente:"), "{t}");
    // The past cases of every server: search, read, helpdesk requests.
    let (e, t) = tool("investigation_search", serde_json::json!({"query": "ordine"})).await;
    assert!(!e && t.contains(&inv.id) && t.contains("\"server\""), "{t}");
    let (e, t) = tool("investigation_read", serde_json::json!({"id": inv.id})).await;
    assert!(!e && t.contains("Ordine fermo") && t.contains("helpdeskRequest"), "{t}");
    let (e, t) = tool("helpdesk_requests", serde_json::json!({"since": "2026-01-01"})).await;
    assert!(!e && t.contains("\"requests\""), "{t}");
    // Another server's investigation: read masked, never resumed (so never written) from here.
    let mut other = server(&key());
    other.id = "srvo".into();
    other.name = "altro cliente".into();
    state.store.upsert_server(&other).await.unwrap();
    let far = investigate::save(
        &state,
        InvestigationInput { id: None, server_id: "srvo".into(), title: "Ordine doppio".into(), text: "t".into(), mask: false, sent_text: "Scrive anna.verdi@altro.it".into(), guide: String::new(), status: None, outcome: Some("Doppio invio; avvisata anna.verdi@altro.it".into()), reply: None, tone: None, images: None, gmail_thread: None, request: None, app: None },
    )
    .await
    .unwrap();
    let (e, t) = tool("investigation_search", serde_json::json!({"query": "ordine doppio"})).await;
    assert!(!e && t.contains(&far.id) && t.contains("altro cliente") && !t.contains("anna.verdi@altro.it"), "{t}");
    let (e, t) = tool("investigation_read", serde_json::json!({"id": far.id})).await;
    assert!(!e && t.contains("Doppio invio") && !t.contains("anna.verdi@altro.it"), "{t}");
    let (e, t) = tool("investigation_resume", serde_json::json!({"id": far.id})).await;
    assert!(e && t.contains("altro server"), "{t}");
    let (e, t) = tool("investigation_close", serde_json::json!({"outcome": "Lock appeso; rispondere a mario.rossi@cliente.it", "reply": "Gentile Mario, scriva a mario.rossi@cliente.it"})).await;
    assert!(!e, "{t}");
    let closed = investigate::get(&state, &inv.id).await.unwrap();
    assert_eq!(closed.status, "chiusa");
    assert!(closed.outcome.contains("Lock appeso") && !closed.outcome.contains("mario.rossi@cliente.it"), "{}", closed.outcome);
    assert!(closed.reply.starts_with("Gentile Mario") && !closed.reply.contains("mario.rossi@cliente.it"), "{}", closed.reply);
    assert!(closed.events.iter().any(|ev| ev.text.starts_with("Chiusa da")), "{:?}", closed.events);
    state.agents.end(&state, &start.id, "test").await;

    // A new session: no investigation to close until it resumes one (reopened).
    let start = state.agents.start(state.clone(), "srvh", "opencode", false, None).await.unwrap();
    let token = start.token.clone();
    let tool = |name: &'static str, args: serde_json::Value| {
        let (ssh, token) = (ssh.clone(), token.clone());
        async move { mcp_tool(&ssh, start.remote_port, &token, name, args).await }
    };
    let (e, t) = tool("investigation_close", serde_json::json!({"outcome": "x"})).await;
    assert!(e && t.contains("investigation_resume"), "{t}");
    let (e, t) = tool("investigation_resume", serde_json::json!({"id": "nessuna"})).await;
    assert!(e, "{t}");
    let (e, t) = tool("investigation_resume", serde_json::json!({"id": inv.id})).await;
    assert!(!e && t.contains("aperta"), "{t}");
    assert_eq!(investigate::get(&state, &inv.id).await.unwrap().status, "aperta");
    let (e, t) = tool("investigation_close", serde_json::json!({"outcome": "Risolto"})).await;
    assert!(!e, "{t}");
    assert_eq!(investigate::get(&state, &inv.id).await.unwrap().outcome, "Risolto");

    state.agents.end(&state, &start.id, "test").await;
    let _ = ssh.exec(&format!("rm -rf {app}")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fleet_reads_every_server() {
    use connector_lib::manager::AppState;
    use connector_lib::store::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-fleet-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    for (id, name, agents) in [("fa", "Cliente A", true), ("fb", "Cliente B", true), ("fc", "Spento", false)] {
        let mut s = server(&key());
        s.id = id.into();
        s.name = name.into();
        s.agents = agents;
        s.production = id == "fa";
        store.upsert_server(&s).await.unwrap();
    }
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool));
    let l = state.agents.fleet_launch(state.clone()).await.unwrap();
    assert!(l.command.contains("--strict-mcp-config") && l.command.contains("flotta-"), "{}", l.command);
    let folder = l.command.split('\'').nth(1).unwrap().to_string();
    let brief = std::fs::read_to_string(format!("{folder}/CLAUDE.md")).unwrap();
    assert!(brief.contains("Cliente A") && brief.contains("Cliente B") && !brief.contains("Spento"), "{brief}");
    let mcp: Value = serde_json::from_str(&std::fs::read_to_string(format!("{folder}/mcp.json")).unwrap()).unwrap();
    let url = mcp["mcpServers"]["connector"]["url"].as_str().unwrap().to_string();
    let auth = mcp["mcpServers"]["connector"]["headers"]["Authorization"].as_str().unwrap().to_string();
    let http = reqwest::Client::new();
    let rpc = |body: Value| {
        let (http, url, auth) = (http.clone(), url.clone(), auth.clone());
        async move { serde_json::from_slice::<Value>(&http.post(&url).header("Authorization", auth).header("Content-Type", "application/json").body(body.to_string()).send().await.unwrap().bytes().await.unwrap()).unwrap() }
    };
    let r = rpc(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}})).await;
    assert!(r["result"]["instructions"].as_str().unwrap().contains("READ-ONLY"), "{r}");
    let r = rpc(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"servers") && names.contains(&"host_status") && !names.contains(&"shell_exec") && !names.iter().any(|n| n.starts_with("propose")), "{names:?}");
    let call = |name: &str, args: Value| rpc(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": name, "arguments": args}}));
    let r = call("servers", json!({})).await;
    let t = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(t.contains("Cliente A") && t.contains("Cliente B") && !t.contains("Spento"), "{t}");
    let r = call("host_status", json!({"server": "cliente b"})).await;
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = call("host_status", json!({"server": "Spento"})).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    let r = call("host_status", json!({})).await;
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("server"), "{r}");
    let r = call("propose_sql", json!({"server": "Cliente A"})).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    // Production calls are recorded.
    let r = call("host_status", json!({"server": "Cliente A"})).await;
    assert_eq!(r["result"]["isError"], false, "{r}");
    let log = state.store.list_prod_log(Some("fa"), "", 10).await.unwrap();
    assert!(log.iter().any(|e| e.action == "Agente su tutti i server" && e.detail.starts_with("host_status")), "{log:?}");
    assert_eq!(state.agents.fleet_list().await[0].servers, 2);

    state.agents.fleet_end(&l.id);
    assert!(!std::path::Path::new(&folder).exists());
    let res = http.post(&url).header("Authorization", auth.clone()).body(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list"}).to_string()).send().await.unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_as_dedicated_user() {
    use connector_lib::manager::AppState;
    use connector_lib::store::Store;
    use std::sync::Arc;
    if std::env::var("CONNECTOR_IT").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-agente-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    for (id, user) in [("su", "agente"), ("sx", "nessuno")] {
        let mut s = server(&key());
        s.id = id.into();
        s.agents = true;
        s.app_path = None;
        s.agent_user = Some(user.into());
        store.upsert_server(&s).await.unwrap();
    }
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    let state = Arc::new(AppState::new(store, pool));
    let (_, target) = state.ssh_target("su").await.unwrap();
    let ssh = state.ssh.get(&target).await.unwrap();

    // Agents are looked for in the dedicated user's PATH.
    let found = connector_lib::mcp::launch::detect(&ssh, Some("agente")).await.unwrap();
    assert_eq!(found.iter().find(|a| a.agent == "claude").and_then(|a| a.version.clone()).as_deref(), Some("2.1.300 (Claude Code)"), "{found:?}");
    let e = connector_lib::mcp::launch::detect(&ssh, Some("nessuno")).await.unwrap_err();
    assert!(format!("{e:#}").contains("NOPASSWD"), "{e:#}");

    let l = state.agents.launch(state.clone(), "su", "claude", None).await.unwrap();
    assert!(l.command.starts_with("sudo -n -H -u 'agente' sh -c "), "{}", l.command);
    let id8 = &l.id[..8];
    let files = ssh.exec(&format!("sudo -n -H -u agente sh -c 'ls -l \"$HOME/.cache/skipper/\"' | grep agent-{id8}")).await.unwrap().stdout;
    assert!(files.contains(".token") && files.contains(".mcp.json") && files.contains("agente"), "{files}");
    // Not in the SSH user's home.
    let mine = ssh.exec(&format!("ls \"$HOME/.cache/skipper/\" 2>/dev/null | grep -c agent-{id8} || true")).await.unwrap().stdout;
    assert_eq!(mine.trim(), "0");
    // The command itself runs as agente and finds its files.
    let who = ssh.exec(&format!("sudo -n -H -u agente sh -c 'id -un; cat \"$HOME/.cache/skipper/agent-{id8}.token\" | wc -c'")).await.unwrap().stdout;
    assert!(who.starts_with("agente") && who.lines().nth(1).is_some_and(|n| n.trim() == "64"), "{who}");

    state.agents.end(&state, &l.id, "test").await;
    let left = ssh.exec(&format!("sudo -n -H -u agente sh -c 'ls \"$HOME/.cache/skipper/\"' | grep -c agent-{id8} || true")).await.unwrap().stdout;
    assert_eq!(left.trim(), "0", "files removed at the end");

    let e = state.agents.launch(state.clone(), "sx", "claude", None).await.unwrap_err();
    assert!(format!("{e:#}").contains("nessuno"), "{e:#}");
}
