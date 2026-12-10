//! Procedure against dev/ sshd (127.0.0.1:2222; fake provisioning API started by the test with
//! php -S). CONNECTOR_IT=1.
//! Run with a temporary keyring (see docs/tecnico/sviluppo.md), like tests/units.rs.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use connector_lib::manager::AppState;
use connector_lib::model::ServerConfig;
use connector_lib::procedures::format;
use connector_lib::procedures::run::{self, Answer, Ctx, Origin, RunEvent};
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use connector_lib::store::Store;
use serde_json::{json, Map, Value};
use tokio_util::sync::CancellationToken;

const PILOT: &str = include_str!("../src/procedures/pilot.toml");

fn server(id: &str, key: &str) -> ServerConfig {
    serde_json::from_value(json!({
        "id": id, "name": format!("srv {id}"), "group": "test", "appPath": "/srv/app/", "production": true,
        "ssh": { "host": "127.0.0.1", "port": 2222, "user": "dev", "auth": { "type": "key", "path": key } }
    }))
    .unwrap()
}

struct Env {
    state: AppState,
    dir: PathBuf,
}

async fn env() -> Option<Env> {
    std::env::var("CONNECTOR_IT").ok()?;
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let dir = std::env::temp_dir().join(format!("connector-proc-{}", uuid::Uuid::new_v4()));
    let store = Store::open(&dir.join("app.db")).await.unwrap();
    store.upsert_server(&server("s1", &key.to_string_lossy())).await.unwrap();
    let pool = SshPool::new(Some(dir.join("known_hosts")), HostKeyPolicy::AcceptNew);
    Some(Env { state: AppState::new(store, pool), dir })
}

type Events = Arc<Mutex<Vec<RunEvent>>>;

/// A run context whose waits are answered by `answers` (sudo password, confirm).
fn ctx<'a>(state: &'a AppState, events: Events, answers: Option<Answer>, cancel: CancellationToken) -> Ctx<'a> {
    let job_id = uuid::Uuid::new_v4().to_string();
    let job = job_id.clone();
    let emit: run::Emit = Arc::new(move |e: RunEvent| {
        if let (RunEvent::Waiting { .. }, Some(a)) = (&e, &answers) {
            run::answer(&job, a.clone());
        }
        events.lock().unwrap().push(e);
    });
    Ctx { app: None, state, emit, cancel, job_id }
}

fn server_end(events: &Events) -> (String, Option<String>, Option<run::RenderedMessage>, Option<usize>, String) {
    events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|e| match e {
            RunEvent::ServerEnd { status, why, message, resume_from, run_id, .. } => Some((status.clone(), why.clone(), message.clone(), *resume_from, run_id.clone())),
            _ => None,
        })
        .expect("ServerEnd")
}

fn values(username: &str) -> Map<String, Value> {
    serde_json::from_value(json!({
        "firstname": "Zoë", "lastname": "D'Angelo", "email": "z@x.it", "username": username, "theme": "dark",
        "profili": [{"value": "OPX", "sub": ["S1", "S2"]}], "pin": "", "operatore_generico": true,
    }))
    .unwrap()
}

async fn sh(state: &AppState, cmd: &str) -> String {
    let t = run::target(state, "s1").await.unwrap();
    t.ssh.exec(cmd).await.unwrap().stdout
}

const FAKE_API: &str = include_str!("fixtures/fake-provisioning.php");
const MACHINE: &str = include_str!("../src/procedures/macchina.toml");

/// A folder on the dev server with a `.env` and the fake provisioning API listening on
/// 127.0.0.1:<port>; the server «api» has it as its app. APP_URL names a host that doesn't
/// resolve: the engine reaches the API through the server's own 127.0.0.1.
async fn fake_api(e: &Env) -> (String, String) {
    use base64::Engine;
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let dir = format!("/tmp/papi-{tag}");
    let port = 20000 + (u16::from_str_radix(&tag[..4], 16).unwrap() % 20000);
    let token = format!("tok-{tag}");
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let mut srv = server("api", &key.to_string_lossy());
    srv.app_path = Some(dir.clone());
    e.state.store.upsert_server(&srv).await.unwrap();
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let envf = format!("APP_URL=http://app-cliente.invalid:{port}\nAUTH_INTERNAL_API_TOKEN={token}\nDB_PASSWORD=dbsegreta99\n");
    sh(&e.state, &format!("mkdir -p {dir} && echo {} | base64 -d > {dir}/.env && echo {} | base64 -d > {dir}/router.php && cd {dir} && {{ nohup php -S 127.0.0.1:{port} router.php > srv.log 2>&1 & echo $! > pid; }} && sleep 1", b64(&envf), b64(FAKE_API))).await;
    (dir, token)
}

