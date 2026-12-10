/**
 * «Tunnel» of a server: ports of devices in the customer's network (RDP, Node-RED, web panels)
 * forwarded to a fixed port of this computer through the server's SSH session. The list is
 * part of the server (shared with the team); which ones are on lives in the backend, until
 * they are switched off or Skipper quits.
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, withHostKeyPrompt, type ServerConfig } from "./api";
import { notify } from "./notify";
import { reloadWebPages, webApi } from "./webpages";

export type TunnelKind = "http" | "https" | "tcp";

export interface TunnelDef {
  /** Empty for a new one: the backend gives it an id. */
  id: string;
  label: string;
  remoteHost: string;
  remotePort: number;
  /** Port of this computer (127.0.0.1). */
  localPort: number;
  kind: TunnelKind;
}

export interface ActiveTunnel {
  serverId: string;
  serverName: string;
  tunnelId: string;
  label: string;
  remoteHost: string;
  remotePort: number;
  localPort: number;
  kind: TunnelKind;
  startedAt: number;
  /** Connections open now, and since the start. */
  connections: number;
  total: number;
  sent: number;
  received: number;
  /** Unix time of the last connection (0 = none yet). */
  lastUsed: number;
  lastError: string | null;
}

export const KIND_LABEL: Record<TunnelKind, string> = { http: "Web (http)", https: "Web (https)", tcp: "Altro (RDP, MQTT…)" };

export const tunnelApi = {
  list: () => invoke<ActiveTunnel[]>("tunnel_list"),
  start: (serverId: string, tunnelId: string) => invoke<ActiveTunnel>("tunnel_start", { serverId, tunnelId }),
  stop: (serverId: string, tunnelId: string) => invoke<void>("tunnel_stop", { serverId, tunnelId }),
  /** The server's tunnels, or all of them without `serverId`. */
  stopAll: (serverId?: string) => invoke<void>("tunnel_stop_all", { serverId: serverId ?? null }),
  freePort: (from: number) => invoke<number | null>("tunnel_free_port", { from }),
  save: (serverId: string, tunnels: TunnelDef[], baseRev?: string, force = false) => invoke<ServerConfig>("server_tunnels_save", { serverId, tunnels, baseRev, force }),
};

/** Port of a device for the kind chosen (the local port starts the same, as in tunnels.conf). */
export const DEFAULT_PORT: Record<TunnelKind, number> = { http: 80, https: 443, tcp: 3389 };

/** Guesses the kind from the device's port: 80/1880/8080… web, 443/8443 https, the rest «altro». */
export function guessKind(port: number): TunnelKind {
  if ([443, 8443, 9443].includes(port)) return "https";
  if ([80, 81, 1880, 3000, 5000, 8000, 8080, 8081, 8088, 8888, 9000].includes(port)) return "http";
  return "tcp";
}

export const addressOf = (t: { localPort: number }) => `127.0.0.1:${t.localPort}`;
export const urlOf = (t: { localPort: number; kind: TunnelKind }) => `${t.kind === "https" ? "https" : "http"}://127.0.0.1:${t.localPort}/`;
export const isWeb = (k: TunnelKind) => k === "http" || k === "https";

// ---------- Shared state: tunnels on ----------

let active: ActiveTunnel[] = [];
const subs = new Set<() => void>();
let started = false;
let timer: number | undefined;

async function refresh() {
  try {
    active = await tunnelApi.list();
  } catch {
    return; // outside Tauri
  }
  subs.forEach((f) => f());
  // Traffic counters move while some are on: polled every few seconds, only then.
  window.clearTimeout(timer);
  if (active.length > 0 && subs.size > 0) timer = window.setTimeout(() => void refresh(), 3000);
}

function start() {
  if (started) return;
  started = true;
  void refresh();
  void listen("tunnels:changed", () => void refresh()).catch(() => {});
}

function subscribe(f: () => void) {
  start();
  subs.add(f);
  if (subs.size === 1 && active.length > 0) void refresh();
  return () => {
    subs.delete(f);
  };
}

