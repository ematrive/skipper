/**
 * Navigation shared by the command palette and the workspaces: requests to open a table
 * or a query in a connection's workspace (kept until that workspace is mounted), the
 * tables each workspace has loaded, recent and favourite tables.
 */
import { useSyncExternalStore } from "react";

export interface TableRef {
  connId: string;
  schema: string;
  table: string;
  kind?: "table" | "view";
}

/** `pane`: the side-by-side pane that takes it (the same server shown twice: `<id>~2`). */
export type NavRequest = (
  | ({ type: "table" } & TableRef)
  | { type: "query"; connId: string; sql: string; title?: string }
  /** Files of the connection's SSH server (the «File» tab), optionally in a folder. */
  | { type: "files"; connId: string; path?: string }
  /** Terminal tab: a new terminal in `cwd`, or `command` run in the active one. With
   *  `agentSession`: a new terminal starting an agent (already confirmed), and `firstMessage`
   *  typed into the agent once it reached Skipper. With `typeOnly`: `command` is typed, not run,
   *  in a new terminal (the user checks it and presses Enter). With `artisan` (an app path): the Artisan dialog.
   *  With `tmux`: the tab of that tmux session (attached, or created in `cwd`); an open one is shown. */
  | { type: "terminal"; connId: string; cwd?: string; command?: string; agentSession?: string; firstMessage?: string; braveServer?: string; typeOnly?: boolean; artisan?: string; title?: string; tmux?: string }
  /** Host view of the server; with `disk` the «Spazio su disco» of its fullest disk, with `procs` «CPU e memoria». */
  | { type: "host"; connId: string; disk?: boolean; procs?: boolean }
  /** «Laravel» section of the server. */
  | { type: "laravel"; connId: string }
  /** A SQL resource opened on its «Code e job falliti» or «Migrazioni» tab (schema: the connection's database). */
  | { type: "sqlTab"; connId: string; tab: "queues" | "migrations"; schema?: string }
  /** A Redis resource opened on its «Code» tab. */
  | { type: "redisTab"; connId: string; tab: "queues" }
  /** Docker tool of the server (or of Questo Mac). */
  | { type: "docker"; connId: string }
  /** «Seriale» of Questo Mac (the serial ports). */
  | { type: "serial"; connId: string }
  /** «Connessioni» of Questo Mac. */
  | { type: "connections"; connId: string; blocks?: boolean }
  /** «Tunnel» tool of the server (the menu bar's tunnels). */
  | { type: "tunnels"; connId: string }
  /** API tool of the server, optionally on a saved request. */
  | { type: "api"; connId: string; requestId?: string }
  /** The server's Panoramica (or a resource's view). */
  | { type: "overview"; connId: string }
  /** Testi of «Questo Mac» (connId "local"): open these files, or a new text (with `content`: holding it, named `name`). */
  | { type: "texts"; connId: string; paths?: string[]; create?: boolean; content?: string; name?: string }
) & {
  pane?: string;
  /** Already taken by a view that hosts the workspace itself (a project's tab in «Multitasking»): the shell does not change view. */
  embedded?: boolean;
};

/** Event to the shell (select the workspace) and to the workspaces (consume the request). */
export const NAV_EVENT = "connector:nav";
const pending = new Map<string, NavRequest>();

/** Name of the terminal tab of an agent: «agente - cliente-uno». */
export const agentTabTitle = (server: string) => `agente - ${server}`;

/**
 * A view that hosts workspaces of its own (the tab of a project in «Multitasking») takes the requests
 * for them while it is in front: it returns true when the request is its own, and the shell never
 * sees it. Requests already addressed (`pane`, `embedded`) are not asked again.
 */
let interceptor: ((r: NavRequest) => boolean) | null = null;
export function setNavInterceptor(f: ((r: NavRequest) => boolean) | null) {
  interceptor = f;
}

export function navigate(r: NavRequest) {
  if (!r.pane && !r.embedded && interceptor?.(r)) return;
  pending.set(r.pane ?? r.connId, r);
  window.dispatchEvent(new CustomEvent(NAV_EVENT, { detail: r }));
}

/** The workspace of `connId` takes its pending request, if any. */
/** The request waiting for `connId` (or for a pane id, see NavRequest). */
export function takeNav(connId: string): NavRequest | null {
  const r = pending.get(connId) ?? null;
  pending.delete(connId);
  return r;
}

// ---------- tables loaded by the workspaces ----------

const index = new Map<string, { schema: string; tables: { name: string; kind: "table" | "view" }[] }>();
export function publishTables(connId: string, schema: string, tables: { name: string; kind: "table" | "view" }[]) {
  index.set(connId, { schema, tables });
}
export function forgetTables(connId: string) {
  index.delete(connId);
}
export const loadedTables = () => [...index.entries()].flatMap(([connId, { schema, tables }]) => tables.map((t) => ({ connId, schema, table: t.name, kind: t.kind })));

// ---------- recent and favourite tables (localStorage, best effort) ----------

const RECENT = "connector:recentTables";
const FAV = "connector:favoriteTables";
const listeners = new Set<() => void>();
const read = (k: string): TableRef[] => {
  try {
    return JSON.parse(localStorage.getItem(k) ?? "[]");
  } catch {
    return [];
  }
};
const write = (k: string, v: TableRef[]) => {
  try {
    localStorage.setItem(k, JSON.stringify(v));
  } catch {
    /* not persisted */
  }
  cache = null;
  listeners.forEach((l) => l());
};
const same = (a: TableRef, b: TableRef) => a.connId === b.connId && a.schema === b.schema && a.table === b.table;

export function touchRecent(t: TableRef) {
  write(RECENT, [t, ...read(RECENT).filter((x) => !same(x, t))].slice(0, 30));
}
export function isFavorite(t: TableRef) {
  return read(FAV).some((x) => same(x, t));
}
export function toggleFavorite(t: TableRef) {
  const f = read(FAV);
  write(FAV, f.some((x) => same(x, t)) ? f.filter((x) => !same(x, t)) : [...f, t]);
}

let cache: { recent: TableRef[]; favorites: TableRef[] } | null = null;
export function useTableLists() {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => (cache ??= { recent: read(RECENT), favorites: read(FAV) }),
  );
}

/** Opens a tool of the sidebar (Dashboard, Note…) from anywhere, e.g. the Impostazioni. */
export const OPEN_TOOL_EVENT = "connector:open-tool";
export function openTool(tool: "dashboard" | "notes" | "prompts" | "assistance" | "news" | "passwords" | "procedures" | "multicmd" | "mcp" | "settings") {
  window.dispatchEvent(new CustomEvent(OPEN_TOOL_EVENT, { detail: tool }));
}