fn all_events(ev: &Events) -> String {
    format!("{:?}", ev.lock().unwrap().iter().filter(|e| !matches!(e, RunEvent::ServerEnd { .. })).collect::<Vec<_>>())
}

#[tokio::test]
async fn pilot_new_user_via_api() {
    let Some(e) = env().await else { return };
    let (dir, token) = fake_api(&e).await;
    let p = format::parse(PILOT).unwrap();
    let origin = Origin { source: "repo".into(), repo_sha: Some("abc1234".into()), dirty: false };

    // Created: the password is in the message only.
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), None, CancellationToken::new()), &p, &origin, "api", &values("z.dangelo"), false, None).await;
    let (st, why, msg, _, run_id) = server_end(&ev);
    assert_eq!((status.as_str(), st.as_str()), ("ok", "ok"), "{why:?} {}", all_events(&ev));
    let msg = msg.expect("message");
    let pw = msg.body.lines().find_map(|l| l.strip_prefix("Password: ")).unwrap().to_string();
    assert_eq!(pw.len(), 16);
    assert!(msg.body.contains("https://test.example.com") && msg.body.contains("Utente: z.dangelo") && msg.to == "z@x.it");
    // The API got it in the body (dry run and creation), with the profiles as objects and no empty PIN.
    let log = sh(&e.state, &format!("cat {dir}/requests.log")).await;
    assert!(log.contains("\"pwlen\":16") && !log.contains(&pw), "{log}");
    assert!(log.contains(r#""profili":[{"code":"OPX","sections":["S1","S2"]}]"#) && log.contains(r#""operatore_generico":true"#) && !log.contains("\"pin\""), "{log}");
    assert!(log.contains(r"users\/z.dangelo?dry_run=1") && log.contains("app-cliente.invalid"), "{log}");
    // Nothing that is kept has the password or the token.
    let runs = e.state.store.list_procedure_runs(Some("app-utente-nuovo"), None, 10).await.unwrap();
    let row = runs.iter().find(|r| r.id == run_id).unwrap();
    assert_eq!(row.status, "ok");
    for secret in [pw.as_str(), token.as_str(), "dbsegreta99"] {
        assert!(!row.data.to_string().contains(secret), "{secret} in history");
        assert!(!all_events(&ev).contains(secret), "{secret} in events");
    }
    let prod = e.state.store.list_prod_log(Some("api"), "", 50).await.unwrap();
    assert!(prod.iter().any(|l| l.detail.contains("Crea l'utente") && l.detail.contains("PUT http://app-cliente.invalid")), "{prod:?}");
    assert!(!prod.iter().any(|l| l.detail.contains("Controlla i dati")), "read-only step not logged");
    assert!(!format!("{prod:?}").contains(&pw) && !format!("{prod:?}").contains(&token));

    // Already there: stops at the dry run, no message.
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), None, CancellationToken::new()), &p, &origin, "api", &values("esiste"), false, None).await;
    let (_, _, msg, resume, _) = server_end(&ev);
    assert_eq!(status, "failed");
    assert!(msg.is_none());
    assert_eq!(resume, Some(0));
    let step_why = ev.lock().unwrap().iter().find_map(|e| match e {
        RunEvent::StepEnd { step: 0, why, .. } => why.clone(),
        _ => None,
    });
    assert!(step_why.unwrap_or_default().contains("esiste già"));

    // Wrong value for a menu read from the server.
    let mut bad = values("x.y");
    bad.insert("lingua".into(), json!("klingon"));
    let ev: Events = Default::default();
    run::run_fresh(&ctx(&e.state, ev.clone(), None, CancellationToken::new()), &p, &origin, "api", &bad, false, None).await;
    assert!(server_end(&ev).1.unwrap_or_default().contains("klingon"));

    // The machine procedure, and the dry run alone (what Claude Code's check does).
    let m = format::parse(MACHINE).unwrap();
    let t = run::target(&e.state, "api").await.unwrap();
    let src = run::read_sources(&e.state, &m, &t, &CancellationToken::new()).await.unwrap();
    let choices = run::choices(m.params.iter().find(|x| x.name == "tipologia").unwrap(), &src);
    assert_eq!(choices[0], json!({"value": "PRESSA", "label": "S1 · PRESSA — Pressa", "sub": false}));
    let mv: Map<String, Value> = serde_json::from_value(json!({"codice": "M 1", "tipologia": "PRESSA", "nome": "Pressa 1", "gruppo": "G1"})).unwrap();
    assert!(run::check_values(&m, &mv, &src).unwrap_err().to_string().contains("Codice"), "pattern without spaces");
    let mv: Map<String, Value> = serde_json::from_value(json!({"codice": "M1", "tipologia": "PRESSA", "nome": "Pressa 1", "gruppo": "G1"})).unwrap();
    let checked = run::check_only(&e.state, &m, &t, &src, &mv, &CancellationToken::new()).await.unwrap();
    assert!(checked.len() == 1 && checked[0].ok, "{checked:?}");
    let mut wrong = mv.clone();
    wrong.insert("versione".into(), json!("DSORT"));
    let checked = run::check_only(&e.state, &m, &t, &src, &wrong, &CancellationToken::new()).await.unwrap();
    assert!(!checked[0].ok && checked[0].why.as_deref().unwrap_or("").contains("versione"), "{checked:?}");
    let ev: Events = Default::default();
    let (status, why) = run::run_fresh_with(&ctx(&e.state, ev.clone(), None, CancellationToken::new()), &m, &origin, "api", &mv, false, Some(&src), None).await;
    assert_eq!(status, "ok", "{why:?} {}", all_events(&ev));
    let state = sh(&e.state, &format!("cat {dir}/state.json")).await;
    assert!(state.contains("\"m1\"") && state.contains("\"gruppo\":\"G1\"") && !state.contains("short_name"), "{state}");

    sh(&e.state, &format!("kill $(cat {dir}/pid); rm -rf {dir}")).await;
    std::fs::remove_dir_all(&e.dir).ok();
}

