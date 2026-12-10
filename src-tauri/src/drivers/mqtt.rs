//! MQTT broker connection (3.1.1 or 5), optionally through the server's SSH tunnel.
//!
//! One client per open resource. Its event loop runs in a task: it reconnects by itself
//! (re-subscribing what was subscribed) and fans received messages out to the streams of
//! the UI through a broadcast channel.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, oneshot};

use super::kv::RBytes;
use crate::model::{MqttOptions, MqttWill};

/// Largest packet accepted or sent (the defaults of the library are 10 KB).
const MAX_PACKET: usize = 16 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MqttMsg {
    pub topic: String,
    pub payload: RBytes,
    pub qos: u8,
    pub retain: bool,
    pub at_ms: i64,
    /// MQTT 5 properties, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub props: Option<MqttProps>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MqttProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_expiry: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_properties: Vec<(String, String)>,
}

impl MqttProps {
    fn is_empty(&self) -> bool {
        self.content_type.is_none() && self.response_topic.is_none() && self.correlation_data.is_none() && self.message_expiry.is_none() && self.user_properties.is_empty()
    }
}

/// What the UI stream receives, in batches.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MqttEvent {
    Msg(MqttMsg),
    /// Connection state changes (after the first connection).
    State { connected: bool, error: Option<String> },
    /// Something to show in the message list (rejected subscription, lost messages…).
    Notice { text: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MqttStatus {
    pub connected: bool,
    pub error: Option<String>,
    pub subscriptions: Vec<(String, u8)>,
}

enum Client {
    V4(rumqttc::AsyncClient),
    V5(rumqttc::v5::AsyncClient),
}

pub struct MqttHandle {
    client: Client,
    events: broadcast::Sender<MqttEvent>,
    state: Arc<Mutex<(bool, Option<String>)>>,
    subs: Arc<Mutex<BTreeMap<String, u8>>>,
    task: tokio::task::AbortHandle,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn qos4(q: u8) -> rumqttc::QoS {
    match q {
        0 => rumqttc::QoS::AtMostOnce,
        1 => rumqttc::QoS::AtLeastOnce,
        _ => rumqttc::QoS::ExactlyOnce,
    }
}

fn qos5(q: u8) -> rumqttc::v5::mqttbytes::QoS {
    use rumqttc::v5::mqttbytes::QoS;
    match q {
        0 => QoS::AtMostOnce,
        1 => QoS::AtLeastOnce,
        _ => QoS::ExactlyOnce,
    }
}

/// A random client id when none is configured (two windows must not kick each other out).
pub fn default_client_id() -> String {
    format!("skipper-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}

/// Checks a topic filter (subscribe) or a topic name (publish, `filter = false`).
pub fn check_topic(t: &str, filter: bool) -> Result<()> {
    if t.is_empty() {
        bail!("topic vuoto");
    }
    if t.len() > 65535 {
        bail!("topic troppo lungo");
    }
    if !filter {
        if t.contains(['+', '#']) {
            bail!("«{t}»: + e # si usano solo per sottoscriversi, non per pubblicare");
        }
        return Ok(());
    }
    let levels: Vec<&str> = t.split('/').collect();
    for (i, l) in levels.iter().enumerate() {
        if l.contains('#') && (*l != "#" || i != levels.len() - 1) {
            bail!("«{t}»: # va da solo e solo come ultimo livello (es. sensori/#)");
        }
        if l.contains('+') && *l != "+" {
            bail!("«{t}»: + va da solo in un livello (es. sensori/+/temperatura)");
        }
    }
    Ok(())
}

impl MqttHandle {
    /// Connects to `host:port` (the tunnel's local end when `real_host` differs) and waits
    /// for the broker's answer, so a wrong password fails here and not later.
    pub async fn connect(host: &str, port: u16, real_host: &str, user: &str, password: &str, o: &MqttOptions) -> Result<(Self, String)> {
        let client_id = if o.client_id.trim().is_empty() { default_client_id() } else { o.client_id.trim().to_string() };
        let tls = if o.tls { Some(tls_config(o, real_host)?) } else { None };
        let (events, _) = broadcast::channel(4096);
        let state = Arc::new(Mutex::new((false, None)));
        let subs: Arc<Mutex<BTreeMap<String, u8>>> = Arc::default();
        let (first_tx, first_rx) = oneshot::channel::<Result<(), String>>();
        let keepalive = Duration::from_secs(u64::from(o.keepalive.max(5)));

        let (client, task) = if o.version == 3 {
            let mut opts = rumqttc::MqttOptions::new(client_id, host, port);
            opts.set_keep_alive(keepalive).set_clean_session(o.clean_session).set_max_packet_size(MAX_PACKET, MAX_PACKET);
            if !user.is_empty() || !password.is_empty() {
                opts.set_credentials(user, password);
            }
            if let Some(w) = will(&o.last_will) {
                opts.set_last_will(rumqttc::LastWill::new(&w.topic, w.payload.clone().into_bytes(), qos4(w.qos), w.retain));
            }
            if let Some(cfg) = tls {
                opts.set_transport(rumqttc::Transport::tls_with_config(rumqttc::TlsConfiguration::Rustls(cfg)));
            }
            let (client, mut ev) = rumqttc::AsyncClient::new(opts, 100);
            let mut net = ev.network_options();
            net.set_connection_timeout(15);
            ev.set_network_options(net);
            let task = tokio::spawn(run_v4(ev, client.clone(), events.clone(), state.clone(), subs.clone(), first_tx));
            (Client::V4(client), task)
        } else {
            let mut opts = rumqttc::v5::MqttOptions::new(client_id, host, port);
            opts.set_keep_alive(keepalive).set_clean_start(o.clean_session).set_max_packet_size(Some(MAX_PACKET as u32));
            opts.set_connection_timeout(15);
            if !o.clean_session {
                // Without an expiry the broker drops the session at disconnection anyway.
                opts.set_session_expiry_interval(Some(3600));
            }
            if !user.is_empty() || !password.is_empty() {
                opts.set_credentials(user, password);
            }
            if let Some(w) = will(&o.last_will) {
                opts.set_last_will(rumqttc::v5::mqttbytes::v5::LastWill::new(&w.topic, w.payload.clone().into_bytes(), qos5(w.qos), w.retain, None));
            }
            if let Some(cfg) = tls {
                opts.set_transport(rumqttc::Transport::tls_with_config(rumqttc::TlsConfiguration::Rustls(cfg)));
            }
            let (client, ev) = rumqttc::v5::AsyncClient::new(opts, 100);
            let task = tokio::spawn(run_v5(ev, client.clone(), events.clone(), state.clone(), subs.clone(), first_tx));
            (Client::V5(client), task)
        };
        let task = task.abort_handle();
        let first = tokio::time::timeout(CONNECT_TIMEOUT, first_rx).await;
        match first {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => {
                task.abort();
                bail!("{e}");
            }
            Ok(Err(_)) => {
                task.abort();
                bail!("connessione MQTT interrotta");
            }
            Err(_) => {
                task.abort();
                bail!("il broker non ha risposto entro {} s", CONNECT_TIMEOUT.as_secs());
            }
        }
        let label = format!("MQTT {}", if o.version == 3 { "3.1.1" } else { "5" });
        Ok((Self { client, events, state, subs, task }, label))
    }

    pub fn events(&self) -> broadcast::Receiver<MqttEvent> {
        self.events.subscribe()
    }

    pub fn status(&self) -> MqttStatus {
        let (connected, error) = self.state.lock().unwrap().clone();
        MqttStatus { connected, error, subscriptions: self.subs.lock().unwrap().iter().map(|(t, q)| (t.clone(), *q)).collect() }
    }

    pub fn is_connected(&self) -> bool {
        self.state.lock().unwrap().0
    }

    pub async fn subscribe(&self, filters: &[(String, u8)]) -> Result<()> {
        for (t, q) in filters {
            check_topic(t, true)?;
            let q = (*q).min(2);
            match &self.client {
                Client::V4(c) => c.subscribe(t, qos4(q)).await?,
                Client::V5(c) => c.subscribe(t, qos5(q)).await?,
            }
            self.subs.lock().unwrap().insert(t.clone(), q);
        }
        Ok(())
    }

    pub async fn unsubscribe(&self, topics: &[String]) -> Result<()> {
        for t in topics {
            if self.subs.lock().unwrap().remove(t).is_none() {
                continue;
            }
            match &self.client {
                Client::V4(c) => c.unsubscribe(t).await?,
                Client::V5(c) => c.unsubscribe(t).await?,
            }
        }
        Ok(())
    }

    pub async fn publish(&self, topic: &str, payload: Vec<u8>, qos: u8, retain: bool, props: Option<MqttProps>) -> Result<()> {
        check_topic(topic, false)?;
        if !self.is_connected() {
            bail!("non connesso al broker: riprova fra qualche secondo");
        }
        match &self.client {
            Client::V4(c) => c.publish(topic, qos4(qos.min(2)), retain, payload).await?,
            Client::V5(c) => match props.filter(|p| !p.is_empty()) {
                None => c.publish(topic, qos5(qos.min(2)), retain, payload).await?,
                Some(p) => {
                    let props = rumqttc::v5::mqttbytes::v5::PublishProperties {
                        content_type: p.content_type,
                        response_topic: p.response_topic,
                        correlation_data: p.correlation_data.map(|s| s.into_bytes().into()),
                        message_expiry_interval: p.message_expiry,
                        user_properties: p.user_properties,
                        ..Default::default()
                    };
                    c.publish_with_properties(topic, qos5(qos.min(2)), retain, payload, props).await?
                }
            },
        }
        Ok(())
    }

    pub fn close(&self) {
        match &self.client {
            Client::V4(c) => {
                let _ = c.try_disconnect();
            }
            Client::V5(c) => {
                let _ = c.try_disconnect();
            }
        }
        // Let the DISCONNECT go out, then stop the loop.
        let task = self.task.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            task.abort();
        });
    }
}

impl Drop for MqttHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn will(w: &Option<MqttWill>) -> Option<&MqttWill> {
    w.as_ref().filter(|w| !w.topic.trim().is_empty())
}

fn set_state(state: &Mutex<(bool, Option<String>)>, events: &broadcast::Sender<MqttEvent>, connected: bool, error: Option<String>) {
    let changed = {
        let mut s = state.lock().unwrap();
        let changed = s.0 != connected || (!connected && s.1 != error);
        *s = (connected, error.clone());
        changed
    };
    if changed {
        let _ = events.send(MqttEvent::State { connected, error });
    }
}

/// Error text in Italian for the common refusals.
fn refused(code: &str) -> String {
    let c = code.to_lowercase();
    if c.contains("password") || c.contains("badusername") || c.contains("notauthorized") || c.contains("notauthorised") {
        format!("il broker ha rifiutato le credenziali ({code})")
    } else if c.contains("clientid") || c.contains("identifier") {
        format!("il broker ha rifiutato il client id ({code})")
    } else if c.contains("protocol") {
        format!("il broker non accetta questa versione di MQTT: prova l'altra ({code})")
    } else {
        format!("connessione rifiutata dal broker ({code})")
    }
}

async fn run_v4(
    mut ev: rumqttc::EventLoop,
    client: rumqttc::AsyncClient,
    events: broadcast::Sender<MqttEvent>,
    state: Arc<Mutex<(bool, Option<String>)>>,
    subs: Arc<Mutex<BTreeMap<String, u8>>>,
    first: oneshot::Sender<Result<(), String>>,
) {
    use rumqttc::{ConnectionError, Event, Packet, SubscribeReasonCode};
    let mut first = Some(first);
    loop {
        match ev.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                set_state(&state, &events, true, None);
                if let Some(f) = first.take() {
                    let _ = f.send(Ok(()));
                }
                let again: Vec<(String, u8)> = subs.lock().unwrap().iter().map(|(t, q)| (t.clone(), *q)).collect();
                if !again.is_empty() {
                    let c = client.clone();
                    tokio::spawn(async move {
                        for (t, q) in again {
                            let _ = c.subscribe(t, qos4(q)).await;
                        }
                    });
                }
            }
            Ok(Event::Incoming(Packet::Publish(p))) => {
                let _ = events.send(MqttEvent::Msg(MqttMsg { topic: p.topic.clone(), payload: RBytes::from_bytes(p.payload.to_vec()), qos: p.qos as u8, retain: p.retain, at_ms: now_ms(), props: None }));
            }
            Ok(Event::Incoming(Packet::SubAck(a))) => {
                if a.return_codes.iter().any(|c| matches!(c, SubscribeReasonCode::Failure)) {
                    let _ = events.send(MqttEvent::Notice { text: "Il broker ha rifiutato una sottoscrizione (permessi o filtro non valido).".into() });
                }
            }
            Ok(_) => {}
            Err(e) => {
                let msg = match &e {
                    ConnectionError::ConnectionRefused(c) => refused(&format!("{c:?}")),
                    e => format!("{e}"),
                };
                if let Some(f) = first.take() {
                    let _ = f.send(Err(msg));
                    return;
                }
                set_state(&state, &events, false, Some(msg));
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

async fn run_v5(
    mut ev: rumqttc::v5::EventLoop,
    client: rumqttc::v5::AsyncClient,
    events: broadcast::Sender<MqttEvent>,
    state: Arc<Mutex<(bool, Option<String>)>>,
    subs: Arc<Mutex<BTreeMap<String, u8>>>,
    first: oneshot::Sender<Result<(), String>>,
) {
    use rumqttc::v5::mqttbytes::v5::{Packet, SubscribeReasonCode};
    use rumqttc::v5::{ConnectionError, Event};
    let mut first = Some(first);
    loop {
        match ev.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                set_state(&state, &events, true, None);
                if let Some(f) = first.take() {
                    let _ = f.send(Ok(()));
                }
                let again: Vec<(String, u8)> = subs.lock().unwrap().iter().map(|(t, q)| (t.clone(), *q)).collect();
                if !again.is_empty() {
                    let c = client.clone();
                    tokio::spawn(async move {
                        for (t, q) in again {
                            let _ = c.subscribe(t, qos5(q)).await;
                        }
                    });
                }
            }
            Ok(Event::Incoming(Packet::Publish(p))) => {
                let props = p.properties.map(|pp| MqttProps {
                    content_type: pp.content_type,
                    response_topic: pp.response_topic,
                    correlation_data: pp.correlation_data.map(|b| String::from_utf8_lossy(&b).into_owned()),
                    message_expiry: pp.message_expiry_interval,
                    user_properties: pp.user_properties,
                });
                let _ = events.send(MqttEvent::Msg(MqttMsg {
                    topic: String::from_utf8_lossy(&p.topic).into_owned(),
                    payload: RBytes::from_bytes(p.payload.to_vec()),
                    qos: p.qos as u8,
                    retain: p.retain,
                    at_ms: now_ms(),
                    props: props.filter(|p| !p.is_empty()),
                }));
            }
            Ok(Event::Incoming(Packet::SubAck(a))) => {
                if a.return_codes.iter().any(|c| !matches!(c, SubscribeReasonCode::Success(_))) {
                    let why = a.properties.and_then(|p| p.reason_string).map(|r| format!(": {r}")).unwrap_or_default();
                    let codes: Vec<String> = a.return_codes.iter().filter(|c| !matches!(c, SubscribeReasonCode::Success(_))).map(|c| format!("{c:?}")).collect();
                    let _ = events.send(MqttEvent::Notice { text: format!("Il broker ha rifiutato una sottoscrizione ({}){why}.", codes.join(", ")) });
                }
            }
            Ok(Event::Incoming(Packet::Disconnect(d))) => {
                let why = d.properties.and_then(|p| p.reason_string).map(|r| format!(": {r}")).unwrap_or_default();
                set_state(&state, &events, false, Some(format!("il broker ha chiuso la connessione ({:?}){why}", d.reason_code)));
            }
            Ok(_) => {}
            Err(e) => {
                let msg = match &e {
                    ConnectionError::ConnectionRefused(c) => refused(&format!("{c:?}")),
                    e => format!("{e}"),
                };
                if let Some(f) = first.take() {
                    let _ = f.send(Err(msg));
                    return;
                }
                set_state(&state, &events, false, Some(msg));
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

// ---------------------------------------------------------------- TLS

pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// TLS settings. Through the SSH tunnel the client connects to 127.0.0.1, so the
/// certificate is checked against the broker's real host name instead.
fn tls_config(o: &MqttOptions, real_host: &str) -> Result<Arc<ClientConfig>> {
    let provider = provider();
    let verifier: Arc<dyn ServerCertVerifier> = if o.tls_insecure {
        Arc::new(AcceptAny(provider.clone()))
    } else {
        let mut roots = RootCertStore::empty();
        if o.ca_pem.trim().is_empty() {
            for c in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(c);
            }
        } else {
            for c in CertificateDer::pem_slice_iter(o.ca_pem.as_bytes()) {
                roots.add(c.context("certificato CA non valido")?).context("certificato CA non valido")?;
            }
            if roots.is_empty() {
                bail!("nessun certificato nel campo CA (serve il PEM: -----BEGIN CERTIFICATE-----)");
            }
        }
        let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build()?;
        let name = ServerName::try_from(real_host.to_string()).map_err(|_| anyhow!("«{real_host}» non è un nome host valido per TLS"))?;
        Arc::new(FixedName { inner, name })
    };
    let b = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions()?.dangerous().with_custom_certificate_verifier(verifier);
    let cfg = if o.client_cert_pem.trim().is_empty() {
        b.with_no_client_auth()
    } else {
        let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(o.client_cert_pem.as_bytes()).collect::<Result<_, _>>().context("certificato client non valido")?;
        let key = PrivateKeyDer::from_pem_slice(o.client_key_pem.as_bytes()).context("chiave privata del certificato client non valida")?;
        b.with_client_auth_cert(certs, key).context("certificato client")?
    };
    Ok(Arc::new(cfg))
}

/// Verifies the certificate for a fixed name (the broker), whatever address was dialled.
#[derive(Debug)]
struct FixedName {
    inner: Arc<WebPkiServerVerifier>,
    name: ServerName<'static>,
}

impl ServerCertVerifier for FixedName {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, intermediates: &[CertificateDer<'_>], _server_name: &ServerName<'_>, ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        self.inner.verify_server_cert(end_entity, intermediates, &self.name, ocsp, now)
    }
    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }
    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// «Accetta qualunque certificato»: encryption without authentication (self-signed brokers).
#[derive(Debug)]
pub(crate) struct AcceptAny(pub(crate) Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptAny {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics() {
        assert!(check_topic("sinlog/+/stato", true).is_ok());
        assert!(check_topic("sinlog/#", true).is_ok());
        assert!(check_topic("#", true).is_ok());
        assert!(check_topic("sinlog/#/x", true).is_err());
        assert!(check_topic("sin+log", true).is_err());
        assert!(check_topic("a/b", false).is_ok());
        assert!(check_topic("a/+", false).is_err());
        assert!(check_topic("", false).is_err());
    }

    #[test]
    fn tls_builds_with_explicit_provider() {
        let o = MqttOptions { tls: true, ..Default::default() };
        assert!(tls_config(&o, "broker.example.com").is_ok());
        let o = MqttOptions { tls: true, tls_insecure: true, ..Default::default() };
        assert!(tls_config(&o, "127.0.0.1").is_ok());
        let o = MqttOptions { tls: true, ca_pem: "nope".into(), ..Default::default() };
        assert!(tls_config(&o, "broker.example.com").is_err());
    }
}
