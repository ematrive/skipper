/**
 * The grid of boxes shared by the dashboard of a server in «Servizi MCP» (McpView) and the
 * personal dashboards (BoardView): boxes that call a tool directly (CallBox, server pages only) or
 * run a recipe built by the chat (RecipeBox: MCP tools of any server, Skipper's worklog, GETs of
 * the personal API collection), shown as a table, a list, a chart…; reordered by dragging,
 * resized, refreshed by hand or every few minutes. Where each call goes and whether a box runs on
 * its own: src/lib/recipeRun.ts.
 */
import { Bell, BellOff, GripVertical, Loader2, MoreHorizontal, Play, RefreshCw, Sparkles } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { boardsApi, mcpPerm, mcpServersApi, toAppError, type BoxAlertState, type McpSavedCall, type McpServer, type McpTool } from "../../lib/api";
import { boardsChanged, boardsNow, setAlerts, useBoardAlerts } from "../../lib/boards";
import { MCP_DASHBOARD_EVENT } from "../mcp/pageChat";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { buildArgs, fieldsOf, fillValues, placeholders, tableOf } from "../../lib/mcpForm";
import { notify } from "../../lib/notify";
import { actionUrl, actionValues, callValue, resolveDates, resolveVars, shape, transform, usesVars, type Recipe, type RowAction, type Shaped } from "../../lib/recipe";
import { actionServer, autoOk, describeCalls, sourceOf, toolsReady } from "../../lib/recipeRun";
import { McpResult, type Result, type ResultMode } from "../mcp/McpResult";
import type { TableOpts } from "../mcp/DataTable";
import { RecipeView } from "../mcp/RecipeView";

/** Where the boxes run: the MCP servers switched on, their tools once loaded, the page's server (Servizi MCP). */
export interface BoxCtx {
  servers: McpServer[];
  tools: Record<string, McpTool[] | undefined>;
  page?: McpServer;
  /** The values chosen for the dashboard's variables (personal dashboards). */
  vars?: Record<string, string>;
  /** ⌥ click on a cell: sets the variable named as the column, when the value is one of its options. */
  pickVar?: (col: string, value: string) => boolean;
}

export const toolTitle = (t: McpTool) => t.title || t.annotations?.title || t.name;
export const readOnly = (t?: McpTool) => !!t?.annotations?.readOnlyHint;
const SPAN: Record<number, string> = { 1: "col-span-6 md:col-span-2", 2: "col-span-6 md:col-span-3", 3: "col-span-6" };
/** Rows of the grid (52 px + 12 px gap) a box spans: low, medium, tall. Small equal rows and
 *  dense placement leave no holes under a shorter box next to a taller one. */
const ROWS: Record<number, number> = { 1: 3, 2: 5, 3: 8 };
/** A dragged size: 1-6 columns, 2-14 rows. */
const GW = [1, 6] as const;
const GH = [2, 14] as const;
const clampTo = (v: number, [lo, hi]: readonly [number, number]) => Math.max(lo, Math.min(hi, v));

/**
 * Dragging the corner of a box: columns and rows of its grid under the pointer, kept on release.
 * The size dragged stays shown until the box comes back saved with it (`saved` changes): cleared
 * on release, the old size would show again for the moment the save takes.
 */
