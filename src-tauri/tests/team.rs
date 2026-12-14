//! Team archive over a real SSH session (dev sshd on 127.0.0.1:2222, see dev/compose.yaml).
use std::path::PathBuf;

use connector_lib::model::{SshAuth, SshConfig};
use connector_lib::ssh::{HostKeyPolicy, SshPool, SshTarget};
use connector_lib::team::crypto::{KdfParams, Sealed, new_meta};
use connector_lib::team::repo::{CasResult, Envelope, Expect, Repo, Transport};

#[tokio::test]
async fn archive_over_ssh() {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let kh = std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()));
    let pool = SshPool::new(Some(kh), HostKeyPolicy::AcceptNew);
    let target = SshTarget {
        config: SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } },
        secret: None,
        forward_agent: false,
    };
    let session = pool.get(&target).await.unwrap();
    let dir = format!("connector-team-test-{}", uuid::Uuid::new_v4());
    let repo = Repo::new(Transport::Ssh(session.clone()), &format!("~/{dir}"));

    let (meta, _) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
    repo.init(&meta).await.unwrap();
    assert_eq!(repo.read_meta().await.unwrap().kdf, meta.kdf);
    let id = uuid::Uuid::new_v4().to_string();
    let env = Envelope { v: 1, id: id.clone(), updated_by: "anna".into(), updated_at: "now".into(), payload: Sealed { nonce: "n".into(), ct: "c'è \"x\"".into() } };
    let CasResult::Done { rev: Some(rev) } = repo.write(&id, Some(&env), Expect::Absent).await.unwrap() else { panic!() };
    let (_, entries) = repo.pull().await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].rev, rev);
    assert_eq!(entries[0].envelope.payload.ct, "c'è \"x\"");
    assert!(matches!(repo.write(&id, Some(&env), Expect::Absent).await.unwrap(), CasResult::Conflict(Some(_))));
    repo.write(&id, None, Expect::Rev(&rev)).await.unwrap();
    assert!(repo.pull().await.unwrap().1.is_empty());

    // Archive files are private to the SSH user.
    let ls = session.exec(&format!("stat -c %a ~/{dir}/team.json ~/{dir}/srv; rm -rf ~/{dir}")).await.unwrap();
    // Last three digits: a setgid bit inherited from the home dir does not matter.
    let modes: Vec<_> = ls.stdout.split_whitespace().map(|m| &m[m.len() - 3..]).collect();
    assert_eq!(modes, ["600", "700"]);
}

