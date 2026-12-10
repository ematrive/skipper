/**
 * The tags of «Note» in one row: as many chips as fit (the chosen one first, then the most used),
 * and «+N» for the others, in a menu with a search field and how many notes have each.
 */
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Search } from "lucide-react";
import { MenuBackdrop } from "../../lib/ContextMenu";
import { fitCount } from "../../lib/noteText";

const GAP = 4;
const chip = (on: boolean) => `shrink-0 rounded-full px-2 py-px whitespace-nowrap ${on ? "bg-sky-600 text-white" : "bg-zinc-200 text-zinc-700 hover:bg-zinc-300 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"}`;

export function TagBar({ tags, selected, onPick, right }: { tags: { tag: string; count: number }[]; selected: string | null; onPick: (tag: string | null) => void; right?: ReactNode }) {
  const same = (t: string) => !!selected && t.toLowerCase() === selected.toLowerCase();
  // The chosen tag first, so it stays in view.
  const ordered = useMemo(() => [...tags.filter((t) => same(t.tag)), ...tags.filter((t) => !same(t.tag))], [tags, selected]); // eslint-disable-line react-hooks/exhaustive-deps
  const row = useRef<HTMLDivElement>(null);
  const measure = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(ordered.length);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);

  useLayoutEffect(() => {
    const el = row.current;
    if (!el) return;
    const fit = () => {
      const m = measure.current;
      if (!m) return;
      const kids = [...m.children] as HTMLElement[];
      const more = kids.pop()?.offsetWidth ?? 28;
      setShown(fitCount(kids.map((k) => k.offsetWidth), el.clientWidth, GAP, more));
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [ordered]);

  const hidden = ordered.length - shown;
  return (
    <div className="flex items-center gap-2 text-xs">
      <div ref={row} className="relative flex min-w-0 flex-1 items-center overflow-hidden" style={{ gap: GAP }}>
        {/* Off screen: the width of every chip (and of «+N»), to know how many fit. */}
        <div ref={measure} aria-hidden className="invisible absolute top-0 left-0 flex" style={{ gap: GAP }}>
          {ordered.map((t) => (
            <span key={t.tag} className={chip(same(t.tag))}>
              #{t.tag}
            </span>
          ))}
          <span className={chip(false)}>+{ordered.length}</span>
        </div>
        {ordered.slice(0, shown).map((t) => (
          <button key={t.tag} className={chip(same(t.tag))} title={`${t.count} ${t.count === 1 ? "nota" : "note"}`} onClick={() => onPick(same(t.tag) ? null : t.tag)}>
            #{t.tag}
          </button>
        ))}
        {hidden > 0 && (
          <button
            className={chip(!!menu)}
            title={`Altre ${hidden} etichette`}
            aria-haspopup="menu"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setMenu({ x: r.left, y: r.bottom + 4 });
            }}
          >
            +{hidden}
          </button>
        )}
      </div>
      {right}
      {menu && <TagMenu {...menu} tags={ordered} selected={selected} onPick={onPick} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** Every tag, filtered as you type; arrows and Enter choose, Esc closes. */
function TagMenu({ x, y, tags, selected, onPick, onClose }: { x: number; y: number; tags: { tag: string; count: number }[]; selected: string | null; onPick: (tag: string | null) => void; onClose: () => void }) {
  const [q, setQ] = useState("");
  const [cur, setCur] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const list = useMemo(() => {
    const w = q.trim().replace(/^#/, "").toLowerCase();
    return w ? tags.filter((t) => t.tag.toLowerCase().includes(w)) : tags;
  }, [q, tags]);
  useLayoutEffect(() => {
    const r = box.current?.getBoundingClientRect();
    if (r) setPos({ left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)), top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)) });
  }, [x, y]);
  const pick = (t: string) => {
    onPick(selected?.toLowerCase() === t.toLowerCase() ? null : t);
    onClose();
  };
  return (
    <>
      <MenuBackdrop onClose={onClose} />
      <div ref={box} role="menu" className="anim-pop fixed z-50 flex max-h-[60vh] w-56 flex-col rounded-md border border-zinc-200 bg-white font-sans text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900" style={pos}>
        <label className="flex items-center gap-1.5 border-b border-zinc-200 px-2 py-1.5 dark:border-zinc-800">
          <Search className="size-3.5 shrink-0 text-zinc-400" />
          <input
            autoFocus
            className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-zinc-400"
            placeholder="Filtra le etichette…"
            value={q}
            onChange={(e) => (setQ(e.target.value), setCur(0))}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") (e.preventDefault(), setCur((c) => Math.min(c + 1, list.length - 1)));
              else if (e.key === "ArrowUp") (e.preventDefault(), setCur((c) => Math.max(c - 1, 0)));
              else if (e.key === "Enter" && list[cur]) (e.preventDefault(), pick(list[cur].tag));
              else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), onClose());
            }}
          />
        </label>
        <div className="min-h-0 flex-1 overflow-y-auto py-1">
          {list.map((t, i) => {
            const on = selected?.toLowerCase() === t.tag.toLowerCase();
            return (
              <button
                key={t.tag}
                role="menuitem"
                className={`flex w-full items-center gap-2 px-3 py-1 text-left ${i === cur ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                onMouseEnter={() => setCur(i)}
                onClick={() => pick(t.tag)}
              >
                <span className={`min-w-0 flex-1 truncate ${on ? "font-semibold" : ""}`}>#{t.tag}</span>
                <span className={`tabular-nums ${i === cur ? "text-sky-100" : "text-zinc-400"}`}>{t.count}</span>
              </button>
            );
          })}
          {!list.length && <p className="px-3 py-1 text-zinc-400">Nessuna etichetta</p>}
        </div>
      </div>
    </>
  );
}
