import { Columns3 } from "lucide-react";
import { useEffect, useState } from "react";

/** Popover to choose the visible columns. */
export function ColumnPicker({ columns, hidden, onChange }: { columns: { name: string; type?: string }[]; hidden: Set<string>; onChange: (h: Set<string>) => void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const shown = columns.filter((c) => c.name.toLowerCase().includes(q.toLowerCase()));
  const visible = columns.filter((c) => !hidden.has(c.name)).length;
  // A click in a web page side by side (another webview) closes it like a click outside.
  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    window.addEventListener("blur", close);
    return () => window.removeEventListener("blur", close);
  }, [open]);
  const toggle = (names: string[], show: boolean) => {
    const n = new Set(hidden);
    for (const x of names) {
      if (show) n.delete(x);
      else n.add(x);
    }
    onChange(n);
  };
  return (
    <div className="relative">
      <button className={`btn px-2 py-1 text-xs ${hidden.size ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setOpen(!open)} title="Colonne visibili">
        <Columns3 className="size-3.5" /> Colonne {hidden.size ? `${visible}/${columns.length}` : ""}
      </button>
      {open && (
        <>
          {/* data-overlay-ignore: the layer that closes it on a click outside does not hide a web page side by side. */}
          <div data-overlay-ignore className="fixed inset-0 z-20" onClick={() => setOpen(false)} />
          <div className="absolute left-0 z-30 mt-1 flex max-h-96 w-72 flex-col rounded-md border border-zinc-200 bg-white shadow-lg dark:border-zinc-700 dark:bg-zinc-900">
            <div className="flex gap-1 border-b border-zinc-200 p-1.5 dark:border-zinc-800">
              <input autoFocus className="field py-0.5 text-xs" placeholder="cerca colonna" value={q} onChange={(e) => setQ(e.target.value)} />
              <button className="btn shrink-0 px-1.5 py-0.5 text-xs" onClick={() => toggle(shown.map((c) => c.name), true)}>
                tutte
              </button>
              <button className="btn shrink-0 px-1.5 py-0.5 text-xs" onClick={() => toggle(shown.map((c) => c.name), false)}>
                nessuna
              </button>
            </div>
            <div className="min-h-0 flex-1 overflow-auto p-1">
              {shown.map((c) => (
                <label key={c.name} className="flex items-center gap-1.5 rounded px-1.5 py-0.5 text-xs hover:bg-zinc-100 dark:hover:bg-zinc-800">
                  <input type="checkbox" checked={!hidden.has(c.name)} onChange={(e) => toggle([c.name], e.target.checked)} />
                  <span className="truncate font-mono">{c.name}</span>
                  <span className="ml-auto shrink-0 font-mono text-[10px] text-zinc-500">{c.type}</span>
                </label>
              ))}
            </div>
            {hidden.size > 0 && (
              <button className="border-t border-zinc-200 py-1 text-xs text-sky-600 hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-800" onClick={() => onChange(new Set())}>
                mostra tutte
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