/** Tunnels switched on (all servers). */
export function useActiveTunnels(): ActiveTunnel[] {
  return useSyncExternalStore(subscribe, () => active);
}

export const isOn = (list: ActiveTunnel[], serverId: string, tunnelId: string) => list.find((t) => t.serverId === serverId && t.tunnelId === tunnelId);

/** Switches a tunnel on (if it isn't) and tells why when it can't. A server never reached
 *  before (one just synced from the team) asks first to trust its host key. */
export async function ensureOn(serverId: string, t: TunnelDef): Promise<boolean> {
  try {
    await withHostKeyPrompt(() => tunnelApi.start(serverId, t.id));
    void refresh();
    return true;
  } catch (e) {
    notify(`Tunnel «${t.label || addressOf(t)}»: ${errText(e)}`, "err");
    return false;
  }
}

function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

export async function openInBrowser(serverId: string, t: TunnelDef) {
  if (await ensureOn(serverId, t)) await openUrl(urlOf(t));
}

/** Event to App: show the web page with this id (a tunnel opened «in Skipper»). */
export const OPEN_WEB_EVENT = "connector:open-web";

/**
 * «Apri in Skipper»: a web page of the server for the tunnel's address (created the first
 * time, then reused: it keeps zoom and saved logins), shown like the other pages.
 */
export async function openInSkipper(server: { id: string; name: string }, t: TunnelDef) {
  if (!(await ensureOn(server.id, t))) return;
  try {
    const url = urlOf(t);
    const pages = await webApi.list();
    const same = (u: string) => u.replace(/\/$/, "") === url.replace(/\/$/, "");
    // Only a page of this server: two servers may use the same port for different devices.
    let page = pages.find((p) => same(p.url) && p.serverId === server.id);
    if (!page) {
      page = await webApi.save({ name: `${server.name} · ${t.label || addressOf(t)}`, url, serverId: server.id });
      await reloadWebPages();
    }
    window.dispatchEvent(new CustomEvent(OPEN_WEB_EVENT, { detail: page.id }));
  } catch (e) {
    notify(errText(e), "err");
  }
}

/**
 * The tunnel behind a saved web page (one made by «In Skipper»: same server, its address on
 * 127.0.0.1), switched on before the page is shown; or the Node-RED resource of the server on
 * that port (its editor's page), opened. True when there is none or it is on.
 */
export async function ensurePageTunnel(page: { url: string; serverId?: string | null }, servers: ServerConfig[]): Promise<boolean> {
  const m = /^(https?):\/\/127\.0\.0\.1:(\d+)(\/|$)/.exec(page.url);
  if (!m || !page.serverId) return true;
  const port = Number(m[2]);
  const server = servers.find((s) => s.id === page.serverId);
  const t = server?.tunnels?.find((x) => x.localPort === port && isWeb(x.kind));
  if (!server) return true;
  if (t) return isOn(active, server.id, t.id) ? true : ensureOn(server.id, t);
  const nr = (await api.listConnections().catch(() => [])).find((c) => c.serverId === server.id && c.kind === "nodered" && c.nodered?.localPort === port);
  if (!nr) return true;
  try {
    await withHostKeyPrompt(() => api.openConnection(nr.id));
    return true;
  } catch (e) {
    notify(`Node-RED «${nr.name}»: ${errText(e)}`, "err");
    return false;
  }
}

export async function copyAddress(t: TunnelDef) {
  try {
    await navigator.clipboard.writeText(isWeb(t.kind) ? urlOf(t) : addressOf(t));
    notify(`Copiato ${isWeb(t.kind) ? urlOf(t) : addressOf(t)}`, "info", { key: "tunnel-copy" });
  } catch (e) {
    notify(errText(e), "err");
  }
}

/** Bytes as «12 kB», «3,4 MB». */
export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const u = ["kB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString("it", { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u[i]}`;
}
