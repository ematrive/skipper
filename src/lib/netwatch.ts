/**
 * «Connessioni» of Questo Mac: the network connections of each app, read by the backend with
 * nettop (src-tauri/src/netwatch.rs), with the history and the alerts for new ones.
 */
import { invoke } from "@tauri-apps/api/core";

/** «out»: opened by the app; «in»: accepted on a port it listens on; «listen»: an open port. */
export type NetDir = "out" | "in" | "listen";

export interface NetConn {
  app: string;
  pid: number;
  /** TCP, UDP, QUIC. */
  proto: string;
  v6: boolean;
  /** Tells apart sockets otherwise identical (the same port on two interfaces). */
  n: number;
  dir: NetDir;
  localIp: string | null;
  localPort: number | null;
  remoteIp: string | null;
  remotePort: number | null;
  /** The remote address's name (reverse DNS), once looked up. */
  host: string | null;
  iface: string;
  state: string;
  bytesIn: number;
  bytesOut: number;
  /** Bytes per second. */
  rx: number;
  tx: number;
  loopback: boolean;
  netbird: boolean;
  /** When the app first had this destination (unix seconds); null if not recorded (loopback). */
  firstSeen: number | null;
  /** The app's .app (or executable), for the application firewall. */
  exe: string | null;
  /** Open toward an address a block applied should stop: the block isn't working (rule id). */
  leak: string | null;
}

export interface NetHistRow {
  app: string;
  dir: NetDir;
  proto: string;
  remote: string;
  port: number;
  host: string | null;
  firstSeen: number;
  lastSeen: number;
  bytesIn: number;
  bytesOut: number;
}

export interface NetwatchSettings {
  alerts: boolean;
  learnSince: number | null;
  muted: string[];
}

export interface NetwatchState {
  settings: NetwatchSettings;
  available: boolean;
  /** While the alerts learn: when they start (unix seconds). */
  learningUntil: number | null;
  /** The oldest destination in the history (unix seconds): «nuova» means something a day after. */
  historySince: number | null;
}

export const netwatchApi = {
  snapshot: () => invoke<NetConn[]>("netwatch_snapshot"),
  history: (search: string, limit = 1000) => invoke<NetHistRow[]>("netwatch_history", { search, limit }),
  settings: () => invoke<NetwatchState>("netwatch_settings"),
  setSettings: (settings: NetwatchSettings) => invoke<NetwatchState>("netwatch_set_settings", { settings }),
};
