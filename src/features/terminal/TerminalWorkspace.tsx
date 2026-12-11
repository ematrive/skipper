/**
 * «Terminale» tab of a connection: several SSH terminals as tabs, up to nine visible in a grid
 * («Dividi», rows × columns) with draggable lines; quick commands, recording to a file,
 * «Mostra nei File».
 */
import { useAiContext } from "../../lib/aiContext";
import { elementAtDrop } from "../../lib/nativeDrop";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Circle, Feather, Flame, FileText, FolderOpen, FolderTree, Layers, Plus, Terminal as TermIcon, X, Zap } from "lucide-react";
import { cellCount, cellStyle, gridStyle, grow, GridLines, GridPicker, paneMenuItems, remapIndex, remapPanes, SplitButton, useSplitGrid, type GridShape, type PaneTarget } from "../../lib/splitGrid";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toAppError, type ConnectionConfig } from "../../lib/api";
import { notify, notifyError } from "../../lib/notify";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd, prodNote } from "../../lib/prodConfirm";
import { whenJobEnds } from "../../lib/jobs";
import { monitorApi } from "../../lib/monitor";
import { navigate } from "../../lib/nav";
import { restoresSession } from "../../lib/session";
import { getSettings } from "../../lib/settings";
import { isDragOutPath } from "../files/dragOut";
import { FileEditor } from "../files/FileEditor";
import { fsApi, type Conflict, type FsEntry } from "../files/fsApi";
import { zoomStep } from "../files/FileEditor";
import { ArtisanDialog } from "../laravel/ArtisanDialog";
import { QuickCommandsDialog } from "./QuickCommands";
import { AgentButton, AgentStrip } from "./AgentPanel";
import { BraveButton } from "./BravePanel";
import { braveOn, braveTitle, useBrave } from "../../lib/brave";
import { agentApi, sinlogApi } from "../../lib/api";
import { useAiBlocked } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";
import { TerminalPane, type TerminalApi } from "./TerminalPane";
import { TermFilesPanel } from "./TermFilesPanel";
import { TmuxWindows } from "./TmuxWindows";
import { createActivity, noteKey, noteOutput, noteProgram, parseTitle, tick as activityTick, type Activity } from "./activity";
import { AppPicker } from "../laravel/AppPicker";
import { normAppPath, type LaravelApp } from "../laravel/apps";
import { CEDIT_FN, expandCommand, isSkipperSession, prodConfirmed, termApi, tmuxName, validTmuxName, type QuickCommand, type TmuxAction } from "./termApi";
import { clipboardWrite } from "./TerminalPane";
import { setSetting, useSettings } from "../../lib/settings";
import { usePublishOpen } from "../../lib/openitems";
import { GitBadge } from "../git/GitBadge";
import { GitPanel } from "../git/GitPanel";
import { useGitRepo } from "../git/useGitRepo";
import { askParams } from "../../lib/askParams";
import { registerTerminal, TERM_TABS_KEY } from "./openTerminals";

interface Tab {
  id: string;
  title: string;
  cwd?: string;
  initialInput?: string;
  /** tmux session of this terminal (it survives closing the tab and the app). */
  tmux?: string;
  /** Renamed by hand: the name no longer follows the tmux session's. */
  named?: boolean;
  /** Agent access started with this terminal: ends with the tab (unless in tmux). */
  agentSession?: string;
  /** Typed into the agent once it reached Skipper (an investigation's brief). */
  firstMessage?: string;
  /** Claude Code of brave mode on this Mac: the server it works on (red frame while sudo is on). */
  braveServer?: string;
}

/** A request from outside (⌘K, «Apri terminale qui»): new terminal in `cwd`, or run `command`. */
export interface TermRequest {
  n: number;
  cwd?: string;
  command?: string;
  /** An agent started from outside (Nuova indagine): see `NavRequest`. */
  agentSession?: string;
  firstMessage?: string;
  braveServer?: string;
  /** `command` typed without Enter (cleanup commands of «Spazio su disco»). */
  typeOnly?: boolean;
  /** The Artisan dialog for this app path (from the Laravel section). */
  artisan?: string;
  /** Name of the new tab (an agent: «agente - <server>»), kept even with tmux. */
  title?: string;
  /** The tab of this tmux session: shown if open, else attached (created in `cwd` if missing) and `command` run in it. */
  tmux?: string;
  /**
   * With `tmux`: text pasted into that session's tab, never with Enter («Prompt» of «Multitasking»,
   * which checked just before that Claude Code is in front in the session). A bracketed paste when
   * the program asked for it, so its lines don't run one by one.
   */
  paste?: string;
}

const TABS_KEY = TERM_TABS_KEY;
/** tmux sessions of every terminal pane, by server: the same server shown on both sides must not
 *  attach its new tabs to the other side's sessions. */
