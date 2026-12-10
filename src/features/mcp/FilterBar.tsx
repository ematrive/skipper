/**
 * The filters above a table, a list or a status grid of a box: a search (not kept) and chips with
 * the values of a few columns (kept in the box, `table.filters`). Clicking a chip switches it;
 * chips of the same column are OR, columns are AND (src/lib/cellFormat.ts `applyFilters`).
 */
import { Search, X } from "lucide-react";
import { statusTone, type RowFilters } from "../../lib/cellFormat";
import { TONE } from "./DataTable";

export interface ChipGroup {
  col: string;
  /** Shown instead of the column's name (lists: «gruppo» for `group`). */
  label?: string;
  /** Values with how many rows have each. */
  values: [string, number][];
  /** Coloured as statuses. */
  status?: boolean;
}

export function FilterBar(p: { groups: ChipGroup[]; filters: RowFilters | undefined; onFilters: (f: RowFilters) => void; search: string; onSearch?: (s: string) => void; shown: number; total: number; extra?: React.ReactNode }) {
  const f = p.filters ?? {};
  const any = Object.values(f).some((v) => v.length) || !!p.search.trim();
  const toggle = (col: string, v: string) => {
    const cur = f[col] ?? [];
    const next = cur.includes(v) ? cur.filter((x) => x !== v) : [...cur, v];
    const out = { ...f, [col]: next };
    if (!next.length) delete out[col];
    p.onFilters(out);
  };
  return (
    <div className="flex shrink-0 items-center gap-1.5 overflow-x-auto border-b border-zinc-200 px-2 py-1 text-[11px] whitespace-nowrap dark:border-zinc-800" data-filterbar>
      {p.onSearch && (
        <label className="flex shrink-0 items-center gap-1 rounded border border-zinc-300 bg-white px-1 dark:border-zinc-700 dark:bg-zinc-800">
          <Search className="size-3 text-zinc-400" />
          <input className="w-24 bg-transparent py-0.5 outline-none" placeholder="Cerca…" value={p.search} onChange={(e) => p.onSearch?.(e.target.value)} onKeyDown={(e) => e.key === "Escape" && p.search && (e.stopPropagation(), p.onSearch?.(""))} />
        </label>
      )}
      {p.extra}
      {p.groups.map((g) => (
        <span key={g.col} className="flex shrink-0 items-center gap-1">
          <span className="text-zinc-400">{g.label ?? g.col}:</span>
          {g.values.map(([v, n]) => {
            const on = f[g.col]?.includes(v);
            const tone = g.status ? statusTone(v) : "none";
            return (
              <button
                key={v}
                className={`rounded-full border px-1.5 ${on ? (tone !== "none" ? `${TONE[tone]} border-transparent font-medium` : "border-sky-500 bg-sky-100 font-medium text-sky-800 dark:bg-sky-900/50 dark:text-sky-200") : "border-zinc-300 text-zinc-600 hover:border-sky-500 dark:border-zinc-700 dark:text-zinc-300"}`}
                title={on ? `Togli il filtro «${v}»` : `Solo le righe con ${g.col} «${v}»`}
                aria-pressed={on}
                onClick={() => toggle(g.col, v)}
              >
                {v} <span className="text-zinc-400">{n}</span>
              </button>
            );
          })}
        </span>
      ))}
      <span className="flex-1" />
      {any && (
        <button
          className="flex shrink-0 items-center gap-0.5 rounded px-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-700"
          title="Togli tutti i filtri"
          onClick={() => {
            p.onSearch?.("");
            p.onFilters({});
          }}
        >
          <X className="size-3" />
        </button>
      )}
      <span className="shrink-0 text-zinc-400 tabular-nums">{p.shown === p.total ? `${p.total} righe` : `${p.shown} di ${p.total} righe`}</span>
    </div>
  );
}
