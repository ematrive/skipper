//! Serial ports of this Mac («Questo Mac → Seriale»): a USB-serial adapter (`/dev/cu.*`) or a
//! serial server on the network in raw TCP mode (`host:port`, Moxa / Lantronix).
//!
//! One stream per open port: what arrives and what is sent, timestamped here, goes to the
//! window (a Tauri channel), to a bounded history (`Ring`, read again when a view is switched and
//! by Claude Code's `serial_read`) and to the log file if one is on. Nothing is interpreted: the
//! window shows it as a terminal (consoles of switches and routers) or as messages (text / hex).
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};

/// History kept per port (the window keeps its own; this is for switching views and Claude Code).
const RING_BYTES: usize = 1 << 20;
/// How often the reader looks at `closing`.
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// `/dev/cu.usbserial-A10K`, or `host:port` for a serial server on the network (raw TCP).
    pub path: String,
    #[serde(default = "default_baud")]
    pub baud: u32,
    #[serde(default = "default_data_bits")]
    pub data_bits: u8,
    /// `none` | `even` | `odd`.
    #[serde(default = "default_none")]
    pub parity: String,
    #[serde(default = "default_stop_bits")]
    pub stop_bits: u8,
    /// `none` | `rtscts` | `xonxoff`.
    #[serde(default = "default_none")]
    pub flow: String,
}

fn default_baud() -> u32 {
    9600
}
fn default_data_bits() -> u8 {
    8
}
fn default_stop_bits() -> u8 {
    1
}
fn default_none() -> String {
    "none".into()
}

impl Config {
    /// «9600 8N1», as Serial and the device manuals write it.
    pub fn short(&self) -> String {
        if is_network(&self.path) {
            return "TCP".into();
        }
        let p = match self.parity.as_str() {
            "even" => 'E',
            "odd" => 'O',
            _ => 'N',
        };
        let flow = match self.flow.as_str() {
            "rtscts" => " RTS/CTS",
            "xonxoff" => " XON/XOFF",
            _ => "",
        };
        format!("{} {}{}{}{}", self.baud, self.data_bits, p, self.stop_bits, flow)
    }

    fn settings(&self, s: &mut serial2::Settings) -> std::io::Result<()> {
        s.set_raw();
        s.set_baud_rate(self.baud)?;
        s.set_char_size(match self.data_bits {
            5 => serial2::CharSize::Bits5,
            6 => serial2::CharSize::Bits6,
            7 => serial2::CharSize::Bits7,
            _ => serial2::CharSize::Bits8,
        });
        s.set_parity(match self.parity.as_str() {
            "even" => serial2::Parity::Even,
            "odd" => serial2::Parity::Odd,
            _ => serial2::Parity::None,
        });
        s.set_stop_bits(if self.stop_bits == 2 { serial2::StopBits::Two } else { serial2::StopBits::One });
        s.set_flow_control(match self.flow.as_str() {
            "rtscts" => serial2::FlowControl::RtsCts,
            "xonxoff" => serial2::FlowControl::XonXoff,
            _ => serial2::FlowControl::None,
        });
        Ok(())
    }

    fn check(&self) -> Result<()> {
        if self.path.trim().is_empty() {
            bail!("manca la porta");
        }
        if is_network(&self.path) {
            return Ok(());
        }
        if !(50..=12_000_000).contains(&self.baud) {
            bail!("velocità non valida: {}", self.baud);
        }
        if !(5..=8).contains(&self.data_bits) || !(1..=2).contains(&self.stop_bits) {
            bail!("formato non valido: {}", self.short());
        }
        Ok(())
    }
}

/// `host:port` (a serial server on the network) rather than a device of this Mac.
pub fn is_network(path: &str) -> bool {
    !path.starts_with('/') && path.rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    Rx,
    Tx,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SerialEvent {
    /// Bytes received (`rx`) or sent (`tx`), base64, with the time they were read or written.
    Data { ts: i64, dir: Dir, b64: String },
    /// The port closed: adapter unplugged, connection dropped, or closed by the app (`requested`).
    Closed { reason: String, requested: bool },
}

/// Where the events go: the window's channel (a closure, so the tests do without Tauri).
pub type Sink = Arc<dyn Fn(SerialEvent) + Send + Sync>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chunk {
    pub ts: i64,
    pub dir: Dir,
    #[serde(serialize_with = "as_b64")]
    pub bytes: Vec<u8>,
}

fn as_b64<S: serde::Serializer>(b: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(b))
}