const LIVE_TMUX = new Map<string, Map<symbol, string[]>>();
/** tmux sessions of the tabs saved for the server (the other side resumes them when it opens its Terminale). */
function savedTmux(connId: string): string[] {
  try {
    return (JSON.parse(localStorage.getItem(TABS_KEY(connId)) ?? "[]") as { tmux?: string }[]).map((t) => t.tmux).filter((x): x is string => !!x);
  } catch {
    return [];
  }
}
function tmuxOfOthers(connId: string, me: symbol): string[] {
  return [...(LIVE_TMUX.get(connId) ?? new Map<symbol, string[]>()).entries()].filter(([k]) => k !== me).flatMap(([, v]) => v);
}
const quoteName = (s: string) => (/^[\w@%+=:,./-]+$/.test(s) ? s : `'${s.replace(/'/g, "'\\''")}'`);
/** A job this long that ends with Skipper behind: Mac notification. */
const LONG_RUN_MS = 30_000;
const fmtRun = (ms: number) => {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min${s % 60 ? ` ${s % 60} s` : ""}`;
};
/** The tab of each of `n` panes: the saved ones still open, then the tabs not on screen; null when they run out. */
function fillPanes(slots: (string | null)[], tabs: { id: string }[], n: number): (string | null)[] {
  const out = slots.slice(0, n).map((x, k, a) => (x && tabs.some((t) => t.id === x) && a.indexOf(x) === k ? x : null));
  while (out.length < n) out.push(null);
  const spare = tabs.filter((t) => !out.includes(t.id));
  return out.map((x) => x ?? spare.shift()?.id ?? null);
}
/** `id` into pane `slot`; if another pane shows it, that one takes what `slot` showed. */
function place(p: (string | null)[], id: string, slot: number): (string | null)[] {
  const n = [...p];
  while (n.length <= slot) n.push(null);
  const j = n.indexOf(id);
  if (j === slot) return p;
  if (j >= 0) n[j] = n[slot];
  n[slot] = id;
  return n;
}
const baseName = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").split("/").pop() ?? p;

function load(key: string, def: string): string {
  try {
    return localStorage.getItem(key) ?? def;
  } catch {
    return def;
  }
}
function store(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    /* not persisted */
  }
}

export function TerminalWorkspace({ conn, request, agents = false, brave = false, openSection = "terminal", onShow, secondary = false, apps = [] }: { conn: ConnectionConfig; request?: TermRequest | null; agents?: boolean; brave?: boolean; /** The server's Laravel apps: with more than one, `{app}` and Artisan use the one chosen in the bar. */ apps?: LaravelApp[]; /** Section of the pane it is in («In corso»): «terminal», or the SFTP resource's id. */ openSection?: string; /** Brings this terminal in front where it is nested (the SFTP resource's «Terminale»). */ onShow?: () => void; /** The same server also on the other side: its saved tabs belong to that one (not restored, not saved). */ secondary?: boolean }) {
  const me = useRef(Symbol("term")).current;
  const host = conn.ssh ? `${conn.ssh.user}@${conn.ssh.host}` : conn.name;
  const counter = useRef(0);
  const settings = useSettings();
  /** Terminals of this server in tmux sessions (choice kept on this Mac only). */
  const useTmux = settings.tmuxServers[conn.id] ?? settings.termTmux;
  const tabsRef = useRef<Tab[]>([]);
  /** `tmux`: a session to attach to; `true`: a new one with the next free name; `false`: plain shell; undefined: as the server's choice. */
  const newTab = (cwd?: string, initialInput?: string, tmux?: string | boolean): Tab => {
    counter.current += 1;
    let session = typeof tmux === "string" ? tmux : undefined;
    if (!session && (tmux === true || (tmux === undefined && useTmux))) {
      const taken = new Set([...tabsRef.current.map((t) => t.tmux), ...tmuxOfOthers(conn.id, me), ...(secondary ? savedTmux(conn.id) : [])]);
      let n = 1;
      while (taken.has(tmuxName(conn.name, n))) n++;
      session = tmuxName(conn.name, n);
    }
    // A session made by hand (not Skipper's «skipper-…»): the tab takes its name.
    const title = typeof tmux === "string" && !isSkipperSession(tmux) ? tmux : counter.current === 1 ? host : `${host} (${counter.current})`;
    return { id: `${conn.id}:${crypto.randomUUID()}`, title, cwd, initialInput, tmux: session };
  };
  const [tabs, setTabs] = useState<Tab[]>([]);
  tabsRef.current = tabs;
  useEffect(() => {
    const m = LIVE_TMUX.get(conn.id) ?? new Map<symbol, string[]>();
    m.set(
      me,
      tabs.map((t) => t.tmux).filter((x): x is string => !!x),
    );
    LIVE_TMUX.set(conn.id, m);
  }, [tabs, conn.id, me]);
  useEffect(() => () => void LIVE_TMUX.get(conn.id)?.delete(me), [conn.id, me]);
  // «Dividi»: a grid of panes, each showing one tab (a terminal can't be in two panes).
  const grid = useSplitGrid("term:grid", { persistShape: false });
  const [slots, setSlots] = useState<(string | null)[]>([]);
  const [focusedSlot, setFocusedSlot] = useState(0);
  const [picker, setPicker] = useState<{ x: number; y: number } | null>(null);
  const [zoom, setZoom] = useState(() => Number(load("term:zoom", "1")) || 1);
  const [recording, setRecording] = useState<Record<string, string>>({});
  const [states, setStates] = useState<Record<string, "connecting" | "open" | "closed">>({});
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [manage, setManage] = useState(false);
  // The app of the Artisan dialog when open (the server's, or one chosen in the Laravel section).
  const [artisan, setArtisan] = useState<string | null>(null);
  /** The Laravel app of `{app}` and of the Artisan button (the server's default one until another is chosen). */
  const [appSel, setAppSel] = useState<string | null>(null);
  const appPath = apps.find((a) => a.path === appSel)?.path ?? apps[0]?.path ?? conn.appPath ?? null;
  /** The server for the agents started from here: they work on the app chosen in the bar. */
  const agentConn = useMemo(() => ({ ...conn, appPath }), [conn, appPath]);

  /** Tabs with a bell / notification not seen yet. */
  const [alerts, setAlerts] = useState<Record<string, string>>({});
  const lastAlert = useRef(new Map<string, number>());
  const [dropOn, setDropOn] = useState<string | null>(null);
  /** File open in the editor at the bottom (`cedit`, «Apri in modifica», «Apri file…»). */
  const [edit, setEdit] = useState<{ entry: FsEntry; protocol: "sftp" | "s3" | "local"; goto?: { line: number; n: number } } | null>(null);
  const editDirty = useRef(false);
  const braveState = useBrave();
  // Every process of the SSH user is root while sudo is on: all the server's tabs; on this Mac
  // only the Claude Code of brave mode.
  const braveOf = (t: Tab) => braveOn(braveState, t.braveServer ?? (conn.ssh ? conn.id : ""));
  const [allowed, setAllowed] = useState(!conn.production || prodConfirmed.has(conn.id));
  const apis = useRef(new Map<string, TerminalApi>());
  const panes = useRef<HTMLDivElement>(null);

  /** The tab of every pane: the empty ones (or of a closed tab) take the tabs not on screen. */
  const paneIds = fillPanes(slots, tabs, grid.count);
  const multi = grid.count > 1;
  const focusSlot = Math.min(focusedSlot, grid.count - 1);
  const activeId = paneIds[focusSlot] ?? paneIds.find((x) => x) ?? null;
  const focusSlotRef = useRef(focusSlot);
  focusSlotRef.current = focusSlot;
  /** Shows a tab in a pane; if another pane shows it, the two swap. */
  const placeTab = (id: string, slot: number) => setSlots((cur) => place(fillPanes(cur, tabsRef.current, grid.count), id, slot));
  const active = () => (activeId ? apis.current.get(activeId) : undefined);

  /** Production: confirm once per connection in this app session. */
  const ensureAllowed = useCallback(async () => {
    if (!conn.production || prodConfirmed.has(conn.id)) return true;
    const ok = await confirmProd({
      action: "Aprire il terminale",
      target: conn.name,
      detail: `Una shell su ${host} con i permessi dell'utente SSH: ogni comando agisce sul server.`,
      button: "Apri il terminale",
    });
    if (ok) {
      prodConfirmed.add(conn.id);
      setAllowed(true);
    }
    return ok;
  }, [conn.production, conn.id, conn.name, host]);

  const openTab = useCallback(
    async (cwd?: string, initialInput?: string, tmux?: string | boolean, agentSession?: string, firstMessage?: string, braveServer?: string, title?: string, named?: boolean) => {
      if (!(await ensureAllowed())) {
        if (agentSession) void agentApi.stop(agentSession).catch(() => {});
        return;
      }
      const base = newTab(cwd, initialInput, tmux);
      const t = { ...base, title: title ?? base.title, named, agentSession, firstMessage, braveServer };
      setTabs((ts) => [...ts, t]);
      // Into the focused pane.
      setSlots((cur) => place(cur, t.id, focusSlotRef.current));
      return t.id;
    },
    [ensureAllowed, useTmux], // eslint-disable-line react-hooks/exhaustive-deps
  );

  // First terminal when the tab is first shown (after the production confirmation): the tabs
  // of the last time (names and folders) if the session is restored, otherwise a new one.
  const started = useRef(false);
  useEffect(() => {
    // On production this asks for confirmation right away; if declined, a button stays.
    if (started.current || tabs.length || request) return;
    started.current = true;
    let saved: { title: string; cwd?: string; tmux?: string; named?: boolean }[] = [];
    try {
      saved = restoresSession() && !secondary ? (JSON.parse(localStorage.getItem(TABS_KEY(conn.id)) ?? "[]") as typeof saved) : [];
    } catch {
      saved = [];
    }
    if (saved.length < 2 && !saved[0]?.cwd && !saved[0]?.tmux && saved[0]?.title === host) saved = [];
    if (!saved.length) return void openTab();
    void (async () => {
      if (!(await ensureAllowed())) return;
      const ts: Tab[] = [];
      for (const x of saved.slice(0, 8)) {
        // Each tab as it was: its own tmux session, or a plain shell.
        const t = { ...newTab(x.cwd, undefined, x.tmux ?? false), title: x.title, named: x.named };
        tabsRef.current = [...tabsRef.current, t];
        ts.push(t);
      }
      setTabs(ts);
      setSlots([ts[0].id]);
    })();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    // Each window its own (sessionKey).
    if (!started.current || secondary) return;
    try {
      if (tabs.length) localStorage.setItem(TABS_KEY(conn.id), JSON.stringify(tabs.map((t) => ({ title: t.title, cwd: t.cwd, tmux: t.tmux, named: t.named }))));
      else localStorage.removeItem(TABS_KEY(conn.id));
    } catch {
      /* not persisted */
    }
  }, [tabs, conn.id, secondary]);

  // Requests from ⌘K / «Apri terminale qui».
  const lastReq = useRef(0);
  useEffect(() => {
    if (!request || request.n === lastReq.current) return;
    lastReq.current = request.n;
    if (request.agentSession && request.command) {
      // Confirmed where it was started: a new terminal with the agent.
      window.dispatchEvent(new Event("connector:agent-started"));
      void openTab(undefined, `${request.command}\r`, undefined, request.agentSession, request.firstMessage, request.braveServer, request.title, !!request.title);
      return;
    }
    if (request.tmux) {
      // «Multitasking»: the project's session, one tab only. `command` (Claude Code) is typed
      // only into a tab opened now: whoever asks knows the session is at its prompt.
      const open = tabsRef.current.find((t) => t.tmux === request.tmux);
      if (request.paste) {
        const text = request.paste;
        void (async () => {
          let id = open?.id;
          if (open) showTab(open.id);
          else id = await openTab(undefined, undefined, request.tmux);
          // Only as a bracketed paste: without it xterm sends each newline as Enter, and the first
          // line would be submitted. Claude Code asks for it; a tab just attached gets it from tmux.
          const ready = () => {
            const api = id ? apis.current.get(id) : undefined;
            return api?.alive() && api.bracketedPaste() ? api : null;
          };
          const until = Date.now() + 5000;
          while (!ready() && Date.now() < until) await new Promise((r) => setTimeout(r, 100));
          const api = ready();
          if (api) {
            api.paste(text);
            notify("Prompt incollato in Claude Code: rileggilo e premi Invio");
          } else {
            await clipboardWrite(text).catch(() => {});
            notify("Il terminale del progetto non ha attivo l'incolla protetto, e le righe partirebbero una alla volta: non incollo, il prompt è negli appunti", "warn", { ms: 8000 });
          }
        })();
        return;
      }
      if (open) showTab(open.id);
      else void openTab(request.cwd, request.command ? `${request.command}\r` : undefined, request.tmux);
      return;
    }
    if (request.artisan) {
      // A terminal to run in, then the dialog.
      if (!active()?.alive()) void openTab();
      setArtisan(request.artisan);
      if (apps.some((a) => a.path === normAppPath(request.artisan!))) setAppSel(normAppPath(request.artisan));
      return;
    }
    if (request.typeOnly && request.command) {
      // Always a new terminal: the active one may be running something else (an agent, mysql…).
      void openTab(request.cwd, request.command);
      return;
    }
    const a = active();
    if (request.command && a?.alive() && !request.cwd) {
      void runCommand(request.command, true);
      return;
    }
    void (async () => {
      const filled = request.command ? await askParams(request.command) : null;
      if (request.command && filled == null) return openTab(request.cwd);
      const cmd = filled ? `${expandCommand(filled, appPath, apps)}\r` : undefined;
      if (cmd && conn.production && !(await confirmProd({ action: "Eseguire il comando", target: conn.name, detail: `${cmd.trim()}\n\nIn un nuovo terminale, su ${host}.`, button: "Esegui" }))) {
        return openTab(request.cwd);
      }
      return openTab(request.cwd, cmd);
    })();
  }, [request]); // eslint-disable-line react-hooks/exhaustive-deps

  // The first message of an agent (investigation): typed once the agent reached Skipper, so
  // its interface is up; text and Enter apart (a TUI may take a fast write as a paste).
  const pendingFirst = tabs.filter((t) => t.agentSession && t.firstMessage).map((t) => t.id).join(",");
  useEffect(() => {
    if (!pendingFirst) return;
    let alive = true;
    const started = Date.now();
    const done = new Set<string>();
    const tick = async () => {
      for (const t of tabsRef.current.filter((x) => x.agentSession && x.firstMessage && !done.has(x.id))) {
        // Every server: on «Questo Mac» the session belongs to the server Claude Code works on.
        const info = (await agentApi.list().catch(() => [])).find((s) => s.id === t.agentSession);
        if (!alive) return;
        if (!info) {
          setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, firstMessage: undefined } : x)));
        } else if (info.client) {
          if (done.has(t.id)) continue;
          done.add(t.id);
          const msg = t.firstMessage!;
          setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, firstMessage: undefined } : x)));
          await new Promise((r) => setTimeout(r, 2500));
          await termApi.write(t.id, msg).catch(() => {});
          await new Promise((r) => setTimeout(r, 400));
          await termApi.write(t.id, "\r").catch(() => {});
        } else if (Date.now() - started > 180_000) {
          setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, firstMessage: undefined } : x)));
          notify(`L'agente non si è collegato a Skipper: scrivigli tu «${t.firstMessage}»`, "warn");
        }
      }
    };
    const iv = window.setInterval(() => void tick(), 1000);
    return () => {
      alive = false;
      window.clearInterval(iv);
    };
  }, [pendingFirst, conn.id]); // eslint-disable-line react-hooks/exhaustive-deps

  // ⌘W closes the terminal in focus (as a tab in a browser), ⌘← / ⌘→ go to the previous /
  // next tab (⌘1…⌘9 are the right side's tabs: App.tsx). Only with the focus in a terminal of this
  // server (not in the editor below, the search box or a panel, where ⌘← is «start of line»):
  // two servers side by side do not both react. Ctrl+W stays with the shell (delete word).
  const rootRef = useRef<HTMLDivElement>(null);
  const keys = useRef<{ close: () => void; step: (dir: 1 | -1) => void; reopen: () => void; split: (cols: number) => void }>({ close: () => {}, step: () => {}, reopen: () => {}, split: () => {} });
  keys.current = {
    split: (cols) => void splitTo({ rows: 1, cols }),
    reopen: () => reopenClosed(),
    close: () => activeId && void closeTab(activeId),
    step: (dir) => {
      if (!activeId || tabs.length < 2) return;
      const others = paneIds.filter((x) => x !== activeId);
      const i = tabs.findIndex((t) => t.id === activeId);
      for (let k = 1; k < tabs.length; k++) {
        const t = tabs[(i + dir * k + tabs.length * k) % tabs.length];
        if (!others.includes(t.id)) return showTab(t.id);
      }
    },
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // ⌥⌘1 / 2 / 3: one terminal, two or three side by side (as in Testi).
      if (e.metaKey && e.altKey && !e.ctrlKey && !e.shiftKey && /^Digit[123]$/.test(e.code) && rootRef.current?.offsetParent && rootRef.current.contains(document.activeElement)) {
        e.preventDefault();
        e.stopPropagation();
        return keys.current.split(Number(e.code.slice(5)));
      }
      if (!e.metaKey || e.ctrlKey || e.altKey) return;
      const k = e.key.toLowerCase();
      if (e.shiftKey) {
        // ⌘⇧T: the last terminal closed, again (from anywhere in this server's Terminal).
        const root = rootRef.current;
        const f = document.activeElement;
        if (k !== "t" || !root?.offsetParent || !f || !root.contains(f) || f.matches("input, textarea, select, [contenteditable]") && !f.classList.contains("xterm-helper-textarea")) return;
        e.preventDefault();
        e.stopPropagation();
        return keys.current.reopen();
      }
      if (k !== "w" && k !== "arrowleft" && k !== "arrowright") return;
      const focus = document.activeElement;
      const inTerm = !!focus?.classList.contains("xterm-helper-textarea") && !!panes.current?.contains(focus);
      if (k === "w") {
        // ⌘W also from a button of the bar, as before; not from a text field (search box, editor).
        const root = rootRef.current;
        const field = !!focus && !inTerm && (focus.matches("input, textarea, select, [contenteditable]") || !!focus.closest(".cm-editor"));
        if (!root?.offsetParent || !focus || !root.contains(focus) || field) return;
      } else if (!panes.current?.offsetParent || !inTerm) return;
      e.preventDefault();
      e.stopPropagation();
      if (k === "w") keys.current.close();
      else keys.current.step(k === "arrowright" ? 1 : -1);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  /** Closes the tab; a tmux session only gets detached (it keeps running on the server). */
  const closeTab = async (id: string) => {
    const alive = apis.current.get(id)?.alive();
    const inTmux = !!tabs.find((t) => t.id === id)?.tmux;
    if (alive && !inTmux && !(await confirmDialog({ title: "Chiudere il terminale?", body: "La shell viene chiusa: i programmi in esecuzione al suo interno vengono terminati.", confirmLabel: "Chiudi", danger: true }))) return;
    if (recording[id]) await termApi.record(id, null).catch(() => {});
    const closing = tabs.find((t) => t.id === id);
    // For ⌘⇧T: the folder last read for the active tab, otherwise the starting one. Not the
    // terminals of an agent (their session ends here).
    if (closing && !closing.agentSession && !closing.braveServer) {
      closed.current = [{ title: closing.title, cwd: (id === activeId && cwd) || closing.cwd, tmux: closing.tmux, named: closing.named }, ...closed.current].slice(0, 10);
    }
    // The agent's process ends with the shell: its access too (in tmux it keeps running).
    if (closing?.agentSession && !closing.tmux) void agentApi.stop(closing.agentSession).catch(() => {});
    const rest = tabs.filter((t) => t.id !== id);
    setTabs(rest);
    const after = dropTab(id, rest);
    // The focus was in the closed terminal: to the one in its place (or to the Terminal itself),
    // so ⌘W, ⌘⇧T and ⌘← / ⌘→ keep working without a click.
    const slot = paneIds.indexOf(id);
    const next = slot < 0 ? null : (after[Math.min(slot, after.length - 1)] ?? after.find((x) => x) ?? null);
    setTimeout(() => (next ? apis.current.get(next)?.focus() : rootRef.current?.focus()), 0);
  };

  /**
   * After a tab went away: its pane takes a tab not on screen; with too few tabs a row or a
   * column of panes shrinks (one tab left: one pane), a grid keeps an empty pane.
   */
  const dropTab = (id: string, rest: Tab[]) => {
    const s = grid.shape;
    let shape = s;
    if (rest.length <= 1) shape = { rows: 1, cols: 1 };
    else if (rest.length < cellCount(s) && (s.rows === 1 || s.cols === 1)) shape = s.rows === 1 ? { rows: 1, cols: rest.length } : { rows: rest.length, cols: 1 };
    const kept = paneIds.map((x) => (x === id ? null : x)).filter((x, k) => cellCount(shape) === cellCount(s) || x !== null || k === 0);
    const after = fillPanes(kept, rest, cellCount(shape));
    if (shape !== s) grid.setShape(shape);
    setSlots(after);
    setFocusedSlot((f) => Math.min(f, cellCount(shape) - 1));
    return after;
  };

  /** Terminals closed in this session, the latest first (⌘⇧T). */
  const closed = useRef<{ title: string; cwd?: string; tmux?: string; named?: boolean }[]>([]);
  const reopenClosed = () => {
    const c = closed.current.shift();
    if (!c) return notify("Nessun terminale chiuso da riaprire", "info");
    // tmux: back into its session if still alive on the server (new-session -A).
    void openTab(c.cwd, undefined, c.tmux ?? false, undefined, undefined, undefined, c.title, c.named);
  };
  /** New terminal in the same folder as `t` (in tmux: a new session, not the same one). */
  const duplicateTab = async (t: Tab) => {
    const dir = await cwdOf(t).catch(() => t.cwd);
    void openTab(dir, undefined, !!t.tmux);
  };

  // Tabs reordered by dragging (pointer events: HTML drag and drop is unreliable in the webview).
  const tabDrag = useRef<{ id: string; x0: number; moved: boolean } | null>(null);
  const [dragTab, setDragTab] = useState<string | null>(null);
  const onTabPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
    tabDrag.current = { id, x0: e.clientX, moved: false };
    const move = (ev: PointerEvent) => {
      const d = tabDrag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientX - d.x0) < 5) return;
      d.moved = true;
      setDragTab(d.id);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-tab-id]")?.dataset.tabId;
      if (!over || over === d.id) return;
      setTabs((ts) => {
        const from = ts.findIndex((t) => t.id === d.id);
        const to = ts.findIndex((t) => t.id === over);
        if (from < 0 || to < 0) return ts;
        const next = [...ts];
        next.splice(to, 0, next.splice(from, 1)[0]);
        return next;
      });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragTab(null);
      // The click that ends a drag does not show the tab.
      if (tabDrag.current?.moved) setTimeout(() => (tabDrag.current = null), 0);
      else tabDrag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const tabMenu = (t: Tab, e: React.MouseEvent) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Rinomina…", onClick: () => void renameTab(t) },
        { label: "Duplica", hint: "nuovo terminale nella stessa cartella", onClick: () => void duplicateTab(t) },
        "sep",
        ...paneMenuItems(grid.shape, paneIds, t.id, (how) => void openInPane(t.id, how)),
        "sep",
        { label: "Riapri l'ultimo chiuso", hint: "⌘⇧T", disabled: !closed.current.length, onClick: reopenClosed },
        "sep",
        { label: t.tmux ? "Chiudi la scheda (tmux resta attivo)" : "Chiudi", hint: "⌘W", onClick: () => void closeTab(t.id) },
      ],
    });
  };

  const showTab = (id: string) => {
    setAlerts(({ [id]: _, ...rest }) => rest);
    placeTab(id, focusSlot);
    clearTimeout(focusTimer.current);
    focusTimer.current = setTimeout(() => {
      // Not when something else took the focus meanwhile (the rename dialog of a double click).
      const f = document.activeElement;
      if (f && f !== document.body && !rootRef.current?.contains(f)) return;
      apis.current.get(id)?.focus();
    }, 0);
  };
  const focusTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  /** «Dividi»: the new panes take the tabs not on screen, then new terminals. */
  const splitTo = async (s: GridShape) => {
    const n = cellCount(s);
    const before = grid.count;
    if (n === 1) {
      setSlots(activeId ? [activeId] : []);
      setFocusedSlot(0);
      grid.setShape(s);
      return;
    }
    const cur = remapPanes(paneIds, grid.shape, s);
    const filled = await fillOrOpen(cur);
    if (!filled) return;
    setSlots(filled);
    const firstNew = cur.indexOf(null);
    grid.setShape(s);
    setFocusedSlot(n > before && firstNew >= 0 ? firstNew : Math.max(0, remapIndex(focusSlot, grid.shape, s)));
  };
  /** Empty panes take the tabs not on screen, then new terminals (null: production declined). */
  const fillOrOpen = async (cur: (string | null)[]) => {
    const n = cur.length;
    const all = [...tabs];
    const missing = n - fillPanes(cur, all, n).filter((x) => x).length;
    if (missing > 0) {
      if (!(await ensureAllowed())) return null;
      const fresh = Array.from({ length: missing }, () => newTab());
      all.push(...fresh);
      tabsRef.current = [...tabsRef.current, ...fresh];
      setTabs((ts) => [...ts, ...fresh]);
    }
    return fillPanes(cur, all, n);
  };
  /** Tab menu «Apri a destra / sotto / Nel pannello»: the terminal into that pane, which becomes the active one. */
  const openInPane = async (id: string, how: PaneTarget) => {
    let slot: number;
    if (typeof how === "number") {
      slot = how;
      placeTab(id, slot);
    } else {
      const g = grow(grid.shape, how);
      if (!g) return;
      const cur = remapPanes(paneIds, grid.shape, g.shape).map((x) => (x === id ? null : x));
      cur[g.slot] = id;
      const filled = await fillOrOpen(cur);
      if (!filled) return;
      setSlots(filled);
      grid.setShape(g.shape);
      slot = g.slot;
    }
    setFocusedSlot(slot);
    setAlerts(({ [id]: _, ...rest }) => rest);
    setTimeout(() => apis.current.get(id)?.focus(), 0);
  };

  const setZoomBy = (dir: 1 | -1 | 0) =>
    setZoom((z) => {
      const n = zoomStep(z, dir);
      store("term:zoom", String(n));
      return n;
    });

  // ---------- quick commands ----------

  const runCommand = async (command: string, enter: boolean) => {
    const a = active();
    if (!a?.alive()) return notify("Nessun terminale attivo: aprine uno o riconnetti", "warn");
    const filled = await askParams(command);
    if (filled == null) return;
    const text = expandCommand(filled, appPath, apps);
    if (enter && conn.production && !(await confirmProd({ action: "Eseguire il comando", target: conn.name, detail: `${text}\n\nSu ${host}.`, button: "Esegui" }))) return;
    a.send(enter ? `${text}\r` : text);
    a.focus();
  };

  const commandsMenu = async (e: React.MouseEvent) => {
    const at = { x: e.clientX, y: e.clientY };
    let list: QuickCommand[] = [];
    try {
      list = await termApi.quickList(conn.id);
    } catch (err) {
      notifyError(err);
    }
    const items: MenuItem[] = [{ header: "Clic: esegui · ⇧ clic: scrivi senza Invio" }];
    if (!list.length) items.push({ label: "Nessun comando salvato", disabled: true });
    for (const q of list)
      items.push({
        key: q.id,
        label: (
          <span className="flex min-w-0 flex-col" onMouseDown={(ev) => ((shiftRef.current = ev.shiftKey), undefined)}>
            <span>
              {q.name}
              {q.connId ? "" : <span className="ml-1 text-[10px] text-zinc-400">(tutte)</span>}
            </span>
            <span className="truncate font-mono text-[10px] text-zinc-500">{expandCommand(q.command, appPath, apps)}</span>
          </span>
        ),
        onClick: () => void runCommand(q.command, !shiftRef.current),
      });
    items.push("sep", { label: "Gestisci i comandi…", onClick: () => setManage(true) });
    setMenu({ ...at, items });
  };
  const shiftRef = useRef(false);

  // ---------- recording, files ----------

  const toggleRecord = async () => {
    if (!activeId) return;
    if (recording[activeId]) {
      await termApi.record(activeId, null).catch(() => {});
      notify(`Registrazione salvata in ${recording[activeId]}`);
      setRecording(({ [activeId]: _, ...rest }) => rest);
      return;
    }
    const stamp = new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-");
    const path = await saveDialog({ title: "Registra la sessione in…", defaultPath: `terminale_${conn.name.replace(/[^\w.-]+/g, "-")}_${stamp}.txt` });
    if (!path) return;
    try {
      await termApi.record(activeId, path, `${conn.name} (${host}) · ${new Date().toLocaleString("it-IT")}`);
      setRecording((r) => ({ ...r, [activeId]: path }));

    } catch (err) {
      notifyError(err);
    }
  };

  const showInFiles = async () => {
    const pid = active()?.pid();
    if (!pid) return notify("Cartella corrente non disponibile per questo terminale", "warn");
    try {
      const path = await termApi.cwd(conn.id, pid, tabs.find((t) => t.id === activeId)?.tmux);
      navigate({ type: "files", connId: conn.id, path });
    } catch (err) {
      notifyError(err);
    }
  };

  const renameTab = async (t: Tab) => {
    // The click of the double click would give the focus back to the terminal.
    clearTimeout(focusTimer.current);
    const v = await formDialog({ title: "Nome del terminale", fields: [{ name: "n", label: "Nome", value: t.title }], confirmLabel: "Rinomina" });
    const n = v?.n.trim();
    if (n) setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, title: n, named: true } : x)));
  };

  // ---------- notifications (bell, OSC 9 / 777: Claude Code finished, a long command…) ----------

  const onAlert = (t: Tab, title: string, body: string) => {
    if (!getSettings().termNotify) return;
    const visible = paneIds.includes(t.id) && !!panes.current?.offsetParent;
    if (visible && document.hasFocus()) return;
    const now = Date.now();
    if (now - (lastAlert.current.get(t.id) ?? 0) < 10_000) return;
    lastAlert.current.set(t.id, now);
    const text = body || title || "Il terminale chiede attenzione";
    if (!visible) setAlerts((a) => ({ ...a, [t.id]: text }));
    const head = `${t.title}${title && body ? ` · ${title}` : ""}`;
    void monitorApi.notifyIfBackground(head, text).then((sent) => {
      if (!sent && !visible) notify(`🔔 ${head}: ${text}`, "info");
    });
  };

  // ---------- «in corso» (green dot pulsing) and «finito» (blue dot) of each tab ----------

  const activity = useRef(new Map<string, Activity>());
  const [busy, setBusy] = useState<Record<string, true>>({});
  const activityOf = (id: string) => {
    let a = activity.current.get(id);
    if (!a) activity.current.set(id, (a = createActivity()));
    return a;
  };
  const onOutput = (id: string) => {
    if (noteOutput(activityOf(id), Date.now())) setBusy((b) => ({ ...b, [id]: true }));
  };
  /** A busy stretch ended: blue until the tab is seen, unless it is in sight right now; after a
   *  long one (a build, a deploy, Claude Code) also a Mac notification if Skipper is behind. */
  const finished = useRef<(id: string, ran: number, said?: string) => void>(() => {});
  /** `said`: the program itself said it stopped (Claude Code): always worth a notification. */
  finished.current = (id, ran, said) => {
    setBusy(({ [id]: _, ...rest }) => rest);
    const t = tabs.find((x) => x.id === id);
    if (!t) return activity.current.delete(id);
    const visible = paneIds.includes(id) && !!panes.current?.offsetParent;
    if (visible && document.hasFocus()) return;
    setAlerts((a) => (a[id] ? a : { ...a, [id]: "Ha finito: non l'hai ancora guardato" }));
    if (!getSettings().termNotify) return;
    if (said !== undefined) void monitorApi.notifyIfBackground(t.title, `${said || "Ha finito"}${ran >= 5000 ? ` · dopo ${fmtRun(ran)}` : ""}`);
    else if (ran >= LONG_RUN_MS) void monitorApi.notifyIfBackground(t.title, `Ha finito dopo ${fmtRun(ran)}`);
  };
  /** Working / waiting as the program says (Claude Code's title, OSC 9;4): `what` is its title. */
  const onProgram = (id: string, state: "busy" | "idle" | null, what = "") => {
    const r = noteProgram(activityOf(id), state, Date.now());
    if (r === "busy") setBusy((b) => ({ ...b, [id]: true }));
    else if (r === "done") finished.current(id, activityOf(id).ran, what.replace(/^\S+\s+/, "").trim() || "Ha finito");
  };
  /** Title of the terminal: Claude Code at work or not, and in tmux the session's name (it may
   *  have been renamed in tmux): the tab follows it, unless renamed by hand or a Skipper's one. */
  const onTitle = (t: Tab, raw: string) => {
    const p = parseTitle(raw, !!t.tmux);
    if (p.session && p.session !== t.tmux) {
      const session = p.session;
      setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, tmux: session, title: x.named || isSkipperSession(session) ? x.title : session } : x)));
    }
    // «✳ <topic>»: the topic is what it finished; another title (the shell's) says nothing.
    onProgram(t.id, p.state, p.state === "idle" ? p.title : "");
  };
  useEffect(() => {
    const iv = setInterval(() => {
      const now = Date.now();
      for (const [id, a] of activity.current) if (activityTick(a, now) === "done") finished.current(id, a.ran);
    }, 500);
    return () => clearInterval(iv);
  }, []);
  // Back to the app with the tab in sight: seen.
  useEffect(() => {
    const onFocusWin = () => {
      const seen = paneIds.filter((x): x is string => !!x);
      if (panes.current?.offsetParent && seen.some((id) => alerts[id])) setAlerts((a) => Object.fromEntries(Object.entries(a).filter(([k]) => !seen.includes(k))));
    };
    window.addEventListener("focus", onFocusWin);
    return () => window.removeEventListener("focus", onFocusWin);
  }, [paneIds.join(" "), alerts]); // eslint-disable-line react-hooks/exhaustive-deps

  // ---------- files dropped from the Finder / «Carica file qui»: upload to the terminal's folder ----------

  const uploadHere = async (termId: string, localPaths: string[]) => {
    const api = apis.current.get(termId);
    const pid = api?.pid();
    if (!localPaths.length) return;
    if (!pid || !api?.alive()) return notify("Cartella corrente non disponibile: il terminale non è aperto", "warn");
    try {
      const dir = await termApi.cwd(conn.id, pid, tabs.find((t) => t.id === termId)?.tmux);
      const names = localPaths.map(baseName);
      const existing = new Set((await fsApi.list(conn.id, dir)).map((e) => e.name));
      const clash = names.filter((n) => existing.has(n));
      let conflict: Conflict = "overwrite";
      if (clash.length) {
        const v = await formDialog({
          title: conn.production ? `PRODUZIONE — Caricare ${names.length === 1 ? `«${names[0]}»` : `${names.length} elementi`} in ${dir}?` : clash.length === 1 ? `«${clash[0]}» esiste già in ${dir}` : `${clash.length} elementi esistono già in ${dir}`,
          body: conn.production ? `${clash.length === 1 ? `«${clash[0]}» esiste già` : `${clash.length} elementi esistono già`}.\n\n${prodNote(conn.name)}` : "",
          fields: [
            {
              name: "c",
              label: "Cosa fare",
              options: [
                { value: "rename", label: "Mantieni entrambi (il nuovo diventa «nome (2)»)" },
                { value: "overwrite", label: "Sostituisci" },
                { value: "skip", label: "Salta quelli già presenti" },
              ],
            },
          ],
          confirmLabel: "Carica",
          danger: conn.production,
        });
        if (!v) return;
        conflict = v.c as Conflict;
      } else if (
        conn.production &&
        !(await confirmProd({ action: `Caricare ${names.length === 1 ? "il file" : `${names.length} elementi`}`, target: conn.name, detail: `${names.join(", ")}\n→ ${dir}`, button: "Carica" }))
      )
        return;
      const job = await fsApi.upload(conn.id, `↑ ${names.length === 1 ? names[0] : `${names.length} elementi`} → ${conn.name}:${dir}`, localPaths, dir, conflict);
      const end = await whenJobEnds(job);
      // A failure or cancellation is already on the job's row, in the same panel.
      if (end?.status !== "done") return;
      // Names typed at the prompt (not run), ready for the command; not when renamed.
      if (conflict !== "rename" || !clash.length) api.send(names.map(quoteName).join(" ") + " ");
      api.focus();
    } catch (err) {
      notifyError(err);
    }
  };
  const uploadRef = useRef(uploadHere);
  uploadRef.current = uploadHere;
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const targetAt = (x: number, y: number): string | null =>
      (elementAtDrop(x, y, panes.current)?.closest("[data-term-drop]") as HTMLElement | null)?.dataset.termDrop ?? null;
    let own = false;
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter") own = p.paths.some(isDragOutPath);
          if (own && p.type !== "leave" && p.type !== "drop") return;
          if (p.type === "enter" || p.type === "over") setDropOn(targetAt(p.position.x, p.position.y));
          else if (p.type === "leave") (setDropOn(null), (own = false));
          else if (p.type === "drop") {
            setDropOn(null);
            if (own || p.paths.some(isDragOutPath)) return void (own = false);
            const id = targetAt(p.position.x, p.position.y);
            if (id) void uploadRef.current(id, p.paths);
          }
        })
        .then((u) => (cancelled ? u() : (unlisten = u)))
        .catch(() => {});
    } catch {
      /* not running inside Tauri */
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // ---------- editing a file from the terminal ----------

  // ---------- git of the active terminal's folder ----------

  const [gitOpen, setGitOpen] = useState(() => load("term:git", "0") === "1");
  const [cwd, setCwd] = useState<string | null>(null);
  const git = useGitRepo(conn.kind === "s3" ? null : conn.id, cwd, gitOpen);
  const gitShown = gitOpen && (git.status?.kind === "repo" || git.status?.kind === "foreign");
  const toggleGit = () => setGitOpen((o) => (store("term:git", o ? "0" : "1"), !o));
  const readCwd = useRef<() => void>(() => {});
  readCwd.current = () => {
    const t = tabs.find((x) => x.id === activeId);
    const api = t && apis.current.get(t.id);
    const pid = api?.pid();
    if (!t || !pid || !api?.alive()) return setCwd(null);
    termApi.cwd(conn.id, pid, t.tmux).then(
      (d) => setCwd((c) => (c === d ? c : d)),
      () => {},
    );
  };
  // At the change of terminal, when it connects, after Enter (cd…) and every 5 s while visible.
  useEffect(() => {
    readCwd.current();
  }, [activeId, activeId ? states[activeId] : undefined]);
  useEffect(() => {
    const t = setInterval(() => document.visibilityState === "visible" && panes.current?.offsetParent && readCwd.current(), 5000);
    return () => clearInterval(t);
  }, []);
  const enterTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** Grows after Enter in a terminal: the File panel reads its folder again. */
  const [enterTick, setEnterTick] = useState(0);
  const onPaneKey = (e: React.KeyboardEvent) => {
    if (e.key !== "Enter") return;
    clearTimeout(enterTimer.current);
    enterTimer.current = setTimeout(() => (readCwd.current(), setEnterTick((n) => n + 1)), 700);
  };

  // ---------- File panel beside the terminals ----------

  const [filesOpen, setFilesOpen] = useState(() => load("term:files", "0") === "1");
  const toggleFiles = () => setFilesOpen((o) => (store("term:files", o ? "0" : "1"), !o));
  /** A path dropped from the File panel on a terminal: typed there, without Enter. */
  const typePath = (termId: string, path: string) => {
    const api = apis.current.get(termId);
    if (!api?.alive()) return notify("Il terminale non è aperto", "warn");
    api.send(quoteName(path) + " ");
    // Dropped on a visible pane: only the focus (showTab would swap the two panes).
    api.focus();
  };

  /** Assistente: what Claude needs to know to propose a command in tab `t`. */
  const osOf = useRef<Promise<string> | null>(null);
  const aiInfo = async (t: Tab) => {
    osOf.current ??= sinlogApi.serverOverview(conn.id).then(
      (o) => o.os,
      () => "",
    );
    const [os, cwd] = await Promise.all([osOf.current, cwdOf(t).catch(() => "")]);
    return [`Host: ${conn.id === "local" ? "questo Mac (macOS)" : host}${conn.production ? " — server di PRODUZIONE" : ""}`, os && `Sistema: ${os}`, cwd && `Cartella corrente: ${cwd}`, t.tmux && "Dentro una sessione tmux", appPath && `Cartella dell'applicazione: ${appPath}`, apps.length > 1 && `Altre app Laravel sul server: ${apps.filter((a) => a.path !== appPath).map((a) => a.path).join(", ")}`].filter(Boolean).join("\n");
  };
  const aiOff = useAiBlocked(conn);
  const aiCtx = useAiContext(`terminale su ${host}`, async () => {
    const t = tabs.find((x) => x.id === activeId);
    const api = t && apis.current.get(t.id);
    if (!t || !api) return "";
    return `${await aiInfo(t)}\n\nUltime righe del terminale:\n${api.lastLines(60)}`;
  }, !aiOff);
  const explainAi = (t: Tab, text: string) =>
    openAiPanel({ title: "Spiega dal terminale", task: "shellExplain", context: async () => ({ text: `${await aiInfo(t)}\n\nTesto:\n${text}` }), contextLabel: `${text.split("\n").length} righe selezionate su ${host}`, production: !!conn.production });

  /** Folder of the shell of a tab (tmux: the active pane's). */
  const cwdOf = async (t: Tab | undefined) => {
    const pid = t && apis.current.get(t.id)?.pid();
    if (!t || !pid) throw new Error("Cartella corrente non disponibile: il terminale non è aperto");
    return termApi.cwd(conn.id, pid, t.tmux);
  };
  /** A path typed or selected: quotes and «:line» removed, ~ and relative paths resolved. */
  const resolvePath = async (t: Tab | undefined, raw: string) => {
    let p = raw.trim().replace(/^['"`]+|['"`,;]+$/g, "").replace(/:\d+(:\d+)?$/, "");
    if (p === "~" || p.startsWith("~/")) p = (await fsApi.open(conn.id)).home.replace(/\/$/, "") + p.slice(1);
    else if (!p.startsWith("/")) p = `${(await cwdOf(t)).replace(/\/$/, "")}/${p}`;
    return p;
  };
  /** `create`: a file that does not exist is offered to be created (not for a ⌘clic in the output). */
  const openInEditor = async (path: string, line?: number, create = true) => {
    if (!path) return;
    try {
      if (edit && edit.entry.path !== path && editDirty.current) {
        const ok = await confirmDialog({ title: "Modifiche non salvate", body: `Le modifiche a ${edit.entry.name} non sono salvate. Aprire ${baseName(path)} al loro posto?`, confirmLabel: "Apri senza salvare", danger: true });
        if (!ok) return;
      }
      const info = await fsApi.open(conn.id);
      let entry = await fsApi.stat(conn.id, path);
      if (!entry && !create) return notify(`${path} non esiste su questo server`, "warn");
      if (!entry) {
        const ok = await confirmDialog({
          title: `${conn.production ? "PRODUZIONE — " : ""}Creare ${baseName(path)}?`,
          body: `${path} non esiste: viene creato vuoto e aperto nell'editor.${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
          confirmLabel: "Crea",
          danger: conn.production,
        });
        if (!ok) return;
        await fsApi.writeText(conn.id, path, "");
        entry = await fsApi.stat(conn.id, path);
        if (!entry) throw new Error(`${path}: creato ma non leggibile`);
      }
      if (entry.dir) {
        notify(`${path} è una cartella: la apro nei File`, "info");
        return navigate({ type: "files", connId: conn.id, path });
      }
      editDirty.current = false;
      setEdit({ entry, protocol: info.protocol, goto: line ? { line, n: Date.now() } : undefined });
    } catch (err) {
      notifyError(err);
    }
  };
  const openFileDialog = async (t: Tab | undefined) => {
    let dir = "";
    try {
      dir = `${(await cwdOf(t)).replace(/\/$/, "")}/`;
    } catch {
      /* no shell: start empty */
    }
    const v = await formDialog({ title: "Apri un file in modifica", body: "Percorso sul server (anche relativo alla cartella della shell). Se non esiste viene creato.", fields: [{ name: "p", label: "File", value: dir }], confirmLabel: "Apri" });
    if (v?.p.trim()) void openInEditor(await resolvePath(t, v.p).catch(() => v.p.trim()));
  };

  // ---------- tmux ----------

  const killSession = async (name: string, tabId?: string) => {
    if (!(await confirmDialog({ title: `${conn.production ? "PRODUZIONE — " : ""}Terminare la sessione tmux «${name}»?`, body: `I programmi in esecuzione al suo interno vengono chiusi.${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`, confirmLabel: "Termina", danger: true }))) return;
    try {
      await termApi.tmuxKill(conn.id, name);
      if (tabId) {
        const rest = tabs.filter((t) => t.id !== tabId);
        setTabs(rest);
        dropTab(tabId, rest);
      }
    } catch (err) {
      notifyError(err);
    }
  };

  /** Asks for a session name (letters, digits, - and _), until a valid one or cancel. */
  const askSessionName = async (title: string, value: string, confirmLabel: string) => {
    for (;;) {
      const v = await formDialog({ title, fields: [{ name: "n", label: "Nome della sessione", value }], confirmLabel });
      const n = v?.n.trim();
      if (!n) return null;
      if (validTmuxName(n)) return n;
      notify("Nel nome della sessione solo lettere, cifre, - e _ (niente spazi, punti o due punti)", "warn");
      value = n;
    }
  };

  /** Renames a tmux session on the server; the tab inside it (if any) follows the new name. */
  const renameSession = async (name: string) => {
    const n = await askSessionName(`Rinomina la sessione tmux «${name}»`, isSkipperSession(name) ? "" : name, "Rinomina");
    if (!n || n === name) return;
    try {
      await termApi.tmuxAction(conn.id, name, { kind: "renameSession", name: n });
      setTabs((ts) => ts.map((x) => (x.tmux === name ? { ...x, tmux: n, title: x.named ? x.title : n } : x)));
      setTmuxTick((k) => k + 1);
    } catch (err) {
      notifyError(err);
    }
  };

  /** New terminal in a tmux session with the name chosen by the user (or into it, if it exists). */
  const openNamedTmux = async () => {
    const n = await askSessionName("Nuovo terminale in tmux", "", "Apri");
    if (!n) return;
    const open = tabs.find((t) => t.tmux === n);
    if (open) return showTab(open.id);
    try {
      await termApi.tmuxNew(conn.id, n);
    } catch (err) {
      const msg = toAppError(err).message;
      if (!/esiste già/.test(msg)) return notifyError(err);
      if (!(await confirmDialog({ title: `La sessione «${n}» esiste già`, body: "Aprire un terminale agganciato a quella sessione?", confirmLabel: "Aggancia" }))) return;
    }
    void openTab(undefined, undefined, n);
  };

  /** Grows after a tmux action or Enter: the strip of windows reads them again. */
  const [tmuxTick, setTmuxTick] = useState(0);
  const tmuxDo = async (t: Tab, action: TmuxAction) => {
    if (!t.tmux) return;
    try {
      await termApi.tmuxAction(conn.id, t.tmux, action);
    } catch (err) {
      notifyError(err);
    }
    setTmuxTick((n) => n + 1);
    apis.current.get(t.id)?.focus();
  };
  const detachOthers = (t: Tab) => {
    const pid = apis.current.get(t.id)?.pid();
    if (!pid) return notify("Non so ancora quale sia il client di questa scheda: riprova fra poco", "warn");
    void tmuxDo(t, { kind: "detachOthers", pid });
  };

  const tmuxMenu = async (e: React.MouseEvent) => {
    const at = { x: e.clientX, y: e.clientY };
    const items: MenuItem[] = [
      {
        label: useTmux ? "✓ Nuovi terminali in tmux" : "Nuovi terminali in tmux",
        hint: "Sopravvivono alla chiusura e alle cadute di rete",
        onClick: () => setSetting("tmuxServers", { ...settings.tmuxServers, [conn.id]: !useTmux }),
      },
      { label: "Nuovo terminale in tmux con nome…", hint: "scegli il nome della sessione", onClick: () => void openNamedTmux() },
      "sep",
    ];
    try {
      const r = await termApi.tmuxSessions(conn.id);
      if (!r.installed) items.push({ header: "tmux non è installato su questo server" });
      else if (!r.sessions.length) items.push({ header: "Nessuna sessione tmux aperta" });
      else {
        items.push({ header: "Sessioni tmux sul server" });
        const mine = new Set(tabs.map((t) => t.tmux));
        for (const ss of r.sessions)
          items.push({
            key: ss.name,
            label: (
              <span className="font-mono">
                {ss.name}
                {mine.has(ss.name) ? " ●" : ""}
              </span>
            ),
            hint: `${ss.windows} ${ss.windows === 1 ? "finestra" : "finestre"}${ss.attached ? ` · ${ss.attached} collegat${ss.attached === 1 ? "o" : "i"}` : ""} · ${new Date(ss.activity * 1000).toLocaleString("it-IT", { dateStyle: "short", timeStyle: "short" })}`,
            children: [
              { label: mine.has(ss.name) ? "Mostra" : "Aggancia in un nuovo terminale", onClick: () => (mine.has(ss.name) ? showTab(tabs.find((t) => t.tmux === ss.name)!.id) : void openTab(undefined, undefined, ss.name)) },
              { label: "Rinomina la sessione…", onClick: () => void renameSession(ss.name) },
              { label: "Termina la sessione…", onClick: () => void killSession(ss.name, tabs.find((t) => t.tmux === ss.name)?.id) },
            ],
          });
      }
    } catch (err) {
      items.push({ header: toAppError(err).message });
    }
    setMenu({ ...at, items });
  };

  // ---------- right-click menu in the terminal ----------

  const paneMenu = async (t: Tab, e: React.MouseEvent) => {
    e.preventDefault();
    const at = { x: e.clientX, y: e.clientY };
    const api = apis.current.get(t.id);
    if (!api) return;
    if (paneIds.includes(t.id)) setFocusedSlot(paneIds.indexOf(t.id));
    setAlerts(({ [t.id]: _, ...rest }) => rest);
    let quick: QuickCommand[] = [];
    try {
      quick = await termApi.quickList(conn.id);
    } catch {
      /* menu without them */
    }
    const open = api.alive();
    setMenu({
      ...at,
      items: [
        { label: "Copia", hint: "⌘C", disabled: !api.hasSelection(), onClick: () => api.copy() },
        { label: "Incolla", hint: "⌘V", disabled: !open, onClick: () => api.pasteClipboard() },
        { label: "Seleziona tutto", onClick: () => api.selectAll() },
        { label: "Cerca…", hint: "⌘F", onClick: () => api.find() },
        { label: "Pulisci lo schermo", hint: "⌘K", onClick: () => api.clear() },
        { label: "Ridisegna", onClick: () => api.repaint() },
        ...(aiOff
          ? []
          : [
              "sep" as const,
              { label: "✨ Spiega la selezione", hint: "Assistente", disabled: !api.hasSelection(), onClick: () => explainAi(t, api.selection()) },
              { label: "✨ Spiega le ultime righe", hint: "Assistente", onClick: () => explainAi(t, api.lastLines(80)) },
              { label: "✨ Scrivi un comando…", hint: "⌘I", disabled: !open, onClick: () => api.openAi() },
            ]),
        "sep",
        {
          label: "Comandi rapidi",
          disabled: !open,
          children: [
            ...quick.map((q) => ({ key: q.id, label: q.name, hint: expandCommand(q.command, appPath, apps).slice(0, 60), onClick: () => void runCommand(q.command, true) })),
            ...(quick.length ? ["sep" as const] : []),
            { label: "Gestisci i comandi…", onClick: () => setManage(true) },
          ],
        },
        ...(appPath?.trim() ? [{ label: "Artisan…", disabled: !open, onClick: () => setArtisan(appPath) }] : []),
        "sep",
        ...(conn.kind !== "s3"
          ? [
              {
                label: api.hasSelection() ? `Apri in modifica «${api.selection().trim().slice(0, 40)}»` : "Apri in modifica",
                hint: api.hasSelection() ? undefined : "seleziona un percorso",
                disabled: !api.hasSelection(),
                onClick: () => void resolvePath(t, api.selection()).then(openInEditor, (err) => notifyError(err)),
              },
              { label: "Apri un file…", hint: "anche: cedit file", onClick: () => void openFileDialog(t) },
              { label: "Copia il comando cedit per ~/.bashrc", hint: "per zsh o tmux avviato altrove", onClick: () => void clipboardWrite(CEDIT_FN).then(() => notify("Copiato: incollalo in ~/.bashrc (o ~/.zshrc) sul server, poi apri un nuovo terminale")) },
              "sep" as const,
              { label: "Mostra nei File", disabled: !open, onClick: () => void showInFiles() },
              {
                label: "Carica file qui…",
                hint: "o trascinali nel terminale",
                disabled: !open,
                onClick: () => void openDialog({ multiple: true, title: "File da caricare nella cartella del terminale" }).then((r) => r && uploadHere(t.id, Array.isArray(r) ? r : [r])),
              },
              "sep" as const,
            ]
          : []),
        { label: "Nuovo terminale", onClick: () => void openTab() },
        ...(t.tmux
          ? [
              {
                label: "tmux",
                hint: t.tmux,
                disabled: !open,
                children: [
                  { label: "Dividi accanto", hint: "pannello a destra", onClick: () => void tmuxDo(t, { kind: "split", vertical: false }) },
                  { label: "Dividi sotto", hint: "pannello sotto", onClick: () => void tmuxDo(t, { kind: "split", vertical: true }) },
                  { label: "Zoom del pannello", hint: "a tutta finestra e ritorno", onClick: () => void tmuxDo(t, { kind: "zoom" }) },
                  { label: "Nuova finestra", onClick: () => void tmuxDo(t, { kind: "newWindow" }) },
                  "sep" as const,
                  { label: "Rinomina la sessione…", onClick: () => void renameSession(t.tmux!) },
                  { label: "Stacca gli altri client", hint: "altri terminali collegati a questa sessione", onClick: () => detachOthers(t) },
                  { label: "Termina la sessione…", onClick: () => void killSession(t.tmux!, t.id) },
                ],
              },
            ]
          : [{ label: "Nuovo terminale in tmux", onClick: () => void openTab(undefined, undefined, true) }, { label: "Nuovo terminale in tmux con nome…", onClick: () => void openNamedTmux() }]),
        { label: multi ? "Dividi… / un solo terminale" : "Dividi…", hint: "righe e colonne di terminali", onClick: () => setPicker(at) },
        { label: "Rinomina la scheda…", onClick: () => void renameTab(t) },
        { label: "Duplica la scheda", hint: "stessa cartella", onClick: () => void duplicateTab(t) },
      ],
    });
  };

  // ---------- render ----------

  // «In corso» (Home, ⌘K): the terminals, busy or finished and not seen yet.
  usePublishOpen(
    openSection,
    tabs.map((t) => ({
      tab: t.id,
      icon: "terminal",
      title: t.title,
      detail: t.tmux ? "tmux" : undefined,
      status: alerts[t.id] ? ("done" as const) : busy[t.id] ? ("busy" as const) : undefined,
      statusText: alerts[t.id] ?? (busy[t.id] ? "Qualcosa è in corso" : undefined),
      focus: () => {
        onShow?.();
        showTab(t.id);
      },
    })),
    activeId,
  );

  if (!allowed && !tabs.length)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 text-sm text-zinc-500">
        <p>
          «{conn.name}» è una connessione di <b className="text-red-600">produzione</b>.
        </p>
        <button className="btn btn-danger" onClick={() => void openTab()}>
          <TermIcon className="size-4" /> Apri un terminale su {host}
        </button>
      </div>
    );

  return (
    <div ref={rootRef} tabIndex={-1} className={`flex h-full min-h-0 flex-col outline-none ${conn.production ? "border-2 border-red-600" : ""}`} {...aiCtx}>
      <div className="flex flex-wrap items-center gap-1 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        {/* The tabs ask for their whole width (flex-auto, not flex-1 whose basis is 0): when they
            don't fit next to the buttons, the buttons wrap to the next row instead of covering them. */}
        <div className="flex min-w-52 flex-auto items-center gap-0.5 overflow-x-auto">
          {conn.production && <span className="mr-1 shrink-0 rounded bg-red-600 px-1.5 text-[10px] font-bold text-white">PRODUZIONE</span>}
          {tabs.map((t) => {
            const where = multi && paneIds.includes(t.id) ? String(paneIds.indexOf(t.id) + 1) : "";
            const st = states[t.id];
            return (
              <div
                key={t.id}
                data-tab-id={t.id}
                onPointerDown={(e) => onTabPointerDown(e, t.id)}
                onContextMenu={(e) => tabMenu(t, e)}
                className={`group flex shrink-0 items-center gap-1 rounded px-2 py-0.5 ${dragTab === t.id ? "opacity-60 ring-1 ring-sky-500" : ""} ${t.id === activeId ? "bg-zinc-200 dark:bg-zinc-800" : alerts[t.id] ? "bg-sky-100 hover:bg-sky-200 dark:bg-sky-950 dark:hover:bg-sky-900" : "hover:bg-zinc-100 dark:hover:bg-zinc-800/60"} ${paneIds.includes(t.id) ? "font-medium" : "text-zinc-500"}`}
                onClick={() => !tabDrag.current?.moved && showTab(t.id)}
                onDoubleClick={() => renameTab(t)}
                title="Clic: mostra nel pannello attivo · doppio clic: rinomina · trascina per spostarla · ⌘← ⌘→: scheda precedente / successiva"
              >
                {alerts[t.id] ? (
                  <span title={`Da guardare: ${alerts[t.id]}`} aria-label="da guardare">
                    <Circle className="size-2 fill-sky-500 text-sky-500" />
                  </span>
                ) : (
                  <span title={st === "open" ? (busy[t.id] ? "Qualcosa è in corso" : "Connesso") : st === "closed" ? "Chiuso" : "Connessione…"}>
                    <Circle className={`size-2 ${st === "open" ? `fill-emerald-500 text-emerald-500 ${busy[t.id] ? "motion-safe:animate-pulse" : ""}` : st === "closed" ? "fill-zinc-400 text-zinc-400" : "text-amber-500"}`} />
                  </span>
                )}
                {recording[t.id] && <span className="text-[9px] font-bold text-red-600">REC</span>}
                {braveOf(t) && (
                  <span title={braveTitle(braveOf(t)!)}>
                    <Flame className="brave-flicker size-3 text-red-600" />
                  </span>
                )}
                <span className="max-w-48 truncate">{t.title}</span>
                {t.tmux && (
                  <span className="rounded bg-emerald-600/15 px-1 text-[9px] font-semibold text-emerald-700 dark:text-emerald-400" title={`Sessione tmux ${t.tmux}: chiudendo la scheda resta attiva sul server`}>
                    tmux
                  </span>
                )}
                {where && <span className="text-zinc-400">{where}</span>}
                <button className="rounded p-0.5 opacity-50 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700" onClick={(e) => (e.stopPropagation(), void closeTab(t.id))} title={t.tmux ? "Chiudi la scheda (la sessione tmux resta attiva)" : "Chiudi il terminale"}>
                  <X className="size-3" />
                </button>
              </div>
            );
          })}
          <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => void openTab()} title="Nuovo terminale">
            <Plus className="size-3.5" />
          </button>
        </div>
        <GitBadge git={git} open={gitShown} onClick={() => (gitShown ? toggleGit() : (setGitOpen(true), store("term:git", "1")))} />
        <SplitButton shape={grid.shape} onPick={(s) => void splitTo(s)} hint="anche dal tasto destro nel terminale" />
        <button className={`btn px-2 py-0.5 text-xs ${useTmux ? "ring-1 ring-emerald-500" : ""}`} onClick={(e) => void tmuxMenu(e)} title={useTmux ? "tmux attivo per i nuovi terminali · sessioni sul server" : "Sessioni tmux sul server e terminali persistenti"}>
          <Layers className="size-3.5" /> tmux
        </button>
        {conn.ssh && (
          <AgentButton
            conn={agentConn}
            enabled={agents}
            onError={(m) => notify(`Agente: ${m}`, "err")}
            onLaunch={(command, session) => {
              window.dispatchEvent(new Event("connector:agent-started"));
              void openTab(undefined, `${command}\r`, undefined, session);
            }}
            onCommand={(command) => void openTab(undefined, command)}
          />
        )}
        {conn.ssh && brave && <BraveButton conn={agentConn} />}
        <button className="btn px-2 py-0.5 text-xs" onClick={commandsMenu} title="Comandi rapidi">
          <Zap className="size-3.5" /> Comandi
        </button>
        {appPath?.trim() && (
          <>
            <AppPicker apps={apps} value={appPath} onChange={setAppSel} quiet />
            <button className="btn px-2 py-0.5 text-xs" onClick={() => setArtisan(appPath)} title={`Comandi artisan dell'app ${appPath} e Tinker`}>
              <Feather className="size-3.5" /> Artisan
            </button>
          </>
        )}
        <button className={`btn px-2 py-0.5 text-xs ${activeId && recording[activeId] ? "text-red-600 ring-1 ring-red-500" : ""}`} onClick={toggleRecord} disabled={!activeId} title="Registra l'output del terminale attivo in un file di testo sul Mac">
          <Circle className={`size-3 ${activeId && recording[activeId] ? "fill-red-600" : ""}`} /> {activeId && recording[activeId] ? "Ferma" : "Registra"}
        </button>
        {conn.kind !== "s3" && (
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void openFileDialog(tabs.find((t) => t.id === activeId))} title="Apre un file del server nell'editor qui sotto (anche con il comando cedit FILE nella shell)">
            <FileText className="size-3.5" /> Apri file…
          </button>
        )}
        {conn.kind !== "s3" && (
          <button className={`btn px-2 py-0.5 text-xs ${filesOpen ? "ring-1 ring-sky-500" : ""}`} onClick={toggleFiles} title="Pannello con i file della cartella della shell, accanto al terminale">
            <FolderTree className="size-3.5" /> File
          </button>
        )}
        {conn.kind !== "s3" && (
          <button className="btn px-2 py-0.5 text-xs" onClick={showInFiles} disabled={!activeId} title="Apre la cartella corrente del terminale nella scheda File">
            <FolderOpen className="size-3.5" /> Mostra nei File
          </button>
        )}
        <span className="ml-1 flex items-center gap-0.5 text-[11px] text-zinc-500" title="Dimensione del testo (⌘+ / ⌘− / ⌘0 nel terminale)">
          <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomBy(-1)}>
            −
          </button>
          <button className="w-9 rounded tabular-nums hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomBy(0)}>
            {Math.round(zoom * 100)}%
          </button>
          <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomBy(1)}>
            +
          </button>
        </span>
      </div>
      {(() => {
        const t = tabs.find((x) => x.id === activeId);
        return t?.tmux && states[t.id] === "open" ? <TmuxWindows key={t.id} connId={conn.id} session={t.tmux} production={conn.production} connName={conn.name} tick={tmuxTick + enterTick} onAction={(a) => tmuxDo(t, a)} /> : null;
      })()}
      {conn.ssh && <AgentStrip serverId={conn.id} onNote={notify} />}
      <div className="flex min-h-0 flex-1">
      <div ref={panes} className="relative min-h-0 min-w-0 flex-1" style={tabs.length ? gridStyle(grid) : { display: "flex" }} onKeyDownCapture={onPaneKey}>
        {tabs.map((t) => {
          const slot = paneIds.indexOf(t.id);
          const shown = slot >= 0;
          return (
            <div
              key={t.id}
              className={shown ? `relative min-h-0 min-w-0 ${braveOf(t) ? "brave-frame" : ""} ${dropOn === t.id ? "ring-2 ring-sky-500 ring-inset" : multi && slot === focusSlot ? "ring-1 ring-sky-500/60 ring-inset" : ""}` : "hidden"}
              style={shown ? cellStyle(slot, grid.shape) : undefined}
            >
              <TerminalPane
                ref={(api) => {
                  if (api) apis.current.set(t.id, api);
                  else apis.current.delete(t.id);
                  registerTerminal(t.id, api ? { server: conn.id === "local" ? "Questo Mac" : conn.name, production: !!conn.production, title: () => tabsRef.current.find((x) => x.id === t.id)?.title ?? t.title, api, local: conn.id === "local", tmux: () => tabsRef.current.find((x) => x.id === t.id)?.tmux } : null);
                }}
                termId={t.id}
                connId={conn.id}
                cwd={t.cwd}
                initialInput={t.initialInput}
                tmux={t.tmux}
                onEdit={(path) => void openInEditor(path)}
                onOpenPath={conn.kind === "s3" ? undefined : (raw, line) => void resolvePath(t, raw).then((p) => openInEditor(p, line, false), (err) => notifyError(err))}
                onNoTmux={() => {
                  setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, tmux: undefined } : x)));
                  notify("tmux non è installato su questo server: il terminale è una shell normale e non sopravvive alla chiusura (sudo apt install tmux)", "warn", { key: "no-tmux" });
                }}
                production={conn.production}
                connName={conn.name}
                onAlert={(title, body) => onAlert(t, title, body)}
                onContextMenu={(e) => void paneMenu(t, e)}
                aiInfo={aiOff ? undefined : () => aiInfo(t)}
                zoom={zoom}
                onZoom={setZoomBy}
                onFocus={() => (slot >= 0 && setFocusedSlot(slot), alerts[t.id] && setAlerts(({ [t.id]: _, ...rest }) => rest))}
                onOutput={() => onOutput(t.id)}
                onTitle={(title) => onTitle(t, title)}
                onProgress={(working) => onProgram(t.id, working ? "busy" : null)}
                onInput={() => noteKey(activityOf(t.id), Date.now())}
                onState={(s) => setStates((m) => ({ ...m, [t.id]: s }))}
              />
            </div>
          );
        })}
        {/* A grid with fewer tabs than panes: an empty pane opens a terminal there. */}
        {tabs.length > 0 &&
          paneIds.map(
            (id, k) =>
              !id && (
                <div key={`empty${k}`} className="flex min-h-0 min-w-0 items-center justify-center rounded border border-dashed border-zinc-300 dark:border-zinc-700" style={cellStyle(k, grid.shape)}>
                  <button className="btn text-xs" onClick={() => (setFocusedSlot(k), void openTab())}>
                    <TermIcon className="size-3.5" /> Nuovo terminale qui
                  </button>
                </div>
              ),
          )}
        {multi && tabs.length > 0 && <GridLines grid={grid} container={panes} />}
        {!tabs.length && (
          <div className="flex flex-1 items-center justify-center text-sm text-zinc-500">
            <button className="btn" onClick={() => void openTab()}>
              <TermIcon className="size-4" /> Nuovo terminale
            </button>
          </div>
        )}
      </div>
      {filesOpen && conn.kind !== "s3" && (
        <TermFilesPanel
          connId={conn.id}
          connName={conn.name}
          shellDir={cwd}
          refreshKey={enterTick}
          onOpenFile={(p) => void openInEditor(p)}
          onRun={(c, enter) => void runCommand(c, enter)}
          onDropOnTerm={typePath}
          onClose={toggleFiles}
        />
      )}
      {gitShown && <GitPanel conn={conn} fsId={conn.id} git={git} onClose={toggleGit} onOpenFile={(p, line) => void openInEditor(p, line)} onShowDir={(d) => navigate({ type: "files", connId: conn.id, path: d })} />}
      </div>
      {edit && (
        <FileEditor
          key={edit.entry.path}
          fsId={conn.id}
          entry={edit.entry}
          protocol={edit.protocol}
          goto={edit.goto}
          conn={conn}
          onClose={() => (setEdit(null), (editDirty.current = false), active()?.focus())}
          onSaved={() => {}}
          onDirty={(d) => (editDirty.current = d)}
        />
      )}
      {picker && <GridPicker x={picker.x} y={picker.y} shape={grid.shape} onPick={(g) => void splitTo(g)} onClose={() => setPicker(null)} />}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
      {manage && <QuickCommandsDialog conn={conn} onClose={() => setManage(false)} />}
      {artisan && <ArtisanDialog serverId={conn.id} app={artisan} onRun={(c, enter) => void runCommand(c, enter)} onClose={() => setArtisan(null)} />}
    </div>
  );
}
