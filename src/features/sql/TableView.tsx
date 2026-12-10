import { formatJson } from "../../lib/json";
import { ArrowRightLeft, ChevronDown, ChevronLeft, ChevronRight, Copy, FileDown, FileUp, Filter, Hash, Loader2, Plus, RefreshCw, Save, Trash2, Undo2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, sqlApi, type Cell, type ConnectionConfig, type ResultSet, type RowEdit, type TableInfo } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { DataGrid, rowsAs, type CopyFormat, type GridRow } from "./DataGrid";
import { ColumnPicker } from "./ColumnPicker";
import { isLongValue, ValueEditor } from "./ValueEditor";
import { TableInfoView } from "./TableInfoView";
import { useAutoCountMB } from "../../lib/prefs";
import { StructureEditor } from "./StructureEditor";
import { ImportDialog } from "../tools/ImportDialog";
import { FilterBar } from "./FilterBar";
import { activeCount, buildWhere, emptyFilter, insertSql, keyWhere, quoteIdent, sqlValue, tableRef, updateSql, type Cond, type Dialect, type FilterState } from "../../lib/sqlbuild";

/** Per-table view settings, kept in localStorage (best effort). */
function loadPref<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}
function savePref(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* storage unavailable */
  }
}
import { CopyDialog, ExportDialog } from "../tools/ExportCopy";
import { connectionItems, openQuickCopy, useSqlConnections } from "../tools/QuickCopy";
import { MenuBackdrop, ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { beginDrag, dropClass, useDrag } from "../../lib/dnd";
import { supports } from "../../lib/capabilities";
import { usePane } from "../../lib/active";

const BINARY = /blob|binary|bytea|^bit|geometry|point|polygon|^raw|^long raw|^image$|^xmltype$/i;
/** Columns the grid does not edit (SQL Server's bit is a boolean, not binary). */
const notEditable = (kind: string, type: string) => BINARY.test(type) && !(kind === "mssql" && /^bit$/i.test(type));
const PAGE_SIZES = [100, 200, 500, 1000];

interface Props {
  conn: ConnectionConfig;
  schema: string;
  table: string;
  kind: "table" | "view";
  /** Opened with this filter (e.g. from the DB search) instead of the remembered one. */
  initialFilter?: { filter: FilterState; where: string };
  /** From the object list: size (data + indexes) and row estimate, for the automatic count. */
  sizeBytes?: string | null;
  rowEstimate?: string | null;
  /** Opens a new query tab with this SQL (right-click → «Apri in una query»). */
  onOpenQuery?: (sql: string) => void;
}

interface Pending {
  /** Edited values of existing rows: row index -> column -> value. */
  updates: Map<number, Map<number, Cell>>;
  deleted: Set<number>;
  inserted: { cells: Cell[]; edited: Set<number> }[];
}

const emptyPending = (): Pending => ({ updates: new Map(), deleted: new Set(), inserted: [] });

export function TableView({ conn, schema, table, kind, initialFilter, sizeBytes, rowEstimate, onOpenQuery }: Props) {
  const [tab, setTab] = useState<"data" | "structure" | "ddl" | "info">("data");
  const [info, setInfo] = useState<TableInfo | null>(null);
  const [data, setData] = useState<{ sql: string; result: ResultSet } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const dialect = conn.kind as Dialect;
  const copyOk = supports(conn.kind, "copy");
  const prefKey = `connector.table.${conn.id}.${schema}.${table}`;
  const saved = useMemo(() => {
    const p = loadPref<{ filter: FilterState; where: string; hidden: string[] }>(prefKey, { filter: emptyFilter(), where: "", hidden: [] });
    return initialFilter ? { ...p, ...initialFilter } : p;
  }, [prefKey, initialFilter]);
  const [filter, setFilter] = useState<FilterState>(saved.filter);
  const [draft, setDraft] = useState<FilterState>(saved.filter);
  const [showFilters, setShowFilters] = useState(activeCount(saved.filter) > 0);
  const [hidden, setHidden] = useState<Set<string>>(new Set(saved.hidden));
  const [ctx, setCtx] = useState<{ x: number; y: number; row: number; col: number } | null>(null);
  const [opts, setOpts] = useState({ filter: saved.where, orderBy: "", orderDesc: false, limit: 200, offset: 0 });
  const [dialog, setDialog] = useState<"export" | "copy" | "import" | null>(null);
  /** Whole table (current filter, order and visible columns), no paging. */
  const exportSql = () => {
    const q = (s: string) => quoteIdent(dialect, s);
    const cols = columns.filter((c) => !hidden.has(c.name));
    // Oracle: the driver cannot read XMLTYPE, serialized as text instead.
    const xml = (name: string) => conn.kind === "oracle" && /^xmltype$/i.test(info?.columns.find((x) => x.name === name)?.dataType ?? "");
    const list =
      (hidden.size || cols.some((c) => xml(c.name))) && cols.length
        ? cols.map((c) => (xml(c.name) ? `XMLSERIALIZE(CONTENT ${q(c.name)} AS CLOB NO INDENT) AS ${q(c.name)}` : q(c.name))).join(", ")
        : "*";
    let s = `SELECT ${list} FROM ${tableRef(dialect, schema, table)}`;
    if (opts.filter.trim()) s += ` WHERE ${opts.filter}`;
    if (opts.orderBy) s += ` ORDER BY ${q(opts.orderBy)}${opts.orderDesc ? " DESC" : ""}`;
    return s;
  };
  const [count, setCount] = useState<string | null>(null);
  const [counting, setCounting] = useState(false);
  const [autoMB] = useAutoCountMB();
  // Small tables (or SQLite, local) are counted automatically, also with a filter.
  const autoCount = autoMB > 0 && (conn.kind === "sqlite" || (sizeBytes != null && Number(sizeBytes) <= autoMB * 1024 * 1024));
  const countSeq = useRef(0);
  const countNow = useCallback(() => {
    const seq = ++countSeq.current;
    setCounting(true);
    sqlApi
      .countRows(conn.id, schema, table, opts.filter)
      .then((n) => seq === countSeq.current && setCount(n), (e) => seq === countSeq.current && setError(errMsg(e)))
      .finally(() => seq === countSeq.current && setCounting(false));
  }, [conn.id, schema, table, opts.filter]);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [active, setActive] = useState<{ row: number; col: number } | null>(null);
  /** Long / JSON values are edited in the footer: the grid asks it to take the focus. */
  const [focusReq, setFocusReq] = useState(0);
  const [pending, setPending] = useState<Pending>(emptyPending);
  const [ddl, setDdl] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [i, d] = await Promise.all([
        info ? Promise.resolve(info) : sqlApi.describeTable(conn.id, schema, table),
        sqlApi.browseTable(conn.id, schema, table, opts),
      ]);
      setInfo(i);
      setData(d);
      setPending(emptyPending());
      setSelected(new Set());
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [conn.id, schema, table, opts, info]);

  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn.id, schema, table, opts]);

  useEffect(() => {
    if (tab === "ddl" && ddl === null) {
      sqlApi.objectDdl(conn.id, schema, table, kind).then(setDdl, (e) => setDdl(`-- ${errMsg(e)}`));
    }
  }, [tab, ddl, conn.id, schema, table, kind]);

  useEffect(() => {
    setCount(null);
    if (autoCount && kind === "table") countNow();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opts.filter, autoCount, countNow]);

  const columns = data?.result.columns ?? [];
  const colInfo = useMemo(() => columns.map((c) => info?.columns.find((x) => x.name === c.name)), [columns, info]);
  const pkCols = useMemo(() => new Set(colInfo.flatMap((c, i) => (c?.primaryKey ? [i] : []))), [colInfo]);
  const canEdit = kind === "table" && pkCols.size > 0;
  const { conns, open: openConns } = useSqlConnections();
  const pane = usePane();
  /** Primary key values of saved rows (new / unsaved rows are left out). */
  const rowKeys = (rows: Iterable<number>) =>
    [...rows]
      .filter((r) => r < nExisting)
      .sort((a, b) => a - b)
      .map((r) => Object.fromEntries([...pkCols].map((ci) => [columns[ci].name, data!.result.rows[r][ci]])));
  const rowsFor = (row: number) => (selected.has(row) ? selected : new Set([row]));
  const onRowDrag = (e: React.PointerEvent, row: number) =>
    beginDrag(e, () => {
      const keys = rowKeys(rowsFor(row));
      if (!selected.has(row)) setSelected(new Set([row]));
      return keys.length && copyOk ? { kind: "rows", connId: conn.id, schema, table, keys, pane } : null;
    });
  const editable = colInfo.map((c) => canEdit && !!c && !c.generated && !notEditable(conn.kind, c.dataType));

  const gridRows: GridRow[] = useMemo(() => {
    const base = (data?.result.rows ?? []).map((cells, i) => {
      const u = pending.updates.get(i);
      return {
        cells: u ? cells.map((v, ci) => (u.has(ci) ? u.get(ci)! : v)) : cells,
        edited: u ? new Set(u.keys()) : undefined,
        status: pending.deleted.has(i) ? ("deleted" as const) : undefined,
      };
    });
    return [...base, ...pending.inserted.map((r) => ({ cells: r.cells, edited: r.edited, status: "new" as const }))];
  }, [data, pending]);

  const nExisting = data?.result.rows.length ?? 0;
  const dirty = pending.updates.size + pending.deleted.size + pending.inserted.length;

  const onCellEdit = (row: number, col: number, value: Cell) => {
    setPending((p) => {
      const next: Pending = { updates: new Map(p.updates), deleted: new Set(p.deleted), inserted: [...p.inserted] };
      if (row >= nExisting) {
        const r = next.inserted[row - nExisting];
        const cells = [...r.cells];
        cells[col] = value;
        next.inserted[row - nExisting] = { cells, edited: new Set(r.edited).add(col) };
      } else {
        const original = data!.result.rows[row][col];
        const u = new Map(next.updates.get(row) ?? []);
        if (value === original) u.delete(col);
        else u.set(col, value);
        if (u.size) next.updates.set(row, u);
        else next.updates.delete(row);
      }
      return next;
    });
  };

  const addRow = () =>
    setPending((p) => ({ ...p, inserted: [...p.inserted, { cells: columns.map(() => null), edited: new Set() }] }));

  const deleteSelected = () =>
    setPending((p) => {
      const next: Pending = { updates: new Map(p.updates), deleted: new Set(p.deleted), inserted: [...p.inserted] };
      const removeNew: number[] = [];
      for (const r of selected) {
        if (r >= nExisting) removeNew.push(r - nExisting);
        else if (next.deleted.has(r)) next.deleted.delete(r);
        else next.deleted.add(r);
      }
      next.inserted = next.inserted.filter((_, i) => !removeNew.includes(i));
      setSelected(new Set());
      return next;
    });

  /** Right-click «Elimina»: all marked for deletion, or all restored when they already are; new rows are dropped. */
  const deleteRows = (rows: number[], restore: boolean) =>
    setPending((p) => {
      const next: Pending = { updates: new Map(p.updates), deleted: new Set(p.deleted), inserted: [...p.inserted] };
      for (const r of rows) {
        if (r >= nExisting) continue;
        if (restore) next.deleted.delete(r);
        else next.deleted.add(r);
      }
      const removeNew = new Set(rows.filter((r) => r >= nExisting).map((r) => r - nExisting));
      next.inserted = next.inserted.filter((_, i) => !removeNew.has(i));
      if (removeNew.size) setSelected(new Set());
      return next;
    });

  /** New pending rows with the same values; auto-increment, generated and binary columns left to the database. */
  const duplicateRows = (rows: number[]) => {
    const copies = rows.map((r) => {
      const keep = columns.map((_, ci) => editable[ci] && !colInfo[ci]?.autoIncrement);
      return { cells: gridRows[r].cells.map((v, ci) => (keep[ci] ? v : null)), edited: new Set(columns.flatMap((_, ci) => (keep[ci] ? [ci] : []))) };
    });
    setPending((p) => ({ ...p, inserted: [...p.inserted, ...copies] }));
    setSelected(new Set(copies.map((_, i) => gridRows.length + i)));
  };

  const setColumn = (rows: number[], col: number, value: Cell) => {
    for (const r of rows) if (!pending.deleted.has(r)) onCellEdit(r, col, value);
  };

  const buildEdits = (): RowEdit[] => {
    const rows = data!.result.rows;
    const keyOf = (r: number) => Object.fromEntries([...pkCols].map((ci) => [columns[ci].name, rows[r][ci]]));
    const edits: RowEdit[] = [];
    for (const [r, u] of pending.updates) {
      if (pending.deleted.has(r)) continue;
      edits.push({ op: "update", key: keyOf(r), values: Object.fromEntries([...u].map(([ci, v]) => [columns[ci].name, v])) });
    }
    for (const r of pending.deleted) edits.push({ op: "delete", key: keyOf(r) });
    for (const ins of pending.inserted) {
      edits.push({ op: "insert", values: Object.fromEntries([...ins.edited].map((ci) => [columns[ci].name, ins.cells[ci]])) });
    }
    return edits;
  };

  const save = async () => {
    try {
      const edits = buildEdits();
      const preview = await sqlApi.previewEdits(conn.id, schema, table, edits);
      const ok = conn.production
        ? await confirmProd({ action: `Applicare ${edits.length} modifiche`, target: conn.name, detail: preview.join("\n"), button: "Applica" })
        : await confirmDialog({ title: `Applicare ${edits.length} modifiche?`, body: preview.join("\n"), confirmLabel: "Applica", danger: pending.deleted.size > 0 });
      if (!ok) return;
      await sqlApi.applyEdits(conn.id, schema, table, edits);
      await load();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const typeOf = (ci: number) => colInfo[ci]?.dataType ?? columns[ci]?.typeName ?? "";
  const keyTypes = Object.fromEntries([...pkCols].map((ci) => [columns[ci].name, typeOf(ci)]));
  const ref = tableRef(dialect, schema, table);
  /** The rows (grid indexes, with unsaved edits) as text: visible columns; UPDATE / WHERE only for saved rows. */
  const rowsText = (format: TableCopyFormat, idx: number[]) => {
    const vis = columns.map((_, i) => i).filter((i) => !hiddenIdx.has(i));
    const names = vis.map((i) => columns[i].name);
    const values = (rows: number[]) => rows.map((i) => vis.map((ci) => gridRows[i].cells[ci]));
    if (format === "insert") return insertSql(dialect, ref, names, vis.map(typeOf), values(idx));
    if (format === "where" || format === "update") {
      const saved = idx.filter((i) => i < nExisting);
      const keys = rowKeys(saved);
      if (format === "where") return keyWhere(dialect, keys, keyTypes);
      return updateSql(dialect, ref, names, vis.map(typeOf), values(saved), keys, keyTypes);
    }
    return rowsAs(format, vis.map((i) => columns[i]), values(idx), table);
  };
  const copy = (format: TableCopyFormat) =>
    navigator.clipboard.writeText(rowsText(format, selected.size ? [...selected].sort((a, b) => a - b) : gridRows.map((_, i) => i)));

  const filterCols = useMemo(() => columns.map((c, i) => ({ name: c.name, type: colInfo[i]?.dataType ?? c.typeName })), [columns, colInfo]);
  const hiddenIdx = useMemo(() => new Set(columns.flatMap((c, i) => (hidden.has(c.name) ? [i] : []))), [columns, hidden]);

  const applyFilter = (f: FilterState) => {
    const types = Object.fromEntries(filterCols.map((c) => [c.name, c.type]));
    const where = buildWhere(dialect, f, types);
    setFilter(f);
    setDraft(f);
    setCount(null);
    setOpts((o) => ({ ...o, filter: where, offset: 0 }));
    // Only what changed: the same table open on the other side keeps its own part saved.
    savePref(prefKey, { ...loadPref(prefKey, { filter: emptyFilter(), where: "", hidden: [] as string[] }), filter: f, where });
  };
  const changeHidden = (h: Set<string>) => {
    setHidden(h);
    savePref(prefKey, { ...loadPref(prefKey, { filter: emptyFilter(), where: "", hidden: [] as string[] }), hidden: [...h] });
  };
  const quick = (cond: Cond) => {
    const f = { ...filter, conds: [...filter.conds, cond] };
    setShowFilters(true);
    applyFilter(f);
  };

  function CellMenu({ ctx }: { ctx: { x: number; y: number; row: number; col: number } }) {
    const name = columns[ctx.col]?.name;
    const v = gridRows[ctx.row]?.cells[ctx.col];
    if (!name || v === undefined) return null;
    const short = v === null ? "NULL" : v.length > 30 ? `${v.slice(0, 30)}…` : v;
    const mono = (t: string) => <span className="font-mono">{t}</span>;
    const filters: [string, () => void][] =
      v === null
        ? [
            [`${name} è NULL`, () => quick({ col: name, op: "null", value: "" })],
            [`${name} non è NULL`, () => quick({ col: name, op: "notnull", value: "" })],
          ]
        : [
            [`${name} = ${short}`, () => quick({ col: name, op: "eq", value: v })],
            [`${name} ≠ ${short}`, () => quick({ col: name, op: "ne", value: v })],
            [`${name} contiene ${short}`, () => quick({ col: name, op: "contains", value: v })],
          ];
    const keys = canEdit ? rowKeys(rowsFor(ctx.row)) : [];
    const target = [...rowsFor(ctx.row)].sort((a, b) => a - b);
    const n = (k: number) => (k === 1 ? "la riga" : `${k} righe`);
    const items: MenuItem[] = [
      { header: "Filtra" },
      ...filters.map(([label, onClick]) => ({ label: mono(label), onClick, key: label })),
      "sep",
      ...(v === null ? [] : [{ label: "Copia valore", onClick: () => navigator.clipboard.writeText(v) }]),
      {
        label: `Copia ${n(target.length)} come`,
        children: COPY_FORMATS.filter((f) => !f.key || keys.length).map((f) => ({
          label: f.label,
          hint: f.hint,
          onClick: () => navigator.clipboard.writeText(rowsText(f.id, target)),
        })),
      },
    ];
    if (canEdit) {
      const live = target.filter((r) => !pending.deleted.has(r));
      const allDeleted = target.every((r) => pending.deleted.has(r));
      const col = colInfo[ctx.col];
      items.push("sep");
      if (live.length) items.push({ label: `Duplica ${n(live.length)}`, hint: "Nuove righe con gli stessi valori, da salvare. Le chiavi autoincrementali restano vuote.", onClick: () => duplicateRows(live) });
      if (live.length && editable[ctx.col]) {
        if (col?.nullable && (v !== null || live.length > 1)) items.push({ label: <>Imposta {mono(name)} a NULL</>, onClick: () => setColumn(live, ctx.col, null) });
        if (v !== null && live.length > 1) items.push({ label: <>Imposta {mono(name)} = {mono(short)}</>, hint: "Lo stesso valore in tutte le righe selezionate", onClick: () => setColumn(live, ctx.col, v) });
      }
      items.push({ label: `${allDeleted ? "Ripristina" : "Elimina"} ${n(target.length)}`, onClick: () => deleteRows(target, allDeleted) });
    }
    if (canEdit && keys.length && onOpenQuery) {
      const where = keyWhere(dialect, keys, keyTypes);
      const setCol = pkCols.has(ctx.col) ? [...columns.keys()].find((ci) => !pkCols.has(ci)) : ctx.col;
      const setVal = setCol === undefined ? "" : sqlValue(dialect, gridRows[ctx.row].cells[setCol], typeOf(setCol));
      items.push("sep", {
        label: `Apri in una query (${n(keys.length)})`,
        children: [
          { label: mono("SELECT"), onClick: () => onOpenQuery(`SELECT * FROM ${ref}\nWHERE ${where};`) },
          ...(setCol === undefined ? [] : [{ label: mono("UPDATE"), onClick: () => onOpenQuery(`UPDATE ${ref}\nSET ${quoteIdent(dialect, columns[setCol].name)} = ${setVal}\nWHERE ${where};`) }]),
          { label: mono("DELETE"), onClick: () => onOpenQuery(`DELETE FROM ${ref}\nWHERE ${where};`) },
        ],
      });
    }
    if (keys.length && copyOk) {
      items.push("sep", {
        label: `Copia ${keys.length === 1 ? "la riga" : `${keys.length} righe`} in`,
        children: connectionItems(conns, openConns, conn.id, (c) =>
          openQuickCopy({ source: { connId: conn.id, schema, table, keys }, target: { connId: c.id }, pick: "target" }),
        ),
      });
    }
    return <ContextMenu x={ctx.x} y={ctx.y} items={items} onClose={() => setCtx(null)} />;
  }

  const activeValue = active && gridRows[active.row] ? gridRows[active.row].cells[active.col] : undefined;

  // Drop target: rows / a table dragged from another connection land in this table.
  const drag = useDrag();
  const dropTarget = { connId: conn.id, schema, table, pane };
  // Only from the other pane (side-by-side view, also of the same connection): a table
  // dragged a few pixels in this pane's own tree must not turn into "copy it here".
  const droppable = kind === "table" && copyOk && !!drag && (drag.payload.pane ?? drag.payload.connId) !== pane;
  const dropProps = droppable ? { "data-drop-conn": conn.id, "data-drop-schema": schema, "data-drop-table": table, "data-drop-pane": pane } : {};

  return (
    <div className={`flex h-full flex-col ${droppable ? dropClass(drag, dropTarget, conn.production, true, true) : ""}`} {...dropProps}>
      <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
        {(["data", "structure", "ddl", "info"] as const).map((t) => (
          <button
            key={t}
            className={`rounded px-2.5 py-1 ${tab === t ? "bg-zinc-200 font-semibold dark:bg-zinc-800" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
            onClick={() => setTab(t)}
          >
            {t === "data" ? "Dati" : t === "structure" ? "Struttura" : t === "ddl" ? "DDL" : "Info"}
          </button>
        ))}
        <span className="ml-3 truncate text-xs text-zinc-500 select-text">{data?.sql}</span>
      </div>

      {tab === "data" && (
        <>
          <div className="flex flex-wrap items-center gap-1.5 border-b border-zinc-200 px-2 py-1.5 dark:border-zinc-800">
            <button
              className={`btn px-2 py-1 text-xs ${activeCount(filter) ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`}
              onClick={() => {
                if (!showFilters && !draft.conds.length && columns.length) setDraft({ ...draft, conds: [{ col: columns[0].name, op: "eq", value: "" }] });
                setShowFilters(!showFilters);
              }}
              title="Filtri su uno o più campi"
            >
              <Filter className="size-3.5" /> Filtri{activeCount(filter) ? ` (${activeCount(filter)})` : ""}
            </button>
            <ColumnPicker columns={columns.map((c, i) => ({ name: c.name, type: colInfo[i]?.dataType ?? c.typeName }))} hidden={hidden} onChange={changeHidden} />
            <button className="btn px-2 py-1" title="Ricarica" onClick={load}>
              {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
            </button>
            <div className="mx-1 h-5 w-px bg-zinc-300 dark:bg-zinc-700" />
            <button className="btn px-2 py-1" disabled={opts.offset === 0} onClick={() => setOpts((o) => ({ ...o, offset: Math.max(0, o.offset - o.limit) }))}>
              <ChevronLeft className="size-3.5" />
            </button>
            <span className="text-xs text-zinc-500 tabular-nums">
              {opts.offset + 1}–{opts.offset + nExisting}
              {count !== null ? ` di ${Number(count).toLocaleString("it")}` : counting ? " di …" : !opts.filter.trim() && rowEstimate ? ` di ~${Number(rowEstimate).toLocaleString("it")}` : ""}
            </span>
            <button className="btn px-2 py-1" disabled={nExisting < opts.limit} onClick={() => setOpts((o) => ({ ...o, offset: o.offset + o.limit }))}>
              <ChevronRight className="size-3.5" />
            </button>
            <select className="field w-auto py-1 text-xs" value={opts.limit} onChange={(e) => setOpts((o) => ({ ...o, limit: Number(e.target.value), offset: 0 }))}>
              {PAGE_SIZES.map((n) => (
                <option key={n} value={n}>
                  {n} righe
                </option>
              ))}
            </select>
            <CountButton onCount={countNow} auto={autoCount} counting={counting} />
            <div className="flex-1" />
            <CopyMenu onCopy={copy} hasSelection={selected.size > 0} withKey={canEdit} />
            <button className="btn px-2 py-1 text-xs" onClick={() => setDialog("export")} title="Esporta tutte le righe (con il filtro) in CSV, JSON o SQL">
              <FileDown className="size-3.5" /> Esporta
            </button>
            {kind === "table" && copyOk && (
              <button className="btn px-2 py-1 text-xs" onClick={() => setDialog("copy")} title="Copia le righe in una tabella di un'altra connessione">
                <ArrowRightLeft className="size-3.5" /> Copia in…
              </button>
            )}
            {dialog === "export" && (
              <ExportDialog conn={conn} schema={schema} sql={exportSql()} name={table} tableName={table} onClose={() => setDialog(null)} />
            )}
            {kind === "table" && supports(conn.kind, "import") && (
              <button className="btn px-2 py-1 text-xs" onClick={() => setDialog("import")} title="Importa righe da un file CSV/TSV">
                <FileUp className="size-3.5" /> Importa
              </button>
            )}
            {dialog === "import" && info && <ImportDialog conn={conn} schema={schema} table={table} columns={info.columns} onClose={() => setDialog(null)} />}
            {dialog === "copy" && <CopyDialog conn={conn} schema={schema} table={table} filter={opts.filter} onClose={() => setDialog(null)} />}
            {canEdit && (
              <>
                <button className="btn px-2 py-1 text-xs" onClick={addRow}>
                  <Plus className="size-3.5" /> Riga
                </button>
                <button className="btn px-2 py-1 text-xs" disabled={!selected.size} onClick={deleteSelected}>
                  <Trash2 className="size-3.5" /> Elimina
                </button>
              </>
            )}
            {dirty > 0 && (
              <>
                <button className="btn px-2 py-1 text-xs" onClick={() => setPending(emptyPending())}>
                  <Undo2 className="size-3.5" /> Annulla
                </button>
                <button className="btn btn-primary px-2 py-1 text-xs" onClick={save}>
                  <Save className="size-3.5" /> Applica {dirty} modifiche
                </button>
              </>
            )}
          </div>
          {showFilters && <FilterBar columns={filterCols} value={draft} onChange={setDraft} onApply={applyFilter} dirty={JSON.stringify(draft) !== JSON.stringify(filter)} />}
          {!canEdit && info && (
            <div className="border-b border-amber-200 bg-amber-50 px-3 py-1 text-xs text-amber-800 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-300">
              {kind === "view" ? "Vista: sola lettura." : "Tabella senza chiave primaria: sola lettura dalla griglia (usa l'editor SQL per modificarla)."}
            </div>
          )}
          {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
          <div className="min-h-0 flex-1">
            <DataGrid
              columns={columns}
              rows={gridRows}
              editable={editable}
              pkCols={pkCols}
              sort={opts.orderBy ? { col: opts.orderBy, desc: opts.orderDesc } : null}
              onSort={(col) =>
                setOpts((o) => (o.orderBy === col ? (o.orderDesc ? { ...o, orderBy: "", orderDesc: false } : { ...o, orderDesc: true }) : { ...o, orderBy: col, orderDesc: false }))
              }
              onCellEdit={onCellEdit}
              selected={selected}
              onSelect={setSelected}
              onActiveCell={setActive}
              hidden={hiddenIdx}
              widthKey={`${conn.id}:${schema}.${table}`}
              subtitles={colInfo.map((c, i) => c?.dataType ?? columns[i]?.typeName)}
              titles={colInfo.map((c, i) =>
                c
                  ? [`${c.name} ${c.dataType}`, c.nullable ? "NULL" : "NOT NULL", c.default != null ? `default ${c.default}` : "", c.autoIncrement ? "auto_increment" : "", c.primaryKey ? "chiave primaria" : "", c.comment ?? ""]
                      .filter(Boolean)
                      .join(" · ")
                  : columns[i]?.name,
              )}
              onCellContext={(row, col, e) => setCtx({ x: e.clientX, y: e.clientY, row, col })}
              onRowDrag={canEdit ? onRowDrag : undefined}
              onEditLong={(row, col) => {
                if (!isLongValue(gridRows[row]?.cells[col])) return false;
                setFocusReq((n) => n + 1);
                return true;
              }}
            />
            {ctx && <CellMenu ctx={ctx} />}
          </div>
          <ValueEditor
            value={activeValue}
            cellKey={active ? `${active.row}:${active.col}` : null}
            column={active ? columns[active.col]?.name : undefined}
            type={active ? colInfo[active.col]?.dataType : undefined}
            editable={!!active && !!editable[active.col] && gridRows[active.row]?.status !== "deleted"}
            nullable={active ? (colInfo[active.col]?.nullable ?? true) : true}
            onApply={(key, v) => {
              const [r, c] = key.split(":").map(Number);
              onCellEdit(r, c, v);
            }}
            focusReq={focusReq}
          />
        </>
      )}

      {tab === "structure" && info && (
        <StructureEditor
          conn={conn}
          schema={schema}
          table={table}
          info={info}
          editable={kind === "table" && supports(conn.kind, "alter")}
          onApplied={async () => {
            try {
              setInfo(await sqlApi.describeTable(conn.id, schema, table));
              setDdl(null);
              setOpts((o) => ({ ...o }));
            } catch (e) {
              setError(errMsg(e));
            }
          }}
        />
      )}

      {tab === "info" && <TableInfoView conn={conn} schema={schema} table={table} count={opts.filter.trim() ? null : count} onCount={() => (setTab("data"), countNow())} />}
      {tab === "ddl" && (
        <pre className="min-h-0 flex-1 overflow-auto p-4 font-mono text-xs whitespace-pre-wrap select-text">{ddl ?? "Caricamento…"}</pre>
      )}
    </div>
  );
}

export type TableCopyFormat = CopyFormat | "update" | "where";

/** Copy formats, shared by the «Copia» button and the right-click menu. `key`: needs the primary key. */
export const COPY_FORMATS: { id: TableCopyFormat; label: string; key?: boolean; hint?: string }[] = [
  { id: "tsv", label: "TSV (Excel)" },
  { id: "csv", label: "CSV" },
  { id: "json", label: "JSON" },
  { id: "markdown", label: "Tabella Markdown" },
  { id: "insert", label: "SQL INSERT" },
  { id: "update", label: "SQL UPDATE", key: true, hint: "Una UPDATE per riga con i valori delle colonne visibili, per chiave primaria" },
  { id: "where", label: "Condizione WHERE", key: true, hint: "La condizione sulla chiave primaria delle righe (id IN (…))" },
];

export function CopyMenu({ onCopy, hasSelection, withKey = false }: { onCopy: (f: TableCopyFormat) => void; hasSelection: boolean; withKey?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="relative">
      <button className="btn px-2 py-1 text-xs" onClick={() => setOpen((o) => !o)} title={hasSelection ? "Copia righe selezionate" : "Copia tutte le righe"}>
        <Copy className="size-3.5" /> Copia{hasSelection ? " selezione" : ""}
      </button>
      {open && (
        <div className="absolute right-0 z-20 mt-1 w-44 rounded-md border border-zinc-200 bg-white py-1 shadow-lg dark:border-zinc-700 dark:bg-zinc-900" onMouseLeave={() => setOpen(false)}>
          {COPY_FORMATS.filter((f) => withKey || !f.key).map((f) => (
            <button
              key={f.id}
              title={f.hint}
              className="block w-full px-3 py-1 text-left text-xs hover:bg-zinc-100 dark:hover:bg-zinc-800"
              onClick={() => {
                onCopy(f.id);
                setOpen(false);
              }}
            >
              {f.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function ValueBar({ value, column, type }: { value: Cell | undefined; column?: string; type?: string }) {
  if (value === undefined) return null;
  let shown = value ?? "NULL";
  if (value) shown = formatJson(value) ?? value;
  return (
    <div className="flex max-h-40 shrink-0 gap-2 border-t border-zinc-200 bg-zinc-50 px-3 py-1.5 dark:border-zinc-800 dark:bg-zinc-900">
      <span className="shrink-0 text-xs font-semibold text-zinc-500">
        {column}
        {type ? ` (${type})` : ""}
      </span>
      <pre className={`min-w-0 flex-1 overflow-auto font-mono text-xs whitespace-pre-wrap select-text ${value === null ? "text-zinc-400 italic" : ""}`}>{shown}</pre>
      {value !== null && (
        <button className="self-start text-xs text-sky-600 hover:underline" onClick={() => navigator.clipboard.writeText(value)}>
          copia
        </button>
      )}
    </div>
  );
}

/** «Conta» plus the automatic-count threshold (small popover). */
function CountButton({ onCount, auto, counting }: { onCount: () => void; auto: boolean; counting: boolean }) {
  const [mb, setMb] = useAutoCountMB();
  const [open, setOpen] = useState(false);
  return (
    <div className="relative flex">
      <button
        className="btn rounded-r-none px-2 py-1 text-xs"
        title={auto ? "Conteggio automatico attivo per questa tabella · clic per ricontare" : "Conta righe (COUNT(*), può essere lento su tabelle grandi)"}
        onClick={onCount}
      >
        {counting ? <Loader2 className="size-3.5 animate-spin" /> : <Hash className="size-3.5" />} Conta
        {auto && <span className="text-[10px] text-emerald-600">auto</span>}
      </button>
      <button className="btn rounded-l-none border-l-0 px-1 py-1 text-xs" title="Conteggio automatico" onClick={() => setOpen((o) => !o)}>
        <ChevronDown className="size-3" />
      </button>
      {open && (
        <>
          <MenuBackdrop onClose={() => setOpen(false)} />
          <div className="absolute top-full left-0 z-50 mt-1 w-64 rounded-md border border-zinc-200 bg-white p-3 text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900">
            <label className="flex items-center gap-1.5">
              Conta da solo le tabelle sotto
              <input
                type="number"
                min={0}
                className="field w-16 py-0.5 text-xs"
                value={mb}
                onChange={(e) => setMb(Number(e.target.value))}
                onKeyDown={(e) => (e.key === "Escape" || e.key === "Enter") && setOpen(false)}
                autoFocus
              />
              MB
            </label>
            <p className="mt-2 text-zinc-500">Dati + indici. Il conteggio parte all'apertura e a ogni filtro. 0 = mai.</p>
          </div>
        </>
      )}
    </div>
  );
}
