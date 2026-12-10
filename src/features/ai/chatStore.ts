/**
 * The Assistente's chat (backend `ai::chat_*` + MCP session `mcp/assistant.rs`): one chat while
 * the app is open, kept here so closing the panel loses nothing. Claude Code reads the servers
 * through Skipper; servers with agents off are opened only for this chat, after the user's
 * approval. Its actions on the interface (open a view, write a query or a command) arrive as
 * `agent-event` of type `assistant` and are carried out here.
 */
import { closeAiPanel } from "./AiPanel";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { toAppError } from "../../lib/api";
import { currentAiContext } from "../../lib/aiContext";
import { confirmDialog } from "../../lib/dialog";
import { boardPane, boardsChanged, openBoard, reloadBoards } from "../../lib/boards";
import { API_CHANGED } from "../api/apiClient";
import { navigate } from "../../lib/nav";
import { getSettings, setSetting } from "../../lib/settings";
import { openInvestigation } from "../agents/InvestigationDialog";
import { dismissNoteKey, notify } from "../../lib/notify";
import { carriedItems, confirmBody, lastAnswer, questions, SUMMARY_ASK, UNDO_MS, withCarry } from "./chatReset";

export type ChatItem =
  | { kind: "user"; text: string; screen?: string }
  | { kind: "assistant"; text: string }
  | { kind: "tool"; id: string; name: string; summary: string; state: "run" | "ok" | "err" }
  | { kind: "note"; text: string; tone: "info" | "err" };

export type ChatEvent =
  | { event: "delta"; text: string }
  | { event: "tool"; id: string; name: string; summary: string }
  | { event: "toolDone"; id: string; error: boolean }
  | { event: "turnDone"; costUsd: number | null; ms: number }
  | { event: "stopped" }
  | { event: "failed"; message: string }
  | { event: "ended"; message: string }
  | { event: "servers"; servers: McpStatus[] };

/** A server MCP of the user in this chat, as Claude Code reached it (connected, failed, needs-auth, pending). */
export interface McpStatus {
  name: string;
  status: string;
}

export interface ChatState {
  open: boolean;
  id: string | null;
  items: ChatItem[];
  /** Claude is answering. */
  busy: boolean;
  starting: boolean;
  /** Servers (ids) opened for this chat. */
  granted: string[];
  /** Send the screen in front with each message. */
  useScreen: boolean;
  /** The user's MCP servers in this chat. */
  mcp: McpStatus[];
  /** Text to put in the message field, not sent (`openChat(q, { send: false })`); the panel takes it. */
  draft: string;
}

let state: ChatState = { open: false, id: null, items: [], busy: false, starting: false, granted: [], useScreen: true, mcp: [], draft: "" };
const listeners = new Set<() => void>();
const set = (patch: Partial<ChatState>) => {
  state = { ...state, ...patch };
  listeners.forEach((l) => l());
};
const push = (it: ChatItem) => set({ items: [...state.items, it] });

export const useChat = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );

/** Opens the chat; with a question it sends it, or with `send: false` leaves it in the field to finish. */
export function openChat(question?: string, opts: { send?: boolean } = {}) {
  closeAiPanel();
  if (question?.trim() && opts.send === false) return set({ open: true, draft: question });
  set({ open: true });
  if (question?.trim()) void sendChat(question);
}
/** The panel took the draft. */
export const takeDraft = () => set({ draft: "" });
export const closeChat = () => set({ open: false });
export const toggleChat = () => (state.open ? set({ open: false }) : openChat());
export const setUseScreen = (v: boolean) => set({ useScreen: v });

