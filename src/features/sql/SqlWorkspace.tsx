import { Activity, Code2, Diff, Database, Download, FileCode, ListChecks, ListOrdered, Plus, RefreshCw, Repeat, Search, Table2, Upload, Users, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, sqlApi, toolsApi, type ConnectionConfig, type DbObject, type ResultSet } from "../../lib/api";
import { QueryEditor } from "./QueryEditor";
import { ResultGrid } from "./ResultGrid";
import { SchemaTree } from "./SchemaTree";
import { TableView } from "./TableView";
import { SearchView } from "./SearchView";
import { UsersView } from "./UsersView";
import type { FilterState } from "../../lib/sqlbuild";
import { DumpDialog, RestoreDialog } from "../tools/DumpRestore";
import { QueuesView } from "../sinlog/QueuesView";
import { MigrationsView } from "../laravel/MigrationsView";
import { ReplicaView } from "../sinlog/ReplicaView";
import { HelpButton } from "../help/HelpButton";
import { OBJECTS_CHANGED, useSqlConnections } from "../tools/QuickCopy";
import { DataDiffView } from "../sinlog/DataDiffView";
import { forgetTables, NAV_EVENT, publishTables, takeNav, touchRecent, type NavRequest } from "../../lib/nav";
import { ExportDialog } from "../tools/ExportCopy";
import { quoteIdent, type Dialect } from "../../lib/sqlbuild";
import { isSql, supports } from "../../lib/capabilities";
import { confirmDialog } from "../../lib/dialog";
import { loadTabs, restoresSession, saveTabs, type SavedTab } from "../../lib/session";
import { useSwipeNav } from "../../lib/gestures";
import { ownsKeys, useActive, useActiveSide } from "../../lib/active";
import { usePublishOpen } from "../../lib/openitems";

type Tab =
  | { id: string; type: "table"; schema: string; name: string; kind: "table" | "view"; filter?: { filter: FilterState; where: string }; nonce?: number }
  | { id: string; type: "search"; schema: string }
  | { id: string; type: "query"; title: string; sql?: string }
  | { id: string; type: "ddl"; schema: string; name: string; kind: string }
  | { id: string; type: "users" }
  | { id: string; type: "processes" }
  | { id: string; type: "queues"; schema: string }
  | { id: string; type: "migrations"; schema: string }
  | { id: string; type: "replica" }
  | { id: string; type: "datadiff"; schema: string; table: string; b?: string; nonce: number };

/** Postgres: the resource moved to another database (both panes of the same resource reload). */
const DB_SWITCHED = "connector:db-switched";

const OTHER_LABELS: Record<string, string> = { users: "Utenti", processes: "Processi", queues: "Code", replica: "Replica", search: "Cerca" };
const tabLabel = (t: Tab) =>
  t.type === "table" || t.type === "ddl"
    ? t.name
    : t.type === "query"
      ? t.title
      : t.type === "queues"
        ? `Code ${t.schema}`
        : t.type === "migrations"
          ? `Migrazioni ${t.schema}`
        : t.type === "datadiff"
          ? `Confronto ${t.table}`
          : OTHER_LABELS[t.type];

const TabIcon = ({ t }: { t: Tab }) => {
  const C = t.type === "table" ? Table2 : t.type === "query" ? FileCode : t.type === "ddl" ? Code2 : t.type === "users" ? Users : t.type === "datadiff" ? Diff : Activity;
  return <C className="size-3.5 shrink-0 opacity-60" />;
};

/** Manual chapter for the active tab (the "?" at the end of the toolbar). */
const helpTopic = (type?: Tab["type"]) =>
  ({
    table: "dati#vista-tabella",
    ddl: "dati#elenco-degli-oggetti",
    query: "query",
    search: "cerca",
    users: "utenti",
    processes: "server-e-code#processi",
    queues: "server-e-code#code-e-job-falliti",
    migrations: "server-e-code#migrazioni",
    replica: "server-e-code#replica",
    datadiff: "multi-cliente#confronto-dati",
  })[type ?? "table"] ?? "dati";

/** `secondary`: second pane of the same connection (side by side): it does not publish its
 * tables to the palette nor take its requests, which go to the main pane. */