#[tokio::test]
async fn resume_keeps_the_secret_and_sudo_asks() {
    let Some(e) = env().await else { return };
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let p = format::parse(&format!(
        r#"format = 1
id = "prova"
title = "Prova"
[[params]]
name = "pw"
type = "password"
[params.generate]
length = 20
[[steps]]
title = "Salva il segreto"
command = "cat > /tmp/pw-{tag}"
stdin = "{{{{pw}}}}"
[[steps]]
title = "Serve il flag"
command = "test -f /tmp/flag-{tag}"
[[steps]]
title = "Root"
kind = "sudo"
command = "id -u"
expect = {{ contains = "0" }}
[message]
body = "pw={{{{pw}}}}"
"#
    ))
    .unwrap();
    let origin = Origin { source: "draft".into(), ..Default::default() };
    let sudo = Some(Answer { ok: true, password: Some("devpw".into()), remember: false });
    let ev: Events = Default::default();
    run::run_fresh(&ctx(&e.state, ev.clone(), sudo.clone(), CancellationToken::new()), &p, &origin, "s1", &Map::new(), false, None).await;
    let (st, _, msg, resume, run_id) = server_end(&ev);
    assert_eq!(st, "failed");
    assert!(msg.is_none());
    assert_eq!(resume, Some(1));
    let first = sh(&e.state, &format!("cat /tmp/pw-{tag}")).await;
    assert_eq!(first.trim().len(), 20);

    sh(&e.state, &format!("touch /tmp/flag-{tag}")).await;
    let ev: Events = Default::default();
    let status = run::run_resume(&ctx(&e.state, ev.clone(), sudo, CancellationToken::new()), &run_id, 1).await.unwrap();
    let (st, why, msg, _, _) = server_end(&ev);
    assert_eq!((status.as_str(), st.as_str()), ("ok", "ok"), "{why:?} {:?}", ev.lock().unwrap());
    assert_eq!(msg.unwrap().body, format!("pw={}", first.trim()), "same password after the resume");
    assert!(ev.lock().unwrap().iter().any(|e| matches!(e, RunEvent::Waiting { .. })), "sudo asked for the password");
    sh(&e.state, &format!("rm -f /tmp/pw-{tag} /tmp/flag-{tag}")).await;
    std::fs::remove_dir_all(&e.dir).ok();
}

