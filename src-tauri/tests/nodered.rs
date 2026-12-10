//! Node-RED against dev/ through sshd: nodered:1880 (no login) and nodered-auth:1880 (adminAuth,
//! admin / connector-dev). `docker compose --profile extra up -d --wait sshd nodered nodered-auth`,
//! then CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::nodered::{self, Conflict};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use serde_json::json;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(host: &str, user: &str, local_port: u16) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("nr-{host}"),
        server_id: String::new(),
        server_name: String::new(),
        name: host.into(),
        kind: DbKind::NodeRed,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: host.into(),
        port: 0,
        username: user.into(),
        database: None,
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
        notes: String::new(),
        app_path: None,
        start_path: None,
        s3: None,
        mqtt: None,
        influx: None,
        nodered: Some(NodeRedOptions { local_port, ..Default::default() }),
        agent: None,
        read_only: false,
        share: None,
    }
}

fn pool() -> Arc<SshPool> {
    SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew)
}

async fn open(host: &str, user: &str, password: &str, local_port: u16) -> anyhow::Result<OpenConnection> {
    drivers::open(pool(), cfg(host, user, local_port), ResolvedSecrets { db_password: Some(password.into()), ssh_secret: None }).await
}

/// Reads, changes a tab through `merge`, deploys, and checks the 409 on a stale rev.
async fn round_trip(conn: &OpenConnection) {
    let h = conn.nodered().unwrap();
    let before = h.flows().await.unwrap();
    assert!(!before.rev.is_empty());
    let tab = format!("t{}", uuid::Uuid::new_v4().simple());
    let changed = vec![
        json!({ "id": tab, "type": "tab", "label": "Prova Skipper" }),
        json!({ "id": format!("{tab}-i"), "type": "inject", "z": tab, "name": "ogni minuto", "repeat": "60", "wires": [[format!("{tab}-d")]] }),
        json!({ "id": format!("{tab}-d"), "type": "debug", "z": tab, "wires": [] }),
    ];
    let after = nodered::merge(&before.nodes, &changed, &[]).unwrap();
    let rev = h.deploy(&after, &before.rev).await.unwrap();
    assert!(!rev.is_empty() && rev != before.rev);
    let now = h.flows().await.unwrap();
    let (flows, _) = nodered::summary(&now.nodes);
    assert!(flows.iter().any(|f| f.id == tab && f.nodes == 2), "{flows:?}");
    // The old rev is refused: nothing changes.
    let err = h.deploy(&before.nodes, &before.rev).await.unwrap_err();
    assert!(err.downcast_ref::<Conflict>().is_some(), "{err:#}");
    assert_eq!(h.flows().await.unwrap().rev, now.rev);
    // Removed again.
    let clean = nodered::merge(&now.nodes, &[], std::slice::from_ref(&tab)).unwrap();
    h.deploy(&clean, &now.rev).await.unwrap();
    assert!(!nodered::summary(&h.flows().await.unwrap().nodes).0.iter().any(|f| f.id == tab));
    let nodes = h.nodes().await.unwrap();
    assert!(nodes.as_array().unwrap().iter().any(|m| m["module"] == "node-red" && m["types"].as_array().unwrap().contains(&json!("inject"))), "{nodes}");
}

/// A tab «Calcoli» with function «Raddoppia» (port 0 up to 100, port 1 above, with a warning)
/// → http request (stubbed in the tests); returns the tab's id.
async fn calc_tab(h: &nodered::NodeRedHandle) -> String {
    let before = h.flows().await.unwrap();
    let tab = format!("t{}", uuid::Uuid::new_v4().simple());
    let nodes = vec![
        json!({ "id": tab, "type": "tab", "label": format!("Calcoli {}", &tab[1..7]) }),
        json!({ "id": format!("{tab}-f"), "type": "function", "z": tab, "name": "Raddoppia", "outputs": 2, "x": 300, "y": 100,
                "func": "msg.payload = msg.payload * 2;\nif (msg.payload > 100) { node.warn('alto'); return [null, msg]; }\nreturn [msg, null];",
                "wires": [[format!("{tab}-h")], []] }),
        json!({ "id": format!("{tab}-h"), "type": "http request", "z": tab, "name": "Invia", "method": "POST", "url": "http://192.0.2.1/non-esiste", "x": 500, "y": 100, "wires": [[]] }),
    ];
    h.deploy(&nodered::merge(&before.nodes, &nodes, &[]).unwrap(), &before.rev).await.unwrap();
    tab
}

