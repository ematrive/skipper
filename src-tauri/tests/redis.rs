//! Redis browser against dev/ (through sshd). Enabled only with CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use connector_lib::drivers::kv::{RBytes, RValue, Reply};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

async fn open() -> OpenConnection {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let kh = std::env::temp_dir().join(format!("connector-kh-{}", uuid::Uuid::new_v4()));
    let pool = SshPool::new(Some(kh), HostKeyPolicy::AcceptNew);
    let cfg = ConnectionConfig {
        id: String::new(),
        server_id: String::new(),
        server_name: String::new(),
        name: "redis".into(),
        kind: DbKind::Redis,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: "redis".into(),
        port: 0,
        username: String::new(),
        database: None,
        sqlite_path: None,
        redis_db: Some(0),
        tls_insecure: None,
        ssh: Some(SshConfig {
            host: "127.0.0.1".into(),
            port: 2222,
            user: "dev".into(),
            auth: SshAuth::Key { path: key.to_string_lossy().into_owned() },
        }),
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
    };
    drivers::open(pool, cfg, ResolvedSecrets { db_password: Some("redispw".into()), ssh_secret: None })
        .await
        .unwrap()
}

fn b(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

#[tokio::test]
async fn browse_edit_console_monitor() {
    if !enabled() {
        return;
    }
    let c = open().await;
    let r = c.redis().unwrap();
    let ns = format!("it:{}", uuid::Uuid::new_v4().simple());
    let p = |s: &str| format!("{ns}:{s}");

    // DBs are isolated even when used concurrently (no SELECT on a shared pipe).
    let (args3, args5) = ([b("SET"), b(&p("db")), b("three")], [b("SET"), b(&p("db")), b("five")]);
    let (a, bb) = tokio::join!(r.exec(3, &args3), r.exec(5, &args5));
    assert_eq!(a.unwrap(), Reply::Status("OK".into()));
    assert_eq!(bb.unwrap(), Reply::Status("OK".into()));
    let g3: String = r.query(3, redis::cmd("GET").arg(p("db"))).await.unwrap();
    let g5: String = r.query(5, redis::cmd("GET").arg(p("db"))).await.unwrap();
    assert_eq!((g3.as_str(), g5.as_str()), ("three", "five"));
    let dbs = r.databases().await.unwrap();
    assert_eq!(dbs.count, 16);
    assert!(dbs.keyspace.iter().any(|(d, n)| *d == 3 && *n >= 1), "{:?}", dbs.keyspace);

    // Binary key round-trip through RBytes.
    let mut raw = b(&p("bin:"));
    raw.extend([0xff, 0x00, 0xfe]);
    r.exec(0, &[b("SET"), raw.clone(), vec![0x80, b'x']]).await.unwrap();
    let page = r.scan(0, "0", &p("bin:*"), None, 10).await.unwrap();
    assert_eq!(page.keys.len(), 1);
    let k = &page.keys[0].key;
    assert!(k.hex.is_some());
    assert_eq!(k.bytes().unwrap(), raw);
    let d = r.get(0, k, "0", 100).await.unwrap();
    match d.value {
        RValue::String { value } => assert_eq!(value.bytes().unwrap(), vec![0x80, b'x']),
        other => panic!("{other:?}"),
    }
    let del = r.exec(0, &[b("DEL"), k.bytes().unwrap()]).await.unwrap();
    assert_eq!(del, Reply::Int(1));

    // Sparse match among many keys: SCAN keeps iterating server side.
    let mut pipe = redis::pipe();
    for i in 0..3000 {
        pipe.cmd("SET").arg(p(&format!("noise:{i}"))).arg(i).ignore();
    }
    pipe.cmd("SET").arg(p("needle")).arg("x").ignore();
    pipe.cmd("EXPIRE").arg(p("needle")).arg(600).ignore();
    let mut conn = r.conn(0).await.unwrap();
    let () = pipe.query_async(&mut conn).await.unwrap();
    let page = r.scan(0, "0", &p("needle"), None, 10).await.unwrap();
    assert_eq!(page.keys.len(), 1, "cursor {}", page.cursor);
    assert_eq!(page.keys[0].kind, "string");
    assert!(page.keys[0].ttl_ms > 590_000);
    // TYPE filter and paging.
    let page = r.scan(0, "0", &p("noise:*"), Some("string"), 100).await.unwrap();
    assert!(page.keys.len() >= 100);

    // Collections with bounded reads.
    for i in 0..30 {
        r.exec(0, &[b("HSET"), b(&p("h")), b(&format!("f{i}")), b(&format!("v{i}"))]).await.unwrap();
        r.exec(0, &[b("RPUSH"), b(&p("l")), b(&format!("i{i}"))]).await.unwrap();
        r.exec(0, &[b("ZADD"), b(&p("z")), b(&i.to_string()), b(&format!("m{i}"))]).await.unwrap();
        r.exec(0, &[b("SADD"), b(&p("s")), b(&format!("s{i}"))]).await.unwrap();
    }
    r.exec(0, &[b("XADD"), b(&p("x")), b("*"), b("event"), b("login")]).await.unwrap();
    let d = r.get(0, &RBytes::text(p("h")), "0", 1000).await.unwrap();
    assert_eq!((d.kind.as_str(), d.length, d.truncated), ("hash", 30, false));
    let RValue::Hash { entries, .. } = d.value else { panic!() };
    assert!(entries.iter().any(|(f, v)| f.text == "f7" && v.text == "v7"));
    let d = r.get(0, &RBytes::text(p("l")), "10", 5).await.unwrap();
    let RValue::List { items, offset } = d.value else { panic!() };
    assert_eq!((offset, items[0].text.as_str(), items.len()), (10, "i10", 5));
    assert!(d.truncated);
    let d = r.get(0, &RBytes::text(p("z")), "0", 3).await.unwrap();
    let RValue::Zset { members, .. } = d.value else { panic!() };
    assert_eq!(members[2].0.text, "m2");
    assert_eq!(members[2].1, 2.0);
    let d = r.get(0, &RBytes::text(p("s")), "0", 1000).await.unwrap();
    assert_eq!(d.length, 30);
    let d = r.get(0, &RBytes::text(p("x")), "0", 10).await.unwrap();
    let RValue::Stream { entries } = d.value else { panic!() };
    assert_eq!(entries[0].fields[0].1.text, "login");
    let d = r.get(0, &RBytes::text(p("missing")), "0", 10).await.unwrap();
    assert_eq!(d.kind, "none");

    // Console: quoting, server errors as replies, SELECT intercepted, blocklist.
    let o = r.console(0, &format!(r#"SET {} "a b""#, p("c"))).await.unwrap();
    assert_eq!(o.reply, Reply::Status("OK".into()));
    let o = r.console(0, &format!("GET {}", p("c"))).await.unwrap();
    assert_eq!(o.reply, Reply::Str(RBytes::text("a b")));
    let o = r.console(0, &format!("HGET {} x", p("c"))).await.unwrap();
    assert!(matches!(o.reply, Reply::Err(ref e) if e.contains("WRONGTYPE")), "{:?}", o.reply);
    let o = r.console(0, "SELECT 7").await.unwrap();
    assert_eq!(o.select, Some(7));
    assert!(r.console(0, "SUBSCRIBE ch").await.is_err());
    assert!(r.console(0, "BLPOP q 0").await.is_err());
    // The shared connection still works after the rejected commands.
    let o = r.console(0, "PING").await.unwrap();
    assert_eq!(o.reply, Reply::Status("PONG".into()));

    // MONITOR sees a command issued on another connection, then stops.
    let lines: Arc<Mutex<Vec<String>>> = Default::default();
    let sink = lines.clone();
    r.start_monitor("m1".into(), move |batch| {
        sink.lock().unwrap().extend(batch);
        true
    })
    .await
    .unwrap();
    r.exec(0, &[b("GET"), b(&p("monitored"))]).await.unwrap();
    let mut seen = false;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if lines.lock().unwrap().iter().any(|l| l.contains("monitored")) {
            seen = true;
            break;
        }
    }
    assert!(seen, "{:?}", lines.lock().unwrap());
    assert!(r.stop_monitor("m1"));
    assert!(!r.stop_monitor("m1"));

    // Cleanup.
    let mut cleanup = vec![b("DEL")];
    let mut cur = "0".to_string();
    loop {
        let page = r.scan(0, &cur, &format!("{ns}:*"), None, 1000).await.unwrap();
        cleanup.extend(page.keys.into_iter().map(|k| k.key.bytes().unwrap()));
        cur = page.cursor;
        if cur == "0" {
            break;
        }
    }
    r.exec(0, &cleanup).await.unwrap();
    r.exec(3, &[b("DEL"), b(&p("db"))]).await.unwrap();
    r.exec(5, &[b("DEL"), b(&p("db"))]).await.unwrap();
    c.close().await;
}