/// The last bytes in and out, at most `RING_BYTES`.
#[derive(Default)]
pub struct Ring {
    chunks: VecDeque<Chunk>,
    size: usize,
}

impl Ring {
    pub fn push(&mut self, ts: i64, dir: Dir, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.size += bytes.len();
        self.chunks.push_back(Chunk { ts, dir, bytes: bytes.to_vec() });
        while self.size > RING_BYTES && self.chunks.len() > 1 {
            if let Some(c) = self.chunks.pop_front() {
                self.size -= c.bytes.len();
            }
        }
    }
    pub fn all(&self) -> Vec<Chunk> {
        self.chunks.iter().cloned().collect()
    }
    /// The last `max` bytes, in order (the first chunk possibly cut).
    pub fn tail(&self, max: usize) -> Vec<Chunk> {
        let mut out = Vec::new();
        let mut left = max;
        for c in self.chunks.iter().rev() {
            if left == 0 {
                break;
            }
            let take = c.bytes.len().min(left);
            out.push(Chunk { ts: c.ts, dir: c.dir, bytes: c.bytes[c.bytes.len() - take..].to_vec() });
            left -= take;
        }
        out.reverse();
        out
    }
}

/// The log file: one line per line received (`<`) or per sending (`>`), each with its time.
/// Bytes that are not text are written as `\xNN`, so a binary protocol stays readable.
pub struct Log {
    file: std::fs::File,
    line_start: bool,
}

impl Log {
    fn stamp(ts: i64) -> String {
        chrono::DateTime::from_timestamp_millis(ts).map(|t| t.with_timezone(&chrono::Local).format("%H:%M:%S%.3f").to_string()).unwrap_or_default()
    }
    pub fn add(&mut self, ts: i64, dir: Dir, bytes: &[u8]) -> std::io::Result<()> {
        let out = log_text(&mut self.line_start, ts, dir, bytes);
        self.file.write_all(out.as_bytes())
    }
}

fn escaped(b: u8, out: &mut Vec<u8>) {
    match b {
        b'\t' | 0x20..=0x7e | 0x80..=0xff => out.push(b),
        _ => out.extend_from_slice(format!("\\x{b:02X}").as_bytes()),
    }
}