/** A chat after one event of Claude Code (also for the chats of «Servizi MCP», mcp/pageChat.ts). */
export function chatAfter<S extends { items: ChatItem[]; busy: boolean; id: string | null; mcp: McpStatus[] }>(s: S, e: ChatEvent): S {
  const items = s.items;
  const last = items[items.length - 1];
  const note = (text: string, tone: "info" | "err"): ChatItem[] => [...items, { kind: "note", text, tone }];
  switch (e.event) {
    case "delta":
      return { ...s, items: last?.kind === "assistant" ? [...items.slice(0, -1), { ...last, text: last.text + e.text }] : [...items, { kind: "assistant", text: e.text }] };
    case "tool":
      return { ...s, items: [...items, { kind: "tool", id: e.id, name: e.name, summary: e.summary, state: "run" }] };
    case "toolDone":
      return { ...s, items: items.map((it) => (it.kind === "tool" && it.id === e.id ? { ...it, state: e.error ? "err" : "ok" } : it)) };
    case "turnDone":
      return { ...s, busy: false };
    case "stopped":
      return { ...s, busy: false, items: note("Risposta interrotta.", "info") };
    case "failed":
      return { ...s, busy: false, items: note(e.message, "err") };
    case "servers":
      return { ...s, mcp: e.servers };
    case "ended":
      return { ...s, busy: false, id: null, mcp: [], items: note(`${e.message}. Il prossimo messaggio apre una nuova chat.`, "err") };
  }
}

/** The current chat's channel: events of another one (a chat set aside for «Annulla») do not touch it. */
let gen = 0;
/** The chat set aside by «Nuova chat», alive for UNDO_MS so «Annulla» brings it back. */
type Kept = Pick<ChatState, "id" | "items" | "busy" | "granted" | "mcp"> & { carry: string | null };
let kept: { snap: Kept; gen: number; timer: number } | null = null;
/** «Riassumi e ricomincia» waiting for the summary, written after item `summaryFrom`. */
let summarizing = false;
let summaryFrom = 0;
/** The summary a new chat started from: sent before its first message. */
let carry: string | null = null;
const NOTE_KEY = "chat:new";

function onEvent(e: ChatEvent, g: number) {
  if (g !== gen) {
    if (kept?.gen === g) kept.snap = { ...chatAfter({ ...kept.snap }, e) };
    return;
  }
  const next = chatAfter(state, e);
  set(e.event === "ended" ? { ...next, granted: [] } : next);
  if (summarizing && (e.event === "turnDone" || e.event === "stopped" || e.event === "failed" || e.event === "ended")) {
    summarizing = false;
    const summary = e.event === "turnDone" ? lastAnswer(state.items.slice(summaryFrom)) : "";
    if (summary) setAside("Nuova chat dal riassunto", summary);
    else push({ kind: "note", text: "Riassunto non riuscito: la chat resta com'era.", tone: "err" });
  }
}

/** Ends the chat set aside (its time is over, or another one takes its place). */
function dropKept() {
  if (!kept) return;
  window.clearTimeout(kept.timer);
  const id = kept.snap.id;
  kept = null;
  dismissNoteKey(NOTE_KEY);
  if (id) void invoke("chat_end", { id }).catch(() => {});
}

/** Sets the chat aside and starts an empty one (from `summary`, when given), with «Annulla». */
function setAside(message: string, summary?: string) {
  dropKept();
  if (state.busy && state.id) void invoke("chat_stop", { id: state.id }).catch(() => {});
  kept = { snap: { id: state.id, items: state.items, busy: state.busy, granted: state.granted, mcp: state.mcp, carry }, gen, timer: window.setTimeout(dropKept, UNDO_MS) };
  gen++;
  carry = summary ?? null;
  summarizing = false;
  set({ id: null, items: summary ? carriedItems(summary) : [], busy: false, starting: false, granted: [], mcp: [] });
  notify(message, "info", { key: NOTE_KEY, ms: UNDO_MS, action: { label: "Annulla", run: undoNewChat } });
}

/** «Annulla»: the chat set aside comes back, with Claude's context; a newer one (if started) ends. */
export function undoNewChat() {
  if (!kept) return notify("Troppo tardi: la chat precedente è già chiusa", "info");
  const k = kept;
  kept = null;
  window.clearTimeout(k.timer);
  if (state.id) void invoke("chat_end", { id: state.id }).catch(() => {});
  gen = k.gen;
  carry = k.snap.carry;
  summarizing = false;
  set({ id: k.snap.id, items: k.snap.items, busy: k.snap.busy, starting: false, granted: k.snap.granted, mcp: k.snap.mcp });
}

let unlisten: Promise<() => void> | null = null;
/** Actions of the chat on the interface, and its access changes. */
function listenActions() {
  unlisten ??= listen<{ type: string; chat?: string; action?: Record<string, unknown> }>("agent-event", ({ payload }) => {
    if (payload.type !== "assistant" || payload.chat !== state.id || !payload.action) return;
    runAction(payload.action);
  });
}