#[tokio::test]
async fn cancel_and_confirm() {
    let Some(e) = env().await else { return };
    let p = format::parse("format = 1\nid = \"lenta\"\ntitle = \"Lenta\"\n[[steps]]\nkind = \"confirm\"\nnote = \"Vai?\"\n[[steps]]\ncommand = \"sleep 37\"\n[[steps]]\ncommand = \"echo mai\"\n").unwrap();
    let origin = Origin::default();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        c2.cancel();
    });
    let ev: Events = Default::default();
    let t = std::time::Instant::now();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), Some(Answer { ok: true, ..Default::default() }), cancel), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "cancelled");
    assert!(t.elapsed().as_secs() < 15);
    // Stopped on the server too.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let left = sh(&e.state, "ps -o args | grep '[s]leep 37' || true").await;
    assert!(left.trim().is_empty(), "still running: {left}");
    let ends: Vec<_> = ev
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RunEvent::StepEnd { step, status, .. } => Some((*step, *status)),
            _ => None,
        })
        .collect();
    assert_eq!(ends, vec![(0, run::StepStatus::Confirmed), (1, run::StepStatus::Failed), (2, run::StepStatus::Skipped)]);

    // A confirm answered «no» stops the run.
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), Some(Answer { ok: false, ..Default::default() }), CancellationToken::new()), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "cancelled");
    std::fs::remove_dir_all(&e.dir).ok();
}

/// `always` steps run after a failed step, a confirm answered «no» and «Ferma»; no resume.
#[tokio::test]
async fn always_steps_cleanup() {
    let Some(e) = env().await else { return };
    let origin = Origin::default();
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let proc_with = |middle: &str, n: usize| {
        format::parse(&format!(
            "format = 3\nid = \"pulizia\"\ntitle = \"Pulizia\"\n{middle}\n[[steps]]\ncommand = \"echo mai\"\n[[steps]]\ntitle = \"Ripristina\"\ncommand = \"touch /tmp/always-{tag}-{n}\"\nalways = true\nstop_on_fail = false\n"
        ))
        .unwrap()
    };
    let steps_of = |ev: &Events| -> Vec<(usize, run::StepStatus)> {
        ev.lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                RunEvent::StepEnd { step, status, .. } => Some((*step, *status)),
                _ => None,
            })
            .collect()
    };
    let exists = |n: usize| {
        let st = &e.state;
        let tag = tag.clone();
        async move { sh(st, &format!("test -f /tmp/always-{tag}-{n} && echo si || echo no")).await.trim() == "si" }
    };

    // A failed step: the next one is skipped, the cleanup runs; the run fails, no resume.
    let p = proc_with("[[steps]]\ncommand = \"exit 3\"", 1);
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), None, CancellationToken::new()), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "failed");
    let (_, why, _, resume_from, _) = server_end(&ev);
    assert_eq!(why.as_deref(), Some("fermata al passo 1"));
    assert_eq!(resume_from, None);
    assert_eq!(steps_of(&ev), vec![(0, run::StepStatus::Failed), (1, run::StepStatus::Skipped), (2, run::StepStatus::Ok)]);
    assert!(exists(1).await);

    // A confirm answered «no».
    let p = proc_with("[[steps]]\nkind = \"confirm\"\nnote = \"Vai?\"", 2);
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), Some(Answer { ok: false, ..Default::default() }), CancellationToken::new()), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "cancelled");
    assert_eq!(steps_of(&ev).last(), Some(&(2, run::StepStatus::Ok)));
    assert!(exists(2).await);

    // «Ferma» during a step: the cleanup still reaches the server.
    let p = proc_with("[[steps]]\ncommand = \"sleep 37\"", 3);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        c2.cancel();
    });
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), None, cancel), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "cancelled");
    assert_eq!(steps_of(&ev), vec![(0, run::StepStatus::Failed), (1, run::StepStatus::Skipped), (2, run::StepStatus::Ok)]);
    assert!(exists(3).await);

    // «Ferma» while the cleanup itself runs: it goes on to the end.
    let p = format::parse(&format!(
        "format = 3\nid = \"pulizia\"\ntitle = \"Pulizia\"\n[[steps]]\ntitle = \"Ripristina\"\ncommand = \"sleep 4 && touch /tmp/always-{tag}-4\"\nalways = true\n[[steps]]\ncommand = \"echo mai\"\n"
    ))
    .unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        c2.cancel();
    });
    let ev: Events = Default::default();
    let status = run::run_fresh(&ctx(&e.state, ev.clone(), None, cancel), &p, &origin, "s1", &Map::new(), false, None).await;
    assert_eq!(status, "cancelled");
    assert_eq!(steps_of(&ev), vec![(0, run::StepStatus::Ok), (1, run::StepStatus::Skipped)]);
    assert!(exists(4).await);

    sh(&e.state, &format!("rm -f /tmp/always-{tag}-*")).await;
    std::fs::remove_dir_all(&e.dir).ok();
}

