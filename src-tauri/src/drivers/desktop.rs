//! Remote desktops (RDP, VNC) of a server: the resource only holds the tunnel to the device.
//! VNC is drawn in Skipper by noVNC, which speaks WebSocket: a bridge on 127.0.0.1 (a random
//! port, a token per resource in the path) copies its frames to the device. RDP is drawn by
//! IronRDP's web client (WASM), which reaches the PC through the same bridge speaking
//! RDCleanPath (the Devolutions Gateway protocol): the bridge does the X.224 negotiation and the
//! TLS handshake, hands the server's certificates to the client (NLA runs in the client) and then
//! copies the TLS stream. It can also open in Windows App with a `.rdp` file.
use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures::{SinkExt, StreamExt};
use std::sync::Arc;

use ironrdp_rdcleanpath::{RDCleanPath, RDCleanPathPdu};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::Message;

use crate::model::DbKind;

const TIMEOUT: Duration = Duration::from_secs(10);

pub struct DesktopHandle {
    pub kind: DbKind,
    /// Where the device answers from this computer: the tunnel (127.0.0.1:port) or the device itself.
    pub host: String,
    pub port: u16,
    /// The device and its port as written in the resource (TLS server name for RDP, messages).
    pub real: String,
    pub real_port: u16,
    /// What the PC sent through the bridge (RDP): for the «ⓘ» panel of the screen.
    pub stats: Arc<std::sync::Mutex<RdpStats>>,
    /// The PC's pointer shape, read in the bridge (IronRDP's web client does not pass it on).
    pub cursor: Arc<tokio::sync::watch::Sender<Arc<CursorShape>>>,
    bridge: Mutex<Option<Bridge>>,
}

/// Counts of the RDP traffic from the PC, read in the bridge after TLS: slow-path (TPKT) packets,
/// fast-path PDUs and their updates by code (5 pointer hidden, 6 default, 8 position, 9 color,
/// 10 cached, 11 new, 12 large pointer). `broken`: a packet that does not parse stopped the count.
#[derive(Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpStats {
    pub tpkt: u64,
    pub fastpath: u64,
    pub updates: [u64; 16],
    pub broken: bool,
}

impl RdpStats {
    pub fn pointer_updates(&self) -> u64 {
        [5, 6, 8, 9, 10, 11, 12].iter().map(|&c| self.updates[c]).sum()
    }
}

/// A pointer shape of the PC: «default» (the arrow), «hidden», or an RGBA image with its hotspot.
#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorShape {
    /// Grows with every shape: the screen waits for the next one.
    pub seq: u64,
    pub kind: &'static str,
    pub width: u16,
    pub height: u16,
    pub hot_x: u16,
    pub hot_y: u16,
    /// Non-premultiplied RGBA, base64.
    pub rgba: String,
}

/// Pointer updates of the fast-path stream turned into shapes (with the PC's pointer cache).
#[derive(Default)]
struct PointerDecoder {
    cache: std::collections::HashMap<u16, Arc<CursorShape>>,
    /// A fragmented update being put together (code, bytes).
    frag: Option<(u8, Vec<u8>)>,
    seq: u64,
}

impl PointerDecoder {
    /// One fast-path update: `h` its header byte, `data` its body.
    fn update(&mut self, h: u8, data: &[u8], out: &tokio::sync::watch::Sender<Arc<CursorShape>>) {
        let code = h & 0x0f;
        if !matches!(code, 5 | 6 | 9 | 10 | 11 | 12) {
            return;
        }
        // Bulk-compressed updates are not decoded here (IronRDP does not ask for compression).
        if (h >> 6) & 0x2 != 0 {
            return;
        }
        let whole: Vec<u8> = match (h >> 4) & 0x3 {
            0 => data.to_vec(),
            2 => {
                self.frag = Some((code, data.to_vec()));
                return;
            }
            3 => {
                if let Some((c, b)) = self.frag.as_mut().filter(|(c, _)| *c == code) {
                    let _ = c;
                    b.extend_from_slice(data);
                }
                return;
            }
            _ => match self.frag.take() {
                Some((c, mut b)) if c == code => {
                    b.extend_from_slice(data);
                    b
                }
                _ => return,
            },
        };
        let shape = match self.decode(code, &whole) {
            Some(s) => s,
            None => return,
        };
        self.seq += 1;
        let mut sh = (*shape).clone();
        sh.seq = self.seq;
        out.send_replace(Arc::new(sh));
    }

