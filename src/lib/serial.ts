/**
 * Serial ports of this Mac («Questo Mac → Seriale», src-tauri/src/serial.rs): USB-serial adapters
 * (`/dev/cu.*`) or serial servers on the network in raw TCP (`host:port`). Profiles, the bytes in
 * and out, and the helpers to show them as text or hex.
 */
import { Channel, invoke } from "@tauri-apps/api/core";

export interface SerialConfig {
  /** `/dev/cu.usbserial-A10K`, or `host:port` for a serial server on the network. */
  path: string;
  baud: number;
  dataBits: 5 | 6 | 7 | 8;
  parity: "none" | "even" | "odd";
  stopBits: 1 | 2;
  flow: "none" | "rtscts" | "xonxoff";
}

export type LineEnding = "none" | "cr" | "lf" | "crlf";

/** How a port is used in the window (kept in the profile with the settings). */
export interface SerialOptions {
  /** Added to what is sent (Enter in the terminal, a message sent as text). */
  lineEnding: LineEnding;
  /** Terminal: a bare LF received goes to the start of the line too (boards that send only \n). */
  lfAsCrLf: boolean;
  /** Terminal: what is sent is shown too (devices that do not echo). */
  echo: boolean;
  view: "terminal" | "messages";
  show: "text" | "hex" | "both";
  /** Messages: a pause longer than this (ms) starts a new message. */
  gapMs: number;
  /** Pause between the bytes sent (ms), for devices with a small buffer. 0 = none. */
  charDelayMs: number;
}

export interface QuickSend {
  name: string;
  data: string;
  hex: boolean;
}

export interface SerialProfile {
  id: string;
  name: string;
  config: SerialConfig;
  opts: SerialOptions;
  quick: QuickSend[];
}

export interface PortInfo {
  path: string;
  /** What the name says about the adapter («FTDI o Prolific», «Silicon Labs CP210x»…). */
  hint: string;
  /** Open in Skipper. */
  open: boolean;
}

export interface ModemLines {
  cts: boolean;
  dsr: boolean;
  cd: boolean;
  ri: boolean;
}

export type SerialEvent = { type: "data"; ts: number; dir: "rx" | "tx"; b64: string } | { type: "closed"; reason: string; requested: boolean };

export interface Chunk {
  ts: number;
  dir: "rx" | "tx";
  bytes: Uint8Array;
}

export const BAUDS = [300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

export const defaultConfig = (path = ""): SerialConfig => ({ path, baud: 9600, dataBits: 8, parity: "none", stopBits: 1, flow: "none" });
export const defaultOptions = (): SerialOptions => ({ lineEnding: "cr", lfAsCrLf: true, echo: false, view: "terminal", show: "text", gapMs: 50, charDelayMs: 0 });

/** `host:port` (a serial server on the network) rather than a device of this Mac. */
export const isNetwork = (path: string) => !path.startsWith("/") && /^[^:]+:\d{1,5}$/.test(path);

/** «9600 8N1», as Serial and the device manuals write it. */
export function shortConfig(c: SerialConfig): string {
  if (isNetwork(c.path)) return "TCP";
  const p = c.parity === "even" ? "E" : c.parity === "odd" ? "O" : "N";
  const flow = c.flow === "rtscts" ? " RTS/CTS" : c.flow === "xonxoff" ? " XON/XOFF" : "";
  return `${c.baud} ${c.dataBits}${p}${c.stopBits}${flow}`;
}

export const ENDING: Record<LineEnding, string> = { none: "", cr: "\r", lf: "\n", crlf: "\r\n" };
export const ENDING_LABEL: Record<LineEnding, string> = { none: "nessuno", cr: "CR (\\r)", lf: "LF (\\n)", crlf: "CR LF" };

export function toB64(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}
export function fromB64(b64: string): Uint8Array {
  const s = atob(b64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}
export const utf8 = (s: string) => new TextEncoder().encode(s);

/** `02 41 0D`, `0x02,0x41`, `02410D` → the bytes; an error message says what is wrong. */
export function parseHex(s: string): Uint8Array {
  const out: number[] = [];
  for (const tok of s.split(/[\s,:;]+/).filter(Boolean)) {
    const t = tok.replace(/^0x/i, "");
    if (!t || t.length % 2 || !/^[0-9a-f]+$/i.test(t)) throw new Error(`esadecimale non valido: «${tok}» (scrivi i byte come 02 41 0D)`);
    for (let i = 0; i < t.length; i += 2) out.push(parseInt(t.slice(i, i + 2), 16));
  }
  return new Uint8Array(out);
}

export const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).toUpperCase().padStart(2, "0")).join(" ");