let unlistenExternal: Promise<() => void> | null = null;
/** «Accesso da Claude Code» hands something over (a query, a command, a view, a text): the main window shows it. */
export function listenExternal() {
  unlistenExternal ??= listen<{ type: string; action?: Record<string, unknown>; id?: string; kind?: string; args?: Record<string, unknown> }>("agent-event", ({ payload }) => {
    // A question about what is open («Vede cosa hai aperto»): answered, nothing shown.
    if (payload.type === "uiQuery" && payload.id) return void import("./claudeContext").then((m) => m.answerUiQuery(payload.id!, payload.kind ?? "", payload.args ?? {}));
    if (payload.type !== "external" || !payload.action) return;
    runAction({ ...payload.action, from: "external" });
    const what: Record<string, string> = { query: "una query (non eseguita)", command: "un comando nel terminale (senza Invio)", investigation: "una nuova indagine", view: "una vista", text: "un testo nei Testi" };
    notify(`Claude Code ha aperto ${what[String(payload.action.kind)] ?? "qualcosa"} in Skipper`, "info", { key: "external-action" });
  });
}

export function runAction(a: Record<string, unknown>) {
  const s = (k: string) => (typeof a[k] === "string" ? (a[k] as string) : undefined);
  switch (a.kind) {
    case "access":
      set({ granted: (a.servers as string[]) ?? [] });
      break;
    // Personal dashboards changed by the chat: the views reload; a new one (or a new box) is shown.
    case "dashboard":
      boardsChanged(s("board"));
      break;
    case "board-open": {
      const b = s("board");
      boardsChanged(b);
      // Shown once the list has it (a dashboard just created); not when it is already on the right.
      if (b && !document.querySelector(`[data-pane-key="${CSS.escape(boardPane(b))}"]:not(.hidden)`)) void reloadBoards().then(() => openBoard(b));
      break;
    }
    // The personal API collection changed (Questo Mac → API).
    case "api":
      window.dispatchEvent(new CustomEvent(API_CHANGED, { detail: s("serverId") ?? "local" }));
      break;
    case "query":
      navigate({ type: "query", connId: s("resourceId")!, sql: s("sql") ?? "", title: a.from === "external" ? "Claude Code" : "Assistente" });
      break;
    case "command":
      navigate({ type: "terminal", connId: s("serverId")!, command: s("command"), typeOnly: true });
      break;
    case "investigation":
      openInvestigation({ serverId: s("serverId"), title: s("title"), text: s("text") });
      break;
    // A text in Testi of Questo Mac: new with this content, or a file of the Mac.
    case "text": {
      const path = s("path");
      navigate(path ? { type: "texts", connId: "local", paths: [path] } : { type: "texts", connId: "local", content: s("text") ?? "", name: s("name") });
      break;
    }
    case "view": {
      const server = s("serverId")!;
      const res = s("resourceId");
      switch (a.view) {
        case "table":
          if (res) navigate({ type: "table", connId: res, schema: s("schema") ?? "", table: s("table")! });
          break;
        case "query":
          if (res) navigate({ type: "query", connId: res, sql: "" });
          break;
        case "terminal":
          navigate({ type: "terminal", connId: server });
          break;
        case "host":
          navigate({ type: "host", connId: server });
          break;
        case "files":
          navigate({ type: "files", connId: server, path: s("path") });
          break;
        case "api":
          navigate({ type: "api", connId: server });
          break;
        default:
          navigate({ type: "overview", connId: res ?? server });
      }
      break;
    }
  }
}

export async function consent(): Promise<boolean> {
  if (getSettings().aiChatConsent) return true;
  const ok = await confirmDialog({
    title: "Chat con l'Assistente",
    body:
      "Nella chat Claude Code del Mac usa gli strumenti di Skipper: legge i server con l'accesso degli agenti acceso (database, Redis, log, stato del server), cerca nella guida e apre viste.\n\n" +
      "I server con l'accesso spento li apre solo se lo consenti, e solo per questa chat. Modifiche e comandi che non sono semplici letture vengono sempre proposti e aspettano la tua approvazione; le query e i comandi che ti prepara vengono scritti, non eseguiti. Fanno eccezione i tuoi server MCP (Impostazioni → Assistente → Server MCP): i loro strumenti li usa senza chiedere.\n\n" +
      "Quello che legge passa ad Anthropic con il tuo account, con i dati personali mascherati. Le letture sui server di produzione restano nel registro di produzione.",
    confirmLabel: "Apri la chat",
  });
  if (ok) setSetting("aiChatConsent", true);
  return ok;
}