/// Investigations between two Macs through a local archive (no SSH): the original text stays
/// with its author, closing travels, a colleague's delete arrives, a missing `inv` folder
/// deletes nothing.
#[tokio::test]
async fn investigations_between_two_macs() {
    use connector_lib::manager::AppState;
    use connector_lib::mcp::investigate::{self, InvestigationInput};
    use connector_lib::store::Store;
    use connector_lib::team::investigations;

    let root = std::env::temp_dir().join(format!("connector team inv it {}", uuid::Uuid::new_v4()));
    let archive = root.join("archivio");
    let repo = Repo::new(Transport::Local, archive.to_str().unwrap());
    let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
    repo.init(&meta).await.unwrap();
    let server_id = uuid::Uuid::new_v4().to_string();
    let mac = |name: &str| {
        let (root, server_id, name) = (root.clone(), server_id.clone(), name.to_string());
        async move {
            let store = Store::open(&root.join(format!("{name}.db"))).await.unwrap();
            let srv: connector_lib::model::ServerConfig = serde_json::from_value(serde_json::json!({ "id": server_id, "name": "cliente-uno", "group": "test", "share": {} })).unwrap();
            store.upsert_server(&srv).await.unwrap();
            AppState::new(store, SshPool::new(None, HostKeyPolicy::AcceptNew))
        }
    };
    let (mario, anna) = (mac("mario").await, mac("anna").await);

    let input = InvestigationInput {
        id: None,
        server_id: server_id.clone(),
        title: "Ordini fermi".into(),
        text: "mario.rossi@cliente.it scrive: gli ordini sono fermi".into(),
        mask: true,
        sent_text: "••• scrive: gli ordini sono fermi".into(),
        guide: String::new(),
        status: None,
        outcome: None,
        reply: None,
        tone: Some("tu".into()),
        images: None,
        gmail_thread: Some("thread-1".into()),
        request: None,
        app: None,
    };
    let inv = investigate::save(&mario, input.clone()).await.unwrap();
    investigations::sync(&mario, &repo, &key, "Mario").await.unwrap();
    let files = std::fs::read_to_string(archive.join("inv").join(format!("{}.json", inv.id))).unwrap();
    assert!(!files.contains("mario.rossi") && !files.contains("thread-1"), "encrypted, without the original");

    assert_eq!(investigations::sync(&anna, &repo, &key, "Anna").await.unwrap(), 1);
    let theirs = investigate::get(&anna, &inv.id).await.unwrap();
    assert!(theirs.remote && theirs.published);
    assert_eq!(theirs.by, "Mario");
    assert_eq!(theirs.text, theirs.sent_text, "the colleague sees what the agent got");
    assert!(theirs.gmail_thread.is_none());

    // Anna's agent closes it; Mario gets the outcome and keeps his original text.
    investigate::close(&anna, &inv.id, "Lock appeso in Redis, tolto", Some("Ciao, abbiamo sistemato."), "Claude Code").await.unwrap();
    investigations::sync(&anna, &repo, &key, "Anna").await.unwrap();
    assert_eq!(investigations::sync(&mario, &repo, &key, "Mario").await.unwrap(), 1);
    let mine = investigate::get(&mario, &inv.id).await.unwrap();
    assert_eq!(mine.status, "chiusa");
    assert_eq!(mine.outcome, "Lock appeso in Redis, tolto");
    assert_eq!(mine.reply, "Ciao, abbiamo sistemato.");
    assert_eq!(mine.tone, "tu");
    assert!(mine.text.contains("mario.rossi@cliente.it"));
    assert_eq!(mine.gmail_thread.as_deref(), Some("thread-1"));
    assert!(mine.events.iter().any(|e| e.text == "Chiusa da Claude Code"));

    // Saving the dialog unchanged (status and outcome not sent) does not reopen it anywhere.
    let mut again = input.clone();
    again.id = Some(inv.id.clone());
    investigate::save(&mario, again).await.unwrap();
    investigations::sync(&mario, &repo, &key, "Mario").await.unwrap();
    investigations::sync(&anna, &repo, &key, "Anna").await.unwrap();
    assert_eq!(investigate::get(&anna, &inv.id).await.unwrap().status, "chiusa");

    // No `inv` folder at all (archive restored, not readable…): nothing is deleted here.
    std::fs::rename(archive.join("inv"), root.join("inv-da-parte")).unwrap();
    assert_eq!(investigations::sync(&mario, &repo, &key, "Mario").await.unwrap(), 0);
    assert!(investigate::get(&mario, &inv.id).await.is_ok());
    std::fs::rename(root.join("inv-da-parte"), archive.join("inv")).unwrap();

    // Anna deletes it (from the archive first): Mario's copy goes at his next sync.
    repo.write_inv(&inv.id, None, Expect::Any).await.unwrap();
    anna.store.delete_investigation(&inv.id).await.unwrap();
    assert_eq!(investigations::sync(&mario, &repo, &key, "Mario").await.unwrap(), 1);
    assert!(investigate::get(&mario, &inv.id).await.is_err());

    // A server no longer shared: Mario's own investigations stay, as not published.
    let kept = investigate::save(&mario, input).await.unwrap();
    investigations::sync(&mario, &repo, &key, "Mario").await.unwrap();
    investigations::forget_server(&mario.store, &server_id).await.unwrap();
    let kept = investigate::get(&mario, &kept.id).await.unwrap();
    assert!(!kept.published && kept.team_dirty);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn helpdesk_requests_between_two_macs() {
    use connector_lib::google::MailMeta;
    use connector_lib::helpdesk::{self, Classifier, HelpRequest, Team, Triage};
    use connector_lib::manager::AppState;
    use connector_lib::model::ServerConfig;
    use connector_lib::store::Store;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let root = std::env::temp_dir().join(format!("connector team helpdesk it {}", uuid::Uuid::new_v4()));
    let archive = root.join("archivio");
    let repo = Repo::new(Transport::Local, archive.to_str().unwrap());
    let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
    repo.init(&meta).await.unwrap();
    let prod = uuid::Uuid::new_v4().to_string();
    let mac = |name: &str| {
        let (root, prod, name) = (root.clone(), prod.clone(), name.to_string());
        async move {
            let store = Store::open(&root.join(format!("{name}.db"))).await.unwrap();
            for (id, n, domains) in [(prod.as_str(), "Vega prod", vec!["vega.example"]), ("altro", "Orione prod", vec![])] {
                let srv: ServerConfig = serde_json::from_value(serde_json::json!({ "id": id, "name": n, "group": n.split(' ').next().unwrap(), "mailDomains": domains })).unwrap();
                store.upsert_server(&srv).await.unwrap();
            }
            AppState::new(store, SshPool::new(None, HostKeyPolicy::AcceptNew))
        }
    };
    let (mario, anna) = (mac("mario").await, mac("anna").await);
    let team = |me: &str| Team { repo: Repo::new(Transport::Local, archive.to_str().unwrap()), key: key.clone(), me: me.into() };
    let (tm, ta) = (team("Mario"), team("Anna"));

    // The copies of one mail: same Message-ID, different Gmail ids.
    let mail = |gmail: &str, msg: &str, root: &str, from: &str| MailMeta {
        id: gmail.into(),
        message_id: msg.into(),
        root_id: root.into(),
        from: format!("Luca <{from}>"),
        name: "Luca".into(),
        address: from.into(),
        subject: "M12: lavoro 58796 non in export_jobs".into(),
        date: Some(chrono::Utc::now()),
        automatic: false,
        thread_key: None,
        ..Default::default()
    };
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    // A reply to a solved request whose Message-ID starts with «grazie» is a thank-you; «rotto»: Claude fails.
    let classify_fn = move |m: MailMeta, _s: Vec<ServerConfig>, solved: Option<String>| -> futures::future::BoxFuture<'static, anyhow::Result<(String, Triage)>> {
        counter.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if m.message_id.starts_with("rotto") {
                anyhow::bail!("Claude non risponde");
            }
            if m.message_id.starts_with("grazie") {
                assert!(solved.is_some(), "Claude is told which solved request (or closed investigation) it replies to");
                return Ok(("Grazie, ora va.".to_string(), Triage { assistenza: false, riassunto: "Conferma che ora funziona".into(), ..Default::default() }));
            }
            Ok((
                "Buongiorno, il lavoro 58796 della M12 non è in export_jobs. Luca, 333 1234567".to_string(),
                Triage { assistenza: true, server: "Orione prod".into(), sicurezza: "media".into(), titolo: "M12: lavoro 58796 mancante".into(), riassunto: "Lavoro non arrivato".into(), ..Default::default() },
            ))
        })
    };
    let classify: Classifier<'_> = &classify_fn;

    let (c, changed) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m1", "a1@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert!(changed && c.new.len() == 1, "{c:?}");
    let r = &c.new[0];
    assert_eq!(r.server_id.as_deref(), Some(prod.as_str()), "the domain wins over a server of another customer");
    assert_eq!(r.confidence, "alta");
    assert!(!r.text.contains("333 1234567"), "masked: {}", r.text);
    let file = std::fs::read_to_string(archive.join("req").join(format!("{}.json", r.id))).unwrap();
    assert!(!file.contains("58796"), "encrypted");

    // Anna's copy of the same mail: found in the archive, Claude not asked again.
    let (c, _) = helpdesk::ingest(&anna, Some(&ta), false, "Anna", "example.com", vec![mail("g-a1", "a1@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(c.new.len(), 1, "new for Anna too");

    // Both take it: the first wins, the second is told who.
    let id = r.id.clone();
    let taken = helpdesk::apply(&anna, Some(&ta), &id, "take", None).await.unwrap();
    assert_eq!(taken.taken_by, "Anna");
    let err = helpdesk::apply(&mario, Some(&tm), &id, "take", None).await.unwrap_err().to_string();
    assert!(err.contains("già presa da Anna"), "{err}");
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![], classify).await.unwrap();
    let mine: Vec<HelpRequest> = mario.store.get_setting("helpdesk.requests").await.unwrap().unwrap();
    assert_eq!(mine[0].status, "presa");
    assert_eq!(c.taken.len(), 1, "Mario is told that Anna took it");

    // A reply of the customer, seen by both Macs: counted once. Our own reply: not counted.
    for (state, t, me, g) in [(&mario, &tm, "Mario", "g-m2"), (&anna, &ta, "Anna", "g-a2")] {
        let reply = mail(g, "a2@vega.example", "a1@vega.example", "luca@vega.example");
        let ours = mail(&format!("{g}-ours"), "s1@example.com", "a1@vega.example", "mario@example.com");
        helpdesk::ingest(state, Some(t), false, me, "example.com", vec![ours, reply], classify).await.unwrap();
    }
    let r = helpdesk::apply(&anna, Some(&ta), &id, "link", Some("inv-1".into())).await.unwrap();
    assert_eq!(r.messages, 2, "{r:?}");
    assert_eq!(r.investigation.as_deref(), Some("inv-1"));

    // Solved, then the customer writes again: it waits again, as new.
    helpdesk::apply(&anna, Some(&ta), &id, "resolve", None).await.unwrap();
    helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![], classify).await.unwrap();
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m3", "a3@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert_eq!(c.new.len(), 1, "reopened: {c:?}");
    assert_eq!(c.new[0].messages, 3);
    assert_eq!(asked.load(Ordering::SeqCst), 2, "Claude read the reply to the solved request");

    // Solved again, then only a thank-you, seen by both Macs: it stays solved, no pill, Claude asked once.
    helpdesk::apply(&anna, Some(&ta), &id, "link", Some("inv-1".into())).await.unwrap();
    helpdesk::apply(&anna, Some(&ta), &id, "resolve", None).await.unwrap();
    helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![], classify).await.unwrap();
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m8", "grazie1@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert!(c.new.is_empty(), "a thank-you is not a new request: {c:?}");
    let (c, _) = helpdesk::ingest(&anna, Some(&ta), false, "Anna", "example.com", vec![mail("g-a8", "grazie1@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert!(c.new.is_empty(), "{c:?}");
    assert_eq!(asked.load(Ordering::SeqCst), 3, "the second Mac does not ask Claude again");
    let mine: Vec<HelpRequest> = anna.store.get_setting("helpdesk.requests").await.unwrap().unwrap();
    let r = mine.iter().find(|r| r.id == id).unwrap();
    assert_eq!((r.status.as_str(), r.messages, r.closing_reply.as_str()), ("risolta", 4, "Conferma che ora funziona"), "{r:?}");

    // Claude does not answer: it waits again, as before.
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m9", "rotto1@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert_eq!(c.new.len(), 1, "not read: reopened {c:?}");
    assert!(c.new[0].closing_reply.is_empty());
    // «Rimetti in attesa» of a solved one (Claude was wrong) clears what the customer replied.
    helpdesk::apply(&mario, Some(&tm), &id, "resolve", None).await.unwrap();
    let r = helpdesk::apply(&mario, Some(&tm), &id, "restore", None).await.unwrap();
    assert!(r.status == "attesa" && r.closing_reply.is_empty(), "{r:?}");
    let asked_so_far = asked.load(Ordering::SeqCst);

    // Automatic mails and our own never start a request; nothing asked to Claude.
    let mut auto = mail("g-m4", "x1@news.it", "x1@news.it", "news@news.it");
    auto.automatic = true;
    let own = mail("g-m5", "y1@example.com", "y1@example.com", "luca@example.com");
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![auto, own], classify).await.unwrap();
    assert!(c.new.is_empty());
    assert_eq!(asked.load(Ordering::SeqCst), asked_so_far);

    // VPN off: Mario classifies a new mail by himself (the pill shows), Anna does it in the
    // archive meanwhile; back online the archive's copy wins. A reply to a request already in
    // the archive waits for it.
    let before = asked.load(Ordering::SeqCst);
    let (c, _) = helpdesk::ingest(&mario, None, true, "Mario", "example.com", vec![mail("g-m6", "c1@vega.example", "c1@vega.example", "giulia@vega.example"), mail("g-m7", "a4@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert_eq!(c.new.len(), 1, "offline: classified here");
    let offline_id = c.new[0].id.clone();
    assert!(c.new[0].dirty);
    helpdesk::ingest(&anna, Some(&ta), false, "Anna", "example.com", vec![mail("g-a6", "c1@vega.example", "c1@vega.example", "giulia@vega.example")], classify).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), before + 2);
    helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m7", "a4@vega.example", "a1@vega.example", "luca@vega.example")], classify).await.unwrap();
    let mine: Vec<HelpRequest> = mario.store.get_setting("helpdesk.requests").await.unwrap().unwrap();
    let r = mine.iter().find(|r| r.id == offline_id).unwrap();
    assert!(!r.dirty && r.rev.is_some() && r.classified_by == "Anna", "{r:?}");
    assert_eq!(mine.iter().find(|r| r.id == id).unwrap().messages, 6, "the reply seen offline counted once back online");

    // Older than 30 days: out of the archive and of the Macs.
    let mut old = mine.iter().find(|r| r.id == offline_id).unwrap().clone();
    old.received = (chrono::Utc::now() - chrono::Duration::days(40)).to_rfc3339();
    tm.repo.write_req(&old.id, Some(&helpdesk::seal(&tm.key, "Mario", &old).unwrap()), Expect::Any).await.unwrap();
    helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![], classify).await.unwrap();
    let mine: Vec<HelpRequest> = mario.store.get_setting("helpdesk.requests").await.unwrap().unwrap();
    assert!(!mine.iter().any(|r| r.id == offline_id));
    assert!(!archive.join("req").join(format!("{offline_id}.json")).exists());
    // …into the history: in `reqold/` and on the Macs that read it, for a year.
    assert!(archive.join("reqold").join(format!("{offline_id}.json")).exists());
    let h = helpdesk::history(&anna, Some(&ta)).await.unwrap();
    assert!(h.iter().any(|r| r.id == offline_id && r.rev.is_some()), "Anna reads it from the team's history");
    let calls = helpdesk::history(&anna, Some(&ta)).await.unwrap();
    assert_eq!(calls.len(), h.len(), "read again: nothing new");
    let all = helpdesk::all_requests(&mario, true).await;
    assert!(all.iter().any(|r| r.id == offline_id) && all.iter().any(|r| r.id == id), "recent and old together");
    assert!(!helpdesk::all_requests(&mario, false).await.iter().any(|r| r.id == offline_id), "the recent ones only");
    // Older than a year: out of the history too.
    let mut ancient = old.clone();
    ancient.received = (chrono::Utc::now() - chrono::Duration::days(400)).to_rfc3339();
    std::fs::write(archive.join("reqold").join(format!("{offline_id}.json")), serde_json::to_vec(&helpdesk::seal(&tm.key, "Mario", &ancient).unwrap()).unwrap()).unwrap();
    let h = helpdesk::history(&anna, Some(&ta)).await.unwrap();
    assert!(!h.iter().any(|r| r.id == offline_id));
    assert!(!archive.join("reqold").join(format!("{offline_id}.json")).exists());

    // A reply in the Gmail conversation of a closed investigation taken «Da Gmail» (no request):
    // the request is born tied to it, and a thank-you is solved at once.
    use connector_lib::mcp::investigate::{self, InvestigationInput};
    let input = |thread: &str, status: &str| InvestigationInput {
        id: None,
        server_id: prod.clone(),
        title: "Cambio password".into(),
        text: "Come cambio la password di Loris?".into(),
        mask: true,
        sent_text: "Come cambio la password di Loris?".into(),
        guide: String::new(),
        status: Some(status.into()),
        outcome: None,
        reply: None,
        tone: None,
        images: None,
        gmail_thread: Some(thread.into()),
        request: None,
        app: None,
    };
    let inv = investigate::save(&mario, input("t-inv", "chiusa")).await.unwrap();
    let mut thanks = mail("g-m10", "grazie2@vega.example", "z1@vega.example", "francesca@vega.example");
    thanks.thread_id = "t-inv".into();
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![thanks], classify).await.unwrap();
    assert!(c.new.is_empty(), "no pill: {c:?}");
    let mine: Vec<HelpRequest> = mario.store.get_setting("helpdesk.requests").await.unwrap().unwrap();
    let r = mine.iter().find(|r| r.investigation.as_deref() == Some(inv.id.as_str())).expect("tied to the investigation");
    assert_eq!((r.status.as_str(), r.server_id.as_deref()), ("risolta", Some(prod.as_str())));
    let inv = investigate::get(&mario, &inv.id).await.unwrap();
    assert_eq!(inv.request.as_deref(), Some(r.id.as_str()));
    assert!(inv.events.iter().any(|e| e.text.starts_with("Risposta del cliente")), "{:?}", inv.events);

    // «Unisci a…» an investigation without a request: tied, solved if closed, taken if open.
    let (c, _) = helpdesk::ingest(&mario, Some(&tm), false, "Mario", "example.com", vec![mail("g-m11", "z2@vega.example", "z2@vega.example", "giorgio@vega.example")], classify).await.unwrap();
    assert!(c.new.len() == 1 && c.new[0].investigation.is_none(), "{c:?}");
    let loose = c.new[0].id.clone();
    let closed = investigate::save(&mario, input("t-altro", "chiusa")).await.unwrap();
    let r = helpdesk::attach(&mario, Some(&tm), &loose, &closed.id).await.unwrap();
    assert_eq!((r.status.as_str(), r.investigation.as_deref()), ("risolta", Some(closed.id.as_str())));
    assert_eq!(investigate::get(&mario, &closed.id).await.unwrap().request.as_deref(), Some(loose.as_str()));
    let open_inv = investigate::save(&mario, input("t-terzo", "aperta")).await.unwrap();
    let err = helpdesk::attach(&mario, Some(&tm), &loose, &open_inv.id).await.unwrap_err().to_string();
    assert!(err.contains("già un'altra indagine"), "{err}");

    // Without a team: only on this Mac.
    let solo = mac("solo").await;
    let (c, _) = helpdesk::ingest(&solo, None, false, "Solo", "example.com", vec![mail("g-s1", "b1@vega.example", "b1@vega.example", "luca@vega.example")], classify).await.unwrap();
    assert_eq!(c.new.len(), 1);
    let r = helpdesk::apply(&solo, None, &c.new[0].id, "dismiss", None).await.unwrap();
    assert!(r.status == "scartata" && r.dirty);
    assert!(!archive.join("req").join(format!("{}.json", r.id)).exists());
    let _ = std::fs::remove_dir_all(root);
}

