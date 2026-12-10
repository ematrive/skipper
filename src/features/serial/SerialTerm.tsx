/**
 * The terminal of a serial port (xterm.js): the console of a switch, a router, a board. Lighter
 * than the Terminale's pane: no shell, no reconnection of its own (the port is SerialView's), the
 * DOM renderer (the GPU one shares a glyph atlas with the Terminale's, see TerminalPane).
 * What is typed goes out as bytes through `onInput`.
 */
import { ChevronDown, ChevronUp, X } from "lucide-react";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { Terminal } from "@xterm/xterm";
import { useSettings } from "../../lib/settings";
import { useTheme } from "../../lib/theme";
import { clipboardWrite, termOptions } from "../terminal/TerminalPane";
import { termTheme } from "../terminal/themes";

export interface SerialTermApi {
  write(bytes: Uint8Array): void;
  clear(): void;
  focus(): void;
  /** The last `n` lines as text. */
  lastLines(n: number): string;
}

export const SerialTerm = forwardRef<SerialTermApi, { onInput: (bytes: Uint8Array) => void; onFocus?: () => void }>(function SerialTerm({ onInput, onFocus }, ref) {
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const search = useRef<SearchAddon | null>(null);
  /** Written before xterm was loaded (the first bytes of a fast device). */
  const early = useRef<Uint8Array[]>([]);
  const [find, setFind] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);
  const settings = useSettings();
  const { resolved } = useTheme();
  const latest = useRef({ onInput, onFocus });
  latest.current = { onInput, onFocus };

  useImperativeHandle(ref, () => ({
    write: (b) => (term.current ? term.current.write(b) : early.current.push(b)),
    clear: () => term.current?.clear(),
    focus: () => term.current?.focus(),
    lastLines: (n) => {
      const b = term.current?.buffer.active;
      if (!b) return "";
      const out: string[] = [];
      for (let i = Math.max(0, b.length - n); i < b.length; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
      return out.join("\n").trimEnd();
    },
  }));

  useEffect(() => {
    let disposed = false;
    let ro: ResizeObserver | null = null;
    (async () => {
      const [{ Terminal }, { FitAddon }, { SearchAddon }, { Unicode11Addon }] = await Promise.all([
        import("@xterm/xterm"),
        import("@xterm/addon-fit"),
        import("@xterm/addon-search"),
        import("@xterm/addon-unicode11"),
        import("@xterm/xterm/css/xterm.css"),
      ]);
      if (disposed || !host.current) return;
      const t = new Terminal({ ...termOptions(settings, zoom, resolved === "dark"), allowProposedApi: true });
      const f = new FitAddon();
      const s = new SearchAddon();
      t.loadAddon(f);
      t.loadAddon(s);
      t.loadAddon(new Unicode11Addon());
      t.unicode.activeVersion = "11";
      t.open(host.current);
      const enc = new TextEncoder();
      t.onData((d) => latest.current.onInput(enc.encode(d)));
      // Bytes that are not text (some keys, mouse reports): one byte per character.
      t.onBinary((d) => latest.current.onInput(Uint8Array.from(d, (c) => c.charCodeAt(0) & 0xff)));
      t.attachCustomKeyEventHandler((ev) => {
        if (ev.type !== "keydown" || !ev.metaKey) return true;
        const k = ev.key.toLowerCase();
        if (k === "f") return setFind(""), false;
        if (k === "c" && t.hasSelection()) return void clipboardWrite(t.getSelection()), false;
        if (k === "k") return t.clear(), false;
        if (k === "=" || k === "+") return setZoom((z) => Math.min(2.5, z + 0.1)), false;
        if (k === "-") return setZoom((z) => Math.max(0.6, z - 0.1)), false;
        if (k === "0") return setZoom(1), false;
        return true;
      });
      t.textarea?.addEventListener("focus", () => latest.current.onFocus?.());
      term.current = t;
      fit.current = f;
      search.current = s;
      for (const b of early.current) t.write(b);
      early.current = [];
      ro = new ResizeObserver(() => {
        try {
          if (host.current?.offsetWidth) f.fit();
        } catch {
          /* hidden */
        }
      });
      ro.observe(host.current);
    })();
    return () => {
      disposed = true;
      ro?.disconnect();
      term.current?.dispose();
      term.current = null;
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const t = term.current;
    if (!t) return;
    Object.assign(t.options, termOptions(settings, zoom, resolved === "dark"));
    try {
      fit.current?.fit();
    } catch {
      /* hidden */
    }
  }, [zoom, resolved, settings]);

  const findNext = (dir: 1 | -1) => {
    if (!find) return;
    if (dir > 0) search.current?.findNext(find);
    else search.current?.findPrevious(find);
  };
  const closeFind = () => (setFind(null), search.current?.clearDecorations(), term.current?.focus());

  return (
    <div className="relative flex h-full min-h-0 flex-col">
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
              if (e.key === "Escape") closeFind();
            }}
          />
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => findNext(-1)} title="Precedente (⇧Invio)">
            <ChevronUp className="size-3.5" />
          </button>
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => findNext(1)} title="Successivo (Invio)">
            <ChevronDown className="size-3.5" />
          </button>
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={closeFind} title="Chiudi (Esc)">
            <X className="size-3.5" />
          </button>
        </div>
      )}
      <div className="relative min-h-0 flex-1 overflow-hidden" style={{ background: termTheme(settings.termTheme, resolved === "dark").background }}>
        <div ref={host} data-serial-term className="absolute inset-x-1 top-1 bottom-0 overflow-hidden" />
      </div>
    </div>
  );
});
