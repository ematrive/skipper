/**
 * «Dividi» as a grid of panes (Testi, Terminale): rows × columns up to 3 × 3, chosen with a
 * table-like picker; every line between columns or rows is dragged, double click evens it out.
 * The proportions are remembered per number of columns / rows.
 */
import { LayoutGrid, Square } from "lucide-react";
import { useCallback, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from "react";
import { MenuBackdrop, type MenuItem } from "./ContextMenu";

export type GridShape = { rows: number; cols: number };
export const GRID_MAX = 3;
/** Room between panes, where the draggable lines are. */
const GAP = 6;
/** Smallest pane, in % of the panes area. */
const MIN = 10;

export const cellCount = (s: GridShape) => s.rows * s.cols;
const even = (n: number) => Array.from({ length: n }, () => 100 / n);
const clampShape = (s: Partial<GridShape> | null | undefined): GridShape => {
  const f = (v: unknown) => (typeof v === "number" && v >= 1 ? Math.min(GRID_MAX, Math.round(v)) : 1);
  return { rows: f(s?.rows), cols: f(s?.cols) };
};

type Saved = { shape?: GridShape; cols?: Record<string, number[]>; rows?: Record<string, number[]> };
const read = (key: string): Saved | null => {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as Saved) : null;
  } catch {
    return null;
  }
};
const write = (key: string, v: Saved) => {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* not persisted */
  }
};
const valid = (a: number[] | undefined, n: number) => (a && a.length === n && a.every((x) => x > 0) ? a : even(n));

export type SplitGrid = ReturnType<typeof useSplitGrid>;

/**
 * Shape and proportions of a pane grid. `persistShape: false` keeps only the proportions
 * (the Terminale starts with one pane every time, as before).
 */
export function useSplitGrid(storageKey: string, opts: { persistShape?: boolean; initial?: () => GridShape } = {}) {
  const persistShape = opts.persistShape ?? true;
  const [saved, setSaved] = useState<Saved>(() => {
    const s = read(storageKey) ?? {};
    const shape = persistShape && s.shape ? clampShape(s.shape) : persistShape && opts.initial ? clampShape(opts.initial()) : { rows: 1, cols: 1 };
    return { ...s, shape };
  });
  const shape = saved.shape ?? { rows: 1, cols: 1 };
  const colFr = valid(saved.cols?.[shape.cols], shape.cols);
  const rowFr = valid(saved.rows?.[shape.rows], shape.rows);
  const savedRef = useRef(saved);
  savedRef.current = saved;
  const commit = useCallback(
    (next: Saved) => {
      setSaved(next);
      write(storageKey, persistShape ? next : { ...next, shape: undefined });
    },
    [storageKey, persistShape],
  );
  const setShape = useCallback((s: GridShape) => commit({ ...savedRef.current, shape: clampShape(s) }), [commit]);
  const setFr = useCallback(
    (axis: "cols" | "rows", fr: number[] | null) => {
      const cur = savedRef.current;
      const n = fr?.length ?? (axis === "cols" ? cur.shape?.cols : cur.shape?.rows) ?? 1;
      const map = { ...(cur[axis] ?? {}) };
      if (fr) map[n] = fr;
      else delete map[n];
      commit({ ...cur, [axis]: map });
    },
    [commit],
  );
  return { shape, colFr, rowFr, count: cellCount(shape), setShape, setFr };
}

/** Grid container style (template from the proportions). */
export const gridStyle = (g: { colFr: number[]; rowFr: number[] }): CSSProperties => ({
  display: "grid",
  gridTemplateColumns: g.colFr.map((f) => `minmax(0, ${f}fr)`).join(" "),
  gridTemplateRows: g.rowFr.map((f) => `minmax(0, ${f}fr)`).join(" "),
  gap: GAP,
});
/** Where pane `i` (left to right, then top to bottom) goes. */
export const cellStyle = (i: number, s: GridShape): CSSProperties => ({ gridRow: Math.floor(i / s.cols) + 1, gridColumn: (i % s.cols) + 1 });

export const shapeLabel = (s: GridShape) => {
  if (s.rows === 1 && s.cols === 1) return "Uno";
  if (s.rows === 1) return `${s.cols} affiancati`;
  if (s.cols === 1) return `${s.rows} uno sopra l'altro`;
  return `${s.cols} colonne × ${s.rows} righe`;
};

