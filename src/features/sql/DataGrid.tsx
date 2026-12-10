import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, KeyRound } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Cell, ColumnMeta } from "../../lib/api";
import { measureMax, ResizeHandle, useColumnWidths } from "../../lib/colwidths";
import { MenuBackdrop } from "../../lib/ContextMenu";

export interface GridRow {
  cells: Cell[];
  status?: "new" | "deleted";
  /** Column indexes with unsaved changes. */
  edited?: Set<number>;
}

interface Props {
  columns: ColumnMeta[];
  rows: GridRow[];
  /** Per column: can be edited inline. */
  editable?: boolean[];
  pkCols?: Set<number>;
  sort?: { col: string; desc: boolean } | null;
  onSort?: (col: string) => void;
  onCellEdit?: (row: number, col: number, value: Cell) => void;
  selected: Set<number>;
  onSelect: (s: Set<number>) => void;
  onActiveCell?: (cell: { row: number; col: number } | null) => void;
  /** Column indexes not shown (data stays intact, so keys keep working). */
  hidden?: Set<number>;
  /** Second header line per column (e.g. the SQL type). */
  subtitles?: (string | undefined)[];
  /** Header tooltips per column. */
  titles?: (string | undefined)[];
  onCellContext?: (row: number, col: number, e: React.MouseEvent) => void;
  /** When set, user-resized column widths are remembered under this key. */
  widthKey?: string;
  /** Pointer down on a row number: start dragging rows (drag & drop between connections). */
  onRowDrag?: (e: React.PointerEvent, row: number) => void;
  /** Before inline editing: true = the value is edited elsewhere (the footer editor). */
  onEditLong?: (row: number, col: number) => boolean;
}

const ROW_H = 26;
const NUMERIC = /int|decimal|numeric|float|double|real|serial|bit|year/i;

function colWidth(c: ColumnMeta, rows: GridRow[], i: number) {
  let max = c.name.length + 3;
  for (let r = 0; r < Math.min(rows.length, 100); r++) {
    const v = rows[r].cells[i];
    max = Math.max(max, v === null ? 4 : Math.min(v.length, 60));
  }
  return Math.min(Math.max(max * 7.2 + 16, 70), 420);
}

