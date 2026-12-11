/**
 * One SSH terminal (xterm.js): pty resize, links, search (⌘F), zoom (⌘+ / ⌘− / ⌘0),
 * reconnect after the connection drops. The shell PID arrives through OSC 1337 (for
 * «Mostra nei File»).
 */
import { openAiPanel } from "../ai/AiPanel";
import { aiAsk as aiAskFn, isCancel, sanitizeForPty, type AiRun } from "../../lib/ai";
import { useAiBlocked } from "../ai/AiButton";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronUp, Loader2, Plug, Sparkles, X } from "lucide-react";
import { notify } from "../../lib/notify";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import { toAppError } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";
import { monoStack, useSettings, type Settings } from "../../lib/settings";
import { useTheme } from "../../lib/theme";
import { termTheme } from "./themes";
import { findPaths, pathAt } from "./pathLinks";

/** The sidebar's green dot counts open terminals: ask it to refresh (App listens to this event). */
const openChanged = () => window.dispatchEvent(new Event("connector:connections-changed"));
import { b64bytes, termApi, type TermEvent } from "./termApi";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { Terminal } from "@xterm/xterm";

export interface TerminalApi {
  /** Types text (a command: add "\r" to run it). */
  send(text: string): void;
  /** Pastes text as a paste (bracketed paste: shells and Claude Code don't run it line by line). */
  paste(text: string): void;
  /** The program asked for bracketed paste: a paste reaches it whole, its newlines don't press Enter. */
  bracketedPaste(): boolean;
  focus(): void;
  pid(): number | null;
  /** Shell still running. */
  alive(): boolean;
  hasSelection(): boolean;
  selection(): string;
  copy(): void;
  /** Reads the Mac clipboard and pastes it (with the production check). */
  pasteClipboard(): void;
  selectAll(): void;
  clear(): void;
  /** Rebuilds the glyph cache of the GPU renderer and draws the whole screen again. */
  repaint(): void;
  find(): void;
  /** The last `n` lines of the screen and scrollback, as text. */
  lastLines(n: number): string;
  /** Opens the Assistente's «what do you want to do» bar (⌘I). */
  openAi(): void;
}

/** Mac clipboard through the Tauri plugin (WKWebView refuses writes without a user gesture, e.g. OSC 52). */
export async function clipboardWrite(text: string) {
  try {
    const { writeText } = await import("@tauri-apps/plugin-clipboard-manager");
    await writeText(text);
  } catch {
    await navigator.clipboard.writeText(text).catch(() => {});
  }
}
async function clipboardRead(): Promise<string> {
  try {
    const { readText } = await import("@tauri-apps/plugin-clipboard-manager");
    return (await readText()) ?? "";
  } catch {
    return navigator.clipboard.readText().catch(() => "");
  }
}

/**
 * Live terminals. The WebGL addon shares one glyph atlas among the terminals with the same font,
 * size and colours (side by side, other tabs): clearing it for one terminal leaves the others
 * pointing at old atlas positions, now holding other glyphs (characters swapped in still rows).
 * So the atlas is only ever cleared for all of them, in one synchronous pass.
 */
const liveTerms = new Set<Terminal>();
function repaintAll() {
  for (const t of liveTerms) t.clearTextureAtlas();
  for (const t of liveTerms) t.refresh(0, t.rows - 1);
}
let repaintTimer: ReturnType<typeof setTimeout> | undefined;
/** Window back in front or visible, or a terminal shown again: one repaint of all, shortly after. */
function scheduleRepaintAll() {
  clearTimeout(repaintTimer);
  repaintTimer = setTimeout(repaintAll, 150);
}
const onWindowShown = () => document.visibilityState === "visible" && scheduleRepaintAll();
function addLiveTerm(t: Terminal) {
  if (!liveTerms.size) {
    window.addEventListener("focus", onWindowShown);
    document.addEventListener("visibilitychange", onWindowShown);
  }
  liveTerms.add(t);
}
function removeLiveTerm(t: Terminal) {
  if (!liveTerms.delete(t) || liveTerms.size) return;
  window.removeEventListener("focus", onWindowShown);
  document.removeEventListener("visibilitychange", onWindowShown);
  clearTimeout(repaintTimer);
}