fn calc_suite(tab: &str) -> serde_json::Value {
    json!({
        "name": "Raddoppia", "flow": tab,
        "cases": [
            { "name": "raddoppia", "input": { "node": format!("{tab}-f"), "msg": { "payload": 21, "topic": "t" } },
              "expect": [{ "node": format!("{tab}-f"), "msg": { "payload": 42, "topic": "t" } }, { "node": format!("{tab}-h"), "input": true, "msg": { "payload": { "$gt": 40 } } }, { "node": format!("{tab}-f"), "port": 1, "none": true }] },
            { "name": "alto", "input": { "node": format!("{tab}-f"), "msg": { "payload": 60 } },
              "expect": [{ "node": format!("{tab}-f"), "port": 1, "msg": { "payload": 120 } }, { "node": format!("{tab}-f"), "none": true }] },
            { "name": "sbagliato apposta", "input": { "node": format!("{tab}-f"), "msg": { "payload": 1 } }, "timeoutMs": 1500,
              "expect": [{ "node": format!("{tab}-f"), "msg": { "payload": 3 } }] }
        ]
    })
}

/// The suite on `h` (listening): two cases pass, the third fails with the difference; the
/// temporary tab is gone after, and the flow under test did not change.
async fn check_calc_run(r: &connector_lib::nodered_test::RunResult) {
    assert!(r.error.is_none(), "{r:#?}");
    assert_eq!((r.passed, r.failed), (2, 1), "{r:#?}");
    assert!(r.cases[2].problems[0].contains("atteso 3, arrivato 2"), "{r:#?}");
    assert!(r.cases[1].errors.iter().any(|e| e.contains("alto")), "the warning of the node: {r:#?}");
    assert!(r.notes.iter().any(|n| n.contains("stub") && n.contains("Invia")), "{:?}", r.notes);
}

#[tokio::test]
async fn without_login() {
    if !enabled() {
        return;
    }
    let conn = open("nodered", "", "", 0).await.unwrap();
    assert!(conn.server_version.starts_with("Node-RED "), "{}", conn.server_version);
    assert!(!conn.nodered().unwrap().auth);
    round_trip(&conn).await;
    // The monitor's check.
    let d = connector_lib::sinlog::multi::dashboard_check(&pool(), &conn, 0, false).await;
    assert!(d.ok && d.error.is_none(), "{d:?}");
    assert!(d.version.starts_with("Node-RED"), "{d:?}");
}

#[tokio::test]
async fn with_admin_auth() {
    if !enabled() {
        return;
    }
    let missing = open("nodered-auth", "", "", 0).await.err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(missing.contains("utente e password"), "{missing}");
    let wrong = open("nodered-auth", "admin", "sbagliata", 0).await.err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(wrong.contains("rifiutato"), "{wrong}");
    // A fixed local port, as the editor's page needs.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let conn = open("nodered-auth", "admin", "connector-dev", port).await.unwrap();
    let h = conn.nodered().unwrap();
    assert!(h.auth);
    assert_eq!(h.base.as_str(), format!("http://127.0.0.1:{port}/"));
    // /comms with the token: the deploys arrive (the retained one first).
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    h.listen(Arc::new(move |rev, first| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send((rev, first));
        })
    }));
    let (_, first) = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv()).await.expect("no deploy from /comms").unwrap();
    assert!(first);
    assert!(h.live.snapshot().connected);
    round_trip(&conn).await;
    let (rev, first) = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv()).await.expect("no deploy from /comms").unwrap();
    assert!(!first && !rev.is_empty());
    // Flow tests with the token (POST/DELETE /flow, inject with props, captures over /comms).
    while rx.try_recv().is_ok() {}
    let tab = calc_tab(h).await;
    let suite: connector_lib::nodered_test::Suite = serde_json::from_value(calc_suite(&tab)).unwrap();
    let before = h.flows().await.unwrap();
    let r = connector_lib::nodered_test::run(h, &suite, "test").await;
    check_calc_run(&r).await;
    let after = h.flows().await.unwrap();
    assert_eq!(after.nodes, before.nodes, "the temporary tab is gone, the flows are as before");
    let gone = nodered::merge(&after.nodes, &[], &[tab]).unwrap();
    h.deploy(&gone, &after.rev).await.unwrap();
    conn.close().await;
    assert!(!h.live.listening());
}