async function ensureStarted(): Promise<string | null> {
  if (state.id) return state.id;
  if (!(await consent())) return null;
  set({ starting: true });
  try {
    const g = gen;
    const channel = new Channel<ChatEvent>();
    channel.onmessage = (e) => onEvent(e, g);
    listenActions();
    const id = await invoke<string>("chat_start", { model: getSettings().aiModel, channel });
    // «Annulla» while it started: this one is not wanted any more.
    if (g !== gen) {
      void invoke("chat_end", { id }).catch(() => {});
      return null;
    }
    set({ id, starting: false });
    return id;
  } catch (e) {
    set({ starting: false });
    push({ kind: "note", text: toAppError(e).message, tone: "err" });
    return null;
  }
}

export async function sendChat(text: string) {
  const t = text.trim();
  if (!t || state.busy) return;
  const ctx = state.useScreen ? currentAiContext() : null;
  let screen: [string, string] | null = null;
  if (ctx) {
    try {
      screen = [ctx.label, await ctx.get()];
    } catch {
      screen = null;
    }
  }
  push({ kind: "user", text: t, screen: screen?.[1].trim() ? screen[0] : undefined });
  set({ busy: true });
  const g = gen;
  const id = await ensureStarted();
  // «Annulla» while it started: the chat now shown is the one put back, untouched.
  if (!id && g !== gen) return;
  // Not started (notice declined, Claude Code missing): the message goes, the error (if any) stays.
  if (!id) {
    const items = [...state.items];
    const i = items.map((x) => x.kind).lastIndexOf("user");
    if (i >= 0) items.splice(i, 1);
    return set({ busy: false, items });
  }
  try {
    const sent = withCarry(carry, t);
    carry = null;
    await invoke("chat_send", { id, text: sent, screen, mask: getSettings().aiMask });
  } catch (e) {
    set({ busy: false });
    push({ kind: "note", text: toAppError(e).message, tone: "err" });
  }
}

export const stopChat = () => state.id && void invoke("chat_stop", { id: state.id }).catch(() => {});

/** A new chat: Claude Code stops, the servers opened for the old one close. */
export async function newChat(grantedNames?: string[]) {
  // Nothing asked yet: nothing to lose.
  if (!questions(state.items)) {
    const id = state.id;
    gen++;
    carry = null;
    set({ id: null, items: [], busy: false, starting: false, granted: [], mcp: [] });
    if (id) await invoke("chat_end", { id }).catch(() => {});
    return;
  }
  if (!(await confirmDialog({ title: "Iniziare una nuova chat?", body: confirmBody({ busy: state.busy, granted: grantedNames ?? state.granted }), confirmLabel: "Nuova chat" }))) return;
  setAside("Nuova chat iniziata");
}

/** «Riassumi e ricomincia»: Claude sums the chat up, a new chat starts from the summary. */
export async function summarizeAndRestart() {
  if (state.busy || !state.id || summarizing) return;
  summarizing = true;
  set({ busy: true, items: [...state.items, { kind: "note", text: "Preparo il riassunto per la nuova chat…", tone: "info" }] });
  summaryFrom = state.items.length;
  try {
    await invoke("chat_send", { id: state.id, text: SUMMARY_ASK, screen: null, mask: getSettings().aiMask });
  } catch (e) {
    summarizing = false;
    set({ busy: false });
    push({ kind: "note", text: toAppError(e).message, tone: "err" });
  }
}

export async function revokeAccess(serverId: string) {
  if (!state.id) return;
  try {
    const granted = await invoke<string[]>("chat_revoke", { id: state.id, serverId });
    set({ granted });
    push({ kind: "note", text: "Accesso tolto per questa chat.", tone: "info" });
  } catch (e) {
    push({ kind: "note", text: toAppError(e).message, tone: "err" });
  }
}
