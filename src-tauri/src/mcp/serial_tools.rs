//! Claude Code and the serial ports open in «Questo Mac → Seriale» (`crate::serial`): it lists
//! them and reads what went through (masked) with «Vede cosa hai aperto»; it proposes bytes to
//! send with «Propone modifiche», sent only when the user approves them in Skipper.
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::propose::{self, PreviewItem, Proposal};
use super::Host;
use crate::serial::{self, Dir};

/// Who asks, in the dialog (`AGENT_NAMES` in `src/lib/api.ts`).
const AGENT: &str = "Claude Code esterno";
const READ_DEFAULT: usize = 4_000;
const READ_MAX: usize = 20_000;
const SEND_MAX: usize = 4_096;
/// After an approved sending, how long the answer of the device is awaited.
const ANSWER: Duration = Duration::from_millis(1500);

pub fn read_definitions() -> Vec<Value> {
    let ro = json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    vec![
        json!({
            "name": "serial_list",
            "title": "Porte seriali aperte",
            "description": "The serial ports the user has open in Skipper («Questo Mac → Seriale»): USB-serial adapters of this Mac or serial servers on the network. Id, name, device or address, settings (e.g. 9600 8N1). Read one with `serial_read`.",
            "inputSchema": { "type": "object", "properties": {}, "required": [], "additionalProperties": false },
            "annotations": ro,
        }),
        json!({
            "name": "serial_read",
            "title": "Leggi una porta seriale",
            "description": "The last bytes received («<») and sent («>») on a serial port open in Skipper, oldest first, each line with its time. `format`: `text` (default; bytes that are not text as \\xNN, personal data and secrets masked) or `hex` (the raw bytes, not masked). Keys the user types in the terminal are not kept, only what the device sends back. Only reads: to send use `serial_send`.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "From `serial_list`." },
                "bytes": { "type": "integer", "description": "How many of the last bytes (default 4000, at most 20000)." },
                "format": { "type": "string", "enum": ["text", "hex"] }
            }, "required": ["id"], "additionalProperties": false },
            "annotations": ro,
        }),
    ]
}

pub fn send_definition() -> Value {
    json!({
        "name": "serial_send",
        "title": "Proponi un invio sulla seriale",
        "description": "Proposes bytes to send on a serial port open in Skipper (a command to a device console, an AT command, a binary request). Nothing is sent now: the user sees the text, the exact bytes in hex and your reason, and approves or rejects. The call waits for the decision (up to 10 minutes); when sent, it returns what the device answered in the following 1.5 seconds (read more later with `serial_read`). Give `text` (with `line_ending`) or `hex`, not both.",
        "inputSchema": { "type": "object", "properties": {
            "id": { "type": "string", "description": "From `serial_list`." },
            "text": { "type": "string", "description": "Text to send, e.g. `show interfaces`." },
            "line_ending": { "type": "string", "enum": ["none", "cr", "lf", "crlf"], "description": "Added after `text` (default cr, the Enter of a console)." },
            "hex": { "type": "string", "description": "Bytes in hex instead of text, e.g. `01 03 00 00 00 0A C5 CD`." },
            "reason": { "type": "string", "description": "Why, in the user's language: the user reads it before approving." }
        }, "required": ["id", "reason"], "additionalProperties": false },
        "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false },
    })
}

/// What was read, line by line: `HH:MM:SS.mmm < text` (as the log file).
pub fn render(chunks: &[serial::Chunk], hex: bool) -> String {
    if hex {
        let mut out = String::new();
        let mut last: Option<Dir> = None;
        for c in chunks {
            if last != Some(c.dir) {
                if last.is_some() {
                    out.push('\n');
                }
                out.push_str(if c.dir == Dir::Rx { "< " } else { "> " });
            } else {
                out.push(' ');
            }
            out.push_str(&serial::to_hex(&c.bytes));
            last = Some(c.dir);
        }
        return out;
    }
    let mut start = true;
    chunks.iter().map(|c| serial::log_text(&mut start, c.ts, c.dir, &c.bytes)).collect()
}

/// The bytes asked: text plus its line ending, or hex.
pub fn bytes_of(args: &Value) -> Result<Vec<u8>> {
    let text = args.get("text").and_then(Value::as_str);
    let hex = args.get("hex").and_then(Value::as_str).filter(|h| !h.trim().is_empty());
    let out = match (text, hex) {
        (Some(_), Some(_)) => bail!("dai `text` oppure `hex`, non tutti e due"),
        (None, None) => bail!("manca `text` o `hex`"),
        (None, Some(h)) => serial::parse_hex(h)?,
        (Some(t), None) => {
            let end: &[u8] = match args.get("line_ending").and_then(Value::as_str).unwrap_or("cr") {
                "none" => b"",
                "lf" => b"\n",
                "crlf" => b"\r\n",
                _ => b"\r",
            };
            [t.as_bytes(), end].concat()
        }
    };
    if out.is_empty() {
        bail!("niente da inviare");
    }
    if out.len() > SEND_MAX {
        bail!("troppi byte ({}), al massimo {SEND_MAX}", out.len());
    }
    Ok(out)
}

