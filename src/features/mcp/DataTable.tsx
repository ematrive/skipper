/**
 * The tables of «Servizi MCP» (call boxes, recipe boxes, the Strumenti panel): a marked sticky
 * header that sorts on click, rows in zebra, two densities, columns resized by dragging (double
 * click: fit, remembered per box), hidden columns, values shown by kind (numbers on the right,
 * dates, ✓/—, coloured statuses and priorities, links), and a click on a row shows all its fields.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowDown, ArrowUp, Copy, Sparkles, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { applyFilters, columnKind, compareCells, filterColumns, formatCell, ruleTone, statusTone, valueCounts, type ColorRule, type ColumnKind, type RowFilters, type Tone } from "../../lib/cellFormat";
import { measureMax, useTableColumns } from "../../lib/colwidths";
import { ContextMenu } from "../../lib/ContextMenu";
import { FilterBar } from "./FilterBar";
import { notify } from "../../lib/notify";
import { clipboardWrite } from "../terminal/TerminalPane";
import type { RowAction } from "../../lib/recipe";

export interface TableOpts {
  zebra?: boolean;
  dense?: boolean;
  sort?: { col: string; dir: 1 | -1 } | null;
  hidden?: string[];
  /** Raised by «Larghezze automatiche»: the widths start again. */
  widthsGen?: number;
  /** Row filters: the values chosen per column (also lists: `group`, `badge`). */
  filters?: RowFilters;
  /** The columns with filter chips (else chosen by their values). */
  filterCols?: string[];
  /** The filter bar switched off from the box's menu. */
  noFilters?: boolean;
  /** Colour rules per column (set by the chat): a dot of the first rule that holds. */
  colors?: Record<string, ColorRule[]>;
}

/** The dot of a colour rule before a value. */
export const DOT: Record<Tone, string> = { red: "bg-red-500", amber: "bg-amber-500", green: "bg-emerald-500", blue: "bg-sky-500", gray: "bg-zinc-400", none: "bg-zinc-300" };

/** A row as {column: value}. */
export const rowRecord = (columns: string[], r: string[]) => Object.fromEntries(columns.map((c, j) => [c, r[j] ?? ""]));

/** Pill colours of statuses and priorities (also the badges of list boxes). */
export const TONE: Record<Tone, string> = {
  red: "bg-red-100 text-red-800 dark:bg-red-900/50 dark:text-red-200",
  amber: "bg-amber-100 text-amber-800 dark:bg-amber-900/50 dark:text-amber-200",
  green: "bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-200",
  blue: "bg-sky-100 text-sky-800 dark:bg-sky-900/50 dark:text-sky-200",
  gray: "bg-zinc-200 text-zinc-700 dark:bg-zinc-700 dark:text-zinc-200",
  none: "bg-zinc-100 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300",
};

function Cell({ kind, v, rules }: { kind: ColumnKind; v: string; rules?: ColorRule[] }) {
  if (!v.trim()) return null;
  const tone = ruleTone(rules, v);
  if (tone)
    return (
      <>
        <span className={`mr-1.5 inline-block size-2 rounded-full align-middle ${DOT[tone]}`} />
        {formatCell(kind === "status" ? "text" : kind, v)}
      </>
    );
  if (kind === "status") return <span className={`inline-block max-w-full truncate rounded-full px-1.5 align-middle text-[10px] leading-4 font-medium ${TONE[statusTone(v)]}`}>{v}</span>;
  if (kind === "url")
    return (
      <button
        className="max-w-full truncate text-sky-600 hover:underline dark:text-sky-400"
        onClick={(e) => {
          e.stopPropagation();
          void openUrl(v.trim());
        }}
      >
        {v.replace(/^https?:\/\/(www\.)?/, "")}
      </button>
    );
  return <>{formatCell(kind, v)}</>;
}