    fn decode(&mut self, code: u8, b: &[u8]) -> Option<Arc<CursorShape>> {
        use ironrdp_graphics::pointer::{DecodedPointer, PointerBitmapTarget};
        use ironrdp_pdu::pointer::{CachedPointerAttribute, ColorPointerAttribute, LargePointerAttribute, PointerAttribute};
        let plain = |kind: &'static str| Some(Arc::new(CursorShape { kind, ..Default::default() }));
        let image = |p: DecodedPointer| {
            use base64::Engine as _;
            Arc::new(CursorShape {
                seq: 0,
                kind: "bitmap",
                width: p.width,
                height: p.height,
                hot_x: p.hotspot_x,
                hot_y: p.hotspot_y,
                rgba: base64::engine::general_purpose::STANDARD.encode(&p.bitmap_data),
            })
        };
        let t = PointerBitmapTarget::Accelerated;
        match code {
            5 => plain("hidden"),
            6 => plain("default"),
            9 => {
                let a: ColorPointerAttribute<'_> = ironrdp_core::decode(b).ok()?;
                let s = image(DecodedPointer::decode_color_pointer_attribute(&a, t).ok()?);
                self.cache.insert(a.cache_index, s.clone());
                Some(s)
            }
            10 => {
                let a: CachedPointerAttribute = ironrdp_core::decode(b).ok()?;
                self.cache.get(&a.cache_index).cloned()
            }
            11 => {
                let a: PointerAttribute<'_> = ironrdp_core::decode(b).ok()?;
                let s = image(DecodedPointer::decode_pointer_attribute(&a, t).ok()?);
                self.cache.insert(a.color_pointer.cache_index, s.clone());
                Some(s)
            }
            12 => {
                let a: LargePointerAttribute<'_> = ironrdp_core::decode(b).ok()?;
                let s = image(DecodedPointer::decode_large_pointer_attribute(&a, t).ok()?);
                self.cache.insert(a.cache_index, s.clone());
                Some(s)
            }
            _ => None,
        }
    }
}

/// Reads the server → client stream after TLS. The NLA exchange comes first (DER, not RDP): the
/// count starts at the first TPKT packet (the MCS Connect Response).
#[derive(Default)]
struct RdpScanner {
    started: bool,
    buf: Vec<u8>,
    pointer: PointerDecoder,
}

impl RdpScanner {
    fn feed(&mut self, chunk: &[u8], st: &mut RdpStats, cursor: Option<&tokio::sync::watch::Sender<Arc<CursorShape>>>) {
        if st.broken {
            return;
        }
        if !self.started {
            if chunk.len() < 2 || chunk[0] != 3 || chunk[1] != 0 {
                return;
            }
            self.started = true;
        }
        self.buf.extend_from_slice(chunk);
        loop {
            let b = &self.buf;
            if b.is_empty() {
                return;
            }
            let (len, fast, head) = if b[0] == 3 {
                if b.len() < 4 {
                    return;
                }
                (u16::from_be_bytes([b[2], b[3]]) as usize, false, 4)
            } else if b[0] & 0x03 == 0 {
                if b.len() < 2 {
                    return;
                }
                if b[1] & 0x80 != 0 {
                    if b.len() < 3 {
                        return;
                    }
                    ((((b[1] & 0x7f) as usize) << 8) | b[2] as usize, true, 3)
                } else {
                    (b[1] as usize, true, 2)
                }
            } else {
                st.broken = true;
                self.buf.clear();
                return;
            };
            if len < head {
                st.broken = true;
                self.buf.clear();
                return;
            }
            if b.len() < len {
                return;
            }
            if fast {
                st.fastpath += 1;
                // Encrypted (standard RDP security only): 8-byte signature first.
                let mut i = head + if b[0] & 0x80 != 0 { 8 } else { 0 };
                while i < len {
                    let h = b[i];
                    i += 1;
                    if (h >> 6) & 0x2 != 0 {
                        i += 1;
                    }
                    if i + 2 > len {
                        break;
                    }
                    let size = u16::from_le_bytes([b[i], b[i + 1]]) as usize;
                    i += 2;
                    if let Some(out) = cursor
                        && i + size <= len
                    {
                        self.pointer.update(h, &b[i..i + size], out);
                    }
                    i += size;
                    st.updates[(h & 0x0f) as usize] += 1;
                }
            } else {
                st.tpkt += 1;
            }
            self.buf.drain(..len);
        }
    }
}

