/**
 * «Dashboard»: «Monitoraggio» (the servers' health, DashboardView) and the personal dashboards,
 * one pill each. A personal dashboard (BoardView) is a grid of boxes built by the Assistente's
 * chat from the user's MCP servers, Skipper's hours and the personal API collection: the chat
 * makes and changes them (src-tauri/src/mcp/dashboard.rs), here they are shown, run, moved,
 * resized, renamed and removed. BoardView is also the pane `board:<id>` of the side-by-side view.
 */
import { Activity, Columns2, LayoutDashboard, Loader2, Maximize2, MessageSquare, PanelRightClose, PanelRightOpen, Plus, RefreshCw, X } from "lucide-react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { boardsApi, mcpServersApi, toAppError, type BoardVar, type ConnectionConfig, type McpSavedCall, type McpServer, type McpTool } from "../../lib/api";
import { alertBoards, BOARDS_EVENT, boardPane, presentBoard, reloadAlerts, useBoardAlerts, boardsChanged, openBoardSide, reloadBoards, setBoards, setCurrentBoard, useBoards, useCurrentBoard } from "../../lib/boards";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { MCP_SERVERS_EVENT } from "../../lib/mcpSaved";
import { notify } from "../../lib/notify";
import { serversOf } from "../../lib/recipeRun";
import { API_CHANGED, apiApi } from "../api/apiClient";
import { PageChat } from "../mcp/McpChat";
import { newPage, sendPage, usePageChat } from "../mcp/pageChat";
import { DashboardView } from "../sinlog/DashboardView";
import { BoxGrid, restoreRemoved, selfRunning, type BoxCtx } from "./BoxGrid";

/** What to ask the Assistente, as examples in an empty dashboard. */
const EXAMPLES = ["i miei task aperti, per priorità, in una tabella", "le ore di questa settimana per progetto, come grafico a barre", "gli ordini di oggi dall'API del portale, con il totale in un KPI"];
/** The dashboard's width kept beside the chat; below it the chat takes the whole width. */
const DASH_MIN = 320;
const FILE_FILTER = [{ name: "Dashboard di Skipper", extensions: ["json"] }];

/** «Esporta…»: the dashboard as a file to keep or pass on. */
async function exportBoard(id: string, name: string) {
  const path = await saveDialog({ title: `Esporta «${name}»`, defaultPath: `${name.replace(/[/:\\]/g, "-")}.skipper-dashboard.json`, filters: FILE_FILTER });
  if (!path) return;
  try {
    await boardsApi.exportTo(id, path);
    notify(`Esportata in ${path}`);
  } catch (e) {
    notify(toAppError(e).message, "err");
  }
}

/** «Importa da file…»: a new dashboard, with what was left out and why. */
async function importBoard() {
  const path = await openDialog({ title: "Importa una dashboard", multiple: false, filters: FILE_FILTER });
  if (!path || Array.isArray(path)) return;
  try {
    const r = await boardsApi.importFrom(path);
    await reloadBoards();
    setCurrentBoard(r.board.id);
    const lines = [`${r.imported} box importati in «${r.board.name}».`];
    if (r.alerts) lines.push(`${r.alerts} con un avviso, importato sospeso: riattivalo dal menu del box.`);
    if (r.skipped.length) lines.push("", "Non importati (su questo Mac manca la fonte):", ...r.skipped.map((s) => `• ${s.title}: ${s.why}`));
    await confirmDialog({ title: "Dashboard importata", body: lines.join("\n"), confirmLabel: "OK" });
  } catch (e) {
    notify(toAppError(e).message, "err");
  }
}
/** Whether the chat beside a dashboard is open (per dashboard, on this Mac). */
const chatKey = (id: string) => `board-chat:${id}`;
function chatShown(id: string): boolean | null {
  try {
    const v = localStorage.getItem(chatKey(id));
    return v === null ? null : v === "1";
  } catch {
    return null;
  }
}

