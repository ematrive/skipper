import { isMainWindow } from "./window";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import type { DashboardCheck } from "./api";

export type Level = "ok" | "warn" | "bad";

export interface MonitorSettings {
  /** Watched connection ids; null = production connections tagged «sinlog». */
  ids: string[] | null;
  /** Minutes between rounds; 0 = off. */
  intervalMin: number;
  keepInTray: boolean;
  notify: boolean;
  /** id → unix seconds until which notifications are muted. */
  snooze: Record<string, number>;
  /** Server id → maintenance (no judging, no notifications) until a time. */
  maintenance: Record<string, Maintenance>;
  ntfy: NtfySettings;
  netbird: NetbirdSettings;
  gchat: GchatSettings;
}

/** Events this Mac publishes in the Google Chat spaces of the workspaces. */
export interface GchatSettings {
  /** «Questo Mac pubblica su Google Chat». */
  enabled: boolean;
  problems: boolean;
  recovered: boolean;
  disk: boolean;
  brave: boolean;
  maintenance: boolean;
}

export interface Maintenance {
  /** Unix seconds. */
  until: number;
  note: string;
  /** Start of a maintenance planned in the calendar (unix seconds); absent = already started. */
  from?: number;
  /** Event of the maintenance calendar. */
  event?: string;
}

export interface NtfySettings {
  /** «Questo Mac pubblica su ntfy». */
  enabled: boolean;
  url: string;
  problems: boolean;
  recovered: boolean;
  disk: boolean;
  brave: boolean;
  maintenance: boolean;
  /** The topic of the personal dashboards' alerts (empty: not on ntfy). */
  boardsTopic?: string;
}

export interface NetbirdSettings {
  enabled: boolean;
  url: string;
}

export interface PeerInfo {
  name: string;
  ip: string;
  connected: boolean;
  lastSeen: string | null;
  os: string;
  version: string;
  /** The peer's login expired: it is off NetBird until someone logs in again on the server. */
  loginExpired: boolean;
}

/** A peer as the NetBird client of this Mac sees it. */
export interface LocalPeer {
  fqdn: string;
  ip: string;
  /** Connected, Idle (lazy connection: not an error), Connecting. */
  status: string;
  since: string | null;
  /** P2P or Relayed. */
  connectionType: string;
  latencyMs: number | null;
}

/** The NetBird client of this Mac (`netbird status --json`). */
export interface LocalStatus {
  found: boolean;
  running: boolean;
  daemonStatus: string;
  managementUrl: string;
  managementConnected: boolean;
  managementError: string;
  ip: string;
  fqdn: string;
  version: string;
  peersTotal: number;
  peersConnected: number;
  peers: LocalPeer[];
  error: string;
  /** Why this Mac cannot reach the customers through NetBird, null when fine. */
  problem: string | null;
}

export interface NetbirdPeerView {
  api: PeerInfo | null;
  /** API on with a token: `api: null` then means no peer matches. */
  apiOn: boolean;
  local: LocalPeer | null;
}

/** A server whose host is checked once per round, for its monitored resources. */
export interface WatchedServer {
  id: string;
  name: string;
  group: string;
  production: boolean;
}

export interface MonitorEntry {
  check: DashboardCheck;
  /** Unix seconds. */
  at: number;
  confirmed: Level | null;
  diskFullDays: number | null;
  netbird: PeerInfo | null;
}

export interface MonitorStatus {
  settings: MonitorSettings;
  watched: string[];
  entries: Record<string, MonitorEntry>;
  running: boolean;
  lastRound: number | null;
  networkOutage: boolean;
  /** Saved API requests checked by the monitor (watched while their check is on). */
  apiChecks: ApiCheck[];
  /** Hosts checked once per server (their ids are in `watched` too). */
  servers: WatchedServer[];
  ntfyToken: boolean;
  netbirdToken: boolean;
}

export interface ApiCheck {
  id: string;
  serverId: string;
  serverName: string;
  group: string;
  production: boolean;
  name: string;
  method: string;
  url: string;
}

export interface HealthSample {
  ts: number;
  level: Level;
  latencyMs: number | null;
  diskPct: number | null;
  loadPerCpu: number | null;
  memAvailPct: number | null;
  redisMemPct: number | null;
  jobsPending: number | null;
  failed24h: number | null;
}

