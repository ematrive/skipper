//! InfluxDB 2.x against dev/ influx through sshd (influx:8086, org dev, bucket sinlog,
//! token connector-dev-token). `docker compose --profile extra up -d --wait sshd influx`, then CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;

use connector_lib::drivers::influx::SchemaRequest;
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(org: &str) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: "influx".into(),
        server_id: String::new(),
        server_name: String::new(),
        name: "influx".into(),
        kind: DbKind::Influx,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: "influx".into(),
        port: 0,
        username: String::new(),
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
        influx: Some(InfluxOptions { org: org.into(), ..Default::default() }),
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

fn pool() -> Arc<SshPool> {
    SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew)
}

async fn open(pool: Arc<SshPool>, org: &str, token: &str) -> anyhow::Result<OpenConnection> {
    drivers::open(pool, cfg(org), ResolvedSecrets { db_password: Some(token.into()), ssh_secret: None }).await
}

fn req(what: &str, measurement: Option<&str>, tag: Option<&str>, filters: Vec<(String, Vec<String>)>) -> SchemaRequest {
    SchemaRequest { what: what.into(), bucket: "sinlog".into(), measurement: measurement.map(Into::into), tag: tag.map(Into::into), start: Some("-7d".into()), filters }
}

#[tokio::test]
async fn connect_schema_and_query() {
    if !enabled() {
        return;
    }
    let pool = pool();
    // Empty org: the only one the token sees.
    let conn = open(pool.clone(), "", "connector-dev-token").await.unwrap();
    assert!(conn.server_version.starts_with("InfluxDB 2."), "{}", conn.server_version);
    let h = conn.influx().unwrap();
    assert_eq!(h.org, "dev");
    h.ping().await.unwrap();

    let buckets = h.buckets().await.unwrap();
    let names: Vec<&str> = buckets.iter().map(|b| b.name.as_str()).collect();
    assert!(names.contains(&"sinlog") && names.contains(&"archivio"), "{names:?}");
    assert!(buckets.iter().any(|b| b.system), "{names:?}");
    assert!(!buckets[0].system, "user buckets first: {names:?}");

    let c = CancellationToken::new();
    let m = h.schema(&req("measurements", None, None, vec![]), &c).await.unwrap();
    assert_eq!(m, ["oeeDataPoint", "piecesDeclaration"]);
    let f = h.schema(&req("fields", Some("oeeDataPoint"), None, vec![]), &c).await.unwrap();
    assert_eq!(f, ["oee", "oee_availability", "pezzi_tot"]);
    let t = h.schema(&req("tags", Some("oeeDataPoint"), None, vec![]), &c).await.unwrap();
    assert_eq!(t, ["macchina", "sezione", "tipologia"]);
    let all = h.schema(&req("tagValues", Some("oeeDataPoint"), Some("macchina"), vec![]), &c).await.unwrap();
    assert_eq!(all, ["M1", "M2", "M3"]);
    let presse = h.schema(&req("tagValues", Some("oeeDataPoint"), Some("macchina"), vec![("sezione".into(), vec!["presse".into()])]), &c).await.unwrap();
    assert_eq!(presse, ["M1", "M2"]);

    // Several series, aggregated.
    let flux = r#"from(bucket: "sinlog")
  |> range(start: -1d)
  |> filter(fn: (r) => r._measurement == "oeeDataPoint" and r._field == "oee")
  |> aggregateWindow(every: 1h, fn: mean, createEmpty: false)"#;
    let r = h.query(flux, 50_000, &c).await.unwrap();
    assert_eq!(r.series.len(), 3, "{:?}", r.series.iter().map(|s| &s.key).collect::<Vec<_>>());
    assert!(r.series.iter().all(|s| s.numeric && s.value_col.is_some() && s.end > s.start));
    assert!(r.series[0].key.iter().any(|(k, v)| k == "macchina" && v == "M1"));
    assert!(!r.truncated);

    // Strings with quotes and commas, mixed value types in one response.
    let flux = r#"from(bucket: "sinlog") |> range(start: -7d) |> filter(fn: (r) => r._measurement == "piecesDeclaration") |> limit(n: 3)"#;
    let r = h.query(flux, 50_000, &c).await.unwrap();
    let vi = r.columns.iter().position(|c| c.name == "_value").unwrap();
    let note = r.series.iter().find(|s| !s.numeric).expect("serie stringa");
    assert_eq!(r.rows[note.start][vi].as_deref(), Some("turno \"A\", ok"));
    assert!(r.series.iter().any(|s| s.numeric));
    let ai = r.columns.iter().position(|c| c.name == "articolo").unwrap();
    assert_eq!(r.rows[0][ai].as_deref(), Some("ABC 1"));

    // Row limit: the response is cut while streaming.
    let r = h.query(r#"from(bucket: "sinlog") |> range(start: -7d)"#, 100, &c).await.unwrap();
    assert_eq!(r.rows.len(), 100);
    assert!(r.truncated);

    // Errors: compile error (HTTP 400) and runtime error after the response started.
    let e = h.query("from(bucket: \"sinlog\") |> nonsense()", 10, &c).await.unwrap_err().to_string();
    assert!(e.contains("nonsense") || e.contains("undefined"), "{e}");
    let e = h.query(r#"from(bucket: "sinlog") |> range(start: -1h) |> map(fn: (r) => ({r with x: die(msg: "boom")}))"#, 10, &c).await.unwrap_err().to_string();
    assert!(e.contains("boom"), "{e}");

    // Read only.
    let e = h.query(r#"from(bucket: "sinlog") |> range(start: -1h) |> to(bucket: "archivio")"#, 10, &c).await.unwrap_err().to_string();
    assert!(e.contains("sola lettura"), "{e}");
    let e = h.query("w = to\nfrom(bucket: \"sinlog\") |> range(start: -1h) |> w(bucket: \"archivio\")", 10, &c).await.unwrap_err().to_string();
    assert!(e.contains("sola lettura"), "{e}");
    let e = h.query("import \"http\"\nhttp.post(url: \"http://example.com\")", 10, &c).await.unwrap_err().to_string();
    assert!(e.contains("sola lettura"), "{e}");

    // Cancel.
    let c2 = CancellationToken::new();
    c2.cancel();
    assert!(h.query(r#"from(bucket: "sinlog") |> range(start: -7d)"#, 10, &c2).await.is_err());
}

#[tokio::test]
async fn bad_token_and_org() {
    if !enabled() {
        return;
    }
    let pool = pool();
    let e = format!("{:#}", open(pool.clone(), "dev", "sbagliato").await.err().unwrap());
    assert!(e.contains("token non valido"), "{e}");
    let e = format!("{:#}", open(pool.clone(), "nessuna", "connector-dev-token").await.err().unwrap());
    assert!(e.contains("nessuna"), "{e}");
    let e = format!("{:#}", open(pool, "dev", "").await.err().unwrap());
    assert!(e.contains("token"), "{e}");
}
