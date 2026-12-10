/**
 * A status grid of a dashboard box (render `status`): a coloured tile for each monitor, server or
 * service, grouped, with how many are down per group; «Solo problemi», search and chips on the
 * groups (kept in `table.filters` like a table's). Click: the link, else the tile's fields.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { Sparkles, X } from "lucide-react";
import { useMemo, useState } from "react";
import { applyFilters, filterColumns, statusTone, valueCounts, type Tone } from "../../../lib/cellFormat";
import { ContextMenu } from "../../../lib/ContextMenu";
import type { StatusTile } from "../../../lib/recipe";
import type { TableOpts } from "../DataTable";
import { FilterBar } from "../FilterBar";

const toneOf = (t: StatusTile): Tone => (t.tone as Tone | undefined) ?? (t.status ? statusTone(t.status) : "none");
const TILE: Record<Tone, string> = {
  red: "border-red-500 bg-red-500/15 text-red-900 dark:text-red-100",
  amber: "border-amber-500 bg-amber-500/15 text-amber-900 dark:text-amber-100",
  green: "border-emerald-500/60 bg-emerald-500/10 text-emerald-900 dark:text-emerald-100",
  blue: "border-sky-500/60 bg-sky-500/10 text-sky-900 dark:text-sky-100",
  gray: "border-zinc-400/60 bg-zinc-500/10 text-zinc-700 dark:text-zinc-300",
  none: "border-zinc-300 bg-zinc-50 text-zinc-700 dark:border-zinc-700 dark:bg-zinc-800/60 dark:text-zinc-300",
};
/** Problems first: down, then warnings. */
const BAD: Tone[] = ["red", "amber"];
const record = (t: StatusTile): Record<string, string> => t.data ?? { label: t.label, ...(t.status ? { status: t.status } : {}), ...(t.value ? { value: t.value } : {}) };
const FIELDS = ["label", "status", "value", "group", "hint"] as const;