function useBoxResize(onResize: ((gw?: number, gh?: number) => void) | undefined, saved: string) {
  const [preview, setPreview] = useState<{ gw: number; gh: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  useEffect(() => setPreview(null), [saved]);
  // A save that failed (or changed nothing): back to the box's own size after a while.
  useEffect(() => {
    if (!preview || dragging) return;
    const t = window.setTimeout(() => setPreview(null), 3000);
    return () => window.clearTimeout(t);
  }, [preview, dragging]);
  const start = (e: React.PointerEvent<HTMLElement>) => {
    const section = e.currentTarget.closest("section");
    const grid = section?.parentElement;
    if (!section || !grid || !onResize) return;
    e.preventDefault();
    e.stopPropagation();
    const cs = getComputedStyle(grid);
    const colGap = parseFloat(cs.columnGap) || 0;
    const rowGap = parseFloat(cs.rowGap) || 0;
    const colW = (grid.clientWidth - 5 * colGap) / 6;
    const rowH = parseFloat(cs.gridAutoRows) || 52;
    const r0 = section.getBoundingClientRect();
    const x0 = e.clientX;
    const y0 = e.clientY;
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    setDragging(true);
    let last: { gw: number; gh: number } | null = null;
    const move = (ev: PointerEvent) => {
      last = { gw: clampTo(Math.round((r0.width + ev.clientX - x0 + colGap) / (colW + colGap)), GW), gh: clampTo(Math.round((r0.height + ev.clientY - y0 + rowGap) / (rowH + rowGap)), GH) };
      setPreview(last);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      setDragging(false);
      if (last) onResize(last.gw, last.gh);
      else setPreview(null);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  return { preview, dragging, start };
}
const VIEWS: [ResultMode, string][] = [
  ["auto", "Automatica"],
  ["table", "Tabella"],
  ["list", "Elenco"],
  ["text", "Testo"],
];

/** Asks to go ahead with a tool set to «chiedi», showing its arguments. */
export const confirmCall = (server: string, tool: string, args: Record<string, unknown>) =>
  confirmDialog({
    title: `Usare «${tool}»?`,
    body: `Su «${server}», con:\n\n${Object.entries(args).map(([k, v]) => `• ${k}: ${typeof v === "string" ? v : JSON.stringify(v)}`).join("\n") || "(nessun parametro)"}\n\nLo strumento è impostato su «chiedi» (Servizi MCP → Strumenti → permessi).`,
    confirmLabel: "Esegui",
  });

/** Calls a tool with form values (`{{nome}}` asked first, unless `quiet`: then it does not run). */
export async function callTool(server: McpServer, tool: McpTool, vals: Record<string, string>, quiet = false, origin = "strumenti"): Promise<Result | null> {
  const perm = mcpPerm(server, tool.name);
  if (perm === "deny") return { error: `Lo strumento ${tool.name} è vietato: si cambia in Strumenti, accanto al suo nome.`, at: Date.now() };
  let v = vals;
  const names = placeholders(v);
  if (names.length) {
    if (quiet) return null;
    const a = await formDialog({ title: toolTitle(tool), fields: names.map((n) => ({ name: n, label: n })), confirmLabel: "Esegui" });
    if (!a) return null;
    v = fillValues(v, a);
  }
  const { args, error } = buildArgs(fieldsOf(tool.inputSchema), v);
  if (error) return { error, at: Date.now() };
  if (perm === "ask" && (quiet || !(await confirmCall(server.name, tool.name, args)))) return null;
  try {
    return { out: await mcpServersApi.call(server.id, tool.name, args, origin), at: Date.now() };
  } catch (e) {
    return { error: toAppError(e).message, at: Date.now() };
  }
}

/** The box runs on its own (also with «Aggiorna»): only reads, nothing to ask. */
export function selfRunning(b: McpSavedCall, ctx: BoxCtx): boolean {
  if (b.recipe) return autoOk(b.recipe.calls, ctx);
  const page = ctx.page;
  if (!page) return false;
  const tool = ctx.tools[page.id]?.find((x) => x.name === b.tool);
  return readOnly(tool) && mcpPerm(page, b.tool) === "allow" && !placeholders(b.values).length;
}

/** The frame of a box: grip, title, time of the last run, ▶/↻, menu (also on right click). */
function BoxShell(p: {
  box: McpSavedCall;
  title?: string;
  at?: number;
  running?: boolean;
  canRun: boolean;
  auto: boolean;
  onRun: () => void;
  items: MenuItem[];
  onGrab: (e: React.PointerEvent) => void;
  dragging: boolean;
  /** The box's alert and its state (personal dashboards). */
  alert?: BoxAlertState;
  /** Just added or changed by the chat: shown with a ring for a moment. */
  fresh?: boolean;
  /** The corner dragged: the size in grid columns and rows (none: back to the menu's sizes). */
  onResize?: (gw?: number, gh?: number) => void;
  children: React.ReactNode;
}) {
  const { box } = p;
  const resize = useBoxResize(p.onResize, `${box.gw}x${box.gh}`);
  const gw = resize.preview?.gw ?? box.gw;
  const rows = resize.preview?.gh ?? box.gh ?? ROWS[box.h] ?? ROWS[2];
  const al = box.alert;
  const on = !!al?.enabled && !!p.alert?.active;
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  // Data older than twice the box's refresh interval (a failed or skipped update): the time turns amber.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const iv = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(iv);
  }, []);
  const ageMin = p.at ? Math.floor((now - p.at) / 60_000) : 0;
  const stale = !!p.at && box.refreshMin > 0 && ageMin >= 2 * box.refreshMin;
  const openMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY });
  };
  return (
    <section
      data-box={box.id}
      className={`${gw ? "col-span-6 md:[grid-column:span_var(--gw)/span_var(--gw)]" : (SPAN[box.w] ?? SPAN[2])} relative flex min-h-0 min-w-0 flex-col rounded-lg border bg-white dark:bg-zinc-900 ${on ? "border-red-500 ring-1 ring-red-500/40" : "border-zinc-200 dark:border-zinc-800"} ${p.fresh ? "ring-2 ring-violet-500" : ""} ${resize.dragging ? "ring-2 ring-sky-500" : ""} transition-shadow duration-700 ${p.dragging ? "opacity-50" : ""}`}
      style={{ gridRowEnd: `span ${rows}`, ...(gw ? ({ "--gw": gw } as React.CSSProperties) : {}) }}
    >
      <header className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800" onContextMenu={openMenu}>
        <button className="cursor-grab rounded p-0.5 text-zinc-400 hover:text-zinc-600 active:cursor-grabbing" title="Trascina per spostarlo" onPointerDown={p.onGrab}>
          <GripVertical className="size-3.5" />
        </button>
        {box.recipe && <Sparkles className="size-3 shrink-0 text-violet-500" aria-label="creato dalla chat" />}
        <span className="min-w-0 flex-1 truncate text-xs font-semibold" title={p.title}>
          {box.title}
        </span>
        {al && (
          <span className={`relative shrink-0 ${on ? "text-red-600" : al.enabled ? "text-zinc-500" : "text-zinc-300 dark:text-zinc-600"}`} aria-label={on ? "Avviso acceso" : "Avviso"} title={alertTitle(al, p.alert)}>
            {al.enabled ? <Bell className="size-3.5" /> : <BellOff className="size-3.5" />}
            {(on || (al.enabled && p.alert?.lastError)) && <span className={`absolute -top-0.5 -right-0.5 size-1.5 rounded-full ${on ? "bg-red-600" : "bg-amber-500"}`} />}
          </span>
        )}
        {p.at && (
          <span className={`shrink-0 text-[10px] ${stale ? "font-medium text-amber-600 dark:text-amber-400" : "text-zinc-400"}`} title={stale ? `Dati di ${ageAgo(ageMin)}: l'aggiornamento ogni ${box.refreshMin} min non è arrivato` : "Ultimo aggiornamento"} data-stale={stale || undefined}>
            {new Date(p.at).toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" })}
          </span>
        )}
        <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={p.auto ? "Aggiorna" : "Esegui"} disabled={!p.canRun || p.running} onClick={p.onRun}>
          {p.running ? <Loader2 className="size-3.5 animate-spin" /> : p.auto ? <RefreshCw className="size-3.5" /> : <Play className="size-3.5" />}
        </button>
        <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Opzioni del box" onClick={openMenu}>
          <MoreHorizontal className="size-3.5" />
        </button>
      </header>
      {on && (
        <p className="border-b border-red-200 bg-red-50 px-2 py-1 text-xs font-medium text-red-700 dark:border-red-900 dark:bg-red-950/50 dark:text-red-300" role="alert">
          {p.alert!.message || al!.text}
        </p>
      )}
      <div className="min-h-0 flex-1">{p.children}</div>
      {p.onResize && (
        <div
          className="absolute right-0 bottom-0 z-10 hidden size-3.5 cursor-nwse-resize rounded-br-lg text-zinc-400 hover:text-sky-500 md:block"
          title="Trascina per ridimensionare · doppio clic: torna alle misure del menu"
          onPointerDown={resize.start}
          onDoubleClick={() => p.onResize?.(undefined, undefined)}
          data-resize
        >
          <svg viewBox="0 0 14 14" className="size-full" aria-hidden>
            <path d="M12 6 6 12M12 10 10 12" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
          </svg>
        </div>
      )}
      {resize.dragging && resize.preview && <span className="pointer-events-none absolute right-4 bottom-1 z-10 rounded bg-sky-600 px-1 text-[10px] text-white tabular-nums">{`${resize.preview.gw} × ${resize.preview.gh}`}</span>}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={[{ header: box.title }, ...p.items]} onClose={() => setMenu(null)} />}
    </section>
  );
}