/** xterm options from Impostazioni → Terminale (font, cursor, scrollback, colours). */
export function termOptions(s: Settings, zoom: number, dark: boolean) {
  return {
    fontFamily: monoStack(s.termFont),
    fontSize: Math.round(s.termFontSize * zoom),
    cursorBlink: s.termCursorBlink,
    cursorStyle: s.termCursor,
    scrollback: s.termScrollback,
    scrollSensitivity: s.termScrollSpeed,
    macOptionIsMeta: s.termOptionMeta,
    // With tmux «mouse on» or Claude Code's mouse mode, Option+drag still selects text.
    macOptionClickForcesSelection: true,
    theme: termTheme(s.termTheme, dark),
  };
}

export const TerminalPane = forwardRef<
  TerminalApi,
  {
    termId: string;
    connId: string;
    cwd?: string;
    zoom: number;
    onZoom: (dir: 1 | -1 | 0) => void;
    onFocus: () => void;
    onState?: (s: "connecting" | "open" | "closed") => void;
    /** Text typed right after the shell opens (a quick command). */
    initialInput?: string;
    /** Production server: pasting several lines asks for confirmation. */
    production?: boolean;
    /** Connection name, for the production confirmation. */
    connName?: string;
    /** Bell or desktop notification request (OSC 9 / OSC 777) from the program in the terminal. */
    onAlert?: (title: string, body: string) => void;
    onContextMenu?: (e: React.MouseEvent) => void;
    /** Assistente (⌘I): host, system and folder of the shell, for a proposed command. */
    aiInfo?: () => Promise<string>;
    /** tmux session to attach to (created if missing) instead of a plain shell. */
    tmux?: string;
    /** tmux was asked for but is not installed on the server: it is a plain shell. */
    onNoTmux?: () => void;
    /** `cedit FILE` in the shell (OSC 1337;ConnectorEdit=<absolute path>). */
    onEdit?: (path: string) => void;
    /** Output arrived / a key was typed: «in corso» and «finito» of the tab. */
    onOutput?: () => void;
    onInput?: () => void;
    /** Window title set by the program (OSC 0/2; in tmux from tmux, with the session's name). */
    onTitle?: (title: string) => void;
    /** Progress of the program (OSC 9;4): true while working, false when it says it is done. */
    onProgress?: (working: boolean) => void;
    /** ⌘clic on a path in the output (as written: relative, ~, with its line if any). */
    onOpenPath?: (path: string, line?: number) => void;
  }