/** The draggable lines between columns and rows, over the grid container (which is `relative`). */
export function GridLines({ grid, container }: { grid: SplitGrid; container: RefObject<HTMLElement | null> }) {
  const { shape, colFr, rowFr, setFr } = grid;
  const lines: { axis: "cols" | "rows"; i: number; at: number; n: number }[] = [];
  let acc = 0;
  for (let i = 0; i < shape.cols - 1; i++) lines.push({ axis: "cols", i, at: (acc += colFr[i]), n: shape.cols });
  acc = 0;
  for (let i = 0; i < shape.rows - 1; i++) lines.push({ axis: "rows", i, at: (acc += rowFr[i]), n: shape.rows });
  return (
    <>
      {lines.map(({ axis, i, at, n }) => {
        const x = axis === "cols";
        // Start of the gap after pane i: its share of the room without gaps, plus the gaps before it.
        const pos = `calc(${at / 100} * (100% - ${(n - 1) * GAP}px) + ${i * GAP}px)`;
        return (
          <div
            key={`${axis}${i}`}
            className={`absolute z-10 bg-zinc-300 hover:bg-sky-500/70 active:bg-sky-500 dark:bg-zinc-700 ${x ? "top-0 bottom-0 cursor-col-resize" : "right-0 left-0 cursor-row-resize"}`}
            style={x ? { left: pos, width: GAP } : { top: pos, height: GAP }}
            title="Trascina per regolare · doppio clic: parti uguali"
            onDoubleClick={() => setFr(axis, null)}
            onPointerDown={(e) => {
              e.preventDefault();
              const el = e.currentTarget;
              el.setPointerCapture(e.pointerId);
              const r = container.current!.getBoundingClientRect();
              const start = [...(x ? colFr : rowFr)];
              const room = (x ? r.width : r.height) - (n - 1) * GAP;
              const before = start.slice(0, i).reduce((a, b) => a + b, 0);
              const pair = start[i] + start[i + 1];
              let last = start;
              const move = (ev: PointerEvent) => {
                const p = (((x ? ev.clientX - r.left : ev.clientY - r.top) - i * GAP - GAP / 2) / room) * 100;
                const a = Math.max(MIN, Math.min(pair - MIN, p - before));
                last = start.map((f, k) => (k === i ? a : k === i + 1 ? pair - a : f));
                setFr(axis, last);
              };
              const up = () => {
                el.removeEventListener("pointermove", move);
                el.removeEventListener("pointerup", up);
                setFr(axis, last);
              };
              el.addEventListener("pointermove", move);
              el.addEventListener("pointerup", up);
            }}
          />
        );
      })}
    </>
  );
}

/** Table-like picker of the grid: hover lights up rows × columns, click (or ↑↓←→ + Invio) applies. */
export function GridPicker({ x, y, shape, onPick, onClose }: { x: number; y: number; shape: GridShape; onPick: (s: GridShape) => void; onClose: () => void }) {
  const [hover, setHover] = useState<GridShape>(shape);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect();
    if (r) setPos({ left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)), top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)) });
  }, [x, y]);
  const hoverRef = useRef(hover);
  hoverRef.current = hover;
  useLayoutEffect(() => {
    // Capture phase, as in ContextMenu: the keys do not reach a terminal or an editor.
    const key = (e: KeyboardEvent) => {
      const h = hoverRef.current;
      const set = (s: GridShape) => (e.preventDefault(), e.stopPropagation(), setHover(clampShape(s)));
      if (e.key === "Escape") return void (e.preventDefault(), e.stopPropagation(), onClose());
      if (e.key === "Enter") return void (e.preventDefault(), e.stopPropagation(), onPick(h), onClose());
      if (e.key === "ArrowRight") set({ ...h, cols: h.cols + 1 });
      else if (e.key === "ArrowLeft") set({ ...h, cols: h.cols - 1 });
      else if (e.key === "ArrowDown") set({ ...h, rows: h.rows + 1 });
      else if (e.key === "ArrowUp") set({ ...h, rows: h.rows - 1 });
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose, onPick]);
  return (
    <>
      <MenuBackdrop onClose={onClose} />
      <div ref={ref} role="dialog" aria-label="Dividi" className="anim-pop fixed z-50 rounded-md border border-zinc-200 bg-white p-2 font-sans text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900" style={pos}>
        <div className="grid gap-1" style={{ gridTemplateColumns: `repeat(${GRID_MAX}, 1.75rem)` }} onMouseLeave={() => setHover(shape)}>
          {Array.from({ length: GRID_MAX * GRID_MAX }, (_, k) => {
            const r = Math.floor(k / GRID_MAX) + 1;
            const c = (k % GRID_MAX) + 1;
            const lit = r <= hover.rows && c <= hover.cols;
            const current = r <= shape.rows && c <= shape.cols;
            return (
              <button
                key={k}
                aria-label={shapeLabel({ rows: r, cols: c })}
                className={`h-6 rounded-sm border transition-colors ${lit ? "border-sky-500 bg-sky-500/80" : current ? "border-sky-400 bg-sky-100 dark:border-sky-700 dark:bg-sky-950" : "border-zinc-300 bg-zinc-50 dark:border-zinc-700 dark:bg-zinc-800"}`}
                onMouseEnter={() => setHover({ rows: r, cols: c })}
                onClick={() => (onPick({ rows: r, cols: c }), onClose())}
              />
            );
          })}
        </div>
        <div className="mt-1.5 flex items-center gap-1 text-zinc-600 dark:text-zinc-300">
          {hover.rows * hover.cols === 1 ? <Square className="size-3" /> : <LayoutGrid className="size-3" />}
          <span>{shapeLabel(hover)}</span>
        </div>
      </div>
    </>
  );
}