export function StatusGridView({ items, opts = {}, onOpts, onAskRow }: { items: StatusTile[]; opts?: TableOpts; onOpts?: (o: TableOpts) => void; onAskRow?: (row: Record<string, string>) => void }) {
  const [q, setQ] = useState("");
  const [bad, setBad] = useState(false);
  const [detail, setDetail] = useState<StatusTile | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; t: StatusTile } | null>(null);
  const rows = useMemo(() => items.map((t) => FIELDS.map((f) => t[f] ?? "")), [items]);
  const fcols = useMemo(() => (opts.noFilters ? [] : filterColumns(["group"], rows.map((r) => [r[3]]), ["text"], opts.filterCols?.filter((c) => c === "group"))), [rows, opts.noFilters, opts.filterCols]);
  const chips = useMemo(() => fcols.map((c) => ({ col: c, label: "gruppo", values: valueCounts(rows, 3) })), [fcols, rows]);
  const problems = items.filter((t) => BAD.includes(toneOf(t))).length;
  const shown = useMemo(() => {
    const keep = new Set(applyFilters(rows, [...FIELDS], opts.noFilters ? undefined : opts.filters, q));
    return items.filter((t, i) => keep.has(rows[i]) && (!bad || BAD.includes(toneOf(t))));
  }, [items, rows, opts.filters, opts.noFilters, q, bad]);
  const groups = useMemo(() => {
    const out: [string, StatusTile[]][] = [];
    for (const t of shown) {
      const g = t.group ?? "";
      const at = out.find(([k]) => k === g);
      if (at) at[1].push(t);
      else out.push([g, [t]]);
    }
    return out;
  }, [shown]);
  if (!items.length) return <p className="p-3 text-xs text-zinc-500">Niente da mostrare.</p>;
  const onlyBad = (
    <button className={`shrink-0 rounded-full border px-1.5 ${bad ? "border-transparent bg-red-100 font-medium text-red-800 dark:bg-red-900/50 dark:text-red-200" : "border-zinc-300 text-zinc-600 hover:border-sky-500 dark:border-zinc-700 dark:text-zinc-300"}`} aria-pressed={bad} title="Solo gli elementi giù o in allarme" onClick={() => setBad(!bad)}>
      Solo problemi <span className="text-zinc-400">{problems}</span>
    </button>
  );
  return (
    <div className="flex h-full min-h-0 flex-col">
      {!opts.noFilters && <FilterBar groups={chips} filters={opts.filters} onFilters={(f) => onOpts?.({ ...opts, filters: f })} search={q} onSearch={setQ} shown={shown.length} total={items.length} extra={onlyBad} />}
      <div className="min-h-0 flex-1 space-y-2 overflow-auto p-2 text-xs">
        {groups.map(([g, list]) => {
          const down = list.filter((t) => toneOf(t) === "red").length;
          return (
            <section key={g}>
              {g && (
                <h3 className="mb-1 flex items-center gap-1.5 text-[11px] font-semibold tracking-wide text-zinc-600 uppercase dark:text-zinc-300">
                  <span className="truncate">{g}</span>
                  <span className="font-normal text-zinc-400">{list.length}</span>
                  {down > 0 && <span className="rounded-full bg-red-100 px-1.5 font-medium text-red-800 normal-case dark:bg-red-900/50 dark:text-red-200">{down} giù</span>}
                </h3>
              )}
              <div className="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-1">
                {list.map((t, i) => (
                  <button
                    key={i}
                    className={`flex min-w-0 items-center gap-1.5 rounded border px-1.5 py-1 text-left hover:brightness-110 ${TILE[toneOf(t)]} ${detail === t ? "ring-2 ring-sky-500" : ""}`}
                    title={[t.label, t.status, t.value, t.hint].filter(Boolean).join(" · ")}
                    onClick={() => (t.url ? void openUrl(t.url) : setDetail(detail === t ? null : t))}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setMenu({ x: e.clientX, y: e.clientY, t });
                    }}
                  >
                    <span className="min-w-0 flex-1 truncate font-medium">{t.label}</span>
                    {(t.value || t.status) && <span className="shrink-0 text-[10px] opacity-75 tabular-nums">{t.value || t.status}</span>}
                  </button>
                ))}
              </div>
            </section>
          );
        })}
        {!shown.length && <p className="p-1 text-zinc-500">{bad ? "Nessun problema." : "Nessun elemento con questi filtri."}</p>}
      </div>
      {detail && (
        <div className="max-h-[50%] shrink-0 overflow-auto border-t-2 border-zinc-300 bg-white text-xs dark:border-zinc-600 dark:bg-zinc-900">
          <div className="sticky top-0 flex items-center gap-1 bg-white px-2 py-1 dark:bg-zinc-900">
            <span className="flex-1 truncate font-semibold">{detail.label}</span>
            {onAskRow && (
              <button className="flex items-center gap-1 rounded px-1 py-0.5 text-violet-600 hover:bg-zinc-200 dark:text-violet-400 dark:hover:bg-zinc-700" title="Chiedi alla chat qualcosa su questo elemento" onClick={() => onAskRow(record(detail))}>
                <Sparkles className="size-3.5" /> Chiedi
              </button>
            )}
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi" onClick={() => setDetail(null)}>
              <X className="size-3.5" />
            </button>
          </div>
          <dl className="grid grid-cols-[minmax(80px,auto)_1fr] gap-x-3 gap-y-1 px-2 pb-2 select-text">
            {Object.entries(record(detail)).map(([k, v]) => (
              <div key={k} className="contents">
                <dt className="font-medium text-zinc-500">{k}</dt>
                <dd className="break-words whitespace-pre-wrap">{v || "—"}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}
      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={[...(onAskRow ? [{ label: "Chiedi alla chat su questo elemento…", onClick: () => onAskRow(record(menu.t)) }] : []), { label: "Mostra i campi", onClick: () => setDetail(menu.t) }, ...(menu.t.url ? [{ label: "Apri il link", onClick: () => void openUrl(menu.t.url!) }] : [])]}
          onClose={() => setMenu(null)}
        />
      )}
    </div>
  );
}