async fn post(port: u16, body: serde_json::Value) -> serde_json::Value {
    let resp = reqwest::Client::new().post(format!("http://127.0.0.1:{port}/mcp")).header("authorization", "Bearer segreto").header("content-type", "application/json").body(body.to_string()).send().await.unwrap();
    serde_json::from_str(&resp.text().await.unwrap()).unwrap_or(serde_json::Value::Null)
}

/// Claude Code through «Accesso da Claude Code»: reads the flows, proposes a change; rejected
/// nothing changes, approved it is deployed with a copy saved before.
#[tokio::test]
async fn claude_code_reads_and_proposes() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::propose::Decision;
    use connector_lib::store::Store;
    use connector_lib::ssh::HostKeyPolicy;
    if !enabled() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("connector-nr-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let srv: ServerConfig = serde_json::from_value(json!({ "id": "srvnr", "name": "cliente-nr", "group": "g", "agents": true, "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key } } })).unwrap();
    store.upsert_server(&srv).await.unwrap();
    let mut res = cfg("nodered", "", 0);
    res.id = "nr1".into();
    res.server_id = "srvnr".into();
    res.name = "Node-RED".into();
    res.ssh = None;
    store.upsert(&res).await.unwrap();
    let state = Arc::new(AppState::new(store, SshPool::new(Some(dir.join("kh")), HostKeyPolicy::AcceptNew)));
    let mut s = connector_lib::mcp::external::load(&state.store).await;
    s.propose = true;
    connector_lib::mcp::external::save(&state.store, &s).await.unwrap();
    let port = state.agents.external_start_with(state.clone(), 0, "segreto".into()).await.unwrap();
    let call = |name: &str, args: serde_json::Value| json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let text = |r: &serde_json::Value| r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string();

    let r = post(port, json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await;
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"nodered_flows") && names.contains(&"nodered_flow") && names.contains(&"propose_nodered"), "{names:?}");
    let r = post(port, call("servers", json!({}))).await;
    assert!(text(&r).contains("Node-RED"), "{r}");

    // A tab to work on, deployed directly (as from the editor) once Skipper listens to /comms.
    let h = state.get_open("nr1").await.unwrap();
    let copies_by = |by: &'static str| {
        let state = state.clone();
        async move {
            let all: Vec<serde_json::Value> = state.store.get_setting("nodered_copies:nr1").await.unwrap().unwrap_or_default();
            all.into_iter().filter(|c| (c["by"] == "Editor") == (by == "Editor")).collect::<Vec<_>>()
        }
    };
    let until = |what: &'static str, ok: Box<dyn Fn() -> futures::future::BoxFuture<'static, bool> + Send>| async move {
        for _ in 0..100 {
            if ok().await {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("{what}: non è successo");
    };
    {
        let st = state.clone();
        until("ascolto di /comms", Box::new(move || {
            let st = st.clone();
            Box::pin(async move { st.store.get_setting::<serde_json::Value>("nodered_last:nr1").await.unwrap().is_some() })
        }))
        .await;
    }
    // Leftovers of a run that failed half way.
    let old = h.nodered().unwrap().flows().await.unwrap();
    let stale: Vec<String> = old.nodes.iter().filter(|n| n["type"] == "tab" && n["label"].as_str().is_some_and(|l| l.starts_with("Forni CC"))).filter_map(|n| n["id"].as_str().map(str::to_string)).collect();
    if !stale.is_empty() {
        h.nodered().unwrap().deploy(&nodered::merge(&old.nodes, &[], &stale).unwrap(), &old.rev).await.unwrap();
    }
    let before = h.nodered().unwrap().flows().await.unwrap();
    let tab = format!("t{}", uuid::Uuid::new_v4().simple());
    let mine = vec![json!({ "id": tab, "type": "tab", "label": "Forni CC" }), json!({ "id": format!("{tab}-f"), "type": "function", "z": tab, "name": "Calcola", "func": "return msg;", "wires": [[]] })];
    h.nodered().unwrap().deploy(&nodered::merge(&before.nodes, &mine, &[]).unwrap(), &before.rev).await.unwrap();

    let r = post(port, call("nodered_flows", json!({ "server": "cliente-nr", "resource": "Node-RED" }))).await;
    assert!(text(&r).contains("Forni CC"), "{r}");
    let r = post(port, call("nodered_flow", json!({ "server": "cliente-nr", "resource": "Node-RED", "flow": "forni cc" }))).await;
    let nodes: Vec<serde_json::Value> = serde_json::from_str(&text(&r)).unwrap();
    assert_eq!(nodes.len(), 2, "{r}");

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
    let mut f = nodes[1].clone();
    f["func"] = json!("msg.payload = msg.payload * 2;\nreturn msg;");
    let args = json!({ "server": "cliente-nr", "resource": "Node-RED", "nodes": [f], "reason": "raddoppia il valore" });
    let propose = |args: serde_json::Value| tokio::spawn(async move { post(port, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "propose_nodered", "arguments": args}})).await });

    let task = propose(args.clone());
    let p = pending().await;
    assert_eq!((p.kind.as_str(), p.items.len()), ("nodered", 1), "{:?}", p.items);
    assert!(p.items[0].text.contains("Forni CC") && p.items[0].text.contains("1 modificato"), "{:?}", p.items);
    decide(&p.id, false);
    let r = task.await.unwrap();
    assert!(text(&r).contains("RIFIUTATO"), "{r}");
    let func_now = |flows: &nodered::Flows| flows.nodes.iter().find(|n| n["id"] == json!(format!("{tab}-f"))).map(|n| n["func"].as_str().unwrap_or("").to_string());
    assert_eq!(func_now(&h.nodered().unwrap().flows().await.unwrap()).as_deref(), Some("return msg;"));

    let task = propose(args.clone());
    let p = pending().await;
    decide(&p.id, true);
    let r = task.await.unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(text(&r).contains("pubblicata"), "{r}");
    let now = h.nodered().unwrap().flows().await.unwrap();
    assert!(func_now(&now).unwrap().contains("* 2"));
    // The copy of the flows before the deploy.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let copies = copies_by("agent").await;
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(copies[0]["reason"], "raddoppia il valore");
    // The direct deploy of the tab left a copy «Editor»; the approved one did not add another.
    assert_eq!(copies_by("Editor").await.len(), 1);

    // Inject → function (context, error, status) → debug; started by the agent after approval.
    let now = h.nodered().unwrap().flows().await.unwrap();
    let probe = vec![
        json!({ "id": format!("{tab}-i"), "type": "inject", "z": tab, "name": "Prova", "props": [{ "p": "payload" }], "payload": "{\"a\":1,\"email\":\"mario.rossi@example.com\"}", "payloadType": "json", "wires": [[format!("{tab}-g")]] }),
        json!({ "id": format!("{tab}-g"), "type": "function", "z": tab, "name": "Controlla", "func": "global.set('skipperTest', 42); global.set('dbPassword', 'hunter2'); node.status({fill:'red',text:'guasto'}); node.error('valore fuori scala', msg); return msg;", "outputs": 1, "wires": [[format!("{tab}-d")]] }),
        json!({ "id": format!("{tab}-d"), "type": "debug", "z": tab, "name": "Uscita", "active": true, "complete": "payload", "wires": [] }),
    ];
    h.nodered().unwrap().deploy(&nodered::merge(&now.nodes, &probe, &[]).unwrap(), &now.rev).await.unwrap();
    let r = post(port, call("nodered_inject", json!({ "server": "cliente-nr", "resource": "Node-RED", "node": format!("{tab}-g"), "reason": "prova" }))).await;
    assert!(text(&r).contains("non è un nodo inject"), "{r}");
    let inject_args = json!({ "server": "cliente-nr", "resource": "Node-RED", "node": format!("{tab}-i"), "reason": "provo il flusso" });
    let task = tokio::spawn(async move { post(port, json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "nodered_inject", "arguments": inject_args}})).await });
    let p = pending().await;
    assert_eq!(p.kind, "nodered_action");
    assert!(p.items[0].text.contains("Prova") && p.items[0].text.contains("Forni CC"), "{:?}", p.items);
    decide(&p.id, true);
    let r = task.await.unwrap();
    assert!(text(&r).contains("avviato"), "{r}");
    let mut seen = String::new();
    for _ in 0..50 {
        let r = post(port, call("nodered_debug", json!({ "server": "cliente-nr", "resource": "Node-RED", "flow": "Forni CC", "logLines": 0 }))).await;
        seen = text(&r);
        if seen.contains("valore fuori scala") && seen.contains("Uscita") && seen.contains("guasto") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(seen.contains("valore fuori scala") && seen.contains("\"error\"") && seen.contains("guasto"), "{seen}");
    assert!(!seen.contains("mario.rossi@example.com"), "e-mail masked: {seen}");
    // The inject changed between the preview and the approval: not started.
    let again = json!({ "server": "cliente-nr", "resource": "Node-RED", "node": format!("{tab}-i"), "reason": "di nuovo" });
    let task = tokio::spawn(async move { post(port, json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "nodered_inject", "arguments": again}})).await });
    let p = pending().await;
    let cur = h.nodered().unwrap().flows().await.unwrap();
    let mut renamed = cur.nodes.iter().find(|n| n["id"] == json!(format!("{tab}-i"))).unwrap().clone();
    renamed["name"] = json!("Prova (cambiata)");
    h.nodered().unwrap().deploy(&nodered::merge(&cur.nodes, &[renamed], &[]).unwrap(), &cur.rev).await.unwrap();
    decide(&p.id, true);
    let r = task.await.unwrap();
    assert!(text(&r).contains("NON avviato"), "{r}");
    // Node-RED on another host (seen from the server): no service, said so.
    let r = post(port, call("nodered_debug", json!({ "server": "cliente-nr", "resource": "Node-RED", "limit": 1 }))).await;
    assert!(text(&r).contains("servizio di Node-RED non noto"), "{r}");
    let r = post(port, call("nodered_debug", json!({ "server": "cliente-nr", "resource": "Node-RED", "errorsOnly": true, "logLines": 0 }))).await;
    assert!(!text(&r).contains("Uscita"), "{r}");
    let r = post(port, call("nodered_context", json!({ "server": "cliente-nr", "resource": "Node-RED", "scope": "global" }))).await;
    let ctx = text(&r);
    assert!(ctx.contains("skipperTest") && ctx.contains("42") && !ctx.contains("hunter2"), "{ctx}");
    let r = post(port, call("nodered_context", json!({ "server": "cliente-nr", "resource": "Node-RED", "scope": "global", "key": "skipperTest" }))).await;
    assert!(text(&r).contains("42"), "{r}");
    // Modules: versions with the latest on npm, an install approved in Skipper (Node-RED runs npm).
    let r = post(port, call("nodered_nodes", json!({ "server": "cliente-nr", "resource": "Node-RED" }))).await;
    let m: serde_json::Value = serde_json::from_str(&text(&r)).unwrap();
    assert!(m["modules"].as_array().unwrap().iter().any(|x| x["module"] == "node-red" && x["core"] == true), "{m}");
    assert!(m["latest"].is_string(), "npm reachable from the tests: {m}");
    let random = json!({ "server": "cliente-nr", "resource": "Node-RED", "module": "node-red-node-random", "reason": "serve un numero casuale" });
    if m["modules"].as_array().unwrap().iter().any(|x| x["module"] == "node-red-node-random") {
        // Installed by an earlier run: same version, nothing to propose.
        let r = post(port, call("propose_nodered_module", random)).await;
        assert!(text(&r).contains("già installato"), "{r}");
    } else {
        let task = tokio::spawn(async move { post(port, json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "propose_nodered_module", "arguments": random}})).await });
        let p = pending().await;
        assert_eq!((p.kind.as_str(), p.items[0].before.as_ref().unwrap()["action"].as_str()), ("nodered_action", Some("module")));
        assert!(p.items[0].text.contains("node-red-node-random"), "{:?}", p.items);
        decide(&p.id, true);
        let r = task.await.unwrap();
        assert!(text(&r).contains("Approvato e installato"), "{r}");
    }
    let r = post(port, call("nodered_nodes", json!({ "server": "cliente-nr", "resource": "Node-RED" }))).await;
    assert!(text(&r).contains("node-red-node-random"), "{r}");
    let r = post(port, call("propose_nodered_module", json!({ "server": "cliente-nr", "resource": "Node-RED", "module": "rm -rf /", "reason": "x" }))).await;
    assert!(text(&r).contains("non valido") || r["result"]["isError"] == true, "{r}");

    // Documentation of the nodes, core and from the palette.
    let r = post(port, call("nodered_node_help", json!({ "server": "cliente-nr", "resource": "Node-RED", "type": "inject" }))).await;
    let help: serde_json::Value = serde_json::from_str(&text(&r)).unwrap_or_else(|_| panic!("{r}"));
    assert_eq!(help["module"], "node-red");
    assert!(help["help"].as_str().unwrap().contains("Injects a message"), "{help}");
    assert!(help["definition"]["props"].as_array().unwrap().iter().any(|p| p["name"] == "repeat"), "{help}");
    assert!(help["examples"].as_array().unwrap().iter().any(|e| e["id"] == json!(format!("{tab}-i"))), "{help}");
    let r = post(port, call("nodered_node_help", json!({ "server": "cliente-nr", "resource": "Node-RED", "type": "random" }))).await;
    let help: serde_json::Value = serde_json::from_str(&text(&r)).unwrap_or_else(|_| panic!("{r}"));
    assert_eq!(help["module"], "node-red-node-random");
    assert!(help["definition"]["props"].as_array().unwrap().iter().any(|p| p["name"] == "low"), "{help}");
    assert!(!help["help"].as_str().unwrap().is_empty());
    let r = post(port, call("nodered_node_help", json!({ "server": "cliente-nr", "resource": "Node-RED", "type": "mqtt-in" }))).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("mqtt in"), "{r}");
    // Checked before proposing: a type Node-RED lacks would stop every flow.
    let bad = json!({ "id": format!("{tab}-x"), "type": "contrib-che-non-esiste", "z": tab, "wires": [[format!("{tab}-nessuno")]] });
    let good = json!({ "id": format!("{tab}-y"), "type": "debug", "z": tab, "wires": [] });
    let r = post(port, call("nodered_check", json!({ "server": "cliente-nr", "resource": "Node-RED", "nodes": [bad.clone(), good.clone()] }))).await;
    let c: serde_json::Value = serde_json::from_str(&text(&r)).unwrap_or_else(|_| panic!("{r}"));
    assert_eq!((c["ok"].as_bool(), c["errors"].as_array().unwrap().len(), c["placed"].as_u64()), (Some(false), 2, Some(2)), "{c}");
    let r = post(port, call("nodered_check", json!({ "server": "cliente-nr", "resource": "Node-RED", "nodes": [good] }))).await;
    assert!(text(&r).contains("\"ok\": true"), "{r}");
    let r = post(port, json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "propose_nodered", "arguments": { "server": "cliente-nr", "resource": "Node-RED", "nodes": [bad], "reason": "x" }}})).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("NON inviata"), "{r}");
    assert!(state.agents.pending().is_empty());

    // «Node-RED di prova»: changes and injects without approval, copies kept apart.
    let mut sandbox = res.clone();
    sandbox.nodered.as_mut().unwrap().sandbox = true;
    state.store.upsert(&sandbox).await.unwrap();
    let probe = json!({ "id": format!("{tab}-s"), "type": "debug", "z": tab, "name": "Di prova", "wires": [] });
    let r = post(port, json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "propose_nodered", "arguments": { "server": "cliente-nr", "resource": "Node-RED", "nodes": [probe], "reason": "prova libera" }}})).await;
    assert!(text(&r).contains("senza approvazione"), "{r}");
    assert!(state.agents.pending().is_empty());
    let r = post(port, call("nodered_inject", json!({ "server": "cliente-nr", "resource": "Node-RED", "node": format!("{tab}-i"), "reason": "prova libera" }))).await;
    assert!(text(&r).contains("Avviato senza approvazione"), "{r}");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let all: Vec<serde_json::Value> = state.store.get_setting("nodered_copies:nr1").await.unwrap().unwrap_or_default();
    assert_eq!(all.iter().filter(|c| c["free"] == true).count(), 1, "{all:?}");
    // Copy of a flow to a «Node-RED di prova»: never to itself, and the target must be a test one;
    // here a second resource on another server, same container (so the flow is «aggiornato»).
    let r = post(port, call("nodered_copy_flow", json!({ "server": "cliente-nr", "resource": "Node-RED", "flow": "Forni CC", "to": "Node-RED", "reason": "prova" }))).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("nessun Node-RED di prova"), "{r}");
    let srv2: ServerConfig = serde_json::from_value(json!({ "id": "srvnr2", "name": "laboratorio", "group": "g", "agents": true, "ssh": srv.ssh })).unwrap();
    state.store.upsert_server(&srv2).await.unwrap();
    let mut lab = sandbox.clone();
    (lab.id, lab.server_id, lab.name) = ("nr2".into(), "srvnr2".into(), "Prova".into());
    lab.nodered.as_mut().unwrap().sandbox = false;
    state.store.upsert(&lab).await.unwrap();
    let r = post(port, call("nodered_copy_flow", json!({ "server": "cliente-nr", "resource": "Node-RED", "flow": "Forni CC", "to": "Prova", "reason": "prova" }))).await;
    assert!(r["result"]["isError"] == true && text(&r).contains("nessun Node-RED di prova"), "not a test one: {r}");
    lab.nodered.as_mut().unwrap().sandbox = true;
    state.store.upsert(&lab).await.unwrap();
    let r = post(port, call("nodered_copy_flow", json!({ "server": "cliente-nr", "resource": "Node-RED", "flow": "Forni CC", "to": "prova", "reason": "prova" }))).await;
    assert!(text(&r).contains("Flusso «Forni CC» aggiornato su «Prova (laboratorio)»") && text(&r).contains("altro server"), "{r}");
    assert!(state.agents.pending().is_empty());
    let lab_copies: Vec<serde_json::Value> = state.store.get_setting("nodered_copies:nr2").await.unwrap().unwrap_or_default();
    assert!(lab_copies.iter().any(|c| c["free"] == true && c["reason"].as_str().unwrap_or("").contains("Forni CC")), "{lab_copies:?}");
    state.store.delete("nr2").await.unwrap();
    // Flow tests through the tools: once inline, then saved and run by id.
    let calc = calc_tab(h.nodered().unwrap()).await;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let editor_before = copies_by("Editor").await.len();
    let r = post(port, call("nodered_test_run", json!({ "server": "cliente-nr", "resource": "Node-RED", "suite": calc_suite(&calc) }))).await;
    let t = text(&r);
    assert!(t.starts_with("2 casi superati, 1 FALLITI") && t.contains("atteso 3, arrivato 2"), "{t}");
    let mut saved = calc_suite(&calc);
    saved["cases"].as_array_mut().unwrap().pop();
    let r = post(port, call("nodered_test_save", json!({ "server": "cliente-nr", "resource": "Node-RED", "suite": saved }))).await;
    let id = serde_json::from_str::<serde_json::Value>(&text(&r)).unwrap_or_else(|_| panic!("{r}"))["saved"].as_str().unwrap().to_string();
    let r = post(port, call("nodered_test_run", json!({ "server": "cliente-nr", "resource": "Node-RED", "suite": id }))).await;
    assert!(text(&r).starts_with("Tutti i 2 casi superati"), "{r}");
    let r = post(port, call("nodered_tests", json!({ "server": "cliente-nr", "resource": "Node-RED" }))).await;
    let list: serde_json::Value = serde_json::from_str(&text(&r)).unwrap();
    assert_eq!(list[0]["last"]["passed"], 2, "{list}");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert_eq!(copies_by("Editor").await.len(), editor_before, "the temporary tabs left no copies");
    let now = h.nodered().unwrap().flows().await.unwrap();
    assert!(!now.nodes.iter().any(connector_lib::nodered_test::is_test_tab));
    let r = post(port, call("nodered_test_delete", json!({ "server": "cliente-nr", "resource": "Node-RED", "id": id }))).await;
    assert!(text(&r).contains("eliminata"), "{r}");
    h.nodered().unwrap().deploy(&nodered::merge(&now.nodes, &[], &[calc]).unwrap(), &now.rev).await.unwrap();
    state.store.upsert(&res).await.unwrap();

    let now = h.nodered().unwrap().flows().await.unwrap();

    // A deploy from the editor between the preview and the approval: refused, nothing overwritten.
    let task = propose(json!({ "server": "cliente-nr", "resource": "Node-RED", "remove": [tab.clone()], "reason": "via" }));
    let p = pending().await;
    // (rev is a hash of the flows: the editor's deploy must change something.)
    let renamed = nodered::merge(&now.nodes, &[json!({ "id": tab, "type": "tab", "label": "Forni CC (editor)" })], &[]).unwrap();
    h.nodered().unwrap().deploy(&renamed, &now.rev).await.unwrap();
    decide(&p.id, true);
    let r = task.await.unwrap();
    assert!(text(&r).contains("NON pubblicata"), "{r}");
    let after = h.nodered().unwrap().flows().await.unwrap();
    assert!(nodered::summary(&after.nodes).0.iter().any(|f| f.id == tab), "the tab is still there");
    assert_eq!(copies_by("agent").await.len(), 2, "no copy for a deploy that did not happen (one approved, one free)");

    // Clean up.
    h.nodered().unwrap().deploy(&nodered::merge(&after.nodes, &[], &[tab]).unwrap(), &after.rev).await.unwrap();
}

