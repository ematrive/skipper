/**
 * The panel a menu bar widget opens (src-tauri/src/menubar_panel.rs): its own window
 * (`menubar-panel`) with the last hour of numbers and the details of the widget.
 */
import { invoke } from "@tauri-apps/api/core";
import type { MenubarTarget, WidgetKind } from "./menubar";

export const PANEL_LABEL = "menubar-panel";
export const PANEL_DATA_EVENT = "menubar:panel";
export const PANEL_SHOW_EVENT = "menubar:panel-show";

export interface SysVolume {
  name: string;
  mount: string;
  total: number;
  avail: number;
}

export interface SysBattery {
  pct: number;
  /** As `pmset` says: charging, discharging, charged, finishing charge, AC attached… */
  state: string;
  onAc: boolean;
  /** `4:32`. */
  remaining: string | null;
}

/** One sample of this Mac (src-tauri/src/sysmon.rs). Fields of the widgets that are off stay at zero. */
export interface SysSample {
  cpu: number;
  cores: number;
  load: [number, number, number];
  memTotal: number;
  memUsed: number;
  memPressure: number | null;
  swapTotal: number;
  swapUsed: number;
  netRx: number;
  netTx: number;
  netRxSession: number;
  netTxSession: number;
  ifaces: { name: string; ipv4: string[] }[];
  volumes: SysVolume[];
  diskRead: number;
  diskWrite: number;
  topCpu: [string, number][];
  topMem: [string, number][];
  battery: SysBattery | null;
  perCore: number[];
  cpuUser: number | null;
  cpuSys: number | null;
  /** `["Performance", 8], ["Efficiency", 2]` on Apple Silicon. */
  coreKinds: [string, number][];
  uptime: number;
  /** With the memory panel open: the split as Monitoraggio Attività does (bytes). */
  memParts: { app: number; wired: number; compressed: number; cache: number; free: number } | null;
  /** With the disk panel open: the apps reading and writing the most (bytes per second). */
  topDisk: { name: string; read: number; write: number }[];
  /** With the network panel open (read by its own thread, src-tauri/src/netprobe.rs). */
  netDetail: NetDetail | null;
  /** The Claude widget's last reading (src-tauri/src/claudeusage.rs), while it is on or its panel open. */
  claude: ClaudeSnapshot | null;
}

/** One limit of `/usage`: «Current session: 12% used · resets Nov 20, 6:20pm». */
export interface ClaudeWindow {
  kind: "session" | "week" | "model" | "other";
  label: string;
  model: string | null;
  pct: number;
  /** As Claude Code writes it. */
  resets: string | null;
  /** Unix ms, when it could be read. */
  resetsAt: number | null;
}

export interface ClaudePeriod {
  /** `24h`, `7d`. */
  span: string;
  requests: number | null;
  sessions: number | null;
  tips: { pct: number; text: string }[];
  top: [string, string][];
}

export interface ClaudeSnapshot {
  usage: { windows: ClaudeWindow[]; activity: ClaudePeriod[]; note: string | null } | null;
  fetched: number | null;
  fault: { code: "missing" | "login" | "format" | "failed"; message: string } | null;
  raw: string | null;
  account: { loggedIn: boolean; authMethod: string | null; plan: string | null; org: string | null } | null;
  status: { indicator: string; description: string; components: { name: string; status: string }[]; incidents: { name: string; impact: string; status: string; url: string | null }[] } | null;
  statusAt: number | null;
  statusError: string | null;
  loading: boolean;
}

export interface NetDetail {
  /** The router (default gateway) and the interface to it. */
  gateway: string | null;
  iface: string | null;
  /** The router's last answer (ms). */
  pingMs: number | null;
  pingLost: boolean;
  publicIp: string | null;
  publicIpFailed: boolean;
  /** Switched off in Impostazioni → Attività in background. */
  publicIpOff: boolean;
  /** Bytes per second, heaviest first. */
  topNet: { name: string; rx: number; tx: number }[];
  /** The apps can be read here (macOS). */
  appsAvailable: boolean;
  /** Two readings made: an empty topNet means nobody is using the network. */
  appsReady: boolean;
}

/** A point of the last hour; a value is missing when its widget was off. */
export interface SysPoint {
  /** Unix ms. */
  t: number;
  cpu?: number;
  user?: number;
  sys?: number;
  load?: number;
  mem?: number;
  swap?: number;
  pressure?: number;
  rx?: number;
  tx?: number;
  rd?: number;
  wr?: number;
  bat?: number;
  /** The router's answer (ms), with the network panel open. */
  ping?: number;
}

export interface PanelState {
  kind: WidgetKind | null;
  history: SysPoint[];
  sample: SysSample | null;
}

export type NetGrade = "green" | "yellow" | "red";
/** Where a slowdown comes from: the router (Wi-Fi, home network) or the line past it. */
export type NetCause = "local" | "internet";

/** A square: one minute, or half an hour (src-tauri/src/netquality.rs). */
export interface NetCell {
  /** Unix ms. */
  start: number;
  minutes: number;
  grade: NetGrade | null;
  cause: NetCause | null;
  rMs: number | null;
  rLoss: number | null;
  iMs: number | null;
  iLoss: number | null;
  measured: number;
  yellow: number;
  red: number;
}

export interface NetQuality {
  enabled: boolean;
  hour: NetCell[];
  day: NetCell[];
  lastRed: number | null;
  lastRedCause: NetCause | null;
  now: NetGrade | null;
  /** The network blocks pings to the Internet: only the router is graded. */
  inetUnmeasurable: boolean;
}

export const panelApi = {
  netQuality: () => invoke<NetQuality>("menubar_netquality"),
  state: () => invoke<PanelState>("menubar_panel_state"),
  resize: (height: number) => invoke<void>("menubar_panel_resize", { height }),
  close: () => invoke<void>("menubar_panel_close"),
  goto: (target: MenubarTarget) => invoke<void>("menubar_panel_goto", { target }),
  preview: (kind: WidgetKind) => invoke<void>("menubar_panel_preview", { kind }),
  claudeRefresh: () => invoke<void>("menubar_claude_refresh"),
};