/** The buttons of a row (the box's actions). */
export function ActionButtons({ actions, row, onAction, always }: { actions: RowAction[]; row: Record<string, string>; onAction: (a: RowAction, row: Record<string, string>) => void; always?: boolean }) {
  return (
    <span className={`inline-flex gap-1 ${always ? "" : "opacity-50 group-hover/row:opacity-100"}`}>
      {actions.map((a, k) => (
        <button
          key={k}
          className="rounded border border-zinc-300 bg-white px-1.5 text-[10px] font-medium whitespace-nowrap hover:border-sky-500 hover:text-sky-700 dark:border-zinc-600 dark:bg-zinc-800 dark:hover:text-sky-300"
          title={`${a.tool}`}
          onClick={(e) => {
            e.stopPropagation();
            onAction(a, row);
          }}
        >
          {a.label}
        </button>
      ))}
    </span>
  );
}

export function DataTable({ columns, rows, opts, onOpts, widthKey, actions, onAction, onAskRow, noSearch, onPick }: { columns: string[]; rows: string[][]; opts: TableOpts; onOpts: (o: TableOpts) => void; widthKey?: string; actions?: RowAction[]; onAction?: (a: RowAction, row: Record<string, string>) => void; onAskRow?: (row: Record<string, string>) => void; /** The parent has its own search (McpResult). */ noSearch?: boolean; /** ⌥ click on a cell: true when it set a variable of the dashboard (else it filters). */ onPick?: (col: string, value: string) => boolean }) {
  const acts = actions?.length && onAction ? actions : null;
  const actW = acts ? acts.reduce((w, a) => w + a.label.length * 6 + 22, 12) : 0;
  const record = (r: string[]) => rowRecord(columns, r);
  const zebra = opts.zebra ?? true;
  const dense = opts.dense ?? true;
  const [detail, setDetail] = useState<string[] | null>(null);
  const [search, setSearch] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number; row: string[] } | null>(null);
  const kinds = useMemo(() => columns.map((c, j) => columnKind(c, rows.slice(0, 200).map((r) => r[j] ?? ""))), [columns, rows]);
  const shown = useMemo(() => columns.map((c, j) => [c, j] as const).filter(([c]) => !opts.hidden?.includes(c)), [columns, opts.hidden]);
  // Filters: chips on a few columns, shown also with no chip when the table is long (the search).
  const fcols = useMemo(() => (opts.noFilters ? [] : filterColumns(columns, rows, kinds, opts.filterCols)), [columns, rows, kinds, opts.noFilters, opts.filterCols]);
  const bar = !opts.noFilters && (fcols.length > 0 || (!noSearch && rows.length > 8));
  const groups = useMemo(() => fcols.map((c) => ({ col: c, values: valueCounts(rows, columns.indexOf(c)), status: kinds[columns.indexOf(c)] === "status" })), [fcols, rows, columns, kinds]);
  const filtered = useMemo(() => (bar ? applyFilters(rows, columns, opts.filters, search) : rows), [bar, rows, columns, opts.filters, search]);
  const sorted = useMemo(() => {
    const s = opts.sort;
    const j = s ? columns.indexOf(s.col) : -1;
    if (!s || j < 0) return filtered;
    return [...filtered].sort((a, b) => compareCells(kinds[j], a[j] ?? "", b[j] ?? "", s.dir));
  }, [filtered, opts.sort, columns, kinds]);
  /** ⌥ click on a cell of a filtered column: only the rows with that value. */
  const filterOn = (c: string, v: string) => onOpts({ ...opts, filters: { ...opts.filters, [c]: [v.trim()] } });
  // Starting widths from the header and the first values (then dragged, remembered per box).
  const defaults = useMemo(
    () =>
      shown.map(([c, j]) => {
        const texts = [c.toUpperCase(), ...rows.slice(0, 50).map((r) => formatCell(kinds[j], r[j] ?? ""))];
        return Math.round(Math.max(56, Math.min(kinds[j] === "text" ? 360 : 200, measureMax(texts, "12px system-ui") + 28)));
      }),
    [shown, rows, kinds],
  );
  const cols = useTableColumns(
    shown.map(([c]) => c),
    defaults,
    widthKey ? `${widthKey}:${opts.widthsGen ?? 0}` : undefined,
  );
  useEffect(() => {
    if (!detail) return;
    const k = (e: KeyboardEvent) => e.key === "Escape" && setDetail(null);
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [detail]);

  const sortBy = (c: string) => {
    const s = opts.sort;
    onOpts({ ...opts, sort: s?.col !== c ? { col: c, dir: 1 } : s.dir === 1 ? { col: c, dir: -1 } : null });
  };
  const pad = dense ? "py-0.5" : "py-1.5";

  // The header is a table of its own above the scroller, with the same columns, moved
  // sideways with the rows: in WebKit a sticky header inside the dashboard's own scroller
  // stayed a few pixels below the box's top (with <thead> and with every <th>), rows showing above it.
  const headBox = useRef<HTMLDivElement>(null);
  const bodyBox = useRef<HTMLDivElement>(null);
  /** The vertical scrollbar's width: the header leaves it free, so its columns stay over the rows'. */
  const [gutter, setGutter] = useState(0);
  useEffect(() => {
    const b = bodyBox.current;
    if (!b) return;
    const ro = new ResizeObserver(() => setGutter(b.offsetWidth - b.clientWidth));
    ro.observe(b);
    return () => ro.disconnect();
  }, []);
  const tableStyle = { tableLayout: "fixed" as const, width: cols.tableStyle.width + actW, minWidth: "100%" };
  const colgroup = (
    <colgroup>
      {cols.cols}
      {acts && <col style={{ width: actW }} />}
    </colgroup>
  );
  const thBase = "bg-zinc-100 dark:bg-zinc-800";
  return (
    <div className="flex h-full min-h-0 flex-col">
      {bar && <FilterBar groups={groups} filters={opts.filters} onFilters={(f) => onOpts({ ...opts, filters: f })} search={search} onSearch={noSearch ? undefined : setSearch} shown={filtered.length} total={rows.length} />}
      <div ref={headBox} className="shrink-0 overflow-hidden border-b-2 border-zinc-300 bg-zinc-100 dark:border-zinc-600 dark:bg-zinc-800" style={{ paddingRight: gutter }}>
        <table ref={cols.headRef} className="border-collapse text-xs" style={tableStyle}>
          {colgroup}
          <thead>
            <tr>
              {shown.map(([c, j], i) => {
                const s = opts.sort?.col === c ? opts.sort.dir : 0;
                return (
                  <th
                    key={c}
                    className={`${thBase} relative cursor-pointer px-2 py-1.5 text-[11px] font-semibold tracking-wide whitespace-nowrap text-zinc-700 uppercase select-none hover:bg-zinc-200 dark:text-zinc-200 dark:hover:bg-zinc-700 ${kinds[j] === "number" ? "text-right" : "text-left"}`}
                    title={`${c} · clic per ordinare`}
                    onClick={() => sortBy(c)}
                  >
                    <span className={`flex items-center gap-1 ${kinds[j] === "number" ? "justify-end" : ""}`}>
                      <span className="truncate">{c}</span>
                      {s === 1 ? <ArrowUp className="size-3 shrink-0" /> : s === -1 ? <ArrowDown className="size-3 shrink-0" /> : null}
                    </span>
                    {cols.handle(i)}
                  </th>
                );
              })}
              {acts && <th className={thBase} />}
            </tr>
          </thead>
        </table>
      </div>
      <div ref={bodyBox} className="min-h-0 flex-1 overflow-auto select-text" onScroll={(e) => headBox.current && (headBox.current.scrollLeft = e.currentTarget.scrollLeft)}>
        <table ref={cols.tableRef} className="border-collapse text-xs" style={tableStyle}>
          {colgroup}
          <tbody>
            {sorted.map((r, i) => (
              <tr
                key={i}
                className={`group/row cursor-pointer ${zebra && i % 2 ? "bg-zinc-50 dark:bg-zinc-800/40" : ""} hover:bg-sky-50 dark:hover:bg-sky-950/40 ${detail === r ? "!bg-sky-100 dark:!bg-sky-900/40" : ""}`}
                onClick={() => setDetail(detail === r ? null : r)}
                onContextMenu={
                  onAskRow
                    ? (e) => {
                        e.preventDefault();
                        setMenu({ x: e.clientX, y: e.clientY, row: r });
                      }
                    : undefined
                }
              >
                {shown.map(([c, j]) => (
                  <td
                    key={c}
                    className={`truncate border-b border-zinc-100 px-2 dark:border-zinc-800/60 ${pad} ${kinds[j] === "number" ? "text-right tabular-nums" : ""}`}
                    title={bar && fcols.includes(c) ? `${r[j]}\n⌥ clic: solo le righe con questo valore` : r[j]}
                    onClick={
                      ((bar && fcols.includes(c)) || onPick) && r[j]?.trim()
                        ? (e) => {
                            if (!e.altKey) return;
                            if (onPick?.(c, r[j].trim())) return e.stopPropagation();
                            if (!bar || !fcols.includes(c)) return;
                            e.stopPropagation();
                            filterOn(c, r[j]);
                          }
                        : undefined
                    }
                  >
                    <Cell kind={kinds[j]} v={r[j] ?? ""} rules={opts.colors?.[c]} />
                  </td>
                ))}
                {acts && (
                  <td className={`border-b border-zinc-100 px-1 text-right dark:border-zinc-800/60 ${pad}`}>
                    <ActionButtons actions={acts} row={record(r)} onAction={onAction!} />
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
        {!rows.length ? <p className="p-3 text-xs text-zinc-500">Nessuna riga.</p> : !sorted.length && <p className="p-3 text-xs text-zinc-500">Nessuna riga con questi filtri.</p>}
      </div>
      {detail && (
        <div className="max-h-[50%] shrink-0 overflow-auto border-t-2 border-zinc-300 bg-white text-xs dark:border-zinc-600 dark:bg-zinc-900">
          <div className="sticky top-0 flex items-center gap-1 bg-white px-2 py-1 dark:bg-zinc-900">
            <span className="flex-1 font-semibold">Dettaglio della riga</span>
            {acts && <ActionButtons actions={acts} row={record(detail)} onAction={onAction!} always />}
            {onAskRow && (
              <button className="flex items-center gap-1 rounded px-1 py-0.5 text-violet-600 hover:bg-zinc-200 dark:text-violet-400 dark:hover:bg-zinc-700" title="Chiedi alla chat qualcosa su questa riga" onClick={() => onAskRow(record(detail))}>
                <Sparkles className="size-3.5" /> Chiedi
              </button>
            )}
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Copia come JSON" onClick={() => void clipboardWrite(JSON.stringify(Object.fromEntries(columns.map((c, j) => [c, detail[j] ?? ""])), null, 2)).then(() => notify("Riga copiata"))}>
              <Copy className="size-3.5" />
            </button>
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi (Esc)" onClick={() => setDetail(null)}>
              <X className="size-3.5" />
            </button>
          </div>
          <dl className="grid grid-cols-[minmax(80px,auto)_1fr] gap-x-3 gap-y-1 px-2 pb-2 select-text">
            {columns.map((c, j) => (
              <div key={c} className="contents">
                <dt className="font-medium text-zinc-500">{c}</dt>
                <dd className="break-words whitespace-pre-wrap">{(kinds[j] === "text" && !ruleTone(opts.colors?.[c], detail[j] ?? "")) || !detail[j]?.trim() ? detail[j] || "—" : <><Cell kind={kinds[j]} v={detail[j]} rules={opts.colors?.[c]} />{kinds[j] === "date" || kinds[j] === "number" ? <span className="ml-2 text-zinc-400">{detail[j]}</span> : null}</>}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}
      {menu && onAskRow && <ContextMenu x={menu.x} y={menu.y} items={[{ label: "Chiedi alla chat su questa riga…", onClick: () => onAskRow(record(menu.row)) }, { label: "Mostra il dettaglio", onClick: () => setDetail(menu.row) }]} onClose={() => setMenu(null)} />}
    </div>
  );
}