export function BoardsView({ connections, onOpen }: { connections: ConnectionConfig[]; onOpen: (id: string) => void }) {
  const boards = useBoards();
  const current = useCurrentBoard();
  const board = boards?.find((b) => b.id === current);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const alerting = alertBoards(useBoardAlerts());
  // A dashboard not in the list: just created (the list is read again) or removed: back to Monitoraggio.
  useEffect(() => {
    if (boards && current && !board) void reloadBoards().then((list) => !list.some((b) => b.id === current) && setCurrentBoard(""));
  }, [boards, current, board]);

  const create = async () => {
    const v = await formDialog({ title: "Nuova dashboard", body: "Vuota: poi chiedi nella sua chat cosa metterci («aggiungi i miei task aperti, in una tabella»).", fields: [{ name: "n", label: "Nome", placeholder: "per esempio: Vendite" }], confirmLabel: "Crea" });
    if (!v?.n.trim()) return;
    try {
      const b = await boardsApi.create(v.n);
      await reloadBoards();
      setCurrentBoard(b.id);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const pillMenu = (e: React.MouseEvent, id: string) => {
    e.preventDefault();
    const list = boards ?? [];
    const b = list.find((x) => x.id === id);
    if (!b) return;
    const i = list.indexOf(b);
    const move = (by: number) => {
      const ids = list.map((x) => x.id);
      ids.splice(i, 1);
      ids.splice(i + by, 0, id);
      void boardsApi.reorder(ids).then(setBoards, (err) => notify(toAppError(err).message, "err"));
    };
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: b.name },
        {
          label: "Rinomina…",
          onClick: () =>
            void formDialog({ title: "Rinomina la dashboard", fields: [{ name: "n", label: "Nome", value: b.name }], confirmLabel: "Rinomina" }).then((v) => {
              if (v?.n.trim()) void boardsApi.rename(id, v.n).then(setBoards, (err) => notify(toAppError(err).message, "err"));
            }),
        },
        { label: "Apri a lato", hint: "Nella vista affiancata", onClick: () => openBoardSide(id) },
        { label: "Box tolti di recente…", onClick: () => restoreRemoved(id) },
        { label: "Esporta…", hint: "File da tenere o passare a un collega", onClick: () => void exportBoard(id, b.name) },
        { label: "Importa da file…", onClick: () => void importBoard() },
        {
          label: "Duplica",
          hint: "Avvisi della copia sospesi",
          onClick: () =>
            void boardsApi.duplicate(id).then(
              (c) => void reloadBoards().then(() => (setCurrentBoard(c.id), notify(`Creata «${c.name}»`))),
              (err) => notify(toAppError(err).message, "err"),
            ),
        },
        ...(i > 0 ? [{ label: "Sposta a sinistra", onClick: () => move(-1) }] : []),
        ...(i < list.length - 1 ? [{ label: "Sposta a destra", onClick: () => move(1) }] : []),
        "sep",
        {
          label: "Elimina…",
          onClick: () =>
            void confirmDialog({ title: `Eliminare «${b.name}»?`, body: "La dashboard e i suoi box. Le richieste API e i servizi MCP che usa restano.", confirmLabel: "Elimina", danger: true }).then((ok) => {
              if (ok)
                void boardsApi.remove(id).then(
                  (v) => (setBoards(v), boardsChanged(id), void newPage(boardPane(id))),
                  (err) => notify(toAppError(err).message, "err"),
                );
            }),
        },
      ],
    });
  };
  const pill = (active: boolean) => `flex shrink-0 items-center gap-1.5 rounded-full px-3 py-0.5 text-xs font-medium ${active ? "bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"}`;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <nav className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800" aria-label="Dashboard">
        <button className={pill(!board)} onClick={() => setCurrentBoard("")} title="Lo stato dei server e delle risorse monitorate">
          <Activity className="size-3.5" /> Monitoraggio
        </button>
        {(boards ?? []).map((b) => (
          <button key={b.id} className={pill(board?.id === b.id)} onClick={() => setCurrentBoard(b.id)} onContextMenu={(e) => pillMenu(e, b.id)} title="Tasto destro: rinomina, apri a lato, sposta, elimina">
            <LayoutDashboard className="size-3.5" /> {b.name}
            {alerting.has(b.id) && <span className="size-1.5 rounded-full bg-red-600" data-alert-dot aria-hidden title="Un avviso di questa dashboard è acceso" />}
          </button>
        ))}
        <button className="flex shrink-0 items-center rounded-full p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => void create()}
          onContextMenu={(e) => {
            e.preventDefault();
            setMenu({ x: e.clientX, y: e.clientY, items: [{ label: "Nuova dashboard…", onClick: () => void create() }, { label: "Importa da file…", onClick: () => void importBoard() }] });
          }}
          title="Nuova dashboard (o chiedila all'Assistente) · tasto destro: importa da file"
          aria-label="Nuova dashboard"
        >
          <Plus className="size-3.5" />
        </button>
      </nav>
      <div className="min-h-0 flex-1">{board ? <BoardView key={board.id} id={board.id} /> : <DashboardView connections={connections} onOpen={onOpen} />}</div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** The values chosen for a dashboard's variables, on this Mac. */
