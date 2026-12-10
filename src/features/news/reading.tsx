/**
 * How the reader and the digests of «Notizie» show the text: size (A− / A+), a serif font and the
 * width of the column. One choice for both, kept on this Mac (`news:reading`). The size is a CSS
 * `zoom` of the text (the «A» use inline sizes: `.bar .btn` fixes the font size of bar buttons), not a font size: the markdown has headings, tables and code in rem and px,
 * and with zoom everything grows together and still wraps in the panel.
 */
import { ChevronDown } from "lucide-react";
import { useCallback, useRef, useState, useSyncExternalStore } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";

export const READING_SIZES = [0.85, 0.92, 1, 1.1, 1.2, 1.35, 1.5];
const NORMAL = READING_SIZES.indexOf(1);
export type ReadingWidth = "narrow" | "medium" | "wide";
export interface Reading {
  size: number;
  serif: boolean;
  width: ReadingWidth;
}

const KEY = "news:reading";
const WIDTHS: Record<ReadingWidth, string> = { narrow: "max-w-[36rem]", medium: "max-w-[44rem]", wide: "max-w-[60rem]" };
const WIDTH_PX: Record<ReadingWidth, number> = { narrow: 36 * 16, medium: 44 * 16, wide: 60 * 16 };

/** The width the column really gets: its limit (zoomed with the text) or the room there is, if less. */
export const columnPx = (w: ReadingWidth, zoom: number, room: number) => Math.round(Math.min(WIDTH_PX[w] * zoom, room));

/** The room for the column in a scrolling box (its width without padding), followed as it changes. */
export function useRoom(): [number, (el: HTMLElement | null) => void] {
  const [room, setRoom] = useState(0);
  const ro = useRef<ResizeObserver | null>(null);
  const ref = useCallback((el: HTMLElement | null) => {
    ro.current?.disconnect();
    ro.current = null;
    if (!el) return;
    ro.current = new ResizeObserver(([e]) => setRoom(Math.round(e.contentRect.width)));
    ro.current.observe(el);
  }, []);
  return [room, ref];
}

function read(): Reading {
  const def: Reading = { size: NORMAL, serif: false, width: "medium" };
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<Reading> | null;
    if (!v) return def;
    return {
      size: typeof v.size === "number" && READING_SIZES[v.size] ? v.size : NORMAL,
      serif: v.serif === true,
      width: v.width && v.width in WIDTHS ? v.width : "medium",
    };
  } catch {
    return def;
  }
}

let state = read();
const listeners = new Set<() => void>();
function set(patch: Partial<Reading>) {
  state = { ...state, ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(state));
  } catch {
    /* not remembered */
  }
  listeners.forEach((l) => l());
}
const subscribe = (l: () => void) => (listeners.add(l), () => void listeners.delete(l));

/** The choices, and what to put on the box of the text: `style` (zoom) and the classes (font, width). */
export function useReading() {
  const r = useSyncExternalStore(subscribe, () => state);
  return { ...r, zoom: READING_SIZES[r.size], font: r.serif ? "font-serif" : "", widthCls: WIDTHS[r.width] };
}

/**
 * A− / A+ and the menu with size, font and width, for the bar of the reader and of the digests.
 * `room` is the space of the text: a width that would look the same as the one chosen (the panel
 * is narrower than both) is greyed, with a line that says where it shows.
 */
export function ReadingControls({ room }: { room: number }) {
  const r = useReading();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const pct = `${Math.round(r.zoom * 100)}%`;
  const check = (on: boolean, label: string) => `${on ? "✓ " : ""}${label}`;
  const now = columnPx(r.width, r.zoom, room);
  const same = (w: ReadingWidth) => room > 0 && w !== r.width && columnPx(w, r.zoom, room) === now;
  const width = (w: ReadingWidth, label: string): MenuItem => ({
    label: check(r.width === w, label),
    disabled: same(w),
    hint: same(w) ? "Qui non cambia niente: il pannello è più stretto della colonna" : undefined,
    onClick: () => set({ width: w }),
  });
  const anySame = (["narrow", "medium", "wide"] as const).some(same);
  const items: MenuItem[] = [
    { header: `Dimensione del testo (${pct})` },
    { label: check(r.size === NORMAL, "Dimensione normale"), onClick: () => set({ size: NORMAL }) },
    { header: "Carattere" },
    { label: check(!r.serif, "Normale"), onClick: () => set({ serif: false }) },
    { label: check(r.serif, "Con grazie (da giornale)"), onClick: () => set({ serif: true }) },
    { header: "Larghezza della colonna" },
    width("narrow", "Stretta"),
    width("medium", "Media"),
    width("wide", "Larga"),
    ...(anySame ? [{ label: "Si vede a tutta pagina (⤢) o allargando il pannello", disabled: true, key: "width-note" } as MenuItem] : []),
  ];
  return (
    <div className="flex shrink-0 items-center">
      <button className="btn rounded-r-none px-2 leading-none font-semibold" style={{ fontSize: 11 }} data-news-reading-smaller disabled={r.size === 0} title={`Testo più piccolo (ora ${pct})`} onClick={() => set({ size: r.size - 1 })}>
        A
      </button>
      <button
        className="btn -ml-px rounded-none px-2 leading-none font-semibold"
        style={{ fontSize: 15 }}
        data-news-reading-bigger
        disabled={r.size === READING_SIZES.length - 1}
        title={`Testo più grande (ora ${pct})`}
        onClick={() => set({ size: r.size + 1 })}
      >
        A
      </button>
      <button
        className="btn -ml-px rounded-l-none px-1"
        data-news-reading-menu
        title="Dimensione, carattere e larghezza del testo"
        onClick={(e) => {
          const b = e.currentTarget.getBoundingClientRect();
          setMenu({ x: b.left, y: b.bottom + 2 });
        }}
      >
        <ChevronDown className="size-3.5" />
      </button>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={items} onClose={() => setMenu(null)} />}
    </div>
  );
}
