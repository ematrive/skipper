//! MQTT against dev/ mosquitto through sshd (mqtt:1883, sinlog / mqttpw).
//! `docker compose --profile extra up -d sshd mqtt`, then CONNECTOR_IT=1.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use connector_lib::drivers::mqtt::{MqttEvent, MqttMsg};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(version: u8) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("mqtt{version}"),
        server_id: String::new(),
        server_name: String::new(),
        name: "broker".into(),
        kind: DbKind::Mqtt,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: "mqtt".into(),
        port: 0,
        username: "sinlog".into(),
        database: None,
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
        notes: String::new(),
        app_path: None,
        start_path: None,
        s3: None,
        mqtt: Some(MqttOptions { version, ..Default::default() }),
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

async fn open(pool: Arc<SshPool>, version: u8, password: &str) -> anyhow::Result<OpenConnection> {
    drivers::open(pool, cfg(version), ResolvedSecrets { db_password: Some(password.into()), ssh_secret: None }).await
}

async fn next_msg(rx: &mut tokio::sync::broadcast::Receiver<MqttEvent>) -> MqttMsg {
    loop {
        match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.expect("nessun messaggio entro 5 s").unwrap() {
            MqttEvent::Msg(m) => return m,
            _ => continue,
        }
    }
}

#[tokio::test]
async fn subscribe_publish_retained_both_versions() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    for version in [3u8, 5] {
        let a = open(pool.clone(), version, "mqttpw").await.unwrap();
        assert!(a.server_version.starts_with("MQTT"));
        let m = a.mqtt().unwrap();
        let base = format!("connector-it/{}", uuid::Uuid::new_v4().simple());
        // Retained message published before subscribing arrives at the subscription.
        m.publish(&format!("{base}/stato"), b"{\"ok\":true}".to_vec(), 1, true, None).await.unwrap();
        let mut rx = m.events();
        m.subscribe(&[(format!("{base}/#"), 1)]).await.unwrap();
        let r = next_msg(&mut rx).await;
        assert_eq!(r.topic, format!("{base}/stato"));
        assert!(r.retain);
        assert_eq!(r.payload.text, "{\"ok\":true}");

        let props = (version == 5).then(|| connector_lib::drivers::mqtt::MqttProps { content_type: Some("application/json".into()), user_properties: vec![("k".into(), "v".into())], ..Default::default() });
        m.publish(&format!("{base}/a/b"), vec![0xff, 0x00], 0, false, props).await.unwrap();
        let r = next_msg(&mut rx).await;
        assert_eq!(r.topic, format!("{base}/a/b"));
        assert!(!r.retain);
        assert_eq!(r.payload.hex.as_deref(), Some("ff00"));
        if version == 5 {
            let p = r.props.expect("proprietà MQTT 5");
            assert_eq!(p.content_type.as_deref(), Some("application/json"));
            assert_eq!(p.user_properties, vec![("k".to_string(), "v".to_string())]);
        }
        assert_eq!(m.status().subscriptions, vec![(format!("{base}/#"), 1)]);

        // Unsubscribed: nothing arrives any more. Clear the retained message.
        m.unsubscribe(&[format!("{base}/#")]).await.unwrap();
        m.publish(&format!("{base}/stato"), vec![], 1, true, None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        while let Ok(e) = rx.try_recv() {
            assert!(!matches!(e, MqttEvent::Msg(_)), "messaggio dopo l'annullamento");
        }
        assert!(m.publish("a/+", vec![], 0, false, None).await.is_err());
        a.close().await;
    }
}

#[tokio::test]
async fn wrong_password_fails_at_open() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    for version in [3u8, 5] {
        let e = open(pool.clone(), version, "sbagliata").await.err().expect("deve fallire");
        let msg = format!("{e:#}");
        assert!(msg.contains("credenziali") || msg.contains("rifiutat"), "{msg}");
    }
}