/// What the log gets for these bytes (`line_start`: the previous line is finished).
pub(crate) fn log_text(line_start: &mut bool, ts: i64, dir: Dir, bytes: &[u8]) -> String {
    let mut out: Vec<u8> = Vec::new();
    match dir {
        Dir::Tx => {
            if !*line_start {
                out.push(b'\n');
            }
            out.extend_from_slice(format!("{} > ", Log::stamp(ts)).as_bytes());
            let body = bytes.strip_suffix(b"\r\n").or_else(|| bytes.strip_suffix(b"\n")).or_else(|| bytes.strip_suffix(b"\r")).unwrap_or(bytes);
            for &b in body {
                escaped(b, &mut out);
            }
            out.push(b'\n');
            *line_start = true;
        }
        Dir::Rx => {
            for &b in bytes {
                if b == b'\r' {
                    continue;
                }
                if *line_start {
                    out.extend_from_slice(format!("{} < ", Log::stamp(ts)).as_bytes());
                    *line_start = false;
                }
                if b == b'\n' {
                    out.push(b'\n');
                    *line_start = true;
                } else {
                    escaped(b, &mut out);
                }
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `02 41 0D`, `0x02,0x41`, `02410D`: the bytes. Anything else is an error that says where.
pub fn parse_hex(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for tok in s.split(|c: char| c.is_whitespace() || c == ',' || c == ':' || c == ';').filter(|t| !t.is_empty()) {
        let t = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")).unwrap_or(tok);
        if t.is_empty() || t.len() % 2 != 0 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("esadecimale non valido: «{tok}» (scrivi i byte come 02 41 0D)");
        }
        for i in (0..t.len()).step_by(2) {
            out.push(u8::from_str_radix(&t[i..i + 2], 16).unwrap());
        }
    }
    Ok(out)
}

/// `02 41 0D`.
pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortInfo {
    pub path: String,
    /// What the name says about the adapter («FTDI o Prolific», «Silicon Labs CP210x»…).
    pub hint: String,
    /// Open in Skipper.
    pub open: bool,
}

/// The adapter from the device's name, as macOS (and Linux) call them: only a hint.
pub fn describe(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let n = name.to_ascii_lowercase();
    let n = n.trim_start_matches("cu.").trim_start_matches("tty.");
    if n.starts_with("usbserial-") {
        format!("USB seriale (FTDI o Prolific) · {}", &name[name.find('-').map(|i| i + 1).unwrap_or(0)..])
    } else if n.starts_with("usbmodem") || n.starts_with("ttyacm") || n.starts_with("acm") {
        "USB CDC (Arduino, ESP32, modem)".into()
    } else if n.starts_with("slab_usbtouart") || n.contains("cp210") {
        "Silicon Labs CP210x".into()
    } else if n.starts_with("wchusbserial") || n.starts_with("wchusb") {
        "WCH CH340".into()
    } else if n.starts_with("pl2303") {
        "Prolific PL2303".into()
    } else if n.starts_with("ttyusb") {
        "USB seriale".into()
    } else if n.starts_with("bluetooth") {
        "Bluetooth".into()
    } else {
        String::new()
    }
}

/// Devices to show: on macOS the `cu.*` ones (the `tty.*` twin waits for the carrier), without
/// the built-in ones that are never a serial device.
pub fn wanted(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    if cfg!(target_os = "macos") && !name.starts_with("cu.") {
        return false;
    }
    !name.contains("Bluetooth-Incoming-Port") && !name.contains("debug-console") && !name.contains("wlan-debug")
}

enum Io {
    Device(Arc<serial2::SerialPort>),
    Tcp(Arc<std::net::TcpStream>),
}

impl Io {
    fn write_all(&self, b: &[u8]) -> std::io::Result<()> {
        match self {
            Io::Device(p) => p.write_all(b),
            Io::Tcp(s) => (&**s).write_all(b),
        }
    }
    fn read(&self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Io::Device(p) => p.read(buf),
            Io::Tcp(s) => (&**s).read(buf),
        }
    }
    fn device(&self) -> Result<&serial2::SerialPort> {
        match self {
            Io::Device(p) => Ok(p),
            Io::Tcp(_) => bail!("non disponibile su una seriale di rete (TCP)"),
        }
    }
}

struct Handle {
    label: String,
    /// The window that opened it: opening the same port again from that window (reloaded) closes this one.
    window: String,
    /// One sending at a time (with a pause between the bytes they would mix).
    writing: Mutex<()>,
    config: Mutex<Config>,
    io: Io,
    sink: Sink,
    ring: Mutex<Ring>,
    log: Mutex<Option<Log>>,
    closing: AtomicBool,
    ended: AtomicBool,
}

impl Handle {
    fn record(&self, dir: Dir, bytes: &[u8]) {
        let ts = chrono::Utc::now().timestamp_millis();
        self.ring.lock().unwrap().push(ts, dir, bytes);
        if let Some(l) = self.log.lock().unwrap().as_mut() {
            let _ = l.add(ts, dir, bytes);
        }
        (self.sink)(SerialEvent::Data { ts, dir, b64: base64::engine::general_purpose::STANDARD.encode(bytes) });
    }
}

/// An open port, as listed for the window and Claude Code.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPort {
    pub id: String,
    pub label: String,
    pub path: String,
    pub config: String,
    pub open: bool,
    pub log: bool,
}

/// Lines of the modem (only an adapter has them).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lines {
    pub cts: bool,
    pub dsr: bool,
    pub cd: bool,
    pub ri: bool,
}

#[derive(Default)]
pub struct Serials {
    map: Mutex<HashMap<String, Arc<Handle>>>,
}

pub fn list_ports(open: &[String]) -> Result<Vec<PortInfo>> {
    let mut out: Vec<PortInfo> = serial2::SerialPort::available_ports()
        .context("elenco delle porte seriali")?
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| wanted(p))
        .map(|p| PortInfo { hint: describe(&p), open: open.contains(&p), path: p })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    Ok(out)
}

impl Serials {
    /// The paths open (a port is opened by one tab at a time).
    pub fn open_paths(&self) -> Vec<String> {
        self.map.lock().unwrap().values().filter(|h| !h.ended.load(Ordering::Relaxed)).map(|h| h.config.lock().unwrap().path.clone()).collect()
    }