struct Bridge {
    url: String,
    task: JoinHandle<()>,
}

impl DesktopHandle {
    /// Checks that the device speaks the protocol (VNC banner, RDP negotiation) and tells which version.
    pub async fn connect(kind: DbKind, host: &str, port: u16, real: &str, real_port: u16) -> Result<(Self, String)> {
        let version = match kind {
            DbKind::Vnc => probe_vnc(host, port).await,
            _ => probe_rdp(host, port).await,
        }
        .with_context(|| format!("{real}:{real_port}"))?;
        Ok((Self { kind, host: host.to_string(), port, real: real.to_string(), real_port, stats: Default::default(), cursor: Arc::new(tokio::sync::watch::channel(Arc::new(CursorShape { kind: "default", ..Default::default() })).0), bridge: Mutex::new(None) }, version))
    }

    /// WebSocket address for noVNC or IronRDP (the bridge starts the first time); the token is its last segment.
    pub async fn ws_url(&self) -> Result<String> {
        let mut b = self.bridge.lock().await;
        if let Some(b) = b.as_ref().filter(|b| !b.task.is_finished()) {
            return Ok(b.url.clone());
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let token = uuid::Uuid::new_v4().simple().to_string();
        let url = format!("ws://127.0.0.1:{}/{token}", listener.local_addr()?.port());
        let target = Target { kind: self.kind, host: self.host.clone(), port: self.port, real: self.real.clone(), real_port: self.real_port, stats: self.stats.clone(), cursor: self.cursor.clone() };
        let task = tokio::spawn(async move {
            let mut conns = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    a = listener.accept() => {
                        let Ok((s, _)) = a else { break };
                        conns.spawn(serve(s, token.clone(), target.clone()));
                    }
                    Some(_) = conns.join_next(), if !conns.is_empty() => {}
                }
            }
        });
        *b = Some(Bridge { url: url.clone(), task });
        Ok(url)
    }

    pub fn close(&self) {
        if let Ok(mut b) = self.bridge.try_lock()
            && let Some(b) = b.take()
        {
            b.task.abort();
        }
    }
}

impl Drop for DesktopHandle {
    fn drop(&mut self) {
        if let Some(b) = self.bridge.get_mut().take() {
            b.task.abort();
        }
    }
}

#[derive(Clone)]
struct Target {
    kind: DbKind,
    host: String,
    port: u16,
    real: String,
    real_port: u16,
    stats: Arc<std::sync::Mutex<RdpStats>>,
    cursor: Arc<tokio::sync::watch::Sender<Arc<CursorShape>>>,
}

type Ws = tokio_tungstenite::WebSocketStream<TcpStream>;
/// The RDP side of a relay: its counters and the cursor shape for the page.
type RdpTaps = (Arc<std::sync::Mutex<RdpStats>>, Arc<tokio::sync::watch::Sender<Arc<CursorShape>>>);

/// One connection of the screen: VNC copies bytes to the device, RDP goes through RDCleanPath.
async fn serve(stream: TcpStream, token: String, t: Target) {
    // The signature tungstenite asks of the handshake callback.
    #[allow(clippy::result_large_err)]
    let check = |req: &Request, mut resp: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path().trim_start_matches('/') != token {
            let mut e = ErrorResponse::new(None);
            *e.status_mut() = StatusCode::FORBIDDEN;
            return Err(e);
        }
        // noVNC may ask for the «binary» subprotocol: it must be echoed back.
        let asks_binary = req.headers().get("sec-websocket-protocol").and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|p| p.trim() == "binary"));
        if asks_binary {
            resp.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_static("binary"));
        }
        Ok(resp)
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, check).await else { return };
    if t.kind == DbKind::Rdp {
        return serve_rdcleanpath(ws, &token, &t).await;
    }
    let Ok(Ok(tcp)) = tokio::time::timeout(TIMEOUT, TcpStream::connect((t.host.as_str(), t.port))).await else { return };
    let _ = tcp.set_nodelay(true);
    relay(ws, tcp, None).await;
}