/// A customer who writes again with another subject (the forgotten attachment, Outlook without
/// References): the same request, without asking Claude; «Unisci a…» when the subject says nothing.
#[tokio::test]
async fn helpdesk_sequels_and_merge() {
    use connector_lib::google::{self, MailMeta};
    use connector_lib::helpdesk::{self, Classifier, HelpRequest, Team, Triage};
    use connector_lib::manager::AppState;
    use connector_lib::model::ServerConfig;
    use connector_lib::store::Store;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    assert!(helpdesk::same_subject("PROBLEMA JOB ASSEMBLAGGIO -", "R: PROBLEMA JOB ASSEMBLAGGIO - Scusami non ti ho messo l’allegato."));
    assert!(helpdesk::same_subject("I: Errore stampa", "RE: errore stampa"));
    assert!(!helpdesk::same_subject("Errore", "Errore stampa etichette"), "one word joins nothing");
    assert!(!helpdesk::same_subject("Errore stampa", "Errore stampante"), "not at a word's end");
    assert!(!helpdesk::same_subject("", ""));
    // Outlook's Thread-Index: the first 22 bytes are the conversation, the rest the reply.
    use base64::Engine;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let head: Vec<u8> = (0u8..22).collect();
    let reply = [head.clone(), vec![9, 9, 9, 9, 9]].concat();
    assert_eq!(google::thread_key(&b64(&head)), google::thread_key(&b64(&reply)));
    assert!(google::thread_key(&b64(&head)).is_some());
    assert_eq!(google::thread_key("corto"), None);

    let root = std::env::temp_dir().join(format!("connector team helpdesk seguiti {}", uuid::Uuid::new_v4()));
    let archive = root.join("archivio");
    let repo = Repo::new(Transport::Local, archive.to_str().unwrap());
    let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
    repo.init(&meta).await.unwrap();
    let mac = |name: &str| {
        let (root, name) = (root.clone(), name.to_string());
        async move { AppState::new(Store::open(&root.join(format!("{name}.db"))).await.unwrap(), SshPool::new(None, HostKeyPolicy::AcceptNew)) }
    };
    let (mario, anna) = (mac("mario").await, mac("anna").await);
    let team = |me: &str| Team { repo: Repo::new(Transport::Local, archive.to_str().unwrap()), key: key.clone(), me: me.into() };
    let (tm, ta) = (team("Mario"), team("Anna"));
    let mail = |gmail: &str, msg: &str, root: &str, from: &str, subject: &str, thread: Option<&[u8]>| MailMeta {
        id: gmail.into(),
        message_id: msg.into(),
        root_id: root.into(),
        from: format!("Paolo <{from}>"),
        name: "Paolo".into(),
        address: from.into(),
        subject: google::clean_subject(subject),
        date: Some(chrono::Utc::now()),
        automatic: false,
        thread_key: thread.and_then(|t| google::thread_key(&b64(t))),
        ..Default::default()
    };
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    let classify_fn = move |m: MailMeta, _s: Vec<ServerConfig>, _solved: Option<String>| -> futures::future::BoxFuture<'static, anyhow::Result<(String, Triage)>> {
        counter.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(("Ci sono ordini VH nei job.".to_string(), Triage { assistenza: true, titolo: m.subject.clone(), ..Default::default() })) })
    };
    let classify: Classifier<'_> = &classify_fn;
    async fn list(s: &AppState) -> Vec<HelpRequest> {
        s.store.get_setting::<Vec<HelpRequest>>("helpdesk.requests").await.unwrap().unwrap_or_default()
    }
    async fn run(s: &AppState, t: &Team, metas: Vec<MailMeta>, c: Classifier<'_>) -> anyhow::Result<helpdesk::Changes> {
        Ok(helpdesk::ingest(s, Some(t), false, &t.me, "example.com", metas, c).await?.0)
    }

    // The first mail (from Outlook), then the attachment forgotten: another conversation, «R:» and more words.
    let c = run(&mario, &tm, vec![mail("g-1", "p1@cliente.it", "p1@cliente.it", "paolo@cliente.it", "PROBLEMA JOB ASSEMBLAGGIO -", Some(&head[..]))], classify).await.unwrap();
    assert_eq!(c.new.len(), 1);
    let id = c.new[0].id.clone();
    let c = run(&mario, &tm, vec![mail("g-2", "p2@cliente.it", "p2@cliente.it", "paolo@cliente.it", "R: PROBLEMA JOB ASSEMBLAGGIO - Scusami non ti ho messo l'allegato.", None)], classify).await.unwrap();
    assert!(c.new.is_empty(), "a sequel is not a new request: {c:?}");
    assert_eq!(asked.load(Ordering::SeqCst), 1, "Claude not asked for the sequel");
    let l = list(&mario).await;
    assert_eq!(l.len(), 1);
    assert!(l[0].messages == 2 && l[0].roots == vec!["p2@cliente.it".to_string()], "{:?}", l[0]);

    // Anna's copies: one request, counted once.
    run(&anna, &ta, vec![mail("a-2", "p2@cliente.it", "p2@cliente.it", "paolo@cliente.it", "R: PROBLEMA JOB ASSEMBLAGGIO - Scusami non ti ho messo l'allegato.", None), mail("a-1", "p1@cliente.it", "p1@cliente.it", "paolo@cliente.it", "PROBLEMA JOB ASSEMBLAGGIO -", Some(&head[..]))], classify).await.unwrap();
    let l = list(&anna).await;
    assert!(l.len() == 1 && l[0].id == id && l[0].messages == 2, "{l:?}");
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    // A reply to the second mail (its References), and an Outlook reply with another subject.
    run(&mario, &tm, vec![mail("g-3", "p3@cliente.it", "p2@cliente.it", "paolo@cliente.it", "R: R: PROBLEMA JOB ASSEMBLAGGIO - Scusami", None)], classify).await.unwrap();
    run(&mario, &tm, vec![mail("g-4", "p4@cliente.it", "p4@cliente.it", "paolo@cliente.it", "Allegato", Some(&reply[..]))], classify).await.unwrap();
    let l = list(&mario).await;
    assert!(l.len() == 1 && l[0].messages == 4, "{l:?}");

    // Same subject from someone else: another request.
    let c = run(&mario, &tm, vec![mail("g-5", "q1@altro.it", "q1@altro.it", "rita@altro.it", "PROBLEMA JOB ASSEMBLAGGIO -", None)], classify).await.unwrap();
    assert_eq!(c.new.len(), 1);
    // A subject that says nothing: «Unisci a…» by hand (Anna), then its reply goes to the first.
    let c = run(&mario, &tm, vec![mail("g-6", "p6@cliente.it", "p6@cliente.it", "paolo@cliente.it", "Ecco il file", None)], classify).await.unwrap();
    assert_eq!(c.new.len(), 1);
    let other = c.new[0].id.clone();
    let err = helpdesk::merge(&anna, Some(&ta), &other, &other).await.unwrap_err().to_string();
    assert!(err.contains("sé stessa"), "{err}");
    let into = helpdesk::merge(&anna, Some(&ta), &other, &id).await.unwrap();
    assert!(into.id == id && into.messages == 5 && into.followups.contains(&"p6@cliente.it".to_string()), "{into:?}");
    helpdesk::merge(&anna, Some(&ta), &other, &id).await.unwrap();
    run(&mario, &tm, vec![mail("g-7", "p7@cliente.it", "p6@cliente.it", "paolo@cliente.it", "R: Ecco il file", None)], classify).await.unwrap();
    let l = list(&mario).await;
    let gone = l.iter().find(|r| r.id == other).unwrap();
    assert!(gone.status == "unita" && gone.merged_into == id, "{gone:?}");
    assert_eq!(l.iter().find(|r| r.id == id).unwrap().messages, 6, "merging twice counts once; the reply of the joined one counted here");
    // Dismissed («non è assistenza»): a later mail with the same subject and sender is classified anew.
    let rita = l.iter().find(|r| r.from_domain == "altro.it").unwrap().id.clone();
    helpdesk::apply(&mario, Some(&tm), &rita, "dismiss", None).await.unwrap();
    let before = asked.load(Ordering::SeqCst);
    let c = run(&mario, &tm, vec![mail("g-8", "q2@altro.it", "q2@altro.it", "rita@altro.it", "PROBLEMA JOB ASSEMBLAGGIO -", None)], classify).await.unwrap();
    assert_eq!(c.new.len(), 1, "after a dismissed one: a new request");
    assert_eq!(asked.load(Ordering::SeqCst), before + 1);
    let _ = std::fs::remove_dir_all(root);
}