export function DataGrid({ columns, rows, editable, pkCols, sort, onSort, onCellEdit, selected, onSelect, onActiveCell, hidden, subtitles, titles, onCellContext, widthKey, onRowDrag, onEditLong }: Props) {
  const parent = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState<number | null>(null);
  const [active, setActive] = useState<{ row: number; col: number } | null>(null);
  const [editing, setEditing] = useState<{ row: number; col: number; value: string } | null>(null);
  const auto = useMemo(
    () => columns.map((c, i) => Math.max(colWidth(c, rows, i), subtitles?.[i] ? Math.min(subtitles[i]!.length * 6.5 + 16, 260) : 0)),
    [columns, rows, subtitles],
  );
  // Names can repeat in query results (a.id, b.id): key by name + position.
  const colIds = useMemo(() => columns.map((c, i) => `${c.name}#${i}`), [columns]);
  const { custom, set: setWidth, setMany: setWidths, reset: resetWidths } = useColumnWidths(widthKey);
  const widths = useMemo(() => auto.map((w, i) => custom[colIds[i]] ?? w), [auto, custom, colIds]);
  const [headMenu, setHeadMenu] = useState<{ x: number; y: number } | null>(null);
  const fitWidth = (i: number) => {
    const font = parent.current ? getComputedStyle(parent.current).fontFamily : "monospace";
    const cells = rows.slice(0, 500).map((r) => r.cells[i] ?? "NULL");
    const body = measureMax(cells, `12px ${font}`) + 18;
    const head = measureMax([columns[i].name], `600 12px system-ui, sans-serif`) + (pkCols?.has(i) ? 34 : 22);
    const sub = subtitles?.[i] ? measureMax([subtitles[i]!], `10px ${font}`) + 18 : 0;
    return Math.max(body, head, sub);
  };
  const fit = (i: number) => setWidth(colIds[i], fitWidth(i));
  const vis = useMemo(() => columns.map((_, i) => i).filter((i) => !hidden?.has(i)), [columns, hidden]);
  const total = vis.reduce((a, i) => a + widths[i], 48);

  const v = useVirtualizer({ count: rows.length, getScrollElement: () => parent.current, estimateSize: () => ROW_H, overscan: 20 });

  useEffect(() => {
    onActiveCell?.(active);
  }, [active, onActiveCell]);

  const clickRow = (r: number, e: React.MouseEvent) => {
    const s = new Set(e.metaKey || e.ctrlKey ? selected : []);
    if (e.shiftKey && anchor !== null) {
      for (let i = Math.min(anchor, r); i <= Math.max(anchor, r); i++) s.add(i);
    } else if ((e.metaKey || e.ctrlKey) && s.has(r)) {
      s.delete(r);
    } else {
      s.add(r);
      setAnchor(r);
    }
    onSelect(s);
  };

  const commit = (value: Cell) => {
    if (editing && onCellEdit) onCellEdit(editing.row, editing.col, value);
    setEditing(null);
    parent.current?.focus();
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (editing || !active) return;
    const move = (dr: number, dc: number) => {
      const row = Math.max(0, Math.min(rows.length - 1, active.row + dr));
      const pos = Math.max(0, Math.min(vis.length - 1, vis.indexOf(active.col) + dc));
      const col = vis[pos] ?? active.col;
      setActive({ row, col });
      onSelect(new Set([row]));
      setAnchor(row);
      v.scrollToIndex(row);
      e.preventDefault();
    };
    if (e.key === "ArrowDown") move(1, 0);
    else if (e.key === "ArrowUp") move(-1, 0);
    else if (e.key === "ArrowLeft") move(0, -1);
    else if (e.key === "ArrowRight" || e.key === "Tab") move(0, 1);
    else if ((e.key === "Enter" || e.key === "F2") && editable?.[active.col] && rows[active.row]?.status !== "deleted") {
      e.preventDefault();
      if (onEditLong?.(active.row, active.col)) return;
      setEditing({ ...active, value: rows[active.row].cells[active.col] ?? "" });
    }
  };

  return (
    <div
      ref={parent}
      tabIndex={0}
      onKeyDown={onKey}
      className="relative h-full overflow-auto font-mono text-[12px] outline-none select-none"
    >
      <div
        style={{ width: total }}
        className="sticky top-0 z-10 flex border-b border-zinc-300 bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900"
        onContextMenu={(e) => {
          e.preventDefault();
          setHeadMenu({ x: e.clientX, y: e.clientY });
        }}
      >
        <div className="w-12 shrink-0 border-r border-zinc-300 dark:border-zinc-700" />
        {vis.map((i) => {
          const c = columns[i];
          return (
            <div
              key={i}
              style={{ width: widths[i] }}
              className={`relative flex shrink-0 cursor-default flex-col justify-center border-r border-zinc-200 px-2 py-0.5 font-sans dark:border-zinc-800 ${onSort ? "hover:bg-zinc-200 dark:hover:bg-zinc-800" : ""}`}
              title={titles?.[i] ?? `${c.name} — ${c.typeName}`}
              onClick={() => onSort?.(c.name)}
            >
              <div className="flex items-center gap-1 font-semibold">
                {pkCols?.has(i) && <KeyRound className="size-3 shrink-0 text-amber-500" />}
                <span className="truncate">{c.name}</span>
                {sort?.col === c.name && (sort.desc ? <ArrowDown className="size-3 shrink-0" /> : <ArrowUp className="size-3 shrink-0" />)}
              </div>
              {subtitles?.[i] && <div className="truncate font-mono text-[10px] leading-3 font-normal text-zinc-500">{subtitles[i]}</div>}
              <ResizeHandle width={widths[i]} onResize={(w) => setWidth(colIds[i], w)} onFit={() => fit(i)} />
            </div>
          );
        })}
      </div>
      <div style={{ height: v.getTotalSize(), width: total, position: "relative" }}>
        {v.getVirtualItems().map((vi) => {
          const r = rows[vi.index];
          const sel = selected.has(vi.index);
          const base =
            r.status === "deleted"
              ? "bg-red-50 text-red-700 line-through dark:bg-red-950/50 dark:text-red-300"
              : r.status === "new"
                ? "bg-emerald-50 dark:bg-emerald-950/40"
                : vi.index % 2
                  ? "bg-zinc-50/60 dark:bg-zinc-900/40"
                  : "";
          return (
            <div
              key={vi.key}
              className={`absolute left-0 flex border-b border-zinc-100 dark:border-zinc-800/60 ${sel ? "!bg-sky-100 dark:!bg-sky-900/40" : base}`}
              style={{ top: vi.start, height: ROW_H, width: total }}
            >
              <div
                className={`w-12 shrink-0 border-r border-zinc-200 px-1 text-right text-zinc-400 dark:border-zinc-800 ${onRowDrag && r.status !== "new" ? "cursor-grab" : "cursor-pointer"}`}
                style={{ lineHeight: `${ROW_H}px` }}
                onClick={(e) => clickRow(vi.index, e)}
                onPointerDown={onRowDrag && r.status !== "new" ? (e) => onRowDrag(e, vi.index) : undefined}
                title={onRowDrag && r.status !== "new" ? "Trascina su un'altra connessione per copiare le righe selezionate" : undefined}
              >
                {r.status === "new" ? "+" : vi.index + 1}
              </div>
              {vis.map((ci) => {
                const val = r.cells[ci];
                const isActive = active?.row === vi.index && active.col === ci;
                const isEditing = editing?.row === vi.index && editing.col === ci;
                return (
                  <div
                    key={ci}
                    style={{ width: widths[ci], lineHeight: `${ROW_H - 1}px` }}
                    className={`shrink-0 truncate border-r border-zinc-100 px-2 dark:border-zinc-800/60 ${
                      NUMERIC.test(columns[ci]?.typeName ?? "") ? "text-right" : ""
                    } ${r.edited?.has(ci) ? "bg-amber-100 dark:bg-amber-900/40" : ""} ${isActive ? "outline-2 -outline-offset-2 outline-sky-500" : ""}`}
                    onClick={(e) => {
                      setActive({ row: vi.index, col: ci });
                      if (!selected.has(vi.index) || e.shiftKey || e.metaKey || e.ctrlKey) clickRow(vi.index, e);
                    }}
                    onDoubleClick={() => {
                      if (!editable?.[ci] || r.status === "deleted") return;
                      if (onEditLong?.(vi.index, ci)) return;
                      setEditing({ row: vi.index, col: ci, value: val ?? "" });
                    }}
                    onContextMenu={(e) => {
                      if (!onCellContext) return;
                      e.preventDefault();
                      setActive({ row: vi.index, col: ci });
                      onCellContext(vi.index, ci, e);
                    }}
                  >
                    {isEditing ? (
                      <CellEditor
                        initial={editing.value}
                        nullable
                        onCommit={commit}
                        onCancel={() => {
                          setEditing(null);
                          parent.current?.focus();
                        }}
                      />
                    ) : val === null ? (
                      <span className="text-zinc-400 italic">NULL</span>
                    ) : (
                      val
                    )}
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>
      {rows.length === 0 && <div className="p-6 text-center font-sans text-zinc-500">Nessuna riga</div>}
      {headMenu && (
        <>
          <MenuBackdrop onClose={() => setHeadMenu(null)} />
          <div
            className="fixed z-50 min-w-48 rounded-md border border-zinc-200 bg-white py-1 font-sans text-sm shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
            style={{ left: headMenu.x, top: headMenu.y }}
          >
            <button
              className="block w-full px-3 py-1 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
              onClick={() => {
                setWidths(Object.fromEntries(vis.map((i) => [colIds[i], fitWidth(i)])));
                setHeadMenu(null);
              }}
            >
              Adatta tutte le colonne
            </button>
            <button
              className="block w-full px-3 py-1 text-left hover:bg-zinc-100 disabled:opacity-40 dark:hover:bg-zinc-800"
              disabled={!Object.keys(custom).length}
              onClick={() => {
                resetWidths();
                setHeadMenu(null);
              }}
            >
              Ripristina larghezze
            </button>
          </div>
        </>
      )}
    </div>
  );
}

function CellEditor({ initial, onCommit, onCancel }: { initial: string; nullable: boolean; onCommit: (v: Cell) => void; onCancel: () => void }) {
  const [v, setV] = useState(initial);
  return (
    <div className="relative -mx-2 flex h-full items-center bg-white dark:bg-zinc-900">
      <input
        autoFocus
        className="h-full min-w-0 flex-1 bg-transparent px-2 outline-2 -outline-offset-2 outline-sky-500"
        value={v}
        onChange={(e) => setV(e.target.value)}
        onBlur={() => onCommit(v)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") onCommit(v);
          else if (e.key === "Escape") onCancel();
        }}
      />
      <button
        className="mr-0.5 rounded bg-zinc-200 px-1 font-sans text-[10px] dark:bg-zinc-700"
        title="Imposta NULL"
        onMouseDown={(e) => {
          e.preventDefault();
          onCommit(null);
        }}
      >
        NULL
      </button>
    </div>
  );
}

/** Clipboard formats that need only the values (query results too). */
export type CopyFormat = "tsv" | "csv" | "json" | "markdown" | "insert";

/** Clipboard formats for selected rows. */
export function rowsAs(format: CopyFormat, columns: ColumnMeta[], rows: Cell[][], table = "tabella") {
  const names = columns.map((c) => c.name);
  if (format === "markdown") {
    const m = (v: Cell) => (v === null ? "NULL" : v.replace(/\|/g, "\\|").replace(/\r?\n/g, " "));
    return [`| ${names.map(m).join(" | ")} |`, `|${names.map(() => " --- ").join("|")}|`, ...rows.map((r) => `| ${r.map(m).join(" | ")} |`)].join("\n");
  }
  if (format === "json") {
    return JSON.stringify(rows.map((r) => Object.fromEntries(names.map((n, i) => [n, r[i]]))), null, 2);
  }
  if (format === "insert") {
    const lit = (v: Cell) => (v === null ? "NULL" : `'${v.replace(/\\/g, "\\\\").replace(/'/g, "''")}'`);
    return rows.map((r) => `INSERT INTO ${table} (${names.join(", ")}) VALUES (${r.map(lit).join(", ")});`).join("\n");
  }
  if (format === "csv") {
    const q = (v: Cell) => (v === null ? "" : /[",\n\r;]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);
    return [names.map(q).join(","), ...rows.map((r) => r.map(q).join(","))].join("\n");
  }
  const t = (v: Cell) => (v === null ? "NULL" : v.replace(/[\t\n]/g, " "));
  return [names.join("\t"), ...rows.map((r) => r.map(t).join("\t"))].join("\n");
}