const varsKey = (id: string) => `board-vars:${id}`;
function readVars(id: string): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(varsKey(id)) ?? "{}");
  } catch {
    return {};
  }
}

/** The variables at the top of a dashboard: a segmented control (up to 5 options) or a list. */
function VarsBar({ defs, values, onChange }: { defs: BoardVar[]; values: Record<string, string>; onChange: (name: string, value: string) => void }) {
  const changed = defs.some((v) => values[v.name] !== v.default);
  return (
    <div className="flex shrink-0 items-center gap-3 overflow-x-auto border-b border-zinc-200 px-3 py-1 text-xs whitespace-nowrap dark:border-zinc-800" data-vars>
      {defs.map((v) => (
        <span key={v.name} className="flex shrink-0 items-center gap-1.5">
          <span className="text-zinc-500">{v.label}</span>
          {v.options.length <= 5 ? (
            <span className="inline-flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700" role="radiogroup" aria-label={v.label}>
              {v.options.map((o) => {
                const on = values[v.name] === o.value;
                return (
                  <button key={o.value} role="radio" aria-checked={on} className={`border-l border-zinc-300 px-2 py-0.5 first:border-l-0 dark:border-zinc-700 ${on ? "bg-violet-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => onChange(v.name, o.value)}>
                    {o.label ?? o.value}
                  </button>
                );
              })}
            </span>
          ) : (
            <select className="rounded border border-zinc-300 bg-white px-1 py-0.5 dark:border-zinc-700 dark:bg-zinc-800" aria-label={v.label} value={values[v.name]} onChange={(e) => onChange(v.name, e.target.value)}>
              {v.options.map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label ?? o.value}
                </option>
              ))}
            </select>
          )}
        </span>
      ))}
      {changed && (
        <button className="shrink-0 text-zinc-500 hover:underline" title="Torna ai valori predefiniti (quelli che usano gli avvisi)" onClick={() => defs.forEach((v) => onChange(v.name, v.default))}>
          Predefiniti
        </button>
      )}
    </div>
  );
}

/** A personal dashboard: its boxes, run here without Claude; changes are asked to the Assistente. */
export function BoardView({ id, side, present }: { id: string; side?: boolean; /** Full screen (BoardPresent): no header nor chat; the boxes that run on their own refreshed every `present.refreshMin` minutes. */ present?: { refreshMin: number } }) {
  const boards = useBoards();
  const board = boards?.find((b) => b.id === id);
  const [servers, setServers] = useState<McpServer[]>([]);
  const [saved, setSaved] = useState<McpSavedCall[] | null>(null);
  const [tools, setTools] = useState<Record<string, McpTool[] | undefined>>({});
  const [requests, setRequests] = useState<Record<string, string>>({});
  const [kicks, setKicks] = useState<Record<string, number>>({});
  const ctxRef = useRef<BoxCtx>({ servers: [], tools: {} });
  const working = usePageChat(boardPane(id)).busy;
  const refreshAll = useCallback(() => setKicks((k) => ({ ...k, ...Object.fromEntries((saved ?? []).filter((b) => selfRunning(b, ctxRef.current)).map((b) => [b.id, (k[b.id] ?? 0) + 1])) })), [saved]);
  const presentEvery = present?.refreshMin ?? 0;
  useEffect(() => {
    if (!presentEvery) return;
    const iv = window.setInterval(refreshAll, presentEvery * 60_000);
    return () => window.clearInterval(iv);
  }, [presentEvery, refreshAll]);
  // Boxes added or changed since the last load (by the chat): scrolled to and ringed for a moment.
  const [fresh, setFresh] = useState<Set<string>>(new Set());
  const seen = useRef<Map<string, string> | null>(null);
  useEffect(() => {
    if (!saved) return;
    const now = new Map(saved.map((b) => [b.id, JSON.stringify(b.recipe ?? null)]));
    const before = seen.current;
    seen.current = now;
    if (!before) return;
    const changed = [...now].filter(([k, v]) => before.get(k) !== v).map(([k]) => k);
    if (!changed.length) return;
    setFresh(new Set(changed));
    const t0 = window.setTimeout(() => document.querySelector(`[data-box="${CSS.escape(changed[0])}"]`)?.scrollIntoView({ block: "nearest", behavior: "smooth" }), 50);
    const t1 = window.setTimeout(() => setFresh(new Set()), 2500);
    return () => (window.clearTimeout(t0), window.clearTimeout(t1));
  }, [saved]);
  useEffect(() => {
    seen.current = null;
  }, [id]);
  // The chat beside it: as left last time; open on an empty dashboard the first time.
  const [chat, showChat] = useState<boolean | null>(() => chatShown(id));
  const setChat = (v: boolean) => {
    showChat(v);
    try {
      localStorage.setItem(chatKey(id), v ? "1" : "0");
    } catch {
      /* not kept */
    }
  };
  const { size: chatW, handle: chatHandle } = usePaneSize("board:chat", { axis: "x", edge: "start", def: 380, min: 280, max: 800 });
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    if (!root) return;
    setWidth(root.clientWidth);
    const ro = new ResizeObserver(([e]) => setWidth(Math.round(e.contentRect.width)));
    ro.observe(root);
    return () => ro.disconnect();
  }, [root]);

  useEffect(() => {
    const loadServers = () => (void mcpServersApi.list().then(setServers, () => setServers([])), setTools({}));
    const loadBoxes = (e?: Event) => {
      const d = (e as CustomEvent<string | null> | undefined)?.detail;
      if (!d || d === id) void mcpServersApi.savedList().then((v) => setSaved(v.filter((c) => c.board === id)), () => setSaved([]));
    };
    const loadRequests = () =>
      void apiApi.items("local").then(
        (items) => setRequests(Object.fromEntries(items.filter((i) => i.kind === "request").map((i) => [i.id, i.data.name]))),
        () => {},
      );
    loadServers();
    loadBoxes();
    loadRequests();
    window.addEventListener(MCP_SERVERS_EVENT, loadServers);
    window.addEventListener(BOARDS_EVENT, loadBoxes);
    window.addEventListener(API_CHANGED, loadRequests);
    return () => {
      window.removeEventListener(MCP_SERVERS_EVENT, loadServers);
      window.removeEventListener(BOARDS_EVENT, loadBoxes);
      window.removeEventListener(API_CHANGED, loadRequests);
    };
  }, [id]);

  const enabled = useMemo(() => servers.filter((s) => s.enabled), [servers]);
  // The dashboard's variables: the values chosen here (this Mac), else the defaults.
  const [chosen, setChosen] = useState<Record<string, string>>(() => readVars(id));
  useEffect(() => setChosen(readVars(id)), [id]);
  const defs = board?.vars;
  const vars = useMemo(() => Object.fromEntries((defs ?? []).map((v) => [v.name, v.options.some((o) => o.value === chosen[v.name]) ? chosen[v.name] : v.default])), [defs, chosen]);
  const setVar = useCallback(
    (name: string, value: string) =>
      setChosen((c) => {
        const next = { ...c, [name]: value };
        try {
          localStorage.setItem(varsKey(id), JSON.stringify(next));
        } catch {
          /* not kept */
        }
        return next;
      }),
    [id],
  );
  /** ⌥ click on a cell of a column named as a variable (name or label), with one of its values. */
  const pickVar = useCallback(
    (col: string, value: string) => {
      const v = defs?.find((x) => x.name.toLowerCase() === col.toLowerCase() || x.label.toLowerCase() === col.toLowerCase());
      const o = v?.options.find((x) => x.value === value || x.label === value);
      if (!v || !o) return false;
      setVar(v.name, o.value);
      notify(`${v.label}: ${o.label ?? o.value}`);
      return true;
    },
    [defs, setVar],
  );
  const ctx = useMemo<BoxCtx>(() => ({ servers: enabled, tools, vars, pickVar: defs?.length ? pickVar : undefined }), [enabled, tools, vars, pickVar, defs]);
  ctxRef.current = ctx;
  // The tools of the MCP servers the boxes call (loaded once; a failure leaves an empty list:
  // the call fails with its own error when the box runs).
  const needed = useMemo(() => {
    const ids = new Set<string>();
    for (const b of saved ?? []) for (const s of serversOf(b.recipe?.calls ?? [], ctx)) if (s.kind === "http") ids.add(s.id);
    for (const b of saved ?? []) for (const a of b.actions ?? []) if (a.server) ids.add(a.server);
    return [...ids].filter((x) => enabled.some((s) => s.id === x));
  }, [saved, ctx, enabled]);
  useEffect(() => {
    for (const sid of needed)
      if (!(sid in tools)) {
        setTools((t) => (sid in t ? t : { ...t, [sid]: undefined }));
        void mcpServersApi.tools(sid).then(
          (list) => setTools((t) => ({ ...t, [sid]: list })),
          () => setTools((t) => ({ ...t, [sid]: [] })),
        );
      }
  }, [needed, tools]);

  const reload = useCallback(() => void mcpServersApi.savedList().then((v) => setSaved(v.filter((c) => c.board === id)), () => {}), [id]);
  /** What Claude gets: the message with the dashboard it is about. */
  const wire = (text: string) => `Dashboard «${board?.name ?? ""}» (id ${id}): ${text}`;
  const ask = (text: string) => {
    setChat(true);
    void sendPage(boardPane(id), text, wire(text));
  };
  const saveBox = (b: McpSavedCall) =>
    void mcpServersApi.savedSave(b).then(
      (v) => (setSaved(v.filter((c) => c.board === id)), reloadAlerts()),
      (e) => notify(toAppError(e).message, "err"),
    );
  const removeBox = async (b: McpSavedCall) => {
    if (!(await confirmDialog({ title: `Togliere «${b.title}»?`, body: "Solo il box: i servizi e le API che legge non cambiano.", confirmLabel: "Togli", danger: true }))) return;
    void mcpServersApi.savedDelete(b.id).then((v) => (setSaved(v.filter((c) => c.board === id)), reloadAlerts()), (e) => notify(toAppError(e).message, "err"));
  };
  const requestName = useCallback((rid: string) => requests[rid] ?? "richiesta eliminata", [requests]);

  if (boards && !board) return <p className="p-6 text-center text-sm text-zinc-500">Questa dashboard non c'è più.</p>;
  const boxes = saved ?? [];
  const open = !present && (chat ?? (saved !== null && !boxes.length));
  /** Too narrow for the chat and a usable dashboard (a side tab, a small window): the chat takes the whole width. */
  const chatOnly = open && width > 0 && width < chatW + DASH_MIN;
  return (
    <div ref={setRoot} className="flex h-full min-h-0">
      <section className={`min-w-0 flex-1 flex-col ${chatOnly ? "hidden" : "flex"}`}>
        <header className={`flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800 ${present ? "hidden" : ""}`}>
          <LayoutDashboard className="size-4 shrink-0 text-violet-600" />
          <span className="min-w-0 truncate font-semibold">{board?.name}</span>
          {working && (
            <button className="flex min-w-0 items-center gap-1.5 rounded px-1.5 py-0.5 text-xs text-violet-600 hover:bg-zinc-200 dark:text-violet-400 dark:hover:bg-zinc-700" title="L'Assistente sta cambiando questa dashboard: i box compaiono appena li salva" onClick={() => setChat(true)} data-working>
              <Loader2 className="size-3.5 shrink-0 animate-spin" /> <span className="truncate">L'Assistente sta lavorando…</span>
            </button>
          )}
          <span className="flex-1" />
          <button className="btn px-2 py-0.5 text-xs" disabled={!boxes.length} title="Aggiorna i box che leggono soltanto" onClick={refreshAll}>
            <RefreshCw className="size-3.5" /> Aggiorna
          </button>
          <button className="btn px-2 py-0.5 text-xs" disabled={!boxes.length} title="Schermo intero: solo i box, con aggiornamento e rotazione tra le dashboard (Esc per uscire)" aria-label="Schermo intero" onClick={() => presentBoard(id)}>
            <Maximize2 className="size-3.5" />
          </button>
          {!side && (
            <button className="btn px-2 py-0.5 text-xs" title="Apri questa dashboard nella vista affiancata" onClick={() => openBoardSide(id)}>
              <Columns2 className="size-3.5" />
            </button>
          )}
          <button className={`btn px-2 py-0.5 text-xs ${open ? "btn-primary" : ""}`} aria-label="Chat" title={open ? "Chiudi la chat" : "Apri la chat: chiedi all'Assistente di aggiungere o cambiare un box"} onClick={() => setChat(!open)}>
            {open ? <PanelRightClose className="size-3.5" /> : <PanelRightOpen className="size-3.5" />} Chat
          </button>
        </header>
        {!!defs?.length && <VarsBar defs={defs} values={vars} onChange={setVar} />}
        <div className={`h-0.5 shrink-0 overflow-hidden ${working ? "bg-violet-500/20" : ""}`}>{working && <div className="board-working h-full w-1/3 bg-violet-500" />}</div>
        <div className="min-h-0 flex-1 overflow-auto bg-zinc-50 p-3 dark:bg-zinc-950">
          {saved && !boxes.length ? (
            <div className="mx-auto max-w-md p-6 text-center text-sm text-zinc-500">
              <p>
                La dashboard è vuota. Chiedi all'<b>Assistente</b> cosa metterci: prende i dati dai tuoi servizi MCP, dalle ore lavorate e dalle API dei portali che usi, e costruisce tabelle, elenchi, indicatori e grafici che poi si aggiornano da soli.
              </p>
              <div className="mt-3 flex flex-col items-center gap-1.5">
                {EXAMPLES.map((x) => (
                  <button key={x} className="text-xs text-sky-600 hover:underline" onClick={() => ask(`aggiungi ${x}`)}>
                    «{x}»
                  </button>
                ))}
              </div>
              {!open && (
                <button className="btn mt-4" onClick={() => setChat(true)}>
                  <MessageSquare className="size-3.5" /> Apri la chat
                </button>
              )}
            </div>
          ) : (
            <BoxGrid
              boxes={boxes}
              ctx={ctx}
              kicks={kicks}
              onAsk={ask}
              onSave={saveBox}
              onRemove={(b) => void removeBox(b)}
              onReorder={(ids) => void mcpServersApi.savedReorder(ids).then(() => reload(), (e) => notify(toAppError(e).message, "err"))}
              requestName={requestName}
              fresh={fresh}
            />
          )}
        </div>
      </section>
      {open && (
        <aside className={`relative flex min-w-0 flex-col border-zinc-200 dark:border-zinc-800 ${chatOnly ? "flex-1" : "shrink-0 border-l"}`} style={chatOnly ? undefined : { width: chatW }}>
          {!chatOnly && chatHandle}
          <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
            <span className="flex items-center gap-1 px-2 py-0.5 text-xs font-semibold">
              <MessageSquare className="size-3.5" /> Chat
            </span>
            <span className="flex-1" />
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi la chat" aria-label="Chiudi la chat" onClick={() => setChat(false)}>
              <X className="size-3.5" />
            </button>
          </div>
          <PageChat
            key={id}
            chat={boardPane(id)}
            ideas={EXAMPLES.map((x) => `Aggiungi ${x}`)}
            intro={<p>Chiedi all'Assistente cosa mettere in «{board?.name}» o cosa cambiare: prende i dati dai tuoi servizi MCP, dalle ore lavorate e dalle API dei portali che usi. I box poi si aggiornano da soli, senza Claude.</p>}
            outro={<p>Per le API dei portali ti chiede il token in una finestra a parte: non passa dalla chat.</p>}
            placeholder={`Cosa aggiungere o cambiare in ${board?.name ?? "questa dashboard"}… (↩ invia, ⇧↩ a capo)`}
            wire={wire}
          />
        </aside>
      )}
    </div>
  );
}