>(function TerminalPane({ termId, connId, cwd, zoom, onZoom, onFocus, onState, initialInput, production, connName, onAlert, onContextMenu, aiInfo, tmux, onNoTmux, onEdit, onOpenPath, onOutput, onInput, onTitle, onProgress }, ref) {
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const search = useRef<SearchAddon | null>(null);
  const pid = useRef<number | null>(null);
  const webgl = useRef<{ dispose(): void } | null>(null);
  const webglLosses = useRef(0);
  const [state, setState] = useState<"connecting" | "open" | "closed">("connecting");
  const [closedWhy, setClosedWhy] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [find, setFind] = useState<string | null>(null);
  const { resolved } = useTheme();
  const settings = useSettings();
  const latest = useRef({ onZoom, onFocus, onState, cwd, initialInput, production, connName, onAlert, settings, tmux, onNoTmux, onEdit, onOpenPath, onOutput, onInput, onTitle, onProgress, aiInfo });
  latest.current = { onZoom, onFocus, onState, cwd, initialInput, production, connName, onAlert, settings, tmux, onNoTmux, onEdit, onOpenPath, onOutput, onInput, onTitle, onProgress, aiInfo };
  // Assistente: «describe what you want» bar (⌘I); the command is typed, never run.
  const [aiAsk, setAiAsk] = useState<string | null>(null);
  const [aiRun, setAiRun] = useState<AiRun | null>(null);
  const aiBlocked = useAiBlocked();
  const aiOn = settings.aiEnabled && !aiBlocked && !!aiInfo;
  const aiOnRef = useRef(aiOn);
  aiOnRef.current = aiOn;
  const lastLines = (n: number) => {
    const b = term.current?.buffer.active;
    if (!b) return "";
    const line = (i: number) => b.getLine(i)?.translateToString(true) ?? "";
    // From the last line with text: a fresh terminal has its text at the top and empty rows below.
    let end = b.length - 1;
    while (end >= 0 && !line(end).trim()) end--;
    const out: string[] = [];
    for (let i = Math.max(0, end - n + 1); i <= end; i++) out.push(line(i));
    return out.join("\n");
  };
  const askAi = async (question: string) => {
    const t = term.current;
    const info = latest.current.aiInfo;
    if (!t || !info) return;
    const sel = t.getSelection();
    try {
      const context = `${await info()}\n\n${sel ? "Testo selezionato nel terminale" : "Ultime righe del terminale"}:\n${sel || lastLines(60)}`;
      const run = aiAskFn("shellCommand", context, { question });
      setAiRun(run);
      const cmd = sanitizeForPty(await run.done);
      setAiAsk(null);
      if (!cmd) return notify("L'Assistente non ha proposto nessun comando", "warn");
      if (stateRef.current !== "open") return notify("Il terminale non è aperto", "err");
      // More than one line could run as it arrives (a shell without bracketed paste): shown, not typed.
      if (cmd.includes("\n")) return openAiPanel({ title: "Comandi proposti", task: "shellCommand", context: context, answer: "Più righe: copiale e lanciale una alla volta.\n\n```sh\n" + cmd + "\n```", production: !!latest.current.production });
      void termApi.write(termId, cmd);
      t.focus();
    } catch (e) {
      if (!isCancel(e)) notify(e instanceof Error ? e.message : String(e), "err");
    } finally {
      setAiRun(null);
    }
  };
  /**
   * GPU renderer (Impostazioni → Terminale → Accelerazione GPU). WebKit keeps few WebGL contexts and
   * can empty the glyph cache without losing the context: backgrounds drawn, characters gone. On a
   * loss, back to the DOM renderer with the whole screen drawn again; WebGL is tried once more.
   */
  const dropWebgl = () => {
    const gl = webgl.current;
    webgl.current = null;
    try {
      gl?.dispose();
    } catch {
      /* already gone */
    }
    const t = term.current;
    if (t) t.refresh(0, t.rows - 1);
  };
  const loadWebgl = () => {
    const t = term.current;
    if (!t || webgl.current || !latest.current.settings.termWebgl) return;
    void import("@xterm/addon-webgl")
      .then(({ WebglAddon }) => {
        if (term.current !== t || webgl.current || !latest.current.settings.termWebgl) return;
        const gl = new WebglAddon();
        gl.onContextLoss(() => {
          if (webgl.current !== gl) return;
          dropWebgl();
          if (webglLosses.current++ === 0) setTimeout(loadWebgl, 1000);
        });
        t.loadAddon(gl);
        webgl.current = gl;
        t.refresh(0, t.rows - 1);
      })
      .catch(() => {});
  };
  /** Automatic reconnection after a drop: attempt number and seconds left (null = none planned). */
  const [retry, setRetry] = useState<{ n: number; left: number } | null>(null);
  const retryTimer = useRef<ReturnType<typeof setInterval> | null>(null);
  const stopRetry = () => {
    if (retryTimer.current) clearInterval(retryTimer.current);
    retryTimer.current = null;
    setRetry(null);
  };
  const DELAYS = [1, 2, 5, 10, 10];
  const planRetry = (n: number) => {
    if (!latest.current.settings.termAutoReconnect || n >= DELAYS.length) return setRetry(null);
    if (retryTimer.current) clearInterval(retryTimer.current);
    let left = DELAYS[n];
    setRetry({ n: n + 1, left });
    retryTimer.current = setInterval(() => {
      left -= 1;
      if (left > 0) return setRetry({ n: n + 1, left });
      if (retryTimer.current) clearInterval(retryTimer.current);
      retryTimer.current = null;
      void connect(false, n + 1);
    }, 1000);
  };
  useEffect(() => () => void (retryTimer.current && clearInterval(retryTimer.current)), []);
  const stateRef = useRef(state);
  stateRef.current = state;

  const setS = (s: "connecting" | "open" | "closed") => {
    stateRef.current = s;
    setState(s);
    latest.current.onState?.(s);
  };

  /** Paste with a confirmation on production when it is more than one line. */
  const pasteChecked = async (text: string) => {
    const t = term.current;
    if (!t || !text || stateRef.current !== "open") return;
    if (latest.current.production && /[\r\n]./.test(text.trimEnd())) {
      const lines = text.trimEnd().split(/\r?\n/).length;
      const ok = await confirmProd({
        action: `Incollare ${lines} righe`,
        target: latest.current.connName ?? "questo server",
        detail: `${text.slice(0, 600)}${text.length > 600 ? "\n…" : ""}\n\nUna shell può eseguire ogni riga appena la riceve.`,
        button: "Incolla",
      });
      if (!ok) return t.focus();
    }
    t.paste(text);
    t.focus();
  };

  useImperativeHandle(ref, () => ({
    send: (text) => {
      if (stateRef.current === "open") void termApi.write(termId, text);
    },
    paste: (text) => void pasteChecked(text),
    bracketedPaste: () => !!term.current?.modes.bracketedPasteMode,
    focus: () => term.current?.focus(),
    pid: () => pid.current,
    alive: () => stateRef.current === "open",
    hasSelection: () => !!term.current?.hasSelection(),
    selection: () => term.current?.getSelection() ?? "",
    copy: () => {
      const t = term.current;
      if (t?.hasSelection()) void clipboardWrite(t.getSelection());
    },
    pasteClipboard: () => void clipboardRead().then(pasteChecked),
    selectAll: () => term.current?.selectAll(),
    clear: () => term.current?.clear(),
    repaint: repaintAll,
    find: () => setFind(""),
    lastLines,
    openAi: () => aiOnRef.current && setAiAsk((a) => a ?? ""),
  }));

  /**
   * Opens the shell (also to reconnect: same id, the text already shown stays). `attempt` > 0:
   * an automatic reconnection after a drop; failing again plans the next one.
   */
  const connect = async (first: boolean, attempt = 0) => {
    const t = term.current;
    if (!t) return;
    if (!attempt) stopRetry();
    setRetry(null);
    setS("connecting");
    setError(null);
    if (!first) t.write("\r\n\x1b[2m— riconnessione —\x1b[0m\r\n");
    const onEvent = (e: TermEvent) => {
      if (e.type === "data") {
        t.write(b64bytes(e.b64));
        latest.current.onOutput?.();
      }
      else {
        setClosedWhy(e.type === "exit" ? `La shell è terminata${e.code ? ` (codice ${e.code})` : ""}.` : `Connessione chiusa (${e.reason}).`);
        setS("closed");
        openChanged();
        // A drop (not the shell ending, nor a tmux detach): try again by itself.
        if (e.type === "closed" && !e.requested) planRetry(0);
      }
    };
    try {
      await termApi.open(connId, termId, t.cols, t.rows, latest.current.cwd, latest.current.tmux, latest.current.settings.termTmuxMouse, onEvent);
      setS("open");
      openChanged();
      // Resizes during the connection (layout settling, a pane shown meanwhile) were not
      // forwarded: the remote pty would stay at the opening width and cut long lines.
      try {
        if (host.current?.offsetWidth) fit.current?.fit();
      } catch {
        /* hidden */
      }
      void termApi.resize(termId, t.cols, t.rows);
      const init = latest.current.initialInput;
      if (first && init) setTimeout(() => void termApi.write(termId, init), 400);
      t.focus();
    } catch (e) {
      setError(toAppError(e).message);
      setClosedWhy("");
      setS("closed");
      if (attempt) planRetry(attempt);
    }
  };

  useEffect(() => {
    let disposed = false;
    let ro: ResizeObserver | null = null;
    (async () => {
      const [{ Terminal }, { FitAddon }, { SearchAddon }, { WebLinksAddon }, { Unicode11Addon }, { ClipboardAddon }] = await Promise.all([
        import("@xterm/xterm"),
        import("@xterm/addon-fit"),
        import("@xterm/addon-search"),
        import("@xterm/addon-web-links"),
        import("@xterm/addon-unicode11"),
        import("@xterm/addon-clipboard"),
        import("@xterm/xterm/css/xterm.css"),
      ]);
      if (disposed || !host.current) return;
      const t = new Terminal({ ...termOptions(settings, zoom, resolved === "dark"), allowProposedApi: true });
      const f = new FitAddon();
      const s = new SearchAddon();
      t.loadAddon(f);
      t.loadAddon(s);
      t.loadAddon(new WebLinksAddon((_e, uri) => void openUrl(uri)));
      // Widths of emoji and symbols as modern programs (Claude Code, starship) expect them.
      t.loadAddon(new Unicode11Addon());
      t.unicode.activeVersion = "11";
      // OSC 52 (copy from vim, tmux, Claude Code — also over SSH) → Mac clipboard. Reading the
      // clipboard from the server is not allowed.
      t.loadAddon(
        new ClipboardAddon(undefined, {
          readText: async () => "",
          writeText: async (_sel, text) => clipboardWrite(text),
        }),
      );
      t.open(host.current);
      // Paths in the output: underlined while ⌘ is held, ⌘clic opens them in the editor. The
      // click is taken on the host, before xterm: it works also when a program captures the
      // mouse (tmux «mouse on», Claude Code), where xterm sends the clicks to the program.
      t.registerLinkProvider({
        provideLinks: (y, cb) => {
          const line = t.buffer.active.getLine(y - 1)?.translateToString(true) ?? "";
          const found = latest.current.onOpenPath ? findPaths(line) : [];
          cb(
            found.map((p) => {
              const decorations = { underline: false, pointerCursor: false };
              return {
                range: { start: { x: p.start + 1, y }, end: { x: p.end, y } },
                text: p.path,
                decorations,
                activate: () => {},
                hover: (ev: MouseEvent) => {
                  decorations.underline = ev.metaKey;
                  decorations.pointerCursor = ev.metaKey;
                },
              };
            }),
          );
        },
      });
      // The right button is Skipper's menu: not sent to the program (tmux «mouse on» would open its
      // own menu too, under Skipper's). Caught before xterm; the contextmenu event still comes.
      for (const type of ["mousedown", "mouseup"] as const)
        host.current.addEventListener(type, (ev) => ev.button === 2 && ev.stopPropagation(), true);
      host.current.addEventListener(
        "mousedown",
        (ev) => {
          if (!ev.metaKey || ev.button !== 0 || !latest.current.onOpenPath) return;
          const screen = host.current?.querySelector(".xterm-screen");
          if (!screen) return;
          const r = screen.getBoundingClientRect();
          const col = Math.floor(((ev.clientX - r.left) / r.width) * t.cols);
          const row = Math.floor(((ev.clientY - r.top) / r.height) * t.rows);
          if (col < 0 || row < 0 || col >= t.cols || row >= t.rows) return;
          const text = t.buffer.active.getLine(t.buffer.active.viewportY + row)?.translateToString(true) ?? "";
          const p = pathAt(text, col);
          if (!p) return;
          ev.preventDefault();
          ev.stopImmediatePropagation();
          latest.current.onOpenPath(p.path, p.line);
        },
        true,
      );
      term.current = t;
      fit.current = f;
      search.current = s;
      loadWebgl();
      // Shell PID from our start-up command (OSC 1337;ConnectorPid=N).
      t.parser.registerOscHandler(1337, (data) => {
        const m = /^ConnectorPid=(\d+)/.exec(data);
        if (m) pid.current = Number(m[1]);
        if (data === "ConnectorNoTmux") latest.current.onNoTmux?.();
        if (data.startsWith("ConnectorEdit=")) latest.current.onEdit?.(data.slice("ConnectorEdit=".length));
        return true;
      });
      // Notifications: bell, OSC 9 (iTerm2 style; «9;4;state;…» is ConEmu's progress: working
      // with 1 (a percentage) or 3 (no percentage); 0 gone, 2 error, 4 paused) and OSC 777;notify;title;body.
      t.onBell(() => latest.current.onAlert?.("Campanello", ""));
      t.parser.registerOscHandler(9, (data) => {
        const pr = /^4;(\d)/.exec(data);
        if (pr) latest.current.onProgress?.(pr[1] === "1" || pr[1] === "3");
        else if (!/^\d;/.test(data)) latest.current.onAlert?.("", data);
        return true;
      });
      // Title (Claude Code: «◐ …» while it works, «✳ …» when it waits): «in corso» / «finito».
      t.onTitleChange((title) => latest.current.onTitle?.(title));
      t.parser.registerOscHandler(777, (data) => {
        const [kind, title = "", ...body] = data.split(";");
        if (kind === "notify") latest.current.onAlert?.(title, body.join(";"));
        return true;
      });
      t.onSelectionChange(() => {
        if (latest.current.settings.termCopyOnSelect && t.hasSelection()) void clipboardWrite(t.getSelection());
      });
      // ⌘V / menu paste: through pasteChecked (confirmation on production, bracketed paste kept).
      // Capture on the host: runs before xterm's own listener on its textarea.
      host.current.addEventListener(
        "paste",
        (ev) => {
          ev.preventDefault();
          ev.stopImmediatePropagation();
          void pasteChecked(ev.clipboardData?.getData("text/plain") ?? "");
        },
        true,
      );
      t.onData((d) => {
        latest.current.onInput?.();
        if (stateRef.current === "open") void termApi.write(termId, d);
      });
      t.onResize(({ cols, rows }) => {
        if (stateRef.current === "open") void termApi.resize(termId, cols, rows);
      });
      t.attachCustomKeyEventHandler((ev) => {
        // Shift+Enter: ESC CR, the «new line without sending» of Claude Code (same as Option+Enter).
        if (ev.key === "Enter" && ev.shiftKey && !ev.ctrlKey && !ev.metaKey && !ev.altKey) {
          if (ev.type === "keydown" && stateRef.current === "open") void termApi.write(termId, "\x1b\r");
          return false;
        }
        // Option as Meta only on letters (Alt+b / Alt+f, tmux, Claude Code): with digits and symbols
        // Option types what the keyboard says — on the Italian layout ~ is Option+5, @ Option+ò,
        // # Option+à, [ ] Option+è / Option++.
        if (ev.altKey && !ev.ctrlKey && !ev.metaKey && latest.current.settings.termOptionMeta && !/^Key[A-Z]$/.test(ev.code) && ev.key.length === 1) {
          if (ev.type === "keydown" && stateRef.current === "open") void termApi.write(termId, ev.key);
          return false;
        }
        if (ev.type !== "keydown" || !(ev.metaKey || (ev.ctrlKey && ev.shiftKey))) return true;
        const k = ev.key.toLowerCase();
        if (k === "f") return setFind(""), false;
        if (k === "=" || k === "+") return latest.current.onZoom(1), false;
        if (k === "-") return latest.current.onZoom(-1), false;
        if (k === "0") return latest.current.onZoom(0), false;
        if (k === "c" && t.hasSelection()) return void clipboardWrite(t.getSelection()), false;
        if (k === "k") return t.clear(), false;
        // ⌘A (Modifica → Seleziona tutto, lib/selectAll.ts): all the scrollback, as in Terminal.
        if (k === "a" && ev.metaKey) return ev.preventDefault(), t.selectAll(), false;
        if (k === "i" && ev.metaKey && aiOnRef.current) return setAiAsk((a) => a ?? ""), false;
        return true;
      });
      t.textarea?.addEventListener("focus", () => latest.current.onFocus());
      try {
        f.fit();
      } catch {
        /* hidden */
      }
      // Glyph cache rebuilt (for all terminals, see liveTerms) when the window comes back (sleep,
      // another Space) and when a terminal is shown again (tab, view, side by side): a cache
      // emptied by WebKit meanwhile is redrawn.
      addLiveTerm(t);
      let hidden = !host.current.offsetWidth;
      ro = new ResizeObserver(() => {
        const shown = !!host.current?.offsetWidth;
        if (shown && hidden) scheduleRepaintAll();
        hidden = !shown;
        try {
          if (shown) f.fit();
        } catch {
          /* not visible */
        }
      });
      ro.observe(host.current);
      void connect(true);
    })();
    return () => {
      disposed = true;
      ro?.disconnect();
      if (term.current) removeLiveTerm(term.current);
      webgl.current = null;
      void termApi.close(termId).then(openChanged);
      term.current?.dispose();
      term.current = null;
    };
    // The terminal lives as long as the pane.
  }, [termId, connId]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const t = term.current;
    if (!t) return;
    Object.assign(t.options, termOptions(settings, zoom, resolved === "dark"));
    if (!settings.termWebgl) dropWebgl();
    else if (!webgl.current) {
      webglLosses.current = 0;
      loadWebgl();
    }
    try {
      fit.current?.fit();
    } catch {
      /* hidden */
    }
  }, [zoom, resolved, settings]);

  const findNext = (dir: 1 | -1) => {
    if (!find) return;
    const opts = { decorations: { matchOverviewRuler: "#f59e0b", activeMatchColorOverviewRuler: "#0284c7", matchBackground: "#f59e0b55", activeMatchBackground: "#0284c788" } };
    if (dir > 0) search.current?.findNext(find, opts);
    else search.current?.findPrevious(find, opts);
  };

  return (
    <div className="relative flex h-full min-h-0 flex-col" onMouseDown={() => latest.current.onFocus()} onContextMenu={onContextMenu} data-term-drop={termId}>
      {aiAsk !== null && (
        <div className={`absolute top-2 left-1/2 z-20 flex w-[min(640px,calc(100%-24px))] -translate-x-1/2 items-center gap-2 rounded-md border bg-white px-2 py-1.5 text-xs shadow-lg dark:bg-zinc-900 ${production ? "border-red-500" : "border-violet-300 dark:border-violet-800"}`}>
          {aiRun ? <Loader2 className="size-3.5 shrink-0 animate-spin text-violet-600" /> : <Sparkles className="size-3.5 shrink-0 text-violet-600" />}
          <input
            autoFocus
            className="field min-w-0 flex-1 py-0.5 text-xs"
            placeholder={`Cosa vuoi fare? Es. «i 10 file più grandi in /var/log» · ↩ scrive il comando, senza eseguirlo${production ? " · PRODUZIONE" : ""}`}
            value={aiAsk}
            disabled={!!aiRun}
            onChange={(e) => setAiAsk(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && aiAsk.trim()) void askAi(aiAsk.trim());
              if (e.key === "Escape") (aiRun ? aiRun.cancel() : (setAiAsk(null), term.current?.focus()));
            }}
          />
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={aiRun ? "Annulla" : "Chiudi (Esc)"} onClick={() => (aiRun ? aiRun.cancel() : (setAiAsk(null), term.current?.focus()))}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      {find !== null && (
        <div className="absolute top-1 right-3 z-10 flex items-center gap-1 rounded-md border border-zinc-300 bg-white px-1.5 py-1 text-xs shadow dark:border-zinc-700 dark:bg-zinc-900">
          <input
            autoFocus
            className="field w-48 py-0.5 text-xs"
            placeholder="Cerca nell'output"
            value={find}
            onChange={(e) => setFind(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") findNext(e.shiftKey ? -1 : 1);
              if (e.key === "Escape") (setFind(null), search.current?.clearDecorations(), term.current?.focus());
            }}
          />
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => findNext(-1)} title="Precedente (⇧Invio)">
            <ChevronUp className="size-3.5" />
          </button>
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => findNext(1)} title="Successivo (Invio)">
            <ChevronDown className="size-3.5" />
          </button>
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => (setFind(null), search.current?.clearDecorations(), term.current?.focus())} title="Chiudi (Esc)">
            <X className="size-3.5" />
          </button>
        </div>
      )}
      {/* The margin is outside the host: FitAddon reads the host's border-box height (padding included) and,
          with the padding on it, could propose one row/column too many, clipped at the bottom (tmux status line). */}
      <div className="relative min-h-0 flex-1 overflow-hidden" style={{ background: termTheme(settings.termTheme, resolved === "dark").background }}>
        <div ref={host} className="absolute inset-x-1 top-1 bottom-0 overflow-hidden" />
      </div>
      {state === "connecting" && (
        <div className="pointer-events-none absolute inset-x-0 top-2 flex justify-center">
          <span className="flex items-center gap-1.5 rounded bg-zinc-800/80 px-2 py-1 text-xs text-white">
            <Loader2 className="size-3.5 animate-spin" /> Connessione…
          </span>
        </div>
      )}
      {state === "closed" && (
        <div className="flex items-center gap-2 border-t border-amber-300 bg-amber-50 px-3 py-1.5 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-200">
          <span className="min-w-0 flex-1 truncate select-text" title={error ?? closedWhy}>
            {error ?? closedWhy}
          </span>
          {retry && (
            <span className="shrink-0 tabular-nums">
              riconnessione automatica fra {retry.left} s ({retry.n}/{DELAYS.length})
              <button className="ml-2 underline" onClick={stopRetry}>
                annulla
              </button>
            </span>
          )}
          <button className="btn px-2 py-0.5 text-xs" onClick={() => connect(false)}>
            <Plug className="size-3.5" /> {retry ? "Riconnetti ora" : "Riconnetti"}
          </button>
        </div>
      )}
    </div>
  );
});