/** As text, with the control characters visible (␍ ␊, \xNN): a message of a protocol stays readable. */
export function visible(b: Uint8Array): string {
  const text = new TextDecoder("utf-8", { fatal: false }).decode(b);
  let out = "";
  for (const ch of text) {
    const c = ch.codePointAt(0)!;
    if (ch === "\r") out += "␍";
    else if (ch === "\n") out += "␊";
    else if (ch === "\t") out += "\t";
    else if (c < 0x20 || c === 0x7f) out += `\\x${c.toString(16).toUpperCase().padStart(2, "0")}`;
    else out += ch;
  }
  return out;
}

/** What to send: text plus the line ending, or hex. */
export function bytesToSend(input: string, hex: boolean, ending: LineEnding): Uint8Array {
  return hex ? parseHex(input) : utf8(input + ENDING[ending]);
}

export interface Message {
  ts: number;
  dir: "rx" | "tx";
  bytes: Uint8Array;
}

const MAX_MESSAGE = 4096;

/**
 * Chunks as messages: one sending is one message; what arrives is one message until a line ends,
 * a pause longer than `gapMs`, or the direction changes.
 */
export function toMessages(chunks: Chunk[], gapMs: number): Message[] {
  const out: Message[] = [];
  let cur: { ts: number; last: number; dir: "rx" | "tx"; parts: number[] } | null = null;
  const flush = () => {
    if (cur && cur.parts.length) out.push({ ts: cur.ts, dir: cur.dir, bytes: new Uint8Array(cur.parts) });
    cur = null;
  };
  for (const c of chunks) {
    if (c.dir === "tx") {
      flush();
      out.push({ ts: c.ts, dir: "tx", bytes: c.bytes });
      continue;
    }
    if (cur && c.ts - cur.last > gapMs) flush();
    for (const b of c.bytes) {
      if (!cur) cur = { ts: c.ts, last: c.ts, dir: "rx", parts: [] };
      cur.parts.push(b);
      if (b === 0x0a || cur.parts.length >= MAX_MESSAGE) flush();
    }
    if (cur) (cur as { last: number }).last = c.ts;
  }
  flush();
  return out;
}

export const timeLabel = (ts: number) => {
  const d = new Date(ts);
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
};

export const serialApi = {
  ports: () => invoke<PortInfo[]>("serial_ports"),
  open: (id: string, label: string, config: SerialConfig, onEvent: (e: SerialEvent) => void) => {
    const channel = new Channel<SerialEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("serial_open", { id, label, config, channel });
  },
  /** `typed`: keys of the terminal, sent but not kept (history, log, Claude Code) nor sent back as a message. */
  write: (id: string, bytes: Uint8Array, delayMs = 0, typed = false) => invoke<void>("serial_write", { id, b64: toB64(bytes), delayMs: delayMs || null, typed }),
  signal: (id: string, s: { dtr?: boolean; rts?: boolean; brk?: number }) => invoke<ModemLines>("serial_signal", { id, dtr: s.dtr ?? null, rts: s.rts ?? null, brk: s.brk ?? null }),
  reconfigure: (id: string, config: SerialConfig) => invoke<void>("serial_reconfigure", { id, config }),
  log: (id: string, path: string | null, header?: string) => invoke<void>("serial_log", { id, path, header: header ?? null }),
  close: (id: string) => invoke<void>("serial_close", { id }),
  profiles: () => invoke<SerialProfile[]>("serial_profiles"),
  saveProfiles: (profiles: SerialProfile[]) => invoke<void>("serial_profiles_save", { profiles }),
};