export const monitorApi = {
  status: () => invoke<MonitorStatus>("monitor_status"),
  setSettings: (settings: MonitorSettings) => invoke<void>("monitor_set_settings", { settings }),
  runNow: (ids?: string[]) => invoke<void>("monitor_run_now", { ids: ids ?? null }),
  history: (id: string, hours: number) => invoke<HealthSample[]>("health_history", { id, hours }),
  /** Worst level per hour: [hour start (unix s), 0 ok / 1 warn / 2 bad]; a server id includes its resources. */
  levels: (id: string, days: number) => invoke<[number, number][]>("health_levels", { id, days }),
  /** Stores the ntfy / NetBird token in the keychain ("" forgets it). */
  setToken: (kind: "ntfy" | "netbird", token: string) => invoke<void>("monitor_set_token", { kind, token }),
  ntfyTest: (topic: string) => invoke<void>("ntfy_test", { topic }),
  /** Workspaces with a Google Chat webhook ("" = default space). */
  gchatWebhooks: () => invoke<string[]>("gchat_webhooks"),
  gchatSetWebhook: (group: string, url: string) => invoke<string[]>("gchat_set_webhook", { group, url }),
  gchatTest: (group: string) => invoke<void>("gchat_test", { group }),
  netbirdPeers: () => invoke<PeerInfo[] | null>("netbird_peers"),
  netbirdPeer: (serverId: string) => invoke<NetbirdPeerView>("netbird_peer", { serverId }),
  /** The NetBird client of this Mac; `force: false` accepts a reading up to 15 s old. */
  netbirdLocal: (force = true) => invoke<LocalStatus>("netbird_local", { force }),
  notifyIfBackground: (title: string, body: string) => invoke<boolean>("notify_if_background", { title, body }).catch(() => false),
  /** The same for a backend event that reaches every window (⌘⇧N): sent by the main one only, once. */
  notifyEventIfBackground: (title: string, body: string) => (isMainWindow() ? invoke<boolean>("notify_if_background", { title, body }).catch(() => false) : Promise.resolve(false)),
};

let status: MonitorStatus | null = null;
const listeners = new Set<() => void>();
let started = false;

export async function refreshMonitor() {
  try {
    status = await monitorApi.status();
  } catch {
    return;
  }
  listeners.forEach((l) => l());
}

function start() {
  if (started) return;
  started = true;
  void refreshMonitor();
  void listen("monitor:update", () => void refreshMonitor()).catch(() => {});
}

/** Live status of the background monitor (null until the first answer). */
export function useMonitor(): MonitorStatus | null {
  start();
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => status,
  );
}

export async function updateMonitorSettings(patch: Partial<MonitorSettings>) {
  if (!status) await refreshMonitor();
  if (!status) return;
  await monitorApi.setSettings({ ...status.settings, ...patch });
  await refreshMonitor();
}

/** Adds or removes a connection from the watched ones (materializing the default list on first change). */
export async function setWatched(id: string, on: boolean) {
  if (!status) await refreshMonitor();
  if (!status) return;
  const ids = new Set(status.settings.ids ?? status.watched);
  if (on) ids.add(id);
  else ids.delete(id);
  await updateMonitorSettings({ ids: [...ids] });
}

/** Mutes the notifications of a connection for `hours` (0 = unmute). */
export async function snooze(id: string, hours: number) {
  if (!status) await refreshMonitor();
  if (!status) return;
  const s = { ...status.settings.snooze };
  if (hours > 0) s[id] = Math.floor(Date.now() / 1000) + hours * 3600;
  else delete s[id];
  await updateMonitorSettings({ snooze: s });
}

/** Puts a server under maintenance for `hours` (0 = end it now). */
export async function setMaintenance(serverId: string, hours: number, note = "") {
  if (!status) await refreshMonitor();
  if (!status) return;
  const m = { ...status.settings.maintenance };
  if (hours > 0) m[serverId] = { until: Math.floor(Date.now() / 1000) + Math.round(hours * 3600), note };
  else delete m[serverId];
  await updateMonitorSettings({ maintenance: m });
}

/** Maintenance running on a server, if any. */
export function maintenanceOf(s: MonitorStatus | null, serverId: string): Maintenance | null {
  const m = s?.settings.maintenance?.[serverId];
  const now = Date.now() / 1000;
  return m && m.until > now && (m.from ?? 0) <= now ? m : null;
}

/** Maintenance planned in the calendar and not started yet, if any. */
export function plannedMaintenanceOf(s: MonitorStatus | null, serverId: string): Maintenance | null {
  const m = s?.settings.maintenance?.[serverId];
  return m && m.from != null && m.from > Date.now() / 1000 ? m : null;
}

/** Level to show for a connection: the confirmed one for watched connections, else the last check. */
export function shownLevel(e: MonitorEntry | undefined): Level | null {
  if (!e) return null;
  return e.confirmed ?? e.check.level;
}

/** System notification for something long that finished while the user was elsewhere. */
export function notifyLong(startedAt: number, title: string, body: string, minMs = 20_000) {
  if (Date.now() - startedAt >= minMs) void monitorApi.notifyIfBackground(title, body);
}