/// WebSocket (binary frames) <-> a byte stream, until either side closes.
async fn relay<S: AsyncRead + AsyncWrite + Unpin>(ws: Ws, stream: S, rdp: Option<RdpTaps>) {
    let (mut wtx, mut wrx) = ws.split();
    let (mut trx, mut ttx) = tokio::io::split(stream);
    let up = async {
        while let Some(Ok(m)) = wrx.next().await {
            let data = match m {
                Message::Binary(b) => b.to_vec(),
                Message::Text(t) => t.as_bytes().to_vec(),
                Message::Close(_) => break,
                _ => continue,
            };
            if ttx.write_all(&data).await.is_err() || ttx.flush().await.is_err() {
                break;
            }
        }
        let _ = ttx.shutdown().await;
    };
    let down = async {
        let mut buf = vec![0u8; 64 * 1024];
        let mut scan = RdpScanner::default();
        loop {
            match trx.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Some((st, cursor)) = &rdp {
                        scan.feed(&buf[..n], &mut st.lock().unwrap(), Some(cursor));
                    }
                    if wtx.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = wtx.close().await;
    };
    // Either side closing ends the session.
    tokio::select! {
        _ = up => {}
        _ = down => {}
    }
}

/// RDCleanPath (IronRDP's web client): the request carries the client's X.224 Connection Request
/// and the token; the bridge sends it to the PC, does TLS with it and answers with the X.224
/// response and the PC's certificates, then copies the TLS stream. The destination written by the
/// client is ignored: the PC is always the one of the resource.
async fn serve_rdcleanpath(mut ws: Ws, token: &str, t: &Target) {
    let reply = match rdcleanpath_connect(&mut ws, token, t).await {
        Ok((tls, x224, certs)) => match RDCleanPathPdu::new_response(format!("{}:{}", t.real, t.real_port), x224, certs) {
            Ok(pdu) => Ok((tls, pdu)),
            Err(_) => Err(RDCleanPathPdu::new_general_error()),
        },
        Err(pdu) => Err(pdu),
    };
    let (tls, pdu) = match reply {
        Ok(x) => x,
        Err(pdu) => {
            if let Ok(der) = pdu.to_der() {
                let _ = ws.send(Message::Binary(der.into())).await;
            }
            let _ = ws.close(None).await;
            return;
        }
    };
    let Ok(der) = pdu.to_der() else { return };
    if ws.send(Message::Binary(der.into())).await.is_err() {
        return;
    }
    // A new session: the counts start again.
    *t.stats.lock().unwrap() = RdpStats::default();
    relay(ws, tls, Some((t.stats.clone(), t.cursor.clone()))).await;
}

type Tls = tokio_rustls::client::TlsStream<TcpStream>;

/// WSA codes the client turns into messages (connection refused, timed out).
const WSAECONNREFUSED: u16 = 10061;
const WSAETIMEDOUT: u16 = 10060;
/// TLS alert «handshake_failure».
const TLS_HANDSHAKE_FAILURE: u8 = 40;

// The error is the PDU sent back to the client, once per connection: its size does not matter.
#[allow(clippy::result_large_err)]
async fn rdcleanpath_connect(ws: &mut Ws, token: &str, t: &Target) -> Result<(Tls, Vec<u8>, Vec<Vec<u8>>), RDCleanPathPdu> {
    let first = match tokio::time::timeout(TIMEOUT, ws.next()).await {
        Ok(Some(Ok(Message::Binary(b)))) => b,
        _ => return Err(RDCleanPathPdu::new_general_error()),
    };
    let request = RDCleanPathPdu::from_der(&first).ok().and_then(|p| RDCleanPath::try_from(p).ok());
    let Some(RDCleanPath::Request { proxy_auth, x224_connection_request, .. }) = request else {
        return Err(RDCleanPathPdu::new_http_error(400));
    };
    if proxy_auth != token {
        return Err(RDCleanPathPdu::new_http_error(403));
    }
    let mut tcp = match tokio::time::timeout(TIMEOUT, TcpStream::connect((t.host.as_str(), t.port))).await {
        Ok(Ok(s)) => s,
        Ok(Err(_)) => return Err(RDCleanPathPdu::new_wsa_error(WSAECONNREFUSED)),
        Err(_) => return Err(RDCleanPathPdu::new_wsa_error(WSAETIMEDOUT)),
    };
    let _ = tcp.set_nodelay(true);
    let x224 = async {
        tcp.write_all(x224_connection_request.as_bytes()).await?;
        read_tpkt(&mut tcp).await
    };
    let x224 = match tokio::time::timeout(TIMEOUT, x224).await {
        Ok(Ok(b)) => b,
        _ => return Err(RDCleanPathPdu::new_wsa_error(WSAETIMEDOUT)),
    };
    // RDP_NEG_FAILURE (e.g. the PC wants only the standard RDP security): the client explains it.
    if x224.len() >= 12 && x224[11] == 3 {
        return Err(RDCleanPathPdu::new_negotiation_error(x224).unwrap_or_else(|_| RDCleanPathPdu::new_general_error()));
    }
    let (tls, certs) = match tokio::time::timeout(TIMEOUT, tls_handshake(tcp, &t.real)).await {
        Ok(Ok(x)) => x,
        _ => return Err(RDCleanPathPdu::new_tls_error(TLS_HANDSHAKE_FAILURE)),
    };
    Ok((tls, x224, certs))
}

/// One TPKT packet (X.224 Connection Confirm): 4-byte header with the total length.
async fn read_tpkt(s: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await?;
    let len = u16::from_be_bytes([head[2], head[3]]) as usize;
    if head[0] != 3 || !(4..=1024).contains(&len) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut out = head.to_vec();
    out.resize(len, 0);
    s.read_exact(&mut out[4..]).await?;
    Ok(out)
}

/// TLS with the PC, accepting its certificate: Windows PCs use self-signed ones, and the
/// connection already runs inside the SSH tunnel. NLA (in the client) binds to this key.
async fn tls_handshake(tcp: TcpStream, name: &str) -> Result<(Tls, Vec<Vec<u8>>)> {
    use rustls::pki_types::ServerName;
    let provider = super::mqtt::provider();
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(super::mqtt::AcceptAny(provider)))
        .with_no_client_auth();
    let server = ServerName::try_from(name.to_string()).unwrap_or_else(|_| ServerName::try_from("rdp-server".to_string()).expect("valid name"));
    let tls = tokio_rustls::TlsConnector::from(Arc::new(config)).connect(server, tcp).await?;
    let certs = tls.get_ref().1.peer_certificates().unwrap_or_default().iter().map(|c| c.to_vec()).collect();
    Ok((tls, certs))
}