/// A flow of nodered (5.0) copied to nodered-auth (3.1) with its config node, then copied again
/// (updated by id), as `nodered_copy_flow` does after its checks on the resources.
#[tokio::test]
async fn copy_flow_between_instances() {
    if !enabled() {
        return;
    }
    let a = open("nodered", "", "", 0).await.unwrap();
    let b = open("nodered-auth", "admin", "connector-dev", 0).await.unwrap();
    let (src, dst) = (a.nodered().unwrap(), b.nodered().unwrap());
    let tab = calc_tab(src).await;
    // A config node used by the flow: copied (without credentials) the first time.
    let before = src.flows().await.unwrap();
    let broker = format!("{tab}-b");
    let add = vec![
        json!({ "id": broker, "type": "mqtt-broker", "name": format!("Broker {}", &tab[1..7]), "broker": "localhost", "port": "1883" }),
        json!({ "id": format!("{tab}-m"), "type": "mqtt out", "z": tab, "topic": "x", "broker": broker, "x": 700, "y": 100, "wires": [] }),
    ];
    src.deploy(&nodered::merge(&before.nodes, &add, &[]).unwrap(), &before.rev).await.unwrap();

    let p = connector_lib::nodered_copy::prepare(src, &tab, dst).await.unwrap();
    assert!(!p.plan.replaced);
    assert_eq!(p.plan.copied.len(), 1, "{:?}", p.plan);
    dst.deploy(&p.after, &p.before.rev).await.unwrap();
    let there = dst.flows().await.unwrap();
    for id in [tab.clone(), format!("{tab}-f"), format!("{tab}-h"), format!("{tab}-m"), broker.clone()] {
        assert!(there.nodes.iter().any(|n| n["id"] == json!(id)), "{id} missing on the target");
    }

    // Copied again: the same ids, the broker reused, a node gone from the source removed.
    let now = src.flows().await.unwrap();
    let mut f = now.nodes.iter().find(|n| n["id"] == json!(format!("{tab}-f"))).unwrap().clone();
    f["wires"] = json!([[], []]);
    src.deploy(&nodered::merge(&now.nodes, &[f], &[format!("{tab}-h")]).unwrap(), &now.rev).await.unwrap();
    let p = connector_lib::nodered_copy::prepare(src, &tab, dst).await.unwrap();
    assert!(p.plan.replaced && p.plan.copied.is_empty() && p.plan.reused.len() == 1, "{:?}", p.plan);
    assert_eq!(p.plan.remove, vec![format!("{tab}-h")]);
    dst.deploy(&p.after, &p.before.rev).await.unwrap();

    // Clean up both.
    for h in [src, dst] {
        let f = h.flows().await.unwrap();
        let mine: Vec<String> = f.nodes.iter().filter_map(|n| n["id"].as_str()).filter(|id| id.starts_with(&tab)).map(str::to_string).collect();
        h.deploy(&nodered::merge(&f.nodes, &[], &mine).unwrap(), &f.rev).await.unwrap();
    }
    a.close().await;
    b.close().await;
}