export function SqlWorkspace({ conn, secondary }: { conn: ConnectionConfig; secondary?: boolean }) {
  const [schemas, setSchemas] = useState<string[]>([]);
  const [schema, setSchema] = useState("");
  const [objects, setObjects] = useState<DbObject[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [activeTab, setActiveTab] = useState<string | null>(null);
  const queryCounter = useRef(0);
  const [dialog, setDialog] = useState<"dump" | "restore" | null>(null);
  const [exportTable, setExportTable] = useState<string | null>(null);
  const { conns: sqlConns } = useSqlConnections();

  // Postgres: the databases of the server («DB» menu); dbGen counts the switches.
  const [dbs, setDbs] = useState<string[]>([]);
  const [db, setDb] = useState("");
  const [dbGen, setDbGen] = useState(0);
  useEffect(() => {
    if (conn.kind !== "postgres") return;
    sqlApi.listDatabases(conn.id).then(
      (d) => {
        setDbs(d.schemas);
        setDb(d.current ?? "");
      },
      () => {},
    );
  }, [conn.id, conn.kind, dbGen]);

  useEffect(() => {
    sqlApi.listSchemas(conn.id).then(
      (s) => {
        setSchemas(s.schemas);
        setSchema(s.current && s.schemas.includes(s.current) ? s.current : (s.schemas[0] ?? ""));
      },
      (e) => setError(errMsg(e)),
    );
  }, [conn.id, dbGen]);

  const loadObjects = useCallback(async () => {
    if (!schema) return;
    setLoading(true);
    try {
      setObjects(await sqlApi.listObjects(conn.id, schema));
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn.id, schema, dbGen]);

  useEffect(() => {
    setObjects(null);
    loadObjects();
  }, [loadObjects]);

  // A copy created tables here (quick copy): refresh the list.
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ connId: string; schema: string }>).detail;
      if (d.connId === conn.id && d.schema === schema) loadObjects();
    };
    window.addEventListener(OBJECTS_CHANGED, on);
    return () => window.removeEventListener(OBJECTS_CHANGED, on);
  }, [conn.id, schema, loadObjects]);

  // Table names right away, columns as soon as they arrive (one query per schema).
  const [columnsMap, setColumnsMap] = useState<Record<string, string[]>>({});
  useEffect(() => {
    setColumnsMap({});
    if (!schema) return;
    toolsApi.schemaColumns(conn.id, schema).then(setColumnsMap, () => {});
  }, [conn.id, schema, objects]);
  const completion = useMemo(
    () => ({
      ...Object.fromEntries((objects ?? []).filter((o) => o.kind === "table" || o.kind === "view").map((o) => [o.name, [] as string[]])),
      ...columnsMap,
    }),
    [objects, columnsMap],
  );

  const openTab = (t: Tab, replace = false) => {
    setTabs((ts) => (ts.some((x) => x.id === t.id) ? (replace ? ts.map((x) => (x.id === t.id ? t : x)) : ts) : [...ts, t]));
    setActiveTab(t.id);
  };

  const newQuery = (sql?: string) => {
    queryCounter.current += 1;
    openTab({ id: `q-${crypto.randomUUID()}`, type: "query", title: `Query ${queryCounter.current}`, sql });
  };

  /** Editor tabs with uncommitted Oracle changes. */
  const pendingTabs = useRef(new Set<string>());
  const setPending = useCallback((id: string, p: boolean) => void (p ? pendingTabs.current.add(id) : pendingTabs.current.delete(id)), []);
  const closeTab = async (id: string) => {
    if (pendingTabs.current.has(id)) {
      const ok = await confirmDialog({
        title: "Modifiche non confermate",
        body: "Questa scheda ha una transazione aperta. Chiudendola le modifiche vengono annullate (ROLLBACK).",
        confirmLabel: "Chiudi e annulla",
        danger: true,
      });
      if (!ok) return;
      pendingTabs.current.delete(id);
    }
    if (id.startsWith("q-")) sqlApi.closeSession(conn.id, id);
    setTabs((ts) => {
      const i = ts.findIndex((t) => t.id === id);
      const next = ts.filter((t) => t.id !== id);
      if (activeTab === id) setActiveTab(next[Math.min(i, next.length - 1)]?.id ?? null);
      return next;
    });
  };

  // Another database: the tabs of its tables and schemas close, the queries stay (they run on the new one).
  useEffect(() => {
    const on = (e: Event) => {
      if ((e as CustomEvent<string>).detail !== conn.id) return;
      setTabs((ts) => {
        const next = ts.filter((t) => !("schema" in t));
        setActiveTab((cur) => (next.some((t) => t.id === cur) ? cur : (next[0]?.id ?? null)));
        return next;
      });
      setObjects(null);
      setDbGen((g) => g + 1);
    };
    window.addEventListener(DB_SWITCHED, on);
    return () => window.removeEventListener(DB_SWITCHED, on);
  }, [conn.id]);
  const switchDb = async (name: string) => {
    if (name === db) return;
    if (pendingTabs.current.size && !(await confirmDialog({ title: "Modifiche non confermate", body: "Una scheda ha una transazione aperta: cambiando database viene annullata (ROLLBACK).", confirmLabel: "Cambia database", danger: true }))) return;
    setDb(name);
    try {
      await sqlApi.switchDatabase(conn.id, name);
      pendingTabs.current.clear();
      window.dispatchEvent(new CustomEvent(DB_SWITCHED, { detail: conn.id }));
    } catch (e) {
      setError(errMsg(e));
      setDbGen((g) => g + 1);
    }
  };

  // Session: schema, tabs and query text saved per connection, reopened at the next start.
  const sqlByTab = useRef<Record<string, string>>({});
  const restored = useRef(false);
  useEffect(() => {
    if (secondary || restored.current || !schemas.length) return;
    restored.current = true;
    const saved = restoresSession() ? loadTabs(conn.id) : null;
    if (!saved?.tabs.length) return;
    const sch = schemas.includes(saved.schema) ? saved.schema : schema;
    if (sch !== schema) setSchema(sch);
    const back: Tab[] = saved.tabs.flatMap((t): Tab[] => {
      if (t.type === "table") return [{ id: `t-${t.schema}.${t.name}`, ...t }];
      if (t.type === "ddl") return [{ id: `d-${t.schema}.${t.name}`, ...t }];
      if (t.type === "query") {
        const id = `q-${crypto.randomUUID()}`;
        sqlByTab.current[id] = t.sql;
        return [{ id, type: "query", title: t.title, sql: t.sql }];
      }
      if (t.type === "search") return [{ id: `search-${t.schema}`, ...t }];
      if (t.type === "queues") return [{ id: `queues-${t.schema}`, ...t }];
      if (t.type === "migrations") return [{ id: `migrations-${t.schema}`, ...t }];
      // Host / File were tabs of the database before 2.0: now they belong to the server.
      if (t.type === "users" || t.type === "processes" || t.type === "replica") return [{ id: t.type, type: t.type }];
      return [];
    });
    queryCounter.current = Math.max(queryCounter.current, back.filter((t) => t.type === "query").length);
    setTabs((cur) => [...back, ...cur.filter((c) => !back.some((b) => b.id === c.id))]);
    setActiveTab((cur) => cur ?? back[Math.min(saved.active, back.length - 1)]?.id ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [schemas, secondary]);
  const persistRef = useRef<() => void>(() => {});
  persistRef.current = () => {
    if (secondary || !restored.current) return;
    const keep = tabs.flatMap((t): SavedTab[] => {
      switch (t.type) {
        case "table":
          return [{ type: "table", schema: t.schema, name: t.name, kind: t.kind }];
        case "ddl":
          return [{ type: "ddl", schema: t.schema, name: t.name, kind: t.kind }];
        case "query":
          return [{ type: "query", title: t.title, sql: sqlByTab.current[t.id] ?? t.sql ?? "" }];
        case "search":
        case "queues":
        case "migrations":
          return [{ type: t.type, schema: t.schema }];
        case "users":
        case "processes":
        case "replica":
          return [{ type: t.type }];
        default:
          return [];
      }
    });
    const kept = tabs.filter((t) => t.type !== "datadiff");
    saveTabs(conn.id, { schema, tabs: keep, active: Math.max(0, kept.findIndex((t) => t.id === activeTab)) });
  };
  // Debounced, without re-rendering the workspace (query text changes at every key).
  const saveTimer = useRef<number | undefined>(undefined);
  const scheduleSave = useCallback(() => {
    window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => persistRef.current(), 600);
  }, []);
  useEffect(scheduleSave, [tabs, activeTab, schema, scheduleSave]);

  // Back / forward between the tabs visited (trackpad swipe, ⌘[ ⌘], mouse side buttons).
  const rootRef = useRef<HTMLDivElement>(null);
  const hist = useRef<{ back: string[]; fwd: string[]; nav: boolean }>({ back: [], fwd: [], nav: false });
  const prevActive = useRef<string | null>(null);
  const activeRef = useRef(activeTab);
  activeRef.current = activeTab;
  useEffect(() => {
    const prev = prevActive.current;
    prevActive.current = activeTab;
    if (!prev || prev === activeTab) return;
    const h = hist.current;
    if (h.nav) {
      h.nav = false;
      return;
    }
    h.back = [...h.back, prev].slice(-50);
    h.fwd = [];
  }, [activeTab]);
  const step = useCallback((from: "back" | "fwd") => {
    const h = hist.current;
    const to = from === "back" ? "fwd" : "back";
    const ids = new Set(tabsRef.current.map((t) => t.id));
    while (h[from].length) {
      const id = h[from].pop()!;
      if (!ids.has(id) || id === activeRef.current) continue;
      if (activeRef.current) h[to].push(activeRef.current);
      h.nav = true;
      setActiveTab(id);
      return;
    }
  }, []);
  const goBack = useCallback(() => step("back"), [step]);
  const goForward = useCallback(() => step("fwd"), [step]);
  useSwipeNav(rootRef, goBack, goForward);
  const shown = useActive();
  const activeSide = useActiveSide();
  useEffect(() => {
    if (!shown) return;
    const onKey = (e: KeyboardEvent) => {
      // The SQL editor uses ⌘[ / ⌘] to indent (it prevents the default).
      if (e.defaultPrevented || !(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey || (e.key !== "[" && e.key !== "]")) return;
      // Focus here, or nothing focused and this is the active side (two SQL side by side: one only).
      if (!ownsKeys(rootRef.current, activeSide)) return;
      e.preventDefault();
      if (e.key === "[") goBack();
      else goForward();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [shown, activeSide, goBack, goForward]);

  // Close editor sessions when leaving the workspace.
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  useEffect(
    () => () => {
      for (const t of tabsRef.current) if (t.type === "query") sqlApi.closeSession(conn.id, t.id);
    },
    [conn.id],
  );

  const onOpenObject = (o: DbObject) => {
    if (o.kind === "table" || o.kind === "view") {
      openTab({ id: `t-${schema}.${o.name}`, type: "table", schema, name: o.name, kind: o.kind });
      touchRecent({ connId: conn.id, schema, table: o.name, kind: o.kind });
    } else openTab({ id: `d-${schema}.${o.name}`, type: "ddl", schema, name: o.name, kind: o.kind });
  };

  // Tables known to the command palette.
  useEffect(() => {
    if (objects && !secondary) publishTables(conn.id, schema, objects.flatMap((o) => (o.kind === "table" || o.kind === "view" ? [{ name: o.name, kind: o.kind }] : [])));
  }, [conn.id, schema, objects, secondary]);
  useEffect(() => () => void (!secondary && forgetTables(conn.id)), [conn.id, secondary]);

  // Requests from the command palette (also those made before this workspace existed).
  const navRef = useRef<(r: NavRequest) => void>(() => {});
  navRef.current = (r) => {
    if (r.type === "query") return newQuery(r.sql);
    if (r.type === "sqlTab") {
      const sc = r.schema ?? conn.database ?? schema;
      if (sc && sc !== schema && schemas.includes(sc)) setSchema(sc);
      if (sc) openTab({ id: `${r.tab}-${sc}`, type: r.tab, schema: sc });
      return;
    }
    // File / Terminale are tools of the server (the shell routes those requests there).
    if (r.type !== "table") return;
    if (r.schema !== schema && schemas.includes(r.schema)) setSchema(r.schema);
    const kind = r.kind ?? "table";
    openTab({ id: `t-${r.schema}.${r.table}`, type: "table", schema: r.schema, name: r.table, kind });
    touchRecent({ connId: conn.id, schema: r.schema, table: r.table, kind });
  };
  useEffect(() => {
    if (secondary) return;
    const take = () => {
      const r = takeNav(conn.id);
      if (r) navRef.current(r);
    };
    // Wait for the schema list, so a request for another schema can switch to it.
    if (schemas.length) take();
    const on = (e: Event) => (e as CustomEvent<NavRequest>).detail.connId === conn.id && schemas.length && take();
    window.addEventListener(NAV_EVENT, on);
    return () => window.removeEventListener(NAV_EVENT, on);
  }, [conn.id, schemas, secondary]);

  // «In corso» (Home, ⌘K): the tabs, with the queries in progress.
  const [runningTabs, setRunningTabs] = useState<Record<string, true>>({});
  const setRunningTab = useCallback((id: string, on: boolean) => setRunningTabs(({ [id]: _, ...rest }) => (on ? { ...rest, [id]: true } : rest)), []);
  usePublishOpen(
    conn.id,
    tabs.map((t) => ({
      tab: t.id,
      icon: `sql:${t.type}`,
      title: tabLabel(t),
      detail: "schema" in t && t.schema !== schema ? t.schema : undefined,
      status: runningTabs[t.id] ? ("running" as const) : undefined,
      statusText: runningTabs[t.id] ? "Query in corso" : undefined,
      focus: () => setActiveTab(t.id),
    })),
    activeTab,
  );

  // Tools on the top bar, like the Redis workspace: each opens (or focuses) its tab.
  const server = conn.kind !== "sqlite";
  const tools: { id: string; label: string; icon: typeof Table2; run: () => void; show: boolean }[] = [
    { id: `search-${schema}`, label: "Cerca", icon: Search, run: () => openTab({ id: `search-${schema}`, type: "search", schema }), show: true },
    {
      id: `queues-${schema}`,
      label: "Code e job falliti",
      icon: ListChecks,
      run: () => openTab({ id: `queues-${schema}`, type: "queues", schema }),
      show: supports(conn.kind, "queues") && !!objects?.some((o) => o.name === "failed_jobs" || o.name === "jobs"),
    },
    {
      id: `migrations-${schema}`,
      label: "Migrazioni",
      icon: ListOrdered,
      run: () => openTab({ id: `migrations-${schema}`, type: "migrations", schema }),
      show: isSql(conn.kind) && !!objects?.some((o) => o.name === "migrations" && o.kind === "table"),
    },
    { id: "users", label: "Utenti", icon: Users, run: () => openTab({ id: "users", type: "users" }), show: server && supports(conn.kind, "users") },
    { id: "processes", label: "Processi", icon: Activity, run: () => openTab({ id: "processes", type: "processes" }), show: server },
    { id: "replica", label: "Replica", icon: Repeat, run: () => openTab({ id: "replica", type: "replica" }), show: conn.kind === "mysql" },
  ];

  return (
    <div
      ref={rootRef}
      className="flex h-full min-h-0 flex-col"
      onMouseUp={(e) => {
        // Mouse side buttons: 3 = back, 4 = forward.
        if (e.button === 3) goBack();
        else if (e.button === 4) goForward();
      }}
    >
      <div className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-zinc-200 bg-zinc-100/60 px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900/60">
        {conn.kind === "postgres" && dbs.length > 0 && (
          <label
            className="mr-1 flex shrink-0 items-center gap-1.5 rounded-md border border-zinc-300 bg-white py-0.5 pr-1 pl-2 font-medium dark:border-zinc-700 dark:bg-zinc-800"
            title="Database del server: cambiandolo la risorsa si ricollega (fino alla chiusura di Skipper)"
          >
            <Database className="size-3.5 text-sky-600" />
            DB
            <select className="max-w-56 bg-white py-0.5 font-mono outline-none dark:bg-zinc-800" value={db} onChange={(e) => void switchDb(e.target.value)}>
              {dbs.map((d) => (
                <option key={d}>{d}</option>
              ))}
            </select>
          </label>
        )}
        <label
          className="mr-2 flex shrink-0 items-center gap-1.5 rounded-md border border-zinc-300 bg-white py-0.5 pr-1 pl-2 font-medium dark:border-zinc-700 dark:bg-zinc-800"
          title={conn.kind === "mysql" ? "Database" : "Schema"}
        >
          <Database className="size-3.5 text-sky-600" />
          {conn.kind === "mysql" ? "DB" : "Schema"}
          <select className="max-w-56 bg-white py-0.5 font-mono outline-none dark:bg-zinc-800" value={schema} onChange={(e) => setSchema(e.target.value)}>
            {schemas.map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
        </label>
        {tools
          .filter((t) => t.show)
          .map((t) => (
            <button
              key={t.id}
              className={`flex shrink-0 items-center gap-1.5 rounded-md px-2.5 py-1 ${t.id === activeTab ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
              onClick={t.run}
            >
              <t.icon className="size-3.5" /> {t.label}
            </button>
          ))}
        <div className="flex-1" />
        {supports(conn.kind, "dump") && (
          <button className="flex shrink-0 items-center gap-1.5 rounded-md px-2.5 py-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setDialog("dump")}>
            <Download className="size-3.5" /> {server ? "Dump" : "Salva copia"}
          </button>
        )}
        {server && supports(conn.kind, "restore") && (
          <button className="flex shrink-0 items-center gap-1.5 rounded-md px-2.5 py-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setDialog("restore")}>
            <Upload className="size-3.5" /> Ripristina
          </button>
        )}
        <HelpButton className="ml-1" topic={helpTopic(tabs.find((t) => t.id === activeTab)?.type)} />
      </div>
      <div className="flex min-h-0 flex-1">
      <SchemaTree
        connId={conn.id}
        schema={schema}
        production={conn.production}
        objects={objects}
        loading={loading}
        onRefresh={loadObjects}
        onOpen={onOpenObject}
        onDdl={(o) => openTab({ id: `d-${schema}.${o.name}`, type: "ddl", schema, name: o.name, kind: o.kind })}
        onExport={setExportTable}
        onDataDiff={(table, b) => openTab({ id: `dd-${schema}.${table}`, type: "datadiff", schema, table, b, nonce: Date.now() }, true)}
        copy={supports(conn.kind, "copy")}
      />
      {exportTable && (
        <ExportDialog
          conn={conn}
          schema={schema}
          sql={`SELECT * FROM ${conn.kind === "sqlite" ? quoteIdent("sqlite", exportTable) : `${quoteIdent(conn.kind as Dialect, schema)}.${quoteIdent(conn.kind as Dialect, exportTable)}`}`}
          name={exportTable}
          tableName={exportTable}
          onClose={() => setExportTable(null)}
        />
      )}
      {dialog === "dump" && (
        <DumpDialog
          conn={conn}
          schema={schema}
          tables={(objects ?? []).filter((o) => o.kind === "table").map((o) => o.name)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === "restore" && <RestoreDialog conn={conn} schema={schema} schemas={schemas} onClose={() => setDialog(null)} />}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex shrink-0 items-end gap-0.5 overflow-x-auto border-b border-zinc-200 bg-zinc-100/60 px-1 pt-1 dark:border-zinc-800 dark:bg-zinc-900/60">
          {tabs.map((t) => (
            <div
              key={t.id}
              className={`group flex max-w-52 cursor-default items-center gap-1.5 rounded-t-md border border-b-0 px-2.5 py-1 ${
                t.id === activeTab ? "border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-950" : "border-transparent text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"
              }`}
              onClick={() => setActiveTab(t.id)}
              onAuxClick={(e) => e.button === 1 && closeTab(t.id)}
            >
              <TabIcon t={t} />
              <span className="truncate">{tabLabel(t)}</span>
              <button className="rounded p-0.5 opacity-40 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700" onClick={(e) => (e.stopPropagation(), closeTab(t.id))}>
                <X className="size-3" />
              </button>
            </div>
          ))}
          <button className="mb-0.5 ml-1 flex items-center gap-1 rounded px-2 py-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => newQuery()} title="Nuova query">
            <Plus className="size-3.5" /> Query
          </button>
        </div>
        {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
        <div className="relative min-h-0 flex-1">
          {tabs.length === 0 && (
            <div className="flex h-full flex-col items-center justify-center gap-3 text-zinc-500">
              <p>Apri una tabella dall'elenco a sinistra, oppure</p>
              <button className="btn" onClick={() => newQuery()}>
                <FileCode className="size-4" /> Nuova query SQL
              </button>
            </div>
          )}
          {/* Tabs stay mounted (hidden) so editors keep their state. */}
          {tabs.map((t) => (
            <div key={t.id} className={`absolute inset-0 ${t.id === activeTab ? "" : "hidden"}`}>
              {t.type === "table" && (
                <TableView
                  key={t.nonce ?? 0}
                  conn={conn}
                  schema={t.schema}
                  table={t.name}
                  kind={t.kind}
                  initialFilter={t.filter}
                  onOpenQuery={newQuery}
                  {...(() => {
                    const o = t.schema === schema ? objects?.find((x) => x.name === t.name) : undefined;
                    return { sizeBytes: o?.sizeBytes, rowEstimate: o?.rowEstimate };
                  })()}
                />
              )}
              {t.type === "search" && (
                <SearchView
                  conn={conn}
                  schema={t.schema}
                  onOpen={(name, filter) =>
                    openTab({ id: `t-${t.schema}.${name}`, type: "table", schema: t.schema, name, kind: "table", filter, nonce: Date.now() }, true)
                  }
                  onOpenObject={(name, kind) =>
                    kind === "table" || kind === "view"
                      ? openTab({ id: `t-${t.schema}.${name}`, type: "table", schema: t.schema, name, kind })
                      : openTab({ id: `d-${t.schema}.${name}`, type: "ddl", schema: t.schema, name, kind })
                  }
                />
              )}
              {t.type === "query" && (
                <QueryEditor
                  conn={conn}
                  sessionId={t.id}
                  schemas={schemas}
                  initialSchema={schema}
                  completion={completion}
                  initialSql={t.sql}
                  onSqlChange={(v) => {
                    sqlByTab.current[t.id] = v;
                    scheduleSave();
                  }}
                  onPendingChange={(p) => setPending(t.id, p)}
                  onRunningChange={(on) => setRunningTab(t.id, on)}
                />
              )}
              {t.type === "ddl" && <DdlView conn={conn} schema={t.schema} name={t.name} kind={t.kind} />}
              {t.type === "users" && <UsersView conn={conn} />}
              {t.type === "queues" && <QueuesView conn={conn} schema={t.schema} />}
              {t.type === "migrations" && <MigrationsView conn={conn} schema={t.schema} />}
              {t.type === "replica" && <ReplicaView conn={conn} />}
              {t.type === "datadiff" && (
                <DataDiffView key={t.nonce} connections={sqlConns} initial={{ a: conn.id, aSchema: t.schema, table: t.table, b: t.b }} />
              )}
              {t.type === "processes" && <InfoView load={() => sqlApi.listProcesses(conn.id)} title="Processi attivi sul server" />}
            </div>
          ))}
        </div>
      </div>
      </div>
    </div>
  );
}

function DdlView({ conn, schema, name, kind }: { conn: ConnectionConfig; schema: string; name: string; kind: string }) {
  const [ddl, setDdl] = useState<string | null>(null);
  useEffect(() => {
    sqlApi.objectDdl(conn.id, schema, name, kind).then(setDdl, (e) => setDdl(`-- ${errMsg(e)}`));
  }, [conn.id, schema, name, kind]);
  return <pre className="h-full overflow-auto p-4 font-mono text-xs whitespace-pre-wrap select-text">{ddl ?? "Caricamento…"}</pre>;
}

function InfoView({ load, title }: { load: () => Promise<ResultSet>; title: string }) {
  const [rs, setRs] = useState<ResultSet | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = useCallback(() => {
    load().then(
      (r) => {
        setRs(r);
        setError(null);
      },
      (e) => setError(errMsg(e)),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(refresh, [refresh]);
  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">{title}</span>
        <button className="btn px-2 py-1" onClick={refresh}>
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {rs && (
        <div className="min-h-0 flex-1">
          <ResultGrid result={rs} toolbar />
        </div>
      )}
    </div>
  );
}