async fn dial(host: &str, port: u16) -> Result<TcpStream> {
    match tokio::time::timeout(TIMEOUT, TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(e)) => bail!("il device non risponde su questa porta ({e})"),
        Err(_) => bail!("il device non risponde entro {} secondi", TIMEOUT.as_secs()),
    }
}

/// «RFB 003.008\n»: the VNC server's greeting.
async fn probe_vnc(host: &str, port: u16) -> Result<String> {
    let mut s = dial(host, port).await?;
    let mut b = [0u8; 12];
    match tokio::time::timeout(TIMEOUT, s.read_exact(&mut b)).await {
        Ok(Ok(_)) => {}
        Ok(Err(_)) => bail!("la connessione si è chiusa subito: il server VNC accetta solo certi indirizzi, o ha già un utente collegato?"),
        Err(_) => bail!("nessuna risposta: su questa porta non c'è un server VNC?"),
    }
    vnc_version(&b)
}

pub(crate) fn vnc_version(b: &[u8; 12]) -> Result<String> {
    let s = std::str::from_utf8(b).unwrap_or("");
    let Some(v) = s.strip_prefix("RFB ").map(str::trim_end) else {
        bail!("su questa porta non risponde un server VNC");
    };
    let (maj, min) = v.split_once('.').unwrap_or((v, "0"));
    Ok(format!("VNC (RFB {}.{})", maj.trim_start_matches('0'), min.trim_start_matches('0').parse::<u32>().unwrap_or(0)))
}

/// X.224 Connection Request with RDP_NEG_REQ (TLS | CredSSP): the answer tells whether the PC
/// asks for NLA. 19 bytes: TPKT (4), X.224 CR (7), RDP_NEG_REQ (8).
const RDP_NEG_REQ: [u8; 19] = [3, 0, 0, 19, 14, 0xe0, 0, 0, 0, 0, 0, 1, 0, 8, 0, 3, 0, 0, 0];

