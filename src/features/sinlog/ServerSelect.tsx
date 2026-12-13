/**
 * One server out of many, with a search box: what a `<select>` does, but typing filters by name,
 * customer and tags (like `ConnectionPicker`). ↑ ↓ to move, Invio to choose, Esc to close.
 * Takes resources (`ConnectionConfig`) or servers (`ServerConfig`); `note` adds a grey word to a
 * line (the investigations: «agenti spenti»).
 */
import { ChevronDown, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

type Item = { id: string; name: string; group: string; production?: boolean; tags: string[]; serverName?: string };

const label = (c: Item) => `${c.group ? `${c.group} · ` : ""}${c.name}`;
const matches = (c: Item, q: string) => {
  const n = q.trim().toLowerCase();
  return !n || [c.name, c.serverName ?? "", c.group, ...c.tags].some((s) => s.toLowerCase().includes(n));
};

export function ServerSelect<T extends Item>({ connections, value, onChange, placeholder = "Scegli il server…", note }: { connections: T[]; value: string; onChange: (id: string) => void; placeholder?: string; note?: (c: T) => string | undefined }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [hi, setHi] = useState(0);
  const root = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const current = connections.find((c) => c.id === value);
  const shown = useMemo(() => connections.filter((c) => matches(c, q)), [connections, q]);

  useEffect(() => {
    setHi(0);
  }, [q]);
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => !root.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [open]);
  useEffect(() => {
    list.current?.children[hi]?.scrollIntoView({ block: "nearest" });
  }, [hi]);

  const openList = () => {
    setQ("");
    setOpen(true);
    const i = connections.findIndex((c) => c.id === value);
    setHi(i < 0 ? 0 : i);
  };
  const pick = (c: T) => {
    onChange(c.id);
    setOpen(false);
  };

  return (
    <div ref={root} className="relative" data-server-select={value}>
      {open ? (
        <div className="field flex items-center gap-1.5 py-1">
          <Search className="size-3.5 shrink-0 text-zinc-500" />
          <input
            ref={input}
            autoFocus
            className="min-w-0 flex-1 bg-transparent outline-none"
            placeholder="cerca per nome, cliente o tag"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setHi((h) => Math.min(h + 1, shown.length - 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setHi((h) => Math.max(h - 1, 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                if (shown[hi]) pick(shown[hi]);
              } else if (e.key === "Escape") {
                e.preventDefault();
                setOpen(false);
              }
            }}
          />
          {q && (
            <button className="text-zinc-400 hover:text-zinc-600" onClick={() => setQ("")} title="Cancella">
              <X className="size-3.5" />
            </button>
          )}
        </div>
      ) : (
        <button type="button" className="field flex w-full items-center gap-2 text-left" onClick={openList}>
          <span className={`flex-1 truncate ${current ? "" : "text-zinc-500"}`}>{current ? label(current) : placeholder}</span>
          {current && note?.(current) && <span className="shrink-0 text-xs text-zinc-500">{note(current)}</span>}
          {current?.production && <span className="rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
          <ChevronDown className="size-3.5 shrink-0 text-zinc-500" />
        </button>
      )}
      {open && (
        <ul ref={list} role="listbox" className="absolute z-30 mt-1 max-h-72 w-full overflow-auto rounded-lg border border-zinc-200 bg-white py-1 shadow-lg dark:border-zinc-700 dark:bg-zinc-900">
          {shown.map((c, i) => (
            <li
              key={c.id}
              role="option"
              aria-selected={c.id === value}
              className={`flex cursor-pointer items-center gap-2 px-2.5 py-1 text-sm ${i === hi ? "bg-sky-600 text-white" : c.id === value ? "bg-sky-50 dark:bg-sky-950/40" : ""}`}
              onPointerEnter={() => setHi(i)}
              onPointerDown={(e) => {
                e.preventDefault();
                pick(c);
              }}
            >
              <span className="flex-1 truncate">{label(c)}</span>
              {note?.(c) && <span className={`shrink-0 text-xs ${i === hi ? "text-sky-100" : "text-zinc-500"}`}>{note(c)}</span>}
              {c.production && <span className={`rounded px-1 text-[10px] font-bold ${i === hi ? "bg-white text-red-700" : "bg-red-600 text-white"}`}>PROD</span>}
            </li>
          ))}
          {!shown.length && <li className="px-2.5 py-1 text-sm text-zinc-500">Nessun server per «{q}»</li>}
        </ul>
      )}
    </div>
  );
}
