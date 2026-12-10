/**
 * A list of a dashboard box: status dot, done items faded, a value on the right, groups, links,
 * filters (search and chips on `group` and `badge`, kept like a table's in `table.filters`).
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink } from "lucide-react";
import { useMemo, useState } from "react";
import { applyFilters, columnKind, filterColumns, formatCell, statusTone, valueCounts } from "../../../lib/cellFormat";
import { ContextMenu } from "../../../lib/ContextMenu";
import type { ListItem, RowAction } from "../../../lib/recipe";
import { ActionButtons, TONE, type TableOpts } from "../DataTable";
import { FilterBar } from "../FilterBar";
import { TONE_COLOR } from "./palette";

/** The fields of an item the filters look at, as a row. */
const FIELDS = ["title", "subtitle", "badge", "meta", "group"] as const;
const rowOf = (it: ListItem) => FIELDS.map((f) => (it[f] as string | undefined) ?? "");
/** What «Chiedi su questa riga» sends: every field of the item. */
export const itemRecord = (it: ListItem): Record<string, string> => it.data ?? Object.fromEntries(FIELDS.flatMap((f) => (it[f] ? [[f, String(it[f])]] : [])));

export function ListView({ items, actions, onAction, opts = {}, onOpts, onAskRow, noSearch }: { items: ListItem[]; actions?: RowAction[]; onAction?: (a: RowAction, row: Record<string, string>) => void; opts?: TableOpts; onOpts?: (o: TableOpts) => void; onAskRow?: (row: Record<string, string>) => void; /** The parent has its own search (McpResult). */ noSearch?: boolean }) {
  const acts = actions?.length && onAction ? actions : null;
  const [q, setQ] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number; it: ListItem } | null>(null);
  const rows = useMemo(() => items.map(rowOf), [items]);
  const fcols = useMemo(() => (opts.noFilters ? [] : filterColumns(["group", "badge"], rows.map((r) => [r[4], r[2]]), ["text", "status"], opts.filterCols)), [rows, opts.noFilters, opts.filterCols]);
  const bar = !opts.noFilters && (fcols.length > 0 || (!noSearch && items.length > 12));
  const chips = useMemo(() => fcols.map((c) => ({ col: c, label: c === "group" ? "gruppo" : "etichetta", values: valueCounts(rows, FIELDS.indexOf(c as (typeof FIELDS)[number])), status: c === "badge" })), [fcols, rows]);
  const shown = useMemo(() => {
    if (!bar) return items;
    const keep = new Set(applyFilters(rows, [...FIELDS], opts.filters, q));
    return items.filter((_, i) => keep.has(rows[i]));
  }, [bar, items, rows, opts.filters, q]);
  // Groups in the order they first appear.
  const groups = useMemo(() => {
    const out: [string, ListItem[]][] = [];
    for (const it of shown) {
      const g = it.group ?? "";
      const at = out.find(([k]) => k === g);
      if (at) at[1].push(it);
      else out.push([g, [it]]);
    }
    return out;
  }, [shown]);
  const metaKind = useMemo(() => columnKind("meta", items.map((i) => i.meta ?? "")), [items]);
  if (!items.length) return <p className="p-3 text-xs text-zinc-500">Niente da mostrare.</p>;
  return (
    <div className="flex h-full min-h-0 flex-col">
      {bar && <FilterBar groups={chips} filters={opts.filters} onFilters={(f) => onOpts?.({ ...opts, filters: f })} search={q} onSearch={noSearch ? undefined : setQ} shown={shown.length} total={items.length} />}
      <div className="min-h-0 flex-1 overflow-auto text-xs select-text">
        {groups.map(([g, list]) => (
          <section key={g}>
            {g && (
              <h3 className="sticky top-0 z-[1] flex items-center gap-1 border-b border-zinc-200 bg-zinc-100 px-3 py-1 text-[11px] font-semibold tracking-wide text-zinc-700 uppercase dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200">
                <span className="min-w-0 flex-1 truncate">{g}</span>
                <span className="font-normal text-zinc-500">{list.length}</span>
              </h3>
            )}
            <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
              {list.map((it, i) => {
                const tone = it.badge ? statusTone(it.badge) : "none";
                return (
                  <li
                    key={i}
                    className={`group/row flex items-start gap-2 px-3 py-1.5 ${it.url ? "cursor-pointer hover:bg-sky-50 dark:hover:bg-sky-950/40" : ""}`}
                    onClick={() => it.url && void openUrl(it.url)}
                    title={it.url}
                    onContextMenu={
                      onAskRow
                        ? (e) => {
                            e.preventDefault();
                            setMenu({ x: e.clientX, y: e.clientY, it });
                          }
                        : undefined
                    }
                  >
                    <span className="mt-1 size-2 shrink-0 rounded-full" style={{ background: tone === "none" ? "#a1a1aa" : TONE_COLOR[tone] }} />
                    <div className="min-w-0 flex-1">
                      <div className={`flex items-center gap-1 truncate font-medium ${it.done ? "text-zinc-400 line-through" : ""}`} title={it.title}>
                        <span className="truncate">{it.title}</span>
                        {it.url && <ExternalLink className="size-3 shrink-0 text-zinc-400" />}
                      </div>
                      {it.subtitle && <div className="truncate text-[11px] text-zinc-500">{it.subtitle}</div>}
                    </div>
                    {it.meta && <span className="shrink-0 text-[11px] text-zinc-500 tabular-nums">{formatCell(metaKind, it.meta)}</span>}
                    {it.badge && <span className={`shrink-0 rounded-full px-1.5 text-[10px] font-medium ${TONE[tone]}`}>{it.badge}</span>}
                    {acts && <ActionButtons actions={acts} row={it.data ?? { title: it.title }} onAction={onAction!} />}
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
        {!shown.length && <p className="p-3 text-zinc-500">Nessuna voce con questi filtri.</p>}
      </div>
      {menu && onAskRow && <ContextMenu x={menu.x} y={menu.y} items={[{ label: "Chiedi alla chat su questa voce…", onClick: () => onAskRow(itemRecord(menu.it)) }]} onClose={() => setMenu(null)} />}
    </div>
  );
}
