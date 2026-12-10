/**
 * The chats beside a dashboard, kept while the app is open, by key:
 * - an MCP server's id («Servizi MCP» pages): Claude Code of this Mac with that server and
 *   Skipper's tools, plus the `dashboard_*` tools of the page (src-tauri/src/mcp/dashboard.rs);
 *   when it changes the dashboard, `MCP_DASHBOARD_EVENT` tells the page to read its boxes again;
 * - `board:<id>` (a personal dashboard): a chat of the general Assistente (all the servers, the
 *   personal API collection), whose messages name the dashboard; its actions go to `runAction`.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { toAppError } from "../../lib/api";
import { getSettings } from "../../lib/settings";
import { boardIdOf, boardsChanged } from "../../lib/boards";
import { chatAfter, consent, runAction, type ChatEvent, type ChatItem, type McpStatus } from "../ai/chatStore";
import { carriedItems, confirmBody, lastAnswer, questions, SUMMARY_ASK, UNDO_MS, withCarry } from "../ai/chatReset";
import { confirmDialog } from "../../lib/dialog";
import { dismissNoteKey, notify } from "../../lib/notify";

export interface PageChat {
  id: string | null;
  items: ChatItem[];
  busy: boolean;
  starting: boolean;
  mcp: McpStatus[];
}

/** The dashboard of a server changed (detail: server id). */
export const MCP_DASHBOARD_EVENT = "connector:mcp-dashboard";

const EMPTY: PageChat = { id: null, items: [], busy: false, starting: false, mcp: [] };
const chats = new Map<string, PageChat>();
const listeners = new Set<() => void>();
const get = (server: string) => chats.get(server) ?? EMPTY;
const set = (server: string, patch: Partial<PageChat>) => {
  chats.set(server, { ...get(server), ...patch });
  listeners.forEach((l) => l());
};
const push = (server: string, it: ChatItem) => set(server, { items: [...get(server).items, it] });

export const usePageChat = (server: string) =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => get(server),
  );

let unlisten: Promise<() => void> | null = null;
function listenDashboard() {
  unlisten ??= listen<{ type: string; chat?: string; action?: Record<string, unknown> }>("agent-event", ({ payload }) => {
    const a = payload.action;
    if (payload.type !== "assistant" || !a) return;
    for (const [key, c] of chats) {
      if (!c.id || c.id !== payload.chat) continue;
      const board = boardIdOf(key);
      // A personal dashboard's chat: its own dashboard is already open beside it, so a
      // `board-open` of it (a box just added) only reloads its boxes, without opening it again.
      if (board) {
        if (a.kind === "board-open" && a.board === board) boardsChanged(board);
        else if (a.kind !== "access") runAction(a);
      } else if (a.kind === "dashboard") window.dispatchEvent(new CustomEvent(MCP_DASHBOARD_EVENT, { detail: key }));
      // A page of «Servizi MCP»: the interface actions too (a text in Testi, a view, a query…).
      else if (a.kind !== "access") runAction(a);
    }
  });
}

/** Per page: the current chat's channel, the chat set aside for «Annulla», the summary being written, the summary carried. */
const gens = new Map<string, number>();
const gen = (server: string) => gens.get(server) ?? 0;
type Kept = { snap: PageChat; gen: number; timer: number; carry: string | null };
const kept = new Map<string, Kept>();
const summarizing = new Map<string, number>();
const carries = new Map<string, string>();
const noteKey = (server: string) => `chat:new:${server}`;

function onEvent(server: string, e: ChatEvent, g: number) {
  if (g !== gen(server)) {
    const k = kept.get(server);
    if (k?.gen === g) k.snap = chatAfter({ ...k.snap }, e);
    return;
  }
  set(server, chatAfter({ ...get(server) }, e));
  const from = summarizing.get(server);
  if (from !== undefined && (e.event === "turnDone" || e.event === "stopped" || e.event === "failed" || e.event === "ended")) {
    summarizing.delete(server);
    const summary = e.event === "turnDone" ? lastAnswer(get(server).items.slice(from)) : "";
    if (summary) setAside(server, "Nuova chat dal riassunto", summary);
    else push(server, { kind: "note", text: "Riassunto non riuscito: la chat resta com'era.", tone: "err" });
  }
}

function dropKept(server: string) {
  const k = kept.get(server);
  if (!k) return;
  window.clearTimeout(k.timer);
  kept.delete(server);
  dismissNoteKey(noteKey(server));
  if (k.snap.id) void invoke("chat_end", { id: k.snap.id }).catch(() => {});
}

