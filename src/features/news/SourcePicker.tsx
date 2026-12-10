/**
 * The outlet filter of «Notizie»: a button with the outlet chosen, and a popover with a search
 * (the outlets can be many) and the outlets with how many news they have. ↑/↓ move, Invio
 * chooses, Esc closes. Same pattern as `ColumnPicker` (sql/).
 */
import { ChevronDown, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";

const POPOVER_PX = 320; // w-80

export function SourcePicker({ sources, value, onChange }: { sources: { name: string; count: number }[]; value: string; onChange: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  // Near the right edge of the window the popover opens leftwards, so it is not cut off.
  const [toLeft, setToLeft] = useState(false);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  // «Tutte le testate» first, then the outlets that have all the words.
  const shown = [{ name: "", count: sources.reduce((a, s) => a + s.count, 0) }, ...sources.filter((s) => words.every((w) => s.name.toLowerCase().includes(w)))].filter((_, i) => i > 0 || !words.length);
  useEffect(() => {
    if (!open) return;
    setQ("");
    const r = boxRef.current?.getBoundingClientRect();
    setToLeft(!!r && r.left + POPOVER_PX > window.innerWidth - 8);
    const close = () => setOpen(false);
    window.addEventListener("blur", close);
    return () => window.removeEventListener("blur", close);
  }, [open]);
  useEffect(() => setAt(0), [q, open]);
  useEffect(() => listRef.current?.querySelector(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" }), [at]);
  const pick = (v: string) => (onChange(v), setOpen(false));
  const keys = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") (e.preventDefault(), setAt((a) => Math.min(a + 1, shown.length - 1)));
    else if (e.key === "ArrowUp") (e.preventDefault(), setAt((a) => Math.max(a - 1, 0)));
    else if (e.key === "Enter" && shown[at]) (e.preventDefault(), pick(shown[at].name));
    else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), setOpen(false));
  };
  return (
    <div ref={boxRef} className="relative" data-news-source>
      <button className={`btn max-w-52 ${value ? "border-sky-500 text-sky-700 dark:text-sky-300" : ""}`} title="Solo una testata" onClick={() => setOpen(!open)}>
        <span className="truncate">{value || "Tutte le testate"}</span>
        <ChevronDown className="size-3.5 shrink-0 opacity-60" />
      </button>
      {open && (
        <>
          {/* data-overlay-ignore: the layer that closes it on a click outside does not hide a web page side by side. */}
          <div data-overlay-ignore className="fixed inset-0 z-20" onClick={() => setOpen(false)} />
          <div className={`absolute ${toLeft ? "right-0" : "left-0"} z-30 mt-1 flex max-h-96 w-80 max-w-[calc(100vw-1rem)] flex-col rounded-md border border-zinc-200 bg-white shadow-lg dark:border-zinc-700 dark:bg-zinc-900`}>
            <div className="relative border-b border-zinc-200 p-1.5 dark:border-zinc-800">
              <Search className="pointer-events-none absolute top-1/2 left-3.5 size-3.5 -translate-y-1/2 text-zinc-400" />
              <input autoFocus className="field py-0.5 pl-7 text-xs" placeholder="Cerca una testata" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={keys} />
            </div>
            <div ref={listRef} className="min-h-0 flex-1 overflow-auto p-1" role="listbox">
              {shown.map((s, i) => (
                <button
                  key={s.name || "*"}
                  data-i={i}
                  role="option"
                  aria-selected={s.name === value}
                  className={`flex w-full items-center gap-2 rounded px-2 py-1 text-left text-xs ${i === at ? "bg-sky-100 dark:bg-sky-900/50" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"} ${s.name === value ? "font-semibold" : ""}`}
                  onMouseEnter={() => setAt(i)}
                  onClick={() => pick(s.name)}
                >
                  <span className="min-w-0 flex-1 truncate">{s.name || "Tutte le testate"}</span>
                  <span className="shrink-0 text-zinc-500">{s.count}</span>
                </button>
              ))}
              {!shown.length && <p className="px-2 py-1 text-xs text-zinc-500">Nessuna testata con «{q}».</p>}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