async fn probe_rdp(host: &str, port: u16) -> Result<String> {
    let mut s = dial(host, port).await?;
    s.write_all(&RDP_NEG_REQ).await?;
    let mut b = [0u8; 19];
    let n = match tokio::time::timeout(TIMEOUT, read_some(&mut s, &mut b)).await {
        Ok(Ok(n)) => n,
        Ok(Err(_)) => bail!("la connessione si è chiusa subito: su questa porta non c'è il desktop remoto?"),
        Err(_) => bail!("nessuna risposta: su questa porta non c'è il desktop remoto?"),
    };
    rdp_version(&b[..n])
}

async fn read_some(s: &mut TcpStream, b: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < b.len() {
        let k = s.read(&mut b[n..]).await?;
        if k == 0 {
            break;
        }
        n += k;
        // TPKT length: a shorter answer (no negotiation part) is complete.
        if n >= 4 && n >= u16::from_be_bytes([b[2], b[3]]) as usize {
            break;
        }
    }
    if n == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(n)
}

pub(crate) fn rdp_version(b: &[u8]) -> Result<String> {
    if b.len() < 11 || b[0] != 3 || b[5] & 0xf0 != 0xd0 {
        bail!("su questa porta non risponde il desktop remoto (RDP)");
    }
    if b.len() < 19 {
        return Ok("Desktop remoto (RDP)".into());
    }
    let code = u32::from_le_bytes([b[15], b[16], b[17], b[18]]);
    match b[11] {
        2 => Ok(match code {
            0 => "Desktop remoto (RDP, sicurezza standard)",
            1 => "Desktop remoto (RDP con TLS)",
            2 | 8 => "Desktop remoto (RDP con NLA)",
            _ => "Desktop remoto (RDP)",
        }
        .into()),
        3 => bail!(
            "il PC rifiuta la connessione ({})",
            match code {
                1 | 2 | 5 | 6 => "chiede un tipo di sicurezza diverso",
                3 => "il PC non ha un certificato",
                _ => "errore di negoziazione",
            }
        ),
        _ => Ok("Desktop remoto (RDP)".into()),
    }
}

/// `.rdp` file for Windows App: the tunnel's address, the user, the screen fitted to the window.
pub fn rdp_file(addr: &str, username: &str) -> String {
    let mut s = format!("full address:s:{addr}\r\nprompt for credentials on client:i:1\r\nscreen mode id:i:1\r\nsmart sizing:i:1\r\ndynamic resolution:i:1\r\nauthentication level:i:2\r\n");
    if !username.is_empty() {
        s.push_str(&format!("username:s:{username}\r\n"));
    }
    s
}

/// A name not taken in `dir`: «report.pdf», then «report (2).pdf»…
pub fn free_name(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("a free name")
}

/// Keeps only safe path pieces of a name or folder sent by the PC (no «..», no absolute paths).
pub fn safe_piece(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '_' } else { c }).collect::<String>().trim().trim_matches('.').to_string()
}

