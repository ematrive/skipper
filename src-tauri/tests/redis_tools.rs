//! Redis tools against dev/ (through sshd), on dedicated DBs 6–9. CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use connector_lib::drivers::kv::{RBytes, RedisHandle};
use connector_lib::drivers::kv_tools::{self as kt, AnalysisEvent, BulkAction, KValue, QueuePart, WriteMode};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::jobs::Progress;
use connector_lib::model::*;
use connector_lib::sinlog::multi;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

async fn open(pool: Arc<SshPool>) -> OpenConnection {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    let cfg = ConnectionConfig {
        id: "r".into(),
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
        redis_db: Some(6),
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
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
    drivers::open(pool, cfg, ResolvedSecrets { db_password: Some("redispw".into()), ssh_secret: None }).await.unwrap()
}

fn progress() -> Progress {
    Progress::new(Arc::new(|_| {}))
}

async fn cmd(r: &RedisHandle, db: i64, args: &[&str]) -> redis::Value {
    let mut c = redis::cmd(args[0]);
    for a in &args[1..] {
        c.arg(*a);
    }
    r.query(db, &c).await.unwrap()
}

async fn int(r: &RedisHandle, db: i64, args: &[&str]) -> i64 {
    let mut c = redis::cmd(args[0]);
    for a in &args[1..] {
        c.arg(*a);
    }
    r.query(db, &c).await.unwrap()
}

#[tokio::test]
async fn redis_tools() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let c = open(pool.clone()).await;
    let r = c.redis().unwrap();
    for db in 6..=9 {
        cmd(r, db, &["FLUSHDB"]).await;
    }

    // Data: 1200 cache keys, mixed types, a binary key.
    let mut pipe = redis::pipe();
    for i in 0..1200 {
        pipe.cmd("SET").arg(format!("laravel_cache:user:{i}")).arg("x".repeat(i % 50)).ignore();
    }
    pipe.cmd("HSET").arg("sess:abc").arg("user").arg("1").arg("cart").arg("[]").ignore();
    pipe.cmd("RPUSH").arg("list:a").arg("1").arg("2").arg("3").ignore();
    pipe.cmd("SADD").arg("set:a").arg("x").arg("y").ignore();
    pipe.cmd("ZADD").arg("z:a").arg(1.5).arg("m1").arg(2).arg("m2").ignore();
    pipe.cmd("XADD").arg("s:a").arg("1-1").arg("event").arg("login").ignore();
    pipe.cmd("SET").arg(b"bin:\xff\x00".as_slice()).arg(b"\x80\x81".as_slice()).ignore();
    pipe.cmd("PEXPIRE").arg("sess:abc").arg(600_000).ignore();
    let mut conn = r.conn(6).await.unwrap();
    let () = pipe.query_async(&mut conn).await.unwrap();

    // Bulk: preview, guard on "*", expire / persist / delete.
    let pv = kt::bulk_preview(r, 6, "laravel_cache:*", None, false, &CancellationToken::new()).await.unwrap();
    assert_eq!((pv.count, pv.complete, pv.sample.len()), (1200, true, 50));
    assert!(kt::bulk_preview(r, 6, "*", None, false, &CancellationToken::new()).await.is_err());
    let mut p = progress();
    kt::bulk_apply(r, 6, "laravel_cache:user:1*", None, false, &BulkAction::Expire { seconds: 300 }, CancellationToken::new(), &mut p).await.unwrap();
    assert!(int(r, 6, &["TTL", "laravel_cache:user:15"]).await > 290);
    assert_eq!(int(r, 6, &["TTL", "laravel_cache:user:2"]).await, -1);
    let mut p = progress();
    kt::bulk_apply(r, 6, "laravel_cache:user:1*", None, false, &BulkAction::Persist, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(int(r, 6, &["TTL", "laravel_cache:user:15"]).await, -1);

    // Memory analysis.
    let ev: Arc<Mutex<Vec<AnalysisEvent>>> = Default::default();
    let e2 = ev.clone();
    let rep = kt::analyze(r, 6, "*", 100_000, CancellationToken::new(), move |e| e2.lock().unwrap().push(e)).await.unwrap();
    assert_eq!(rep.scanned, 1206);
    assert!(rep.memory_usage && rep.bytes > 0);
    assert_eq!(rep.prefixes[0].prefix, "laravel_cache:user:*");
    assert_eq!(rep.prefixes[0].keys, 1200);
    assert_eq!(rep.no_ttl, 1205, "only sess:abc expires");
    assert!(rep.biggest[0].bytes >= rep.biggest[1].bytes);
    assert!(ev.lock().unwrap().iter().any(|e| matches!(e, AnalysisEvent::Progress { .. })));
    let limited = kt::analyze(r, 6, "*", 100, CancellationToken::new(), |_| {}).await.unwrap();
    assert!(limited.sampled && limited.scanned < 1206);

    // Export → import into DB 7 → same data and TTL.
    let path = std::env::temp_dir().join(format!("connector-redis-{}.jsonl", uuid::Uuid::new_v4())).to_string_lossy().into_owned();
    let mut p = progress();
    kt::export(r, 6, "*", None, &path, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(p.rows, 1206);
    let mut p = progress();
    let (w, s) = kt::import(r, 7, &path, WriteMode::Skip, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!((w, s), (1206, 0));
    for k in ["sess:abc", "list:a", "set:a", "z:a", "s:a", "laravel_cache:user:42"] {
        let a = kt::read_key(r, 6, k.as_bytes()).await.unwrap().unwrap();
        let b = kt::read_key(r, 7, k.as_bytes()).await.unwrap().unwrap();
        let sort = |v: KValue| match v {
            KValue::Set(mut m) => {
                m.sort_by(|x, y| x.text.cmp(&y.text));
                KValue::Set(m)
            }
            KValue::Hash(mut m) => {
                m.sort_by(|x, y| x.0.text.cmp(&y.0.text));
                KValue::Hash(m)
            }
            v => v,
        };
        assert_eq!(sort(a.data), sort(b.data), "{k}");
    }
    assert!(int(r, 7, &["PTTL", "sess:abc"]).await > 500_000);
    let bin = kt::read_key(r, 7, b"bin:\xff\x00").await.unwrap().unwrap();
    assert_eq!(bin.data, KValue::String(RBytes::from_bytes(vec![0x80, 0x81])));
    // Re-import: skip keeps, overwrite replaces.
    cmd(r, 7, &["SET", "list:a", "changed"]).await;
    let mut p = progress();
    assert_eq!(kt::import(r, 7, &path, WriteMode::Skip, CancellationToken::new(), &mut p).await.unwrap(), (0, 1206));
    let mut p = progress();
    kt::import(r, 7, &path, WriteMode::Overwrite, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(int(r, 7, &["LLEN", "list:a"]).await, 3);

    // Copy DB 6 → 8 for a pattern.
    let mut p = progress();
    let (w, _) = kt::copy(r, 6, "laravel_cache:user:11*", None, r, 8, WriteMode::Skip, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(w, 111, "11, 110-119, 1100-1199");
    assert_eq!(int(r, 8, &["DBSIZE"]).await, 111);

    // Bulk delete with cancellation, then for real.
    let cancel = CancellationToken::new();
    cancel.cancel();
    let mut p = progress();
    assert!(kt::bulk_apply(r, 6, "laravel_cache:*", None, false, &BulkAction::Delete, cancel, &mut p).await.is_err());
    let mut p = progress();
    let n = kt::bulk_apply(r, 6, "laravel_cache:*", None, false, &BulkAction::Delete, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(n, 1200);
    assert_eq!(int(r, 6, &["DBSIZE"]).await, 6);

    // Laravel queues on Redis.
    let job = |id: &str| format!(r#"{{"uuid":"{id}","displayName":"App\\Jobs\\Sync","attempts":0,"data":{{"command":"O:4:\"Sync\":0:{{}}"}}}}"#);
    cmd(r, 9, &["RPUSH", "laravel_database_queues:default", &job("a"), &job("b")]).await;
    cmd(r, 9, &["ZADD", "laravel_database_queues:default:reserved", "1730838000", &job("c")]).await;
    cmd(r, 9, &["ZADD", "laravel_database_queues:mqtt:delayed", "1730839000", &job("d")]).await;
    let qs = kt::laravel_queues(r, 9).await.unwrap();
    assert_eq!(qs.len(), 2, "{qs:?}");
    let d = qs.iter().find(|q| q.name == "default").unwrap();
    assert_eq!((d.prefix.as_str(), d.pending, d.reserved, d.delayed), ("laravel_database_", 2, 1, 0));
    let page = kt::queue_jobs(r, 9, "laravel_database_", "default", QueuePart::Pending, 0, 10).await.unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.jobs[0].job, "App\\Jobs\\Sync");
    assert_eq!(page.jobs[0].command.as_deref(), Some("O:4:\"Sync\":0:{}"));
    let dl = kt::queue_jobs(r, 9, "laravel_database_", "mqtt", QueuePart::Delayed, 0, 10).await.unwrap();
    assert_eq!(dl.jobs[0].score, Some(1730839000.0));
    assert_eq!(kt::queue_job_delete(r, 9, "laravel_database_", "default", QueuePart::Pending, &page.jobs[0].payload).await.unwrap(), 1);
    assert_eq!(int(r, 9, &["LLEN", "laravel_database_queues:default"]).await, 1);

    // Dashboard health for Redis (default DB is 6; queues live in 9 → none found there).
    let dc = multi::dashboard_check(&pool, &c, 1, true).await;
    assert!(dc.ok, "{:?}", dc.error);
    let h = dc.redis.unwrap();
    assert!(h.used_memory > 0 && h.connected_clients >= 1);

    // Pub/Sub: receive a published message, list the channel, stop.
    let got: Arc<Mutex<Vec<kt::PubMsg>>> = Default::default();
    let g2 = got.clone();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let c_arc = Arc::new(c);
    let ca = c_arc.clone();
    let task = tokio::spawn(async move {
        kt::pubsub(ca.redis().unwrap(), &["it:chan".into()], &["it:p*".into()], c2, move |b| {
            g2.lock().unwrap().extend(b);
            true
        })
        .await
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    let chans = kt::pubsub_channels(c_arc.redis().unwrap(), "it:*").await.unwrap();
    assert!(chans.iter().any(|(n, s)| n == "it:chan" && *s >= 1), "{chans:?}");
    cmd(c_arc.redis().unwrap(), 6, &["PUBLISH", "it:chan", "ciao"]).await;
    cmd(c_arc.redis().unwrap(), 6, &["PUBLISH", "it:pattern", "{\"a\":1}"]).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap();
    let got = got.lock().unwrap().clone();
    assert!(got.iter().any(|m| m.channel == "it:chan" && m.payload.text == "ciao" && m.pattern.is_none()), "{got:?}");
    assert!(got.iter().any(|m| m.channel == "it:pattern" && m.pattern.as_deref() == Some("it:p*")), "{got:?}");

    // Search inside a key: hash (field and value), list > 1 chunk, zset, set, stream.
    {
        let r = c_arc.redis().unwrap();
        let mut pipe = redis::pipe();
        for i in 0..2500 {
            pipe.cmd("HSET").arg("srch:h").arg(format!("f{i}")).arg(format!("{{\"id\":{i},\"name\":\"user{i}\"}}")).ignore();
            pipe.cmd("RPUSH").arg("srch:l").arg(if i == 2100 { "Needle here".to_string() } else { format!("item {i}") }).ignore();
        }
        pipe.cmd("HSET").arg("srch:h").arg("NeedleField").arg("x").ignore();
        pipe.cmd("ZADD").arg("srch:z").arg(3).arg("has needle").arg(1).arg("other").ignore();
        pipe.cmd("SADD").arg("srch:s").arg("a").arg("needle-b").ignore();
        for i in 0..1500 {
            pipe.cmd("XADD").arg("srch:x").arg(format!("1-{}", i + 1)).arg("msg").arg(if i == 1400 { "the NEEDLE" } else { "nothing" }).ignore();
        }
        let mut conn = r.conn(9).await.unwrap();
        let () = pipe.query_async(&mut conn).await.unwrap();
        let k = |s: &str| RBytes::text(s);
        let h = kt::search_in_key(r, 9, &k("srch:h"), "\"name\":\"user1234\"", false, 500).await.unwrap();
        assert_eq!((h.matches.len(), h.scanned, h.complete), (1, 2501, true));
        assert_eq!(h.matches[0].el.text, "f1234");
        let h = kt::search_in_key(r, 9, &k("srch:h"), "needlefield", false, 500).await.unwrap();
        assert_eq!(h.matches[0].el.text, "NeedleField");
        assert!(kt::search_in_key(r, 9, &k("srch:h"), "needlefield", true, 500).await.unwrap().matches.is_empty());
        let lim = kt::search_in_key(r, 9, &k("srch:h"), "user", false, 10).await.unwrap();
        assert_eq!((lim.matches.len(), lim.complete), (10, false));
        let l = kt::search_in_key(r, 9, &k("srch:l"), "needle", false, 500).await.unwrap();
        assert_eq!((l.matches.len(), l.matches[0].extra.as_deref(), l.scanned), (1, Some("2100"), 2500));
        let z = kt::search_in_key(r, 9, &k("srch:z"), "needle", false, 500).await.unwrap();
        assert_eq!((z.matches[0].el.text.as_str(), z.matches[0].extra.as_deref()), ("has needle", Some("3")));
        let s = kt::search_in_key(r, 9, &k("srch:s"), "needle", false, 500).await.unwrap();
        assert_eq!(s.matches.len(), 1);
        let x = kt::search_in_key(r, 9, &k("srch:x"), "needle", false, 500).await.unwrap();
        assert_eq!((x.matches.len(), x.matches[0].el.text.as_str(), x.scanned), (1, "1-1401", 1500));
        assert_eq!(x.matches[0].value.text, "{\"msg\":\"the NEEDLE\"}");
        assert!(kt::search_in_key(r, 9, &k("srch:missing"), "a", false, 500).await.is_err());
    }

    for db in 6..=9 {
        cmd(c_arc.redis().unwrap(), db, &["FLUSHDB"]).await;
    }
    let _ = std::fs::remove_file(&path);
}