    /// Opens the port (again, same id: the previous one is closed first) and starts reading.
    pub fn open(&self, id: &str, label: &str, window: &str, config: Config, sink: Sink) -> Result<()> {
        config.check()?;
        self.close(id);
        // Left open by this same window before it was reloaded: no tab of it shows it any more.
        let stale: Vec<String> = self.map.lock().unwrap().iter().filter(|(_, h)| h.window == window && h.config.lock().unwrap().path == config.path).map(|(k, _)| k.clone()).collect();
        for k in stale {
            self.close(&k);
        }
        if self.open_paths().contains(&config.path) {
            bail!("{} è già aperta in un'altra scheda", config.path);
        }
        let io = if is_network(&config.path) {
            let addr = std::net::ToSocketAddrs::to_socket_addrs(&config.path).with_context(|| format!("indirizzo {}", config.path))?.next().ok_or_else(|| anyhow!("indirizzo {} non trovato", config.path))?;
            let s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)).with_context(|| format!("connessione a {}", config.path))?;
            s.set_read_timeout(Some(POLL))?;
            let _ = s.set_nodelay(true);
            Io::Tcp(Arc::new(s))
        } else {
            let mut p = serial2::SerialPort::open(&config.path, |mut s: serial2::Settings| {
                config.settings(&mut s)?;
                Ok(s)
            })
            .map_err(|e| open_error(&config.path, e))?;
            p.set_read_timeout(POLL)?;
            p.set_write_timeout(Duration::from_secs(5))?;
            Io::Device(Arc::new(p))
        };
        let h = Arc::new(Handle { label: label.to_string(), window: window.to_string(), writing: Mutex::new(()), config: Mutex::new(config), io, sink, ring: Default::default(), log: Default::default(), closing: AtomicBool::new(false), ended: AtomicBool::new(false) });
        self.map.lock().unwrap().insert(id.to_string(), h.clone());
        std::thread::Builder::new().name(format!("serial-{id}")).spawn(move || read_loop(h))?;
        Ok(())
    }

    fn get(&self, id: &str) -> Result<Arc<Handle>> {
        let h = self.map.lock().unwrap().get(id).cloned().ok_or_else(|| anyhow!("porta seriale non aperta"))?;
        if h.ended.load(Ordering::Relaxed) {
            bail!("la porta seriale è chiusa: riconnettila");
        }
        Ok(h)
    }

    /// `typed`: keys of the terminal, one at a time and possibly a password at a login prompt:
    /// sent, not kept (history, log, Claude Code) nor sent back to the window as a message.
    pub fn write(&self, id: &str, bytes: &[u8], typed: bool) -> Result<()> {
        let h = self.get(id)?;
        let _one = h.writing.lock().unwrap();
        h.io.write_all(bytes).context("invio sulla porta seriale")?;
        if !typed {
            h.record(Dir::Tx, bytes);
        }
        Ok(())
    }

    /// Bytes one at a time with a pause between them (devices with a small buffer).
    pub fn write_slow(&self, id: &str, bytes: &[u8], delay: Duration, typed: bool) -> Result<()> {
        let h = self.get(id)?;
        let _one = h.writing.lock().unwrap();
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 {
                std::thread::sleep(delay);
            }
            h.io.write_all(std::slice::from_ref(b)).context("invio sulla porta seriale")?;
        }
        if !typed {
            h.record(Dir::Tx, bytes);
        }
        Ok(())
    }

    pub fn set_dtr(&self, id: &str, on: bool) -> Result<()> {
        self.get(id)?.io.device()?.set_dtr(on).context("DTR")
    }
    pub fn set_rts(&self, id: &str, on: bool) -> Result<()> {
        self.get(id)?.io.device()?.set_rts(on).context("RTS")
    }
    /// Break for `ms` (Cisco ROM monitor, password recovery).
    pub fn send_break(&self, id: &str, ms: u64) -> Result<()> {
        let h = self.get(id)?;
        let p = h.io.device()?;
        p.set_break(true).context("Break")?;
        std::thread::sleep(Duration::from_millis(ms.clamp(50, 3000)));
        p.set_break(false).context("Break")?;
        Ok(())
    }
    pub fn lines(&self, id: &str) -> Result<Lines> {
        let h = self.get(id)?;
        let p = h.io.device()?;
        Ok(Lines { cts: p.read_cts().unwrap_or(false), dsr: p.read_dsr().unwrap_or(false), cd: p.read_cd().unwrap_or(false), ri: p.read_ri().unwrap_or(false) })
    }
    /// A new speed (or format) without closing the port.
    pub fn reconfigure(&self, id: &str, config: Config) -> Result<()> {
        config.check()?;
        let h = self.get(id)?;
        if h.config.lock().unwrap().path != config.path {
            bail!("per cambiare porta chiudi e riapri");
        }
        // A second handle on the same device (the reader holds the first): the settings are the device's.
        let mut p = h.io.device()?.try_clone()?;
        let mut s = p.get_configuration()?;
        config.settings(&mut s)?;
        p.set_configuration(&s).context("impostazioni della porta")?;
        *h.config.lock().unwrap() = config;
        Ok(())
    }

    /// Starts (`path`) or stops (None) the log to a file of this Mac.
    pub fn log(&self, id: &str, path: Option<&str>, header: &str) -> Result<()> {
        let h = self.get(id)?;
        let mut slot = h.log.lock().unwrap();
        *slot = None;
        if let Some(p) = path {
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(p).with_context(|| format!("apertura di {p}"))?;
            writeln!(file, "--- {header} ---")?;
            *slot = Some(Log { file, line_start: true });
        }
        Ok(())
    }

    pub fn history(&self, id: &str) -> Vec<Chunk> {
        self.map.lock().unwrap().get(id).map(|h| h.ring.lock().unwrap().all()).unwrap_or_default()
    }
    pub fn tail(&self, id: &str, max: usize) -> Result<Vec<Chunk>> {
        let h = self.map.lock().unwrap().get(id).cloned().ok_or_else(|| anyhow!("porta seriale «{id}» non aperta: vedi serial_list"))?;
        let t = h.ring.lock().unwrap().tail(max);
        Ok(t)
    }

    pub fn list(&self) -> Vec<OpenPort> {
        let mut out: Vec<OpenPort> = self
            .map
            .lock()
            .unwrap()
            .iter()
            .map(|(id, h)| {
                let c = h.config.lock().unwrap();
                OpenPort { id: id.clone(), label: h.label.clone(), path: c.path.clone(), config: c.short(), open: !h.ended.load(Ordering::Relaxed), log: h.log.lock().unwrap().is_some() }
            })
            .collect();
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    pub fn close(&self, id: &str) {
        if let Some(h) = self.map.lock().unwrap().remove(id) {
            h.closing.store(true, Ordering::Relaxed);
            if let Io::Tcp(s) = &h.io {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

fn open_error(path: &str, e: std::io::Error) -> anyhow::Error {
    match e.raw_os_error() {
        Some(libc::EBUSY) => anyhow!("{path} è occupata da un altro programma (screen, Arduino IDE, un altro terminale seriale): chiudilo e riprova"),
        Some(libc::ENOENT) | Some(libc::ENXIO) => anyhow!("{path} non c'è più: l'adattatore è scollegato?"),
        Some(libc::EACCES) => anyhow!("{path}: permesso negato"),
        _ => anyhow!("apertura di {path}: {e}"),
    }
}

fn read_loop(h: Arc<Handle>) {
    let mut buf = vec![0u8; 16 * 1024];
    let reason = loop {
        if h.closing.load(Ordering::Relaxed) {
            break String::new();
        }
        match h.io.read(&mut buf) {
            // A timeout is an error (TimedOut): 0 bytes from a ready port is the other end gone.
            Ok(0) => break if matches!(h.io, Io::Tcp(_)) { "il server seriale ha chiuso la connessione".into() } else { "porta chiusa (adattatore scollegato?)".into() },
            Ok(n) => h.record(Dir::Rx, &buf[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => continue,
            Err(e) => break if matches!(h.io, Io::Device(_)) { format!("porta chiusa: {e} (adattatore scollegato?)") } else { format!("connessione interrotta: {e}") },
        }
    };
    h.ended.store(true, Ordering::Relaxed);
    let requested = h.closing.load(Ordering::Relaxed);
    (h.sink)(SerialEvent::Closed { reason: if requested { "chiusa".into() } else { reason }, requested });
}

// ---------- commands ----------

use crate::error::{AppError, CmdResult};
use crate::manager::AppState;
use tauri::State;

const PROFILES: &str = "serial.profiles";

#[tauri::command]
pub async fn serial_ports(state: State<'_, AppState>) -> CmdResult<Vec<PortInfo>> {
    let open = state.serial.open_paths();
    Ok(tauri::async_runtime::spawn_blocking(move || list_ports(&open)).await.map_err(|e| AppError::other(e.to_string()))??)
}

#[tauri::command]
pub async fn serial_open(window: tauri::Window, state: State<'_, AppState>, id: String, label: String, config: Config, channel: tauri::ipc::Channel<SerialEvent>) -> CmdResult<()> {
    // Closed with its window, like the terminals.
    crate::windows::own_term(window.label(), &id);
    let sink: Sink = Arc::new(move |e| {
        let _ = channel.send(e);
    });
    let serial = &state.serial;
    // Opening a TCP server waits for the network (5 s at most): the same as a device, short.
    tokio::task::block_in_place(|| serial.open(&id, &label, window.label(), config, sink))?;
    Ok(())
}

/// Bytes (base64) to the port; with `delay_ms`, one byte at a time. `typed`: keys of the terminal
/// (not kept, see `Serials::write`).
#[tauri::command]
pub async fn serial_write(state: State<'_, AppState>, id: String, b64: String, delay_ms: Option<u64>, typed: Option<bool>) -> CmdResult<()> {
    let typed = typed.unwrap_or(false);
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()).map_err(|e| AppError::other(e.to_string()))?;
    let serial = &state.serial;
    tokio::task::block_in_place(|| match delay_ms.filter(|d| *d > 0) {
        Some(d) => serial.write_slow(&id, &bytes, Duration::from_millis(d.min(1000)), typed),
        None => serial.write(&id, &bytes, typed),
    })?;
    Ok(())
}

/// DTR, RTS (on/off) and Break (milliseconds): only an adapter of this Mac has them.
#[tauri::command]
pub async fn serial_signal(state: State<'_, AppState>, id: String, dtr: Option<bool>, rts: Option<bool>, brk: Option<u64>) -> CmdResult<Lines> {
    let serial = &state.serial;
    tokio::task::block_in_place(|| -> Result<Lines> {
        if let Some(on) = dtr {
            serial.set_dtr(&id, on)?;
        }
        if let Some(on) = rts {
            serial.set_rts(&id, on)?;
        }
        if let Some(ms) = brk {
            serial.send_break(&id, ms)?;
        }
        serial.lines(&id)
    })
    .map_err(Into::into)
}

#[tauri::command]
pub async fn serial_reconfigure(state: State<'_, AppState>, id: String, config: Config) -> CmdResult<()> {
    Ok(state.serial.reconfigure(&id, config)?)
}

#[tauri::command]
pub async fn serial_log(state: State<'_, AppState>, id: String, path: Option<String>, header: Option<String>) -> CmdResult<()> {
    let header = header.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
    Ok(state.serial.log(&id, path.as_deref(), &header)?)
}

#[tauri::command]
pub async fn serial_history(state: State<'_, AppState>, id: String) -> CmdResult<Vec<Chunk>> {
    Ok(state.serial.history(&id))
}

#[tauri::command]
pub async fn serial_close(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state.serial.close(&id);
    Ok(())
}

/// Saved profiles (port or address, settings, quick commands): the window's JSON, kept as is.
#[tauri::command]
pub async fn serial_profiles(state: State<'_, AppState>) -> CmdResult<Vec<serde_json::Value>> {
    Ok(state.store.get_setting(PROFILES).await?.unwrap_or_default())
}

#[tauri::command]
pub async fn serial_profiles_save(state: State<'_, AppState>, profiles: Vec<serde_json::Value>) -> CmdResult<()> {
    Ok(state.store.set_setting(PROFILES, Some(&profiles)).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_format_and_checks() {
        let mut c = Config { path: "/dev/cu.usbserial-A1".into(), baud: 115200, data_bits: 8, parity: "none".into(), stop_bits: 1, flow: "none".into() };
        assert_eq!(c.short(), "115200 8N1");
        c.parity = "even".into();
        c.data_bits = 7;
        c.flow = "rtscts".into();
        assert_eq!(c.short(), "115200 7E1 RTS/CTS");
        assert!(c.check().is_ok());
        c.baud = 10;
        assert!(c.check().is_err());
        let d: Config = serde_json::from_value(serde_json::json!({ "path": "/dev/x" })).unwrap();
        assert_eq!(d.short(), "9600 8N1");
        assert!(is_network("10.0.0.5:4001") && is_network("moxa.lan:950") && !is_network("/dev/cu.usbmodem1") && !is_network("COM3") && !is_network(":80"));
        assert_eq!(Config { path: "moxa:4001".into(), ..d }.short(), "TCP");
    }

    #[test]
    fn hex_both_ways() {
        assert_eq!(parse_hex("02 41 0d").unwrap(), vec![2, 0x41, 0x0d]);
        assert_eq!(parse_hex("0x02,0x41").unwrap(), vec![2, 0x41]);
        assert_eq!(parse_hex("02410D").unwrap(), vec![2, 0x41, 0x0d]);
        assert_eq!(parse_hex("  ").unwrap(), Vec::<u8>::new());
        assert!(parse_hex("0G").is_err() && parse_hex("123").is_err());
        assert_eq!(to_hex(&[2, 0x41, 0x0d]), "02 41 0D");
    }

    #[test]
    fn ports_by_name() {
        assert!(describe("/dev/cu.usbserial-A10KXYZ").contains("A10KXYZ"));
        assert!(describe("/dev/cu.usbmodem14101").contains("Arduino"));
        assert!(describe("/dev/cu.SLAB_USBtoUART").contains("CP210x"));
        assert!(describe("/dev/cu.wchusbserial1420").contains("CH340"));
        assert!(describe("/dev/ttyUSB0").contains("USB"));
        assert_eq!(describe("/dev/cu.something"), "");
        assert!(!wanted("/dev/cu.Bluetooth-Incoming-Port") && !wanted("/dev/cu.debug-console"));
        assert!(wanted("/dev/cu.usbserial-1"));
    }

    #[test]
    fn ring_is_bounded_and_tail_cuts() {
        let mut r = Ring::default();
        r.push(1, Dir::Rx, b"hello ");
        r.push(2, Dir::Tx, b"world");
        let t = r.tail(7);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].bytes, b"o ");
        assert_eq!(t[1].bytes, b"world");
        for i in 0..300 {
            r.push(i, Dir::Rx, &[b'x'; 8192]);
        }
        assert!(r.size <= RING_BYTES && r.all().len() < 300);
    }

    #[test]
    fn log_lines_with_direction() {
        let mut start = true;
        let a = log_text(&mut start, 0, Dir::Rx, b"OK\r\nbo");
        let b = log_text(&mut start, 0, Dir::Rx, b"ot\x02\n");
        let c = log_text(&mut start, 0, Dir::Tx, b"AT+RST\r\n");
        let d = log_text(&mut start, 0, Dir::Rx, b"ready");
        let e = log_text(&mut start, 0, Dir::Tx, b"x");
        let all = format!("{a}{b}{c}{d}{e}");
        let lines: Vec<&str> = all.lines().collect();
        assert_eq!(lines.len(), 5, "{all}");
        assert!(lines[0].ends_with(" < OK"));
        assert!(lines[1].ends_with(" < boot\\x02"));
        assert!(lines[2].ends_with(" > AT+RST"));
        assert!(lines[3].ends_with(" < ready"));
        assert!(lines[4].ends_with(" > x"));
    }

    fn collect() -> (Sink, Arc<Mutex<Vec<SerialEvent>>>) {
        let got: Arc<Mutex<Vec<SerialEvent>>> = Default::default();
        let g = got.clone();
        (Arc::new(move |e| g.lock().unwrap().push(e)), got)
    }

    fn wait(cond: impl Fn() -> bool) {
        for _ in 0..100 {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timeout");
    }

    /// A pair of pseudo terminals stands in for the device: what one end writes, the other reads.
    #[cfg(unix)]
    #[test]
    fn open_read_write_close_on_a_pty() {
        let (dev, ours) = serial2::SerialPort::pair().unwrap();
        // The pair's second end is ours to open by path (as a /dev/cu.* would be).
        let path = std::fs::read_link(format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&ours))).map(|p| p.to_string_lossy().into_owned());
        let Ok(path) = path else { return }; // no /proc (macOS): covered on Linux
        let s = Serials::default();
        let (sink, got) = collect();
        let cfg = Config { path: path.clone(), baud: 115200, data_bits: 8, parity: "none".into(), stop_bits: 1, flow: "none".into() };
        s.open("t1", "prova", "main", cfg.clone(), sink.clone()).unwrap();
        assert!(s.open("t2", "doppia", "main-2", cfg.clone(), sink.clone()).is_err(), "one tab per port");
        dev.write_all(b"ready\r\n").unwrap();
        wait(|| s.history("t1").iter().any(|c| c.dir == Dir::Rx));
        s.write("t1", b"AT\r", false).unwrap();
        // Keys typed in the terminal: sent, not kept.
        s.write("t1", b"secret", true).unwrap();
        let mut buf = [0u8; 16];
        let mut dev = dev;
        dev.set_read_timeout(Duration::from_secs(2)).unwrap();
        let mut got_dev = Vec::new();
        while got_dev.len() < 9 {
            let n = dev.read(&mut buf).unwrap();
            got_dev.extend_from_slice(&buf[..n]);
        }
        assert_eq!(got_dev, b"AT\rsecret");
        assert!(!s.history("t1").iter().any(|c| c.bytes.windows(6).any(|w| w == b"secret")));
        let h = s.history("t1");
        assert_eq!(h.iter().filter(|c| c.dir == Dir::Rx).flat_map(|c| c.bytes.clone()).collect::<Vec<u8>>(), b"ready\r\n");
        assert_eq!(h.last().unwrap().dir, Dir::Tx);
        assert_eq!(s.list()[0].config, "115200 8N1");
        // Log with the time of each line.
        let log = std::env::temp_dir().join(format!("skipper-seriale-{}.log", std::process::id()));
        s.log("t1", Some(log.to_str().unwrap()), "inizio").unwrap();
        dev.write_all(b"temp=21\n").unwrap();
        wait(|| std::fs::read_to_string(&log).unwrap_or_default().contains("< temp=21"));
        s.log("t1", None, "").unwrap();
        let _ = std::fs::remove_file(&log);
        // Speed changed while open.
        s.reconfigure("t1", Config { baud: 9600, ..cfg.clone() }).unwrap();
        assert_eq!(s.list()[0].config, "9600 8N1");
        s.close("t1");
        wait(|| got.lock().unwrap().iter().any(|e| matches!(e, SerialEvent::Closed { requested: true, .. })));
        assert!(s.open_paths().is_empty());
        // Opened again by the same window (reloaded) under a new id: the old opening gives way.
        s.open("t3", "prova", "main", cfg.clone(), sink.clone()).unwrap();
        s.open("t4", "prova", "main", cfg.clone(), sink.clone()).unwrap();
        assert_eq!(s.list().len(), 1);
        // The device goes away (an adapter unplugged): closed, not asked by us.
        got.lock().unwrap().clear();
        drop(dev);
        wait(|| got.lock().unwrap().iter().any(|e| matches!(e, SerialEvent::Closed { requested: false, .. })));
        assert!(s.write("t4", b"x", false).is_err());
        drop(ours);
    }

    #[test]
    fn tcp_serial_server() {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = srv.local_addr().unwrap().to_string();
        let t = std::thread::spawn(move || {
            let (mut c, _) = srv.accept().unwrap();
            c.write_all(b"\x02hi\x03").unwrap();
            let mut b = [0u8; 4];
            c.read_exact(&mut b).unwrap();
            b
        });
        let s = Serials::default();
        let (sink, got) = collect();
        s.open("n", "moxa", "main", Config { path: addr, baud: 9600, data_bits: 8, parity: "none".into(), stop_bits: 1, flow: "none".into() }, sink).unwrap();
        wait(|| !s.history("n").is_empty());
        assert_eq!(s.history("n")[0].bytes, b"\x02hi\x03");
        s.write("n", &parse_hex("01 02 03 04").unwrap(), false).unwrap();
        assert_eq!(t.join().unwrap(), [1, 2, 3, 4]);
        assert!(s.send_break("n", 100).is_err(), "no Break over TCP");
        // The server closed: not asked by us.
        wait(|| got.lock().unwrap().iter().any(|e| matches!(e, SerialEvent::Closed { requested: false, .. })));
        assert!(s.write("n", b"x", false).is_err());
    }
}