/// Headers carry names percent-encoded (non-ASCII letters, spaces).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vnc_banner() {
        assert_eq!(vnc_version(b"RFB 003.008\n").unwrap(), "VNC (RFB 3.8)");
        assert_eq!(vnc_version(b"RFB 003.003\n").unwrap(), "VNC (RFB 3.3)");
        assert!(vnc_version(b"SSH-2.0-Open").is_err());
    }

    #[test]
    fn rdp_answers() {
        let ok = |p: u8| [3, 0, 0, 19, 14, 0xd0, 0, 0, 0x12, 0x34, 0, 2, 0, 8, 0, p, 0, 0, 0];
        assert_eq!(rdp_version(&ok(2)).unwrap(), "Desktop remoto (RDP con NLA)");
        assert_eq!(rdp_version(&ok(1)).unwrap(), "Desktop remoto (RDP con TLS)");
        let mut fail = ok(5);
        fail[11] = 3;
        assert!(rdp_version(&fail).unwrap_err().to_string().contains("sicurezza diverso"));
        assert_eq!(rdp_version(&[3, 0, 0, 11, 6, 0xd0, 0, 0, 0, 0, 0]).unwrap(), "Desktop remoto (RDP)");
        assert!(rdp_version(b"HTTP/1.1 400").is_err());
    }

    #[test]
    fn received_file_names() {
        let dir = std::env::temp_dir().join(format!("skipper-free-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "a.txt"), dir.join("a.txt"));
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        std::fs::write(dir.join("a (2).txt"), "x").unwrap();
        assert_eq!(free_name(&dir, "a.txt"), dir.join("a (3).txt"));
        std::fs::write(dir.join("LEGGIMI"), "x").unwrap();
        assert_eq!(free_name(&dir, "LEGGIMI"), dir.join("LEGGIMI (2)"));
        assert_eq!(safe_piece("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_piece(".."), "");
        assert_eq!(safe_piece("C:\\Windows"), "C__Windows");
        assert_eq!(percent_decode("Relazione%20gi%C3%B9.pdf"), "Relazione giù.pdf");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn rdp_traffic_counts() {
        let mut st = RdpStats::default();
        let mut sc = RdpScanner::default();
        // NLA (DER) before the RDP packets: not counted.
        sc.feed(&[0x30, 0x82, 0x01, 0x00, 9, 9], &mut st, None);
        assert_eq!((st.tpkt, st.fastpath), (0, 0));
        // TPKT of 7 bytes, then a fast-path PDU with a «default pointer» (6) and a «new pointer» (11)
        // update, split across two chunks.
        let tpkt = [3u8, 0, 0, 7, 1, 2, 3];
        let fp = [0u8, 12, 6, 0, 0, 11, 4, 0, 1, 2, 3, 4];
        let all: Vec<u8> = [&tpkt[..], &fp[..]].concat();
        sc.feed(&all[..9], &mut st, None);
        sc.feed(&all[9..], &mut st, None);
        assert_eq!((st.tpkt, st.fastpath), (1, 1));
        assert_eq!((st.updates[6], st.updates[11], st.pointer_updates()), (1, 1, 2));
        assert!(!st.broken);
        sc.feed(&[0x17, 1], &mut st, None);
        assert!(st.broken);
    }

    #[test]
    fn pointer_shapes_from_the_stream() {
        let (tx, rx) = tokio::sync::watch::channel(Arc::new(CursorShape::default()));
        let mut st = RdpStats::default();
        let mut sc = RdpScanner::default();
        sc.feed(&[3, 0, 0, 4], &mut st, Some(&tx));
        // TS_POINTERATTRIBUTE, 32 bpp, 2×2, cache 3, hotspot 1,1: XOR 2 rows × 8 bytes, AND 2 rows × 2 bytes.
        let mut p = vec![];
        for v in [32u16, 3, 1, 1, 2, 2, 4, 16] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
        p.extend_from_slice(&[0, 0, 0, 0]);
        p.push(0);
        let mut upd = vec![11u8];
        upd.extend_from_slice(&(p.len() as u16).to_le_bytes());
        upd.extend_from_slice(&p);
        let total = 2 + upd.len();
        let mut fp = vec![0u8, total as u8];
        fp.extend_from_slice(&upd);
        sc.feed(&fp, &mut st, Some(&tx));
        let shape = rx.borrow().clone();
        assert_eq!((shape.kind, shape.width, shape.height, shape.hot_x, shape.hot_y, shape.seq), ("bitmap", 2, 2, 1, 1, 1));
        // The same shape again from the PC's cache, then the default arrow.
        let cached = [0u8, 7, 10, 2, 0, 3, 0];
        sc.feed(&cached, &mut st, Some(&tx));
        assert_eq!((rx.borrow().kind, rx.borrow().seq), ("bitmap", 2));
        sc.feed(&[0, 5, 6, 0, 0], &mut st, Some(&tx));
        assert_eq!((rx.borrow().kind, rx.borrow().seq), ("default", 3));
    }

    #[test]
    fn rdp_file_has_address_and_user() {
        let f = rdp_file("127.0.0.1:53389", "DOM\\mario");
        assert!(f.contains("full address:s:127.0.0.1:53389\r\n"));
        assert!(f.contains("username:s:DOM\\mario\r\n"));
        assert!(!rdp_file("127.0.0.1:1", "").contains("username"));
    }
}
