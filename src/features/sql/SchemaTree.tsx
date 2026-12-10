import { ChevronDown, ChevronRight, Code2, Eye, Loader2, RefreshCw, Star, Table2, Zap } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import type { DbObject, ObjectKind } from "../../lib/api";
import { usePaneWidth } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { beginDrag, dropClass, useDrag } from "../../lib/dnd";
import { usePane } from "../../lib/active";
import { connectionItems, openQuickCopy, useSqlConnections } from "../tools/QuickCopy";
import { toggleFavorite, useTableLists } from "../../lib/nav";

const SECTIONS: { kind: ObjectKind; label: string; icon: typeof Table2 }[] = [
  { kind: "table", label: "Tabelle", icon: Table2 },
  { kind: "view", label: "Viste", icon: Eye },
  { kind: "procedure", label: "Procedure", icon: Code2 },
  { kind: "function", label: "Funzioni", icon: Code2 },
  { kind: "trigger", label: "Trigger", icon: Zap },
];

function fmtSize(b: string | null) {
  if (!b) return "";
  const n = Number(b);
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

interface Props {
  connId: string;
  schema: string;
  /** The connection is production: drops onto it are shown in red. */
  production?: boolean;
  objects: DbObject[] | null;
  loading: boolean;
  onRefresh: () => void;
  onOpen: (o: DbObject) => void;
  onDdl: (o: DbObject) => void;
  onExport: (table: string) => void;
  /** «Confronta dati con ▸»: opens the comparison as a tab of this workspace. */
  onDataDiff: (table: string, otherConnId: string) => void;
  /** Copy / compare / drag & drop between connections (false for SQL Server). */
  copy?: boolean;
}

export function SchemaTree({ connId, schema, production, objects, loading, onRefresh, onOpen, onDdl, onExport, onDataDiff, copy = true }: Props) {
  const [q, setQ] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set(["procedure", "function", "trigger"]));
  const grouped = useMemo(() => {
    const needle = q.toLowerCase();
    return SECTIONS.map((s) => ({ ...s, items: (objects ?? []).filter((o) => o.kind === s.kind && o.name.toLowerCase().includes(needle)) })).filter(
      (s) => s.items.length,
    );
  }, [objects, q]);
  const tableNames = useMemo(() => (grouped.find((s) => s.kind === "table")?.items ?? []).map((o) => o.name), [grouped]);

  // Selected tables (⌘ / Shift click), for drag & drop and the context menu.
  const [sel, setSel] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const click = (o: DbObject, e: React.MouseEvent) => {
    if (o.kind === "table" && (e.metaKey || e.ctrlKey)) {
      const n = new Set(sel);
      if (n.has(o.name)) n.delete(o.name);
      else n.add(o.name);
      anchor.current = o.name;
      return setSel(n);
    }
    if (o.kind === "table" && e.shiftKey && anchor.current) {
      const [a, b] = [tableNames.indexOf(anchor.current), tableNames.indexOf(o.name)].sort((x, y) => x - y);
      if (a >= 0) return setSel(new Set(tableNames.slice(a, b + 1)));
    }
    anchor.current = o.name;
    setSel(o.kind === "table" ? new Set([o.name]) : new Set());
    onOpen(o);
  };
  /** The tables an action applies to: the selection if `name` is part of it. */
  const targetsOf = (name: string) => (sel.has(name) ? tableNames.filter((t) => sel.has(t)) : [name]);

  const drag = useDrag();
  const paneId = usePane();
  const { favorites } = useTableLists();
  const favSet = useMemo(() => new Set(favorites.filter((f) => f.connId === connId && f.schema === schema).map((f) => f.table)), [favorites, connId, schema]);
  const { conns, open } = useSqlConnections();
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const tableMenu = (e: React.MouseEvent, o: DbObject) => {
    e.preventDefault();
    e.stopPropagation();
    if (!sel.has(o.name)) setSel(new Set([o.name]));
    const tables = targetsOf(o.name);
    const many = tables.length > 1;
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: many ? `${tables.length} tabelle` : o.name },
        ...(many
          ? []
          : [
              { label: "Apri", onClick: () => onOpen(o) },
              { label: "Mostra DDL", onClick: () => onDdl(o) },
              { label: "Esporta…", onClick: () => onExport(o.name) },
              "sep" as const,
            ]),
        ...(copy
          ? [
              {
                label: many ? `Copia ${tables.length} tabelle in` : "Copia in",
                children: connectionItems(conns, open, connId, (c) => openQuickCopy({ source: { connId, schema, tables }, target: { connId: c.id }, pick: "target" })),
              },
              ...(many
                ? []
                : [
                    {
                      label: "Confronta dati con",
                      children: connectionItems(conns, open, connId, (c) => onDataDiff(o.name, c.id)),
                    },
                  ]),
              {
                label: "Importa da altra connessione…",
                hint: "Copia queste tabelle (stesso nome) da un'altra connessione in questa",
                onClick: () => openQuickCopy({ source: { tables }, target: { connId, schema }, pick: "source" }),
              },
              "sep" as const,
            ]
          : []),
        ...(many
          ? []
          : [
              {
                label: favSet.has(o.name) ? "Togli dai preferiti" : "Aggiungi ai preferiti",
                hint: "I preferiti compaiono per primi nella palette dei comandi (⌘K)",
                onClick: () => toggleFavorite({ connId, schema, table: o.name, kind: o.kind === "view" ? "view" : "table" }),
              },
            ]),
        { label: many ? "Copia nomi" : "Copia nome", onClick: () => navigator.clipboard.writeText(tables.join("\n")) },
      ],
    });
  };
  const areaMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        ...(copy ? [{ label: "Importa tabelle da altra connessione…", onClick: () => openQuickCopy({ source: {}, target: { connId, schema }, pick: "source" }) }] : []),
        { label: "Ricarica oggetti", onClick: onRefresh },
      ],
    });
  };

  const pane = usePaneWidth("schemaTree", 256, 180, 640);
  return (
    <div className="relative flex h-full shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: pane.width, maxWidth: "50%" }}>
      {pane.handle}
      <div className="flex gap-1 p-2">
        <input className="field py-1" placeholder="Filtra oggetti…" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="btn px-2 py-1" onClick={onRefresh} title="Ricarica oggetti">
          {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
        </button>
      </div>
      <div
        className={`flex-1 overflow-y-auto px-1 pb-2 ${dropClass(drag, { connId, schema, pane: paneId }, production, true, true)}`}
        data-drop-conn={connId}
        data-drop-pane={paneId}
        data-drop-schema={schema}
        onContextMenu={areaMenu}
      >
        {grouped.map((s) => {
          const isOpen = !collapsed.has(s.kind);
          return (
            <div key={s.kind} className="mt-1">
              <button
                className="flex w-full items-center gap-1 px-1 py-0.5 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase"
                onClick={() =>
                  setCollapsed((c) => {
                    const n = new Set(c);
                    if (n.has(s.kind)) n.delete(s.kind);
                    else n.add(s.kind);
                    return n;
                  })
                }
              >
                {isOpen ? <ChevronDown className="size-3" /> : <ChevronRight className="size-3" />}
                {s.label} <span className="font-normal">({s.items.length})</span>
              </button>
              {isOpen &&
                s.items.map((o) => {
                  const isTable = o.kind === "table";
                  const target = { connId, schema, table: o.name, pane: paneId };
                  return (
                    <button
                      key={o.name}
                      className={`flex w-full items-center gap-1.5 rounded px-2 py-1 text-left select-none [-webkit-user-drag:none] ${
                        sel.has(o.name) ? "bg-sky-100 dark:bg-sky-900/40" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"
                      } ${isTable ? dropClass(drag, target, production, true) : ""}`}
                      onClick={(e) => click(o, e)}
                      onPointerDown={
                        isTable && copy ? (e) => beginDrag(e, () => ({ kind: "tables", connId, schema, tables: targetsOf(o.name), pane: paneId })) : undefined
                      }
                      onContextMenu={isTable ? (e) => tableMenu(e, o) : undefined}
                      {...(isTable ? { "data-drop-conn": connId, "data-drop-schema": schema, "data-drop-table": o.name, "data-drop-pane": paneId } : {})}
                      title={
                        [o.name, o.comment, o.rowEstimate && `~${o.rowEstimate} righe`, fmtSize(o.sizeBytes)].filter(Boolean).join(" · ") +
                        (isTable ? "\n⌘/Shift-clic per selezionarne più d'una · trascina su un'altra connessione per copiare · tasto destro per altre azioni" : "")
                      }
                    >
                      <s.icon className="size-3.5 shrink-0 opacity-60" />
                      <span className="flex-1 truncate">{o.name}</span>
                      {favSet.has(o.name) && <Star className="size-3 shrink-0 fill-amber-400 text-amber-400" />}
                      {o.rowEstimate && <span className="text-[10px] text-zinc-400 tabular-nums">{Number(o.rowEstimate).toLocaleString("it")}</span>}
                    </button>
                  );
                })}
            </div>
          );
        })}
        {objects && grouped.length === 0 && <p className="px-2 py-4 text-center text-zinc-500">Nessun oggetto</p>}
        {!objects && <Skeleton rows={9} />}
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** Placeholder rows while the object list loads (static with «Riduci movimento»). */
export function Skeleton({ rows }: { rows: number }) {
  return (
    <div className="space-y-2 px-2 py-2" aria-label="Caricamento…" role="status">
      <div className="h-2.5 w-16 animate-pulse rounded bg-zinc-200 dark:bg-zinc-800" />
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex items-center gap-2 pl-3">
          <div className="size-3 animate-pulse rounded bg-zinc-200 dark:bg-zinc-800" />
          <div className="h-2.5 animate-pulse rounded bg-zinc-200 dark:bg-zinc-800" style={{ width: `${45 + ((i * 37) % 45)}%` }} />
        </div>
      ))}
    </div>
  );
}
