/**
 * A personal dashboard full screen, for a screen in the office: the window goes full screen and
 * shows only the boxes, refreshed every few minutes, turning to the next dashboard every so many
 * seconds if asked. A thin strip on top (name, time, previous/next, options, exit) hides when the
 * mouse is still. Esc or ✕ exits. Started from the dashboard's header or ⌘K (`presentBoard`).
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { presentBoard, useBoards, usePresenting } from "../../lib/boards";
import { BoardView } from "./BoardsView";

const KEY = "board-present";
interface Opts {
  /** Seconds before the next dashboard (0: stays on this one). */
  rotateSec: number;
  /** Minutes between refreshes of the boxes that run on their own. */
  refreshMin: number;
}
const DEFAULTS: Opts = { rotateSec: 0, refreshMin: 5 };
function load(): Opts {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}
const ROTATE: [number, string][] = [
  [0, "Resta su questa"],
  [30, "Ruota ogni 30 s"],
  [60, "Ruota ogni minuto"],
  [120, "Ruota ogni 2 minuti"],
  [300, "Ruota ogni 5 minuti"],
];
const REFRESH: [number, string][] = [
  [1, "Aggiorna ogni minuto"],
  [5, "Aggiorna ogni 5 minuti"],
  [15, "Aggiorna ogni 15 minuti"],
  [0, "Solo l'aggiornamento di ogni box"],
];

export function BoardPresent() {
  const start = usePresenting();
  return start ? <Present start={start} /> : null;
}

function Present({ start }: { start: string }) {
  const boards = useBoards() ?? [];
  const [id, setId] = useState(start);
  const [opts, setOpts] = useState(load);
  const [shownAt, setShownAt] = useState(() => Date.now());
  const [now, setNow] = useState(() => Date.now());
  const [strip, setStrip] = useState(true);
  const hide = useRef<number | undefined>(undefined);
  const save = (o: Opts) => {
    setOpts(o);
    setShownAt(Date.now());
    try {
      localStorage.setItem(KEY, JSON.stringify(o));
    } catch {
      /* not kept */
    }
  };
  const board = boards.find((b) => b.id === id);
  const go = (step: number) => {
    if (!boards.length) return;
    const i = boards.findIndex((b) => b.id === id);
    setId(boards[(i + step + boards.length) % boards.length].id);
    setShownAt(Date.now());
  };

  // The window full screen while shown (back as it was on exit); Esc exits.
  useEffect(() => {
    const w = getCurrentWindow();
    let was = true;
    void w
      .isFullscreen()
      .then((f) => {
        was = f;
        if (!f) return w.setFullscreen(true);
      })
      .catch(() => {});
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector("[data-dialog]")) presentBoard(null);
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
      if (!was) void w.setFullscreen(false).catch(() => {});
    };
  }, []);
  // The clock, the rotation and its bar.
  useEffect(() => {
    const iv = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(iv);
  }, []);
  useEffect(() => {
    if (opts.rotateSec && boards.length > 1 && now - shownAt >= opts.rotateSec * 1000) go(1);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [now]);
  // A dashboard deleted meanwhile: the first one, or the end.
  useEffect(() => {
    if (boards.length && !board) setId(boards[0].id);
  }, [boards, board]);
  const wake = () => {
    setStrip(true);
    window.clearTimeout(hide.current);
    hide.current = window.setTimeout(() => setStrip(false), 3000);
  };
  useEffect(() => {
    wake();
    return () => window.clearTimeout(hide.current);
  }, []);

  const progress = opts.rotateSec && boards.length > 1 ? Math.min(1, (now - shownAt) / (opts.rotateSec * 1000)) : 0;
  const select = "rounded border border-zinc-300 bg-white px-1 py-0.5 text-xs dark:border-zinc-700 dark:bg-zinc-800";
  return (
    <div className={`fixed inset-0 z-40 flex flex-col bg-zinc-50 dark:bg-zinc-950 ${strip ? "" : "cursor-none"}`} onMouseMove={wake} data-present>
      {progress > 0 && <div className="absolute inset-x-0 top-0 z-30 h-0.5 bg-violet-500" style={{ width: `${progress * 100}%` }} />}
      <div className={`absolute inset-x-0 top-0 z-20 flex items-center gap-2 border-b border-zinc-200 bg-white/95 px-3 py-1.5 text-sm shadow-sm transition-opacity duration-300 dark:border-zinc-800 dark:bg-zinc-900/95 ${strip ? "opacity-100" : "pointer-events-none opacity-0"}`}>
        {boards.length > 1 && (
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Dashboard precedente" onClick={() => go(-1)}>
            <ChevronLeft className="size-4" />
          </button>
        )}
        <span className="min-w-0 truncate font-semibold">{board?.name}</span>
        {boards.length > 1 && (
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Dashboard successiva" onClick={() => go(1)}>
            <ChevronRight className="size-4" />
          </button>
        )}
        <span className="flex-1" />
        {boards.length > 1 && (
          <select className={select} value={opts.rotateSec} onChange={(e) => save({ ...opts, rotateSec: Number(e.target.value) })} aria-label="Rotazione">
            {ROTATE.map(([v, l]) => (
              <option key={v} value={v}>
                {l}
              </option>
            ))}
          </select>
        )}
        <select className={select} value={opts.refreshMin} onChange={(e) => save({ ...opts, refreshMin: Number(e.target.value) })} aria-label="Aggiornamento">
          {REFRESH.map(([v, l]) => (
            <option key={v} value={v}>
              {l}
            </option>
          ))}
        </select>
        <span className="text-xs text-zinc-500 tabular-nums">{new Date(now).toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" })}</span>
        <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Esci dallo schermo intero (Esc)" aria-label="Esci dallo schermo intero" onClick={() => presentBoard(null)}>
          <X className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1">{board && <BoardView key={id} id={id} present={{ refreshMin: opts.refreshMin }} />}</div>
    </div>
  );
}