/// Claude Code's procedure session: describe, check, submit; the batch waits for the approval,
/// runs, and only the outcome goes back (no password, no token).
#[tokio::test]
async fn claude_batch_via_mcp() {
    use connector_lib::procedures::agent::{self, Decision, ProcSession};
    let Some(e) = env().await else { return };
    let (dir, token) = fake_api(&e).await;
    let state = Arc::new(e.state);
    state.store.save_procedure_draft("app-utente-nuovo", PILOT, None).await.unwrap();
    state.store.save_procedure_draft("app-macchina-nuova", MACHINE, None).await.unwrap();
    let s = Arc::new(ProcSession::new("sess-1".into(), "tok".into(), "api".into(), "srv api".into(), true, "app-utente-nuovo".into()));
    let call = |name: &str, args: Value| {
        let (state, s, name) = (state.clone(), s.clone(), name.to_string());
        async move {
            let r = agent::rpc(&state, &s, json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).await.unwrap();
            let text = r["result"]["content"][0]["text"].as_str().unwrap().to_string();
            (r["result"]["isError"] == json!(true), text)
        }
    };
    let (err, list) = call("procedure_list", json!({})).await;
    assert!(!err && list.contains("app-macchina-nuova") && list.contains("\"start\":true"), "{list}");
    let (err, d) = call("procedure_describe", json!({"procedure": "app-utente-nuovo"})).await;
    assert!(!err && d.contains("OPX") && d.contains("subChoices"), "{d}");
    assert!(!d.contains(&token) && !d.contains("dbsegreta99"), "{d}");
    let (err, c) = call("procedure_check", json!({"procedure": "app-utente-nuovo", "items": [
        {"firstname": "Ada", "lastname": "Neri", "email": "a@x.it", "username": "a.neri", "theme": "light", "profili": ["OPX:S1"]},
        {"firstname": "Esi", "lastname": "Ste", "email": "e@x.it", "username": "esiste", "theme": "light", "profili": ["GUT"]},
    ]})).await;
    assert!(!err && c.contains("\"ok\":false") && c.contains("esiste già"), "{c}");
    let (err, c) = call("procedure_check", json!({"procedure": "app-utente-nuovo", "items": [{"password": "scelta-da-me", "username": "x"}]})).await;
    assert!(err && c.contains("la genera Skipper"), "{c}");

    // A refused batch, then an approved one (machine first, then the user).
    let items = json!({"note": "Da file", "items": [
        {"procedure": "app-macchina-nuova", "values": {"codice": "M9", "tipologia": "TORNIO", "nome": "Tornio 9"}},
        {"procedure": "app-utente-nuovo", "values": {"firstname": "Ada", "lastname": "Neri", "email": "a@x.it", "username": "a.neri", "theme": "light", "profili": ["OPX:S1"]}},
    ]});
    for approve in [false, true] {
        let decider = tokio::spawn(async move {
            loop {
                if let Some(b) = agent::pending().into_iter().find(|b| b.session == "sess-1") {
                    assert_eq!(b.items.len(), 2);
                    assert!(b.production && b.items.iter().all(|i| i.check.iter().all(|c| c.ok)));
                    assert!(b.items[1].values.iter().any(|(k, v)| k == "Password iniziale" && v == "••••"));
                    agent::decide(&b.id, Decision { approve, note: if approve { String::new() } else { "non ora".into() } });
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        });
        let (err, out) = call("procedure_submit", items.clone()).await;
        decider.await.unwrap();
        assert!(!err, "{out}");
        if approve {
            assert!(out.contains("\"approved\":true") && !out.contains("\"failed\""), "{out}");
            let results: Value = serde_json::from_str(&out).unwrap();
            assert!(results["results"].as_array().unwrap().iter().all(|r| r["status"] == "ok"), "{out}");
        } else {
            assert!(out.contains("\"approved\":false") && out.contains("non ora"), "{out}");
        }
        assert!(!out.contains(&token));
    }
    let st = sh(&state, &format!("cat {dir}/state.json")).await;
    assert!(st.contains("\"m9\"") && st.contains("\"a.neri\""), "{st}");
    let runs = state.store.list_procedure_runs(None, Some("api"), 10).await.unwrap();
    assert_eq!(runs.iter().filter(|r| r.status == "ok").count(), 2);
    // The text for the customer waits in Connector (not in Claude's answer) until «Fatto».
    let msgs: Vec<_> = agent::messages().into_iter().filter(|m| m.item == "a.neri").collect();
    assert_eq!(msgs.len(), 1);
    let pw = msgs[0].message.body.lines().find_map(|l| l.strip_prefix("Password: ")).unwrap().to_string();
    assert_eq!(pw.len(), 16);
    agent::message_done(&msgs[0].key);
    assert!(!agent::messages().iter().any(|m| m.item == "a.neri"));
    s.end();
    sh(&state, &format!("kill $(cat {dir}/pid); rm -rf {dir}")).await;
    std::fs::remove_dir_all(&e.dir).ok();
}

/// The same batch from «Accesso da Claude Code» (switch «Procedure»): through the external
/// endpoint over HTTP, with `server` in every call; approved once, run, only the outcome back.
#[tokio::test]
async fn claude_batch_via_external_access() {
    use connector_lib::procedures::agent;
    let Some(e) = env().await else { return };
    let (dir, token) = fake_api(&e).await;
    let state = Arc::new(e.state);
    let mut srv = state.store.list_servers().await.unwrap().into_iter().find(|s| s.id == "api").unwrap();
    srv.agents = true;
    state.store.upsert_server(&srv).await.unwrap();
    state.store.save_procedure_draft("app-utente-nuovo", PILOT, None).await.unwrap();
    let mut st = connector_lib::mcp::external::load(&state.store).await;
    st.procedures = true;
    connector_lib::mcp::external::save(&state.store, &st).await.unwrap();
    let port = state.agents.external_start_with(state.clone(), 0, "segreto".into()).await.unwrap();
    let call = |name: &str, args: Value| {
        let name = name.to_string();
        async move {
            let r: Value = serde_json::from_str(&reqwest::Client::new()
                .post(format!("http://127.0.0.1:{port}/mcp"))
                .header("authorization", "Bearer segreto")
                .header("content-type", "application/json")
                .body(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}).to_string())
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap())
            .unwrap();
            (r["result"]["isError"] == json!(true), r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string())
        }
    };
    let (err, list) = call("procedure_list", json!({ "server": "srv api" })).await;
    assert!(!err && list.contains("app-utente-nuovo"), "{list}");
    let (err, out) = call("procedure_list", json!({ "server": "nessuno" })).await;
    assert!(err && out.contains("inesistente"), "{out}");
    let items = json!({ "server": "srv api", "note": "Da Claude Code", "items": [
        {"procedure": "app-utente-nuovo", "values": {"firstname": "Bea", "lastname": "Neri", "email": "b@x.it", "username": "b.neri", "theme": "light", "profili": ["OPX:S1"]}},
    ]});
    let decider = tokio::spawn(async move {
        loop {
            if let Some(b) = agent::pending().into_iter().find(|b| b.session.starts_with("esterno-proc-")) {
                assert_eq!(b.server_name, "srv api");
                agent::decide(&b.id, agent::Decision { approve: true, note: String::new() });
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    });
    let (err, out) = call("procedure_submit", items).await;
    decider.await.unwrap();
    assert!(!err && out.contains("\"approved\":true") && !out.contains(&token), "{out}");
    assert!(sh(&state, &format!("cat {dir}/state.json")).await.contains("\"b.neri\""));
    for m in agent::messages().into_iter().filter(|m| m.item == "b.neri") {
        agent::message_done(&m.key);
    }
    // Switched off: the procedure tools are refused.
    st.procedures = false;
    connector_lib::mcp::external::save(&state.store, &st).await.unwrap();
    let (err, out) = call("procedure_list", json!({ "server": "srv api" })).await;
    assert!(err && out.contains("Impostazioni"), "{out}");
    sh(&state, &format!("kill $(cat {dir}/pid); rm -rf {dir}")).await;
    std::fs::remove_dir_all(&e.dir).ok();
}

/// «Usa Claude Code del Mac» as the app launches it: the folder (request, copied files,
/// permissions), the MCP endpoint with its token, and the end of the session.
#[tokio::test(flavor = "multi_thread")]
async fn claude_launch_folder_and_end() {
    let Some(e) = env().await else { return };
    let state = Arc::new(e.state);
    let p = format::parse(PILOT).unwrap();
    let file = e.dir.join("utenti.csv");
    std::fs::write(&file, "nome;cognome\nAda;Neri\n").unwrap();
    let l = state.agents.procedure_launch(state.clone(), "s1", &p, "Crea gli utenti dell'elenco", &[file.to_string_lossy().into_owned()]).await.unwrap();
    assert!(l.command.contains("procedura-") && l.command.contains("--tools Read,Glob,Grep,Bash"), "{}", l.command);
    let folder = l.command.split('\'').nth(1).unwrap().to_string();
    assert_eq!(std::fs::read_to_string(format!("{folder}/allegati/utenti.csv")).unwrap(), "nome;cognome\nAda;Neri\n");
    let brief = std::fs::read_to_string(format!("{folder}/CLAUDE.md")).unwrap();
    assert!(brief.contains("Crea gli utenti dell'elenco") && brief.contains("allegati/utenti.csv") && brief.contains("app-utente-nuovo"), "{brief}");
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(format!("{folder}/settings.json")).unwrap()).unwrap();
    assert_eq!(settings["permissions"]["ask"], json!(["Bash"]));
    let mcp: Value = serde_json::from_str(&std::fs::read_to_string(format!("{folder}/mcp.json")).unwrap()).unwrap();
    let url = mcp["mcpServers"]["connector"]["url"].as_str().unwrap().to_string();
    let auth = mcp["mcpServers"]["connector"]["headers"]["Authorization"].as_str().unwrap().to_string();
    let http = reqwest::Client::new();
    let post = |body: Value| http.post(&url).header("Authorization", auth.clone()).header("Content-Type", "application/json").body(body.to_string()).send();
    let r: Value = serde_json::from_slice(&post(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await.unwrap().bytes().await.unwrap()).unwrap();
    let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["procedure_list", "procedure_describe", "procedure_check", "procedure_submit"]);
    state.agents.end(&state, &l.id, "scheda chiusa").await;
    assert!(!std::path::Path::new(&folder).exists());
    assert_eq!(post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await.unwrap().status(), 401);
    std::fs::remove_dir_all(&e.dir).ok();
}