/** «Dividi» button of a toolbar: shows the current grid and opens the picker. */
export function SplitButton({ shape, onPick, disabled, compact, hint }: { shape: GridShape; onPick: (s: GridShape) => void; disabled?: boolean; /** Label only in a wide toolbar (`@2xl`). */ compact?: boolean; hint: string }) {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const split = cellCount(shape) > 1;
  return (
    <>
      <button
        className={`btn px-2 py-0.5 text-xs ${split ? "ring-1 ring-sky-500" : ""}`}
        disabled={disabled}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setAt({ x: r.left, y: r.bottom + 4 });
        }}
        title={`Dividi in più pannelli: scegli righe e colonne (${hint})`}
      >
        <LayoutGrid className="size-3.5" /> <span className={compact ? "hidden @2xl:inline" : ""}>{split ? `${shape.cols}×${shape.rows}` : "Dividi"}</span>
      </button>
      {at && <GridPicker x={at.x} y={at.y} shape={shape} onPick={onPick} onClose={() => setAt(null)} />}
    </>
  );
}

/**
 * The panes of `from` placed in the grid `to` by their row and column (not by their order, so
 * a 2 × 2 that gets a third column keeps its bottom row at the bottom); new panes are null.
 */
export function remapPanes<T>(panes: (T | null)[], from: GridShape, to: GridShape): (T | null)[] {
  return Array.from({ length: cellCount(to) }, (_, k) => {
    const r = Math.floor(k / to.cols);
    const c = k % to.cols;
    return r < from.rows && c < from.cols ? (panes[r * from.cols + c] ?? null) : null;
  });
}
/** The pane `k` of `from` in the grid `to` (-1 if it is not there any more). */
export function remapIndex(k: number, from: GridShape, to: GridShape) {
  const r = Math.floor(k / from.cols);
  const c = k % from.cols;
  return r < to.rows && c < to.cols ? r * to.cols + c : -1;
}

export type PaneTarget = "right" | "below" | number;
/** One more column (on the right) or row (below): the new shape and its first new pane. */
export function grow(s: GridShape, how: "right" | "below"): { shape: GridShape; slot: number } | null {
  if (how === "right") return s.cols >= GRID_MAX ? null : { shape: { rows: s.rows, cols: s.cols + 1 }, slot: s.cols };
  return s.rows >= GRID_MAX ? null : { shape: { rows: s.rows + 1, cols: s.cols }, slot: s.rows * s.cols };
}

/** «Apri a destra», «Apri sotto», «Nel pannello ▸» for the right-click menu of a tab. */
export function paneMenuItems(shape: GridShape, panes: (string | null)[], id: string, open: (how: PaneTarget) => void): MenuItem[] {
  const items: MenuItem[] = [
    { label: "Apri a destra", hint: shape.cols >= GRID_MAX ? "Già 3 colonne" : "In una colonna di pannelli in più", disabled: shape.cols >= GRID_MAX, onClick: () => open("right") },
    { label: "Apri sotto", hint: shape.rows >= GRID_MAX ? "Già 3 righe" : "In una riga di pannelli in più", disabled: shape.rows >= GRID_MAX, onClick: () => open("below") },
  ];
  if (cellCount(shape) > 1)
    items.push({
      label: "Nel pannello",
      children: panes.map((p, k) => ({ label: `${k + 1}${p === id ? " · già qui" : ""}`, disabled: p === id, onClick: () => open(k) })),
    });
  return items;
}