/// How the bytes look as text in the dialog: control characters visible.
fn shown(bytes: &[u8]) -> String {
    let mut out = String::new();
    for ch in String::from_utf8_lossy(bytes).chars() {
        match ch {
            '\r' => out.push('␍'),
            '\n' => out.push('␊'),
            '\t' => out.push('\t'),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub async fn call<H: Host>(host: &H, name: &str, args: &Value) -> Result<String> {
    let state = host.state();
    match name {
        "serial_list" => {
            let list = state.serial.list();
            if list.is_empty() {
                return Ok("Nessuna porta seriale aperta in Skipper (Questo Mac → Seriale).".into());
            }
            Ok(json!({ "ports": list.iter().map(|p| json!({ "id": p.id, "name": crate::sinlog::logs::mask(&p.label), "port": p.path, "settings": p.config, "open": p.open })).collect::<Vec<_>>() }).to_string())
        }
        "serial_read" => {
            let id = super::assistant::arg(args, "id").ok_or_else(|| anyhow!("manca `id`: vedi serial_list"))?;
            let max = args.get("bytes").and_then(Value::as_u64).map(|n| n as usize).unwrap_or(READ_DEFAULT).clamp(1, READ_MAX);
            let hex = args.get("format").and_then(Value::as_str) == Some("hex");
            let chunks = state.serial.tail(id, max)?;
            if chunks.is_empty() {
                return Ok("Ancora niente su questa porta.".into());
            }
            let out = render(&chunks, hex);
            Ok(if hex { out } else { crate::sinlog::logs::mask(&out) })
        }
        "serial_send" => {
            let id = super::assistant::arg(args, "id").ok_or_else(|| anyhow!("manca `id`: vedi serial_list"))?;
            let reason = super::assistant::arg(args, "reason").unwrap_or_default().trim().to_string();
            let bytes = bytes_of(args)?;
            let port = state.serial.list().into_iter().find(|p| p.id == id && p.open).ok_or_else(|| anyhow!("porta seriale «{id}» non aperta: vedi serial_list"))?;
            let proposal = Proposal {
                id: uuid::Uuid::new_v4().to_string(),
                session: state.agents.external_session_id().await.unwrap_or_else(|| "flotta-esterno".into()),
                server_id: crate::localenv::LOCAL_ID.into(),
                server_name: "Questo Mac".into(),
                production: false,
                agent: AGENT.into(),
                resource: format!("{} · {} · {}", port.label, port.path, port.config),
                resource_id: id.to_string(),
                db_kind: None,
                kind: "serial".into(),
                reason: reason.clone(),
                schema: None,
                db: None,
                items: vec![PreviewItem { text: shown(&bytes), count: Some(bytes.len() as u64), before: None, note: Some(serial::to_hex(&bytes)) }],
                created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            };
            let d = propose::wait_for(host, &proposal, propose::WAIT).await.map_err(|e| anyhow!(e.replace("la modifica", "l'invio")))?;
            if !d.approve {
                let n = propose::not_approved(&d, "", "non è stato inviato niente");
                return Ok(if n.reply { n.text } else { format!("L'utente ha rifiutato l'invio{}. Non è stato inviato niente.", n.why.map(|r| format!(": {r}")).unwrap_or_default()) });
            }
            let from = chrono::Utc::now().timestamp_millis();
            let serial = &state.serial;
            tokio::task::block_in_place(|| serial.write(id, &bytes, false))?;
            tokio::time::sleep(ANSWER).await;
            let answer: Vec<serial::Chunk> = state.serial.tail(id, READ_MAX)?.into_iter().filter(|c| c.dir == Dir::Rx && c.ts >= from).collect();
            Ok(if answer.is_empty() {
                format!("Inviati {} byte. Nessuna risposta nei primi {} secondi (leggi più tardi con serial_read).", bytes.len(), ANSWER.as_secs_f32())
            } else {
                format!("Inviati {} byte. Risposta del dispositivo:\n{}", bytes.len(), crate::sinlog::logs::mask(&render(&answer, false)))
            })
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_from_text_or_hex() {
        assert_eq!(bytes_of(&json!({ "text": "show ver" })).unwrap(), b"show ver\r");
        assert_eq!(bytes_of(&json!({ "text": "AT", "line_ending": "crlf" })).unwrap(), b"AT\r\n");
        assert_eq!(bytes_of(&json!({ "text": "x", "line_ending": "none" })).unwrap(), b"x");
        assert_eq!(bytes_of(&json!({ "hex": "01 03 00 0A" })).unwrap(), vec![1, 3, 0, 10]);
        assert!(bytes_of(&json!({ "text": "a", "hex": "01" })).is_err());
        assert!(bytes_of(&json!({})).is_err());
        assert!(bytes_of(&json!({ "text": "", "line_ending": "none" })).is_err());
        assert!(bytes_of(&json!({ "hex": "zz" })).is_err());
        assert_eq!(shown(b"AT\r\n\x02"), "AT␍␊\\x02");
    }

    #[test]
    fn read_as_lines_or_hex() {
        let c = |dir, b: &[u8]| serial::Chunk { ts: 0, dir, bytes: b.to_vec() };
        let chunks = vec![c(Dir::Tx, b"AT\r"), c(Dir::Rx, b"\r\nOK\r\n")];
        let t = render(&chunks, false);
        assert!(t.contains(" > AT") && t.contains(" < OK"), "{t}");
        assert_eq!(render(&chunks, true), "> 41 54 0D\n< 0D 0A 4F 4B 0D 0A");
    }

    #[test]
    fn only_with_the_switches() {
        use super::super::external_tools::{definitions, Allowed};
        let off = Allowed::default();
        assert!(!off.has("serial_read") && !off.has("serial_send"));
        let read = Allowed { context: true, ..Default::default() };
        assert!(read.has("serial_list") && read.has("serial_read") && !read.has("serial_send"));
        let send = Allowed { propose: true, ..Default::default() };
        assert!(send.has("serial_send") && !send.has("serial_read"));
        assert!(definitions(send).iter().any(|t| t["name"] == "serial_send"));
        assert!(definitions(read).iter().filter(|t| t["name"].as_str().unwrap().starts_with("serial_")).all(|t| t["annotations"]["readOnlyHint"] == true));
    }
}