/** Sets the page's chat aside for UNDO_MS and starts an empty one (from `summary`, when given). */
function setAside(server: string, message: string, summary?: string) {
  dropKept(server);
  const c = get(server);
  if (c.busy && c.id) void invoke("chat_stop", { id: c.id }).catch(() => {});
  kept.set(server, { snap: c, gen: gen(server), timer: window.setTimeout(() => dropKept(server), UNDO_MS), carry: carries.get(server) ?? null });
  gens.set(server, gen(server) + 1);
  summarizing.delete(server);
  if (summary) carries.set(server, summary);
  else carries.delete(server);
  set(server, { ...EMPTY, items: summary ? carriedItems(summary) : [] });
  notify(message, "info", { key: noteKey(server), ms: UNDO_MS, action: { label: "Annulla", run: () => undoPage(server) } });
}

/** «Annulla»: the page's chat set aside comes back with Claude's context; a newer one ends. */
export function undoPage(server: string) {
  const k = kept.get(server);
  if (!k) return notify("Troppo tardi: la chat precedente è già chiusa", "info");
  kept.delete(server);
  window.clearTimeout(k.timer);
  const cur = get(server).id;
  if (cur) void invoke("chat_end", { id: cur }).catch(() => {});
  gens.set(server, k.gen);
  if (k.carry) carries.set(server, k.carry);
  else carries.delete(server);
  summarizing.delete(server);
  set(server, { ...k.snap, starting: false });
}

/** «Nuova chat» of a page: asked first when there is something to lose, then undoable. */
export async function newPageChat(server: string) {
  const c = get(server);
  if (!questions(c.items)) return newPage(server);
  if (!(await confirmDialog({ title: "Iniziare una nuova chat?", body: confirmBody({ busy: c.busy }), confirmLabel: "Nuova chat" }))) return;
  setAside(server, "Nuova chat iniziata");
}

/** «Riassumi e ricomincia» of a page. */
export async function summarizePage(server: string) {
  const c = get(server);
  if (c.busy || !c.id || summarizing.has(server)) return;
  set(server, { busy: true, items: [...c.items, { kind: "note", text: "Preparo il riassunto per la nuova chat…", tone: "info" }] });
  summarizing.set(server, get(server).items.length);
  try {
    await invoke("chat_send", { id: c.id, text: SUMMARY_ASK, screen: null, mask: getSettings().aiMask });
  } catch (e) {
    summarizing.delete(server);
    set(server, { busy: false });
    push(server, { kind: "note", text: toAppError(e).message, tone: "err" });
  }
}

async function ensure(server: string): Promise<string | null> {
  const c = get(server);
  if (c.id) return c.id;
  if (!(await consent())) return null;
  set(server, { starting: true });
  try {
    const g = gen(server);
    const channel = new Channel<ChatEvent>();
    channel.onmessage = (e) => onEvent(server, e, g);
    listenDashboard();
    const id = await invoke<string>("chat_start", { model: getSettings().aiModel, dashboard: boardIdOf(server) ? null : server, channel });
    // «Annulla» while it started: this one is not wanted any more.
    if (g !== gen(server)) {
      void invoke("chat_end", { id }).catch(() => {});
      return null;
    }
    set(server, { id, starting: false });
    return id;
  } catch (e) {
    set(server, { starting: false });
    push(server, { kind: "note", text: toAppError(e).message, tone: "err" });
    return null;
  }
}

/** `wire`: what Claude gets, when not the text shown (a personal dashboard's messages name it). */
export async function sendPage(server: string, text: string, wire?: string) {
  const t = text.trim();
  if (!t || get(server).busy) return;
  push(server, { kind: "user", text: t });
  set(server, { busy: true });
  const id = await ensure(server);
  if (!id) return set(server, { busy: false });
  try {
    const sent = withCarry(carries.get(server), wire?.trim() || t);
    carries.delete(server);
    await invoke("chat_send", { id, text: sent, screen: null, mask: getSettings().aiMask });
  } catch (e) {
    set(server, { busy: false });
    push(server, { kind: "note", text: toAppError(e).message, tone: "err" });
  }
}

export const stopPage = (server: string) => {
  const id = get(server).id;
  if (id) void invoke("chat_stop", { id }).catch(() => {});
};

/** A new chat for the page at once (nothing to keep, or its dashboard deleted): Claude Code stops. */
export async function newPage(server: string) {
  const id = get(server).id;
  dropKept(server);
  gens.set(server, gen(server) + 1);
  carries.delete(server);
  summarizing.delete(server);
  set(server, { ...EMPTY });
  if (id) await invoke("chat_end", { id }).catch(() => {});
}