/** «40 minuti fa», «3 ore fa». */
const ageAgo = (min: number) => (min < 60 ? `${min} minuti fa` : min < 48 * 60 ? `${Math.round(min / 60)} ore fa` : `${Math.round(min / 1440)} giorni fa`);

const hm = (secs: number) => new Date(secs * 1000).toLocaleString("it-IT", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

/** The bell's tooltip: what it watches, how often, the last check. */
function alertTitle(al: NonNullable<McpSavedCall["alert"]>, st?: BoxAlertState): string {
  const lines = [al.text, al.enabled ? `Controllato ogni ${al.everyMin} min, anche a dashboard chiusa (con Skipper aperto o nella barra dei menu)` : "Avviso sospeso"];
  if (st?.lastRun) lines.push(`Ultimo controllo: ${hm(st.lastRun)}`);
  if (st?.active) lines.push(`Acceso dalle ${hm(st.since)}: ${st.message || al.text}`);
  if (st?.lastError) lines.push(`Errore: ${st.lastError}`);
  return lines.join("\n");
}

/** Menu items of a box's alert: check now, suspend or resume, remove. */
function alertItems(box: McpSavedCall, onChange: (b: McpSavedCall) => void): MenuItem[] {
  const al = box.alert;
  if (!al) return [];
  return [
    "sep",
    { header: "Avviso" },
    {
      label: "Controlla ora",
      hint: al.text,
      onClick: () =>
        void boardsApi.alertCheck(box.id).then(
          (st) => {
            void boardsApi.alerts().then(setAlerts, () => {});
            notify(st.lastError ? `Avviso: ${st.lastError}` : st.active ? `Avviso acceso: ${st.message || al.text}` : "Tutto a posto: la condizione dell'avviso è falsa", st.lastError ? "err" : "info");
          },
          (e) => notify(toAppError(e).message, "err"),
        ),
    },
    al.enabled ? { label: "Sospendi l'avviso", onClick: () => onChange({ ...box, alert: { ...al, enabled: false } }) } : { label: "Riattiva l'avviso", onClick: () => onChange({ ...box, alert: { ...al, enabled: true } }) },
    {
      label: "Togli l'avviso…",
      onClick: () => void confirmDialog({ title: "Togliere l'avviso?", body: `«${al.text}»: il box resta, ma non verrà più controllato in background.`, confirmLabel: "Togli", danger: true }).then((ok) => ok && onChange({ ...box, alert: undefined })),
    },
  ];
}

/** «23 nov, 20:10». */
const when = (ms: number) => new Date(ms).toLocaleString("it-IT", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

/** A box changed in the backend (a version put back): its dashboard or server page reads its boxes again. */
function boxesChanged(box: McpSavedCall) {
  if (box.board) boardsChanged(box.board);
  else window.dispatchEvent(new CustomEvent(MCP_DASHBOARD_EVENT, { detail: box.serverId }));
}

/** Puts back an earlier version of a box. */
function restoreVersion(box: McpSavedCall, at: number) {
  void boardsApi.restore(box.id, at).then(
    () => (boxesChanged(box), notify("Versione ripristinata: quella di prima resta tra le versioni")),
    (e) => notify(toAppError(e).message, "err"),
  );
}

/** Menu items of the earlier versions of a box: undo the chat's last change, choose a version. */
function versionItems(box: McpSavedCall): MenuItem[] {
  if (!box.recipe) return [];
  return [
    {
      label: "Annulla l'ultima modifica della chat",
      onClick: () =>
        void boardsApi.versions(box.id).then((v) => {
          const last = v[0];
          if (!last || last.by !== "chat") return notify(last ? "L'ultima modifica non è della chat: scegli tra le versioni precedenti" : "La chat non ha ancora cambiato questo box", "info");
          restoreVersion(box, last.at);
        }),
    },
    {
      label: "Versioni precedenti…",
      onClick: () =>
        void boardsApi.versions(box.id).then(async (v) => {
          if (!v.length) return notify("Nessuna versione precedente di questo box", "info");
          const a = await formDialog({
            title: `Versioni di «${box.title}»`,
            body: "La versione scelta prende il posto di quella attuale, che resta tra le versioni (così si può tornare indietro).",
            fields: [{ name: "at", label: "Versione", value: String(v[0].at), options: v.map((x) => ({ value: String(x.at), label: `${when(x.at)} · prima di una modifica ${x.by === "chat" ? "della chat" : "tua"}${x.note ? ` (${x.note})` : ""} · «${x.call.title}»` })) }],
            confirmLabel: "Ripristina",
          });
          if (a?.at) restoreVersion(box, Number(a.at));
        }),
    },
  ];
}

/** «Box tolti di recente…» of a dashboard: one put back at the end. */
export function restoreRemoved(board: string) {
  void boardsApi.removed(board).then(async (v) => {
    if (!v.length) return notify("Nessun box tolto di recente da questa dashboard", "info");
    const a = await formDialog({
      title: "Box tolti di recente",
      body: "Il box torna in fondo alla dashboard, com'era quando è stato tolto.",
      fields: [{ name: "id", label: "Box", value: v[0].call.id, options: v.map((x) => ({ value: x.call.id, label: `«${x.call.title}» · tolto ${x.by === "chat" ? "dalla chat" : "da te"} il ${when(x.at)}` })) }],
      confirmLabel: "Ripristina",
    });
    if (!a?.id) return;
    void boardsApi.restoreRemoved(a.id).then(
      () => (boardsChanged(board), notify("Box ripristinato")),
      (e) => notify(toAppError(e).message, "err"),
    );
  });
}

/** «Duplica»: a copy right after the box (its alert suspended); «Sposta nella dashboard»: to another one. */
function copyItems(box: McpSavedCall): MenuItem[] {
  const fail = (e: unknown) => notify(toAppError(e).message, "err");
  const duplicate = async () => {
    try {
      const alert = box.alert ? { ...box.alert, enabled: false } : undefined;
      const all = await mcpServersApi.savedSave({ ...box, id: "", title: `${box.title} (copia)`, alert });
      const copy = all[all.length - 1];
      const ids = all.filter((c) => c.id !== copy.id).map((c) => c.id);
      ids.splice(ids.indexOf(box.id) + 1, 0, copy.id);
      await mcpServersApi.savedReorder(ids);
      boxesChanged(box);
      notify(box.alert ? "Box duplicato: l'avviso della copia è sospeso" : "Box duplicato");
    } catch (e) {
      fail(e);
    }
  };
  const others = box.board ? boardsNow().filter((b) => b.id !== box.board) : [];
  return [
    { label: "Duplica", onClick: () => void duplicate() },
    ...(others.length
      ? [
          {
            label: "Sposta nella dashboard",
            children: others.map((b) => ({
              label: b.name,
              onClick: () =>
                void mcpServersApi.savedSave({ ...box, board: b.id }).then(
                  () => (boardsChanged(box.board), boardsChanged(b.id), notify(`«${box.title}» spostato in «${b.name}»`)),
                  fail,
                ),
            })),
          },
        ]
      : []),
  ];
}

/** Menu items every box has: name, size, how often, remove. */
function commonItems(box: McpSavedCall, auto: boolean, onChange: (b: McpSavedCall) => void, onRemove: () => void, extra: MenuItem[]): MenuItem[] {
  // A size from the menu takes the place of a dragged one.
  const size = (k: "w" | "h", v: number) => onChange({ ...box, [k]: v, [k === "w" ? "gw" : "gh"]: undefined });
  return [
    {
      label: "Rinomina…",
      onClick: () => void formDialog({ title: "Rinomina il box", fields: [{ name: "t", label: "Nome", value: box.title }], confirmLabel: "Rinomina" }).then((v) => v?.t.trim() && onChange({ ...box, title: v.t.trim() })),
    },
    ...copyItems(box),
    ...extra,
    "sep",
    ...([1, 2, 3] as const).map((n) => ({ label: `${box.w === n && !box.gw ? "✓ " : ""}Larghezza: ${["piccola", "media", "grande"][n - 1]}`, onClick: () => size("w", n) })),
    ...([1, 2, 3] as const).map((n) => ({ label: `${box.h === n && !box.gh ? "✓ " : ""}Altezza: ${["bassa", "media", "alta"][n - 1]}`, onClick: () => size("h", n) })),
    "sep",
    ...(auto ? [0, 5, 15, 60].map((m) => ({ label: `${box.refreshMin === m ? "✓ " : ""}${m ? `Aggiorna ogni ${m} min` : "Aggiorna solo a mano"}`, onClick: () => onChange({ ...box, refreshMin: m }) })) : []),
    ...(auto ? ["sep" as const] : []),
    ...(box.actions?.length
      ? [
          {
            label: `Azioni (${box.actions.length})…`,
            onClick: () =>
              void confirmDialog({
                title: `Azioni di «${box.title}»`,
                body: `${box.actions!.map((a) => `• ${a.label}: ${a.tool} ${JSON.stringify(a.args ?? {})}`).join("\n")}\n\nSi aggiungono e si cambiano dalla chat. Toglierle tutte?`,
                confirmLabel: "Togli le azioni",
                danger: true,
              }).then((ok) => ok && onChange({ ...box, actions: [] })),
          },
          "sep" as const,
        ]
      : []),
    { label: "Togli dalla dashboard…", onClick: onRemove },
  ];
}

/** Runs a row action of a box: link, permission, confirmation, call; `done` when it changed something. */
function useRowAction(ctx: BoxCtx, done: () => void) {
  return async (a: RowAction, row: Record<string, string>) => {
    const url = actionUrl(a, row);
    if (url) return void openUrl(url);
    const server = actionServer(a, ctx) as McpServer | undefined;
    if (!server) return notify(`${a.label}: server MCP non trovato`, "err");
    const tool = ctx.tools[server.id]?.find((x) => x.name === a.tool);
    if (!tool) return notify(`Lo strumento ${a.tool} non c'è su «${server.name}»`, "err");
    const perm = mcpPerm(server, a.tool);
    if (perm === "deny") return notify(`${a.tool} è vietato (Servizi MCP → Strumenti → permessi)`, "err");
    const { args, error } = buildArgs(fieldsOf(tool.inputSchema), actionValues(a, row));
    if (error) return notify(`${a.label}: ${error}`, "err");
    if ((perm === "ask" || (a.confirm !== false && !readOnly(tool))) && !(await confirmCall(server.name, `${a.label}» (${a.tool}`, args))) return;
    try {
      const out = await mcpServersApi.call(server.id, a.tool, args, "azione");
      if (out.isError) return notify(`${a.label}: ${out.text.slice(0, 200) || "errore dello strumento"}`, "err");
      notify(`${a.label}: fatto`);
      done();
    } catch (e) {
      notify(`${a.label}: ${toAppError(e).message}`, "err");
    }
  };
}

/** Menu items of the filters of a table, a list or a status grid: on/off, which columns have chips, remove them. */
function filterItems(box: McpSavedCall, columns: string[], onChange: (b: McpSavedCall) => void): MenuItem[] {
  const t = box.table ?? {};
  const set = (patch: Partial<TableOpts>) => onChange({ ...box, table: { ...t, ...patch } });
  const active = Object.values(t.filters ?? {}).some((v) => v.length);
  return [
    "sep",
    { label: `${t.noFilters ? "" : "✓ "}Filtri`, hint: active ? "attivi" : undefined, onClick: () => set({ noFilters: !t.noFilters }) },
    ...(!t.noFilters && columns.length
      ? [
          {
            label: "Colonne dei filtri…",
            onClick: () =>
              void formDialog({
                title: `Filtri di «${box.title}»`,
                body: "Le colonne spuntate hanno i loro valori come pulsanti sopra le righe. Nessuna spuntata: le sceglie Skipper.",
                fields: columns.map((c, i) => ({ name: `c${i}`, label: c, checkbox: true, value: t.filterCols?.includes(c) ? "1" : "" })),
                confirmLabel: "Applica",
              }).then((v) => {
                if (!v) return;
                const cols = columns.filter((_, i) => v[`c${i}`] === "1");
                set({ filterCols: cols.length ? cols : undefined });
              }),
          },
        ]
      : []),
    ...(active ? [{ label: "Togli i filtri", onClick: () => set({ filters: undefined }) }] : []),
  ];
}

/** Menu items of a box whose result is a table: zebra, density, visible columns, sort, widths. */
function tableItems(box: McpSavedCall, columns: string[] | null, onChange: (b: McpSavedCall) => void): MenuItem[] {
  if (!columns) return [];
  const t = box.table ?? {};
  const set = (patch: Partial<TableOpts>) => onChange({ ...box, table: { ...t, ...patch } });
  return [
    ...filterItems(box, columns, onChange),
    "sep",
    { label: `${(t.zebra ?? true) ? "✓ " : ""}Righe a zebra`, onClick: () => set({ zebra: !(t.zebra ?? true) }) },
    { label: `${(t.dense ?? true) ? "✓ " : ""}Righe compatte`, onClick: () => set({ dense: !(t.dense ?? true) }) },
    {
      label: "Colonne…",
      hint: t.hidden?.length ? `${t.hidden.length} nascoste` : undefined,
      onClick: () =>
        void formDialog({
          title: `Colonne di «${box.title}»`,
          body: "Quelle spuntate si vedono nella tabella; il dettaglio della riga le mostra tutte.",
          fields: columns.map((c, i) => ({ name: `c${i}`, label: c, checkbox: true, value: t.hidden?.includes(c) ? "" : "1" })),
          confirmLabel: "Applica",
        }).then((v) => {
          if (!v) return;
          const hidden = columns.filter((_, i) => v[`c${i}`] !== "1");
          if (hidden.length === columns.length) return notify("Lascia almeno una colonna", "err");
          set({ hidden });
        }),
    },
    ...(t.sort ? [{ label: "Togli l'ordinamento", onClick: () => set({ sort: null }) }] : []),
    { label: "Larghezze automatiche", onClick: () => set({ widthsGen: (t.widthsGen ?? 0) + 1 }) },
  ];
}

/** Runs `run` on its own when `auto` (and every `refreshMin` minutes), and whenever `kick` changes. */
function useAutoRun(run: (quiet: boolean) => Promise<void>, auto: boolean, refreshMin: number, kick: number, at?: number) {
  useEffect(() => {
    if (auto) void run(true);
  }, [auto, run]);
  // Back to the window (or the Mac awake again): data older than its refresh interval is read again.
  const last = useRef(at);
  last.current = at;
  useEffect(() => {
    if (!auto || !refreshMin) return;
    const back = () => {
      if (document.visibilityState === "visible" && Date.now() - (last.current ?? 0) > refreshMin * 60_000) void run(true);
    };
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    return () => (window.removeEventListener("focus", back), document.removeEventListener("visibilitychange", back));
  }, [auto, refreshMin, run]);
  useEffect(() => {
    if (kick) void run(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [kick]);
  useEffect(() => {
    if (!auto || !refreshMin) return;
    const iv = window.setInterval(() => void run(true), refreshMin * 60_000);
    return () => window.clearInterval(iv);
  }, [auto, refreshMin, run]);
}

interface BoxProps {
  box: McpSavedCall;
  ctx: BoxCtx;
  /** Changes when the box must run again (↻ all, ⌘K). */
  kick: number;
  onChange: (b: McpSavedCall) => void;
  onRemove: () => void;
  onEdit?: () => void;
  /** Asks the chat (recipe boxes). */
  onAsk: (text: string) => void;
  onGrab: (e: React.PointerEvent) => void;
  dragging: boolean;
  /** The name of a request of the personal API collection (by id), for «Mostra la ricetta». */
  requestName?: (id: string) => string;
  fresh?: boolean;
}

/** «Chiedi su questa riga»: what to ask, then the chat gets the question with the row. */
function askRow(box: McpSavedCall, onAsk: (text: string) => void) {
  return (row: Record<string, string>) =>
    void formDialog({
      title: "Chiedi alla chat",
      body: `Su questa riga di «${box.title}»: ${Object.values(row).filter(Boolean).slice(0, 3).join(" · ").slice(0, 120)}`,
      fields: [{ name: "q", label: "Cosa vuoi sapere?", placeholder: "per esempio: perché è sotto il 99%? cosa devo controllare?", multiline: true }],
      confirmLabel: "Chiedi",
    }).then((v) => v?.q.trim() && onAsk(`${box.board ? "Nella dashboard, n" : "N"}el box «${box.title}» (id ${box.id}), su questa riga ${JSON.stringify(row)}: ${v.q.trim()}`));
}

/** An hour as «20:10». */
const clock = (t?: number) => (t ? new Date(t).toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" }) : "—");

/** «Collegamento…» while the servers' tools load. */
const Connecting = () => (
  <p className="flex items-center gap-2 p-3 text-xs text-zinc-500">
    <Loader2 className="size-3.5 animate-spin" /> Collegamento…
  </p>
);

/** A box that calls one tool of the page's server with the form's values. */
function CallBox(p: BoxProps) {
  const { box } = p;
  const server = p.ctx.page!;
  const tools = p.ctx.tools[server.id];
  const tool = tools?.find((x) => x.name === box.tool);
  const [r, setR] = useState<Result | null>(null);
  // The values as text: a new list from the backend (another box saved) does not run it again.
  const valuesKey = JSON.stringify(box.values);
  const run = useCallback(
    async (quiet: boolean) => {
      if (!tool) return;
      setR((x) => ({ ...x, running: true }));
      const res = await callTool(server, tool, JSON.parse(valuesKey), quiet, "box");
      setR((x) => res ?? { ...x, running: false });
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [tool, server.id, valuesKey],
  );
  // On its own only when the tool just reads, is allowed freely and nothing must be asked.
  const auto = selfRunning(box, p.ctx);
  const onAction = useRowAction(p.ctx, () => void run(true));
  useAutoRun(run, auto, box.refreshMin, p.kick, r?.at);
  const table = r?.out && !r.out.isError && (box.view === "auto" || box.view === "table") ? tableOf(r.out) : null;
  const items = commonItems(box, auto, p.onChange, p.onRemove, [
    ...(p.onEdit ? [{ label: "Modifica i valori…", hint: "Negli Strumenti", onClick: p.onEdit }] : []),
    "sep",
    ...VIEWS.map(([m, l]) => ({ label: `${box.view === m ? "✓ " : ""}Vista: ${l}`, onClick: () => p.onChange({ ...box, view: m }) })),
    ...tableItems(box, table?.columns ?? null, p.onChange),
  ]);
  return (
    <BoxShell box={box} title={`${box.tool}${tool?.description ? ` · ${tool.description}` : ""}`} at={r?.at} running={r?.running} canRun={!!tool} auto={auto} onRun={() => void run(false)} items={items} onGrab={p.onGrab} dragging={p.dragging} fresh={p.fresh} onResize={(gw, gh) => p.onChange({ ...box, gw, gh })}>
      {!tool ? (
        tools ? <p className="p-3 text-xs text-zinc-500">Lo strumento {box.tool} non c'è più su questo server.</p> : <Connecting />
      ) : r ? (
        <McpResult r={r} mode={box.view} compact table={box.table ?? {}} onTable={(t) => p.onChange({ ...box, table: t })} widthKey={`mcp:box:${box.id}`} actions={box.actions} onAction={onAction} onAskRow={askRow(box, p.onAsk)} />
      ) : (
        <p className="p-3 text-xs text-zinc-500">{placeholders(box.values).length ? "Chiede dei valori: premi ▶." : "Lo strumento può modificare dati: premi ▶ per eseguirlo."}</p>
      )}
    </BoxShell>
  );
}

/** A box built by a chat: its recipe run by Skipper (src/lib/recipe.ts, src/lib/recipeRun.ts). */
function RecipeBox(p: BoxProps) {
  const { box, ctx } = p;
  const recipe = box.recipe!;
  /** The last good data (`shaped`, `at`) stays when an update fails (`error`, `errorAt`). */
  const [r, setR] = useState<{ shaped?: Shaped; error?: string; errorAt?: number; running?: boolean; at?: number } | null>(null);
  const recipeKey = JSON.stringify(recipe);
  const ready = toolsReady(recipe.calls, ctx);
  // Only the boxes that use the variables run again when one changes.
  const varsKey = usesVars(recipe) ? JSON.stringify(ctx.vars ?? {}) : "";
  const run = useCallback(
    async (quiet: boolean) => {
      if (!ready) return;
      const rec: Recipe = JSON.parse(recipeKey);
      const vars: Record<string, string> = varsKey ? JSON.parse(varsKey) : {};
      setR((x) => ({ ...x, running: true }));
      try {
        const results: unknown[] = [];
        for (const [i, c] of rec.calls.entries()) {
          const src = sourceOf(c, ctx);
          if (src.kind === "api") {
            results.push(await boardsApi.apiCall(box.id, i, vars));
            continue;
          }
          const args = resolveVars(resolveDates(c.args ?? {}), vars);
          if (src.kind === "skipper") results.push(JSON.parse(await mcpServersApi.skipperCall(c.tool ?? "", args)));
          else if (src.kind === "missing") throw new Error(`server MCP non trovato o spento${src.server ? ` (${src.server})` : ""}: riaccendilo in Impostazioni → Assistente → Server MCP`);
          else {
            const server = src.server as McpServer;
            const tool = c.tool ?? "";
            if (server.kind !== "http") throw new Error(`«${server.name}» non si chiama dai box (solo server http)`);
            const perm = mcpPerm(server, tool);
            if (perm === "deny") throw new Error(`lo strumento ${tool} di «${server.name}» è vietato (Servizi MCP → Strumenti → permessi)`);
            if (perm === "ask" && (quiet || !(await confirmCall(server.name, tool, args)))) return setR((x) => ({ ...x, running: false }));
            const out = await mcpServersApi.call(server.id, tool, args, "box");
            if (out.isError) throw new Error(`${tool}: ${out.text.slice(0, 300) || "errore dello strumento"}`);
            results.push(callValue(out));
          }
        }
        setR({ shaped: shape(rec.render, await transform(rec.transform, results, vars)), at: Date.now() });
      } catch (e) {
        const error = e instanceof Error ? e.message : toAppError(e).message;
        setR((x) => (x?.shaped ? { shaped: x.shaped, at: x.at, error, errorAt: Date.now() } : { error, at: Date.now() }));
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [recipeKey, varsKey, box.id, ready, ctx.page, ctx.servers],
  );
  // On its own only when every call just reads and is allowed freely.
  const auto = autoOk(recipe.calls, ctx);
  const onAction = useRowAction(ctx, () => void run(true));
  useAutoRun(run, auto, box.refreshMin, p.kick, r?.at);
  const where = box.board ? "Nella dashboard, " : "";
  const items = commonItems(box, auto, p.onChange, p.onRemove, [
    {
      label: "Chiedi una modifica alla chat…",
      onClick: () =>
        void formDialog({ title: `Modifica «${box.title}»`, fields: [{ name: "t", label: "Cosa cambiare", placeholder: "per esempio: aggiungi la colonna scadenza, ordina per priorità", multiline: true }], confirmLabel: "Chiedi" }).then(
          (v) => v?.t.trim() && p.onAsk(`${where}nel box «${box.title}» (id ${box.id}): ${v.t.trim()}`),
        ),
    },
    ...versionItems(box),
    {
      label: "Mostra la ricetta…",
      onClick: () => void confirmDialog({ title: `Ricetta di «${box.title}»`, body: `Chiamate:\n${describeCalls(recipe.calls, ctx, p.requestName).join("\n")}${usesVars(recipe) ? "\n\nUsa le variabili della dashboard ({{var.…}} o vars)" : ""}\n\nVista: ${recipe.render}\n\nTrasformazione:\n${recipe.transform || "(nessuna: il primo risultato)"}`, confirmLabel: "OK" }),
    },
    ...tableItems(box, r?.shaped?.render === "table" ? r.shaped.columns : null, p.onChange),
    ...(r?.shaped?.render === "list" ? filterItems(box, ["group", "badge"], p.onChange) : r?.shaped?.render === "status" ? filterItems(box, [], p.onChange) : []),
    ...alertItems(box, p.onChange),
  ]);
  const alerts = useBoardAlerts();
  return (
    <BoxShell box={box} title={`Creato dalla chat: ${recipe.calls.map((c) => (c.api ? `API ${p.requestName?.(c.api.request) ?? ""}`.trim() : c.tool)).join(", ")}`} at={r?.at} running={r?.running} canRun={ready} auto={auto} onRun={() => void run(false)} items={items} onGrab={p.onGrab} dragging={p.dragging} alert={alerts[box.id]} fresh={p.fresh} onResize={(gw, gh) => p.onChange({ ...box, gw, gh })}>
      {r?.error && r.shaped ? (
        <div className="flex h-full min-h-0 flex-col">
          <div className="flex shrink-0 items-center gap-1.5 border-b border-amber-200 bg-amber-50 px-2 py-1 text-[11px] text-amber-800 dark:border-amber-900 dark:bg-amber-950/50 dark:text-amber-200" role="status" data-update-failed>
            <span className="min-w-0 flex-1 truncate" title={r.error}>
              Aggiornamento non riuscito alle {clock(r.errorAt)}: {r.error} · dati delle {clock(r.at)}
            </span>
            <button className="shrink-0 rounded px-1 hover:bg-amber-100 dark:hover:bg-amber-900" disabled={r.running} onClick={() => void run(false)}>
              Riprova
            </button>
            <button className="flex shrink-0 items-center gap-0.5 rounded px-1 hover:bg-amber-100 dark:hover:bg-amber-900" onClick={() => p.onAsk(`${box.board ? "Nella dashboard, i" : "I"}l box «${box.title}» (id ${box.id}) non funziona: ${r.error}. Sistemalo.`)}>
              <Sparkles className="size-3" /> Sistemalo
            </button>
          </div>
          <div className="min-h-0 flex-1">
            <RecipeView s={r.shaped} table={box.table ?? {}} onTable={(t) => p.onChange({ ...box, table: t })} widthKey={`mcp:box:${box.id}`} actions={box.actions} onAction={onAction} onAskRow={askRow(box, p.onAsk)} onPick={ctx.pickVar} />
          </div>
        </div>
      ) : r?.error ? (
        <div className="space-y-2 p-3 text-xs">
          <p className="whitespace-pre-wrap text-red-600">{r.error}</p>
          <button className="btn px-2 py-0.5 text-xs" onClick={() => p.onAsk(`${box.board ? "Nella dashboard, i" : "I"}l box «${box.title}» (id ${box.id}) non funziona: ${r.error}. Sistemalo.`)}>
            <Sparkles className="size-3.5" /> Sistemalo
          </button>
        </div>
      ) : r?.shaped ? (
        <RecipeView s={r.shaped} table={box.table ?? {}} onTable={(t) => p.onChange({ ...box, table: t })} widthKey={`mcp:box:${box.id}`} actions={box.actions} onAction={onAction} onAskRow={askRow(box, p.onAsk)} onPick={ctx.pickVar} />
      ) : r?.running ? (
        <p className="flex items-center gap-2 p-3 text-xs text-zinc-500">
          <Loader2 className="size-3.5 animate-spin" /> In corso…
        </p>
      ) : ready ? (
        <p className="p-3 text-xs text-zinc-500">Usa strumenti che possono modificare dati: premi ▶ per eseguirlo.</p>
      ) : (
        <Connecting />
      )}
    </BoxShell>
  );
}

const Box = (p: BoxProps) => (p.box.recipe ? <RecipeBox {...p} /> : <CallBox {...p} />);

/** The grid: a box dragged by its grip and dropped on another takes its place (`onReorder`, the ids in the new order). */
export function BoxGrid(p: {
  boxes: McpSavedCall[];
  ctx: BoxCtx;
  kicks: Record<string, number>;
  onSave: (b: McpSavedCall) => void;
  onRemove: (b: McpSavedCall) => void;
  onReorder: (ids: string[]) => void;
  onAsk: (text: string) => void;
  onEdit?: (b: McpSavedCall) => void;
  requestName?: (id: string) => string;
  /** Boxes just added or changed by the chat. */
  fresh?: Set<string>;
}) {
  const [drag, setDrag] = useState<string | null>(null);
  const { boxes } = p;
  const grab = (id: string) => (e: React.PointerEvent) => {
    e.preventDefault();
    setDrag(id);
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointerup", up);
      setDrag(null);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-box]")?.dataset.box;
      if (!over || over === id) return;
      const ids = boxes.map((b) => b.id).filter((x) => x !== id);
      ids.splice(ids.indexOf(over) + (boxes.findIndex((b) => b.id === id) < boxes.findIndex((b) => b.id === over) ? 1 : 0), 0, id);
      p.onReorder(ids);
    };
    window.addEventListener("pointerup", up);
  };
  return (
    <div className="grid grid-flow-row-dense auto-rows-[52px] grid-cols-6 gap-3">
      {boxes.map((b) => (
        <Box
          key={b.id}
          box={b}
          ctx={p.ctx}
          onAsk={p.onAsk}
          kick={p.kicks[b.id] ?? 0}
          dragging={drag === b.id}
          onGrab={grab(b.id)}
          onChange={p.onSave}
          onRemove={() => p.onRemove(b)}
          onEdit={p.onEdit ? () => p.onEdit!(b) : undefined}
          requestName={p.requestName}
          fresh={p.fresh?.has(b.id)}
        />
      ))}
    </div>
  );
}
