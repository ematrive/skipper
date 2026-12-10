/**
 * «Servizi MCP»: the dashboard of one MCP server (chosen in the sidebar folder, see McpSection):
 * boxes that call a tool of the server directly, without Claude, and show the result as a table,
 * a list or text; reordered by dragging, resized, refreshed by hand or every few minutes. The
 * «Strumenti» panel explores the server's tools (form from `inputSchema`) and adds boxes. Boxes
 * are stored by the backend (`mcp_saved_*`) and also listed in ⌘K. Only http servers: sse and
 * stdio ones work in the Assistente's chat.
 */
import { BookmarkPlus, Loader2, MessageSquare, PanelRightClose, PanelRightOpen, Play, Plug, RefreshCw, ScrollText, Wrench, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { mcpPerm, mcpServersApi, toAppError, type McpPerm, type McpSavedCall, type McpServer, type McpTool } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { fieldsOf, type FieldSpec } from "../../lib/mcpForm";
import { MCP_RUN_EVENT, MCP_SERVERS_EVENT, setMcpCurrent, takeSavedCall, useMcpCurrent } from "../../lib/mcpSaved";
import { openTool } from "../../lib/nav";
import { notify } from "../../lib/notify";
import { gotoSettingsCat } from "../../lib/settingsNav";
import { BoxGrid, callTool, readOnly, selfRunning, toolTitle, type BoxCtx } from "../boards/BoxGrid";
import { McpLog } from "./McpLog";
import { McpChat } from "./McpChat";
import { McpResult, type Result } from "./McpResult";
import { MCP_DASHBOARD_EVENT, sendPage } from "./pageChat";

/** The least width of the dashboard beside the panel; narrower, the panel takes the whole page. */
const DASH_MIN = 320;


function Field({ f, value, onChange }: { f: FieldSpec; value: string; onChange: (v: string) => void }) {
  if (f.type === "boolean")
    return (
      <label className="flex items-center gap-2 text-xs">
        <input type="checkbox" checked={value === "1" || value === "true"} onChange={(e) => onChange(e.target.checked ? "1" : "0")} />
        <span className="font-medium">{f.label}</span>
        {f.description && <span className="min-w-0 truncate text-zinc-500">{f.description}</span>}
      </label>
    );
  return (
    <div>
      <div className="mb-0.5 flex items-baseline gap-1 text-xs">
        <span className="font-medium">{f.label}</span>
        {f.required && <span className="text-red-500">*</span>}
        {f.description && (
          <span className="min-w-0 truncate text-zinc-500" title={f.description}>
            {f.description}
          </span>
        )}
      </div>
      {f.type === "enum" ? (
        <select className="field w-full text-xs" value={value} onChange={(e) => onChange(e.target.value)}>
          <option value="">{f.required ? "Scegli…" : "—"}</option>
          {f.options!.map((o) => (
            <option key={o}>{o}</option>
          ))}
        </select>
      ) : f.type === "json" || f.long ? (
        <textarea className={`field h-16 w-full resize-y text-xs ${f.type === "json" ? "font-mono" : ""}`} value={value} placeholder={f.type === "json" ? "JSON" : ""} onChange={(e) => onChange(e.target.value)} />
      ) : (
        <input className="field w-full text-xs" value={value} placeholder={f.type === "list" ? "valori separati da virgola" : f.type === "string" ? "" : "numero"} onChange={(e) => onChange(e.target.value)} />
      )}
    </div>
  );
}

const PERM_LABEL: Record<McpPerm, string> = { allow: "Sempre", ask: "Chiedi", deny: "Mai" };
const PERM_CLASS: Record<McpPerm, string> = { allow: "text-emerald-700 dark:text-emerald-400", ask: "text-amber-700 dark:text-amber-400", deny: "text-red-700 dark:text-red-400" };

/** A tool's permission: «Sempre» (chat, boxes, actions use it freely), «Chiedi» (a confirmation first), «Mai». */
function PermSelect({ value, onChange }: { value: McpPerm; onChange: (v: McpPerm) => void }) {
  return (
    <select
      className={`shrink-0 rounded border border-zinc-300 bg-transparent px-1 py-0 text-[10px] font-medium dark:border-zinc-700 ${PERM_CLASS[value]}`}
      value={value}
      title="Permesso: Sempre (senza conferma), Chiedi (conferma prima), Mai — per la chat, i box e le azioni"
      onClick={(e) => e.stopPropagation()}
      onChange={(e) => onChange(e.target.value as McpPerm)}
    >
      {(Object.keys(PERM_LABEL) as McpPerm[]).map((k) => (
        <option key={k} value={k}>
          {PERM_LABEL[k]}
        </option>
      ))}
    </select>
  );
}

export function McpView() {
  const [servers, setServers] = useState<McpServer[] | null>(null);
  const [saved, setSaved] = useState<McpSavedCall[]>([]);
  const [tools, setTools] = useState<Record<string, { list?: McpTool[]; error?: string; loading?: boolean }>>({});
  const current = useMcpCurrent();
  const [panel, showPanel] = useState<null | "chat" | "tools" | "log">(null);
  // The last tab shown: the header's panel button reopens it.
  const [lastTab, setLastTab] = useState<"chat" | "tools" | "log">("chat");
  const setPanel = (p: null | "chat" | "tools" | "log") => {
    showPanel(p);
    if (p) setLastTab(p);
  };
  const [sel, setSel] = useState<{ tool: string; boxId?: string } | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [result, setResult] = useState<Result | null>(null);
  const [kicks, setKicks] = useState<Record<string, number>>({});
  const [filter, setFilter] = useState("");
  const { size: panelW, handle: panelHandle } = usePaneSize("mcp:tools", { axis: "x", edge: "start", def: 380, min: 280, max: 800 });
  const { size: formH, handle: formHandle } = usePaneSize("mcp:form", { axis: "y", def: 300, min: 120, max: 800 });
  // The page's width, followed (the page appears only once the servers are loaded, hence the callback ref).
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    if (!root) return;
    setWidth(root.clientWidth);
    const ro = new ResizeObserver(([e]) => setWidth(Math.round(e.contentRect.width)));
    ro.observe(root);
    return () => ro.disconnect();
  }, [root]);
  /** Too narrow for the panel and a usable dashboard (a side tab, a small window): the panel takes the whole width. */
  const panelOnly = !!panel && width > 0 && width < panelW + DASH_MIN;

  const loadTools = useCallback(async (id: string, loud = false) => {
    setTools((t) => ({ ...t, [id]: { ...t[id], loading: true, error: undefined } }));
    try {
      const list = await mcpServersApi.tools(id);
      list.sort((a, b) => toolTitle(a).localeCompare(toolTitle(b)));
      setTools((t) => ({ ...t, [id]: { list } }));
      return list;
    } catch (e) {
      setTools((t) => ({ ...t, [id]: { error: toAppError(e).message } }));
      if (loud) notify(toAppError(e).message, "err");
      return null;
    }
  }, []);

  useEffect(() => {
    const reload = () => {
      void mcpServersApi.list().then(setServers, () => setServers([]));
      setTools({});
    };
    reload();
    window.addEventListener(MCP_SERVERS_EVENT, reload);
    // The page's chat changed the dashboard.
    const boxesChanged = () => void mcpServersApi.savedList().then(setSaved, () => {});
    boxesChanged();
    window.addEventListener(MCP_DASHBOARD_EVENT, boxesChanged);
    return () => (window.removeEventListener(MCP_SERVERS_EVENT, reload), window.removeEventListener(MCP_DASHBOARD_EVENT, boxesChanged));
  }, []);

  const enabled = useMemo(() => (servers ?? []).filter((s) => s.enabled), [servers]);
  const server = enabled.find((s) => s.id === current) ?? enabled[0];
  const pageTools = server ? tools[server.id]?.list : undefined;
  // Where the page's boxes run: its server (recipes may also name Skipper).
  const ctx = useMemo<BoxCtx>(() => ({ servers: enabled, tools: server ? { [server.id]: pageTools } : {}, page: server }), [enabled, server, pageTools]);
  useEffect(() => {
    if (server && server.id !== current) setMcpCurrent(server.id);
  }, [server, current]);
  useEffect(() => {
    if (server?.kind === "http" && !tools[server.id]) void loadTools(server.id);
  }, [server, tools, loadTools]);
  useEffect(() => {
    setSel(null);
    setResult(null);
  }, [server?.id]);

  // ⌘K → a box: its server, and it runs.
  useEffect(() => {
    const on = () => {
      const id = takeSavedCall();
      const c = id && saved.find((x) => x.id === id);
      if (!c) return;
      setMcpCurrent(c.serverId);
      setKicks((k) => ({ ...k, [c.id]: (k[c.id] ?? 0) + 1 }));
      window.setTimeout(() => document.querySelector(`[data-box="${c.id}"]`)?.scrollIntoView({ block: "nearest", behavior: "smooth" }), 200);
    };
    on();
    window.addEventListener(MCP_RUN_EVENT, on);
    return () => window.removeEventListener(MCP_RUN_EVENT, on);
  }, [saved]);

  const openSettings = () => (openTool("settings"), gotoSettingsCat("assistente"));
  if (!servers) return null;
  if (!server)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center text-sm text-zinc-500">
        <Plug className="size-8 text-zinc-400" />
        <p className="max-w-md">Nessun server MCP acceso. Aggiungili (o importali da Claude Code) in Impostazioni → Assistente → Server MCP: compaiono nella barra a sinistra, sotto Servizi MCP, ognuno con la sua dashboard.</p>
        <button className="btn" onClick={openSettings}>
          Apri le impostazioni
        </button>
      </div>
    );

  const t = tools[server.id];
  const boxes = saved.filter((c) => c.serverId === server.id && !c.board);
  const toolOf = (name: string) => t?.list?.find((x) => x.name === name);
  const current_ = sel ? toolOf(sel.tool) : undefined;
  const setPerm = (tool: string, perm: McpPerm) =>
    void mcpServersApi.setPerm(server.id, tool, perm).then(
      (v) => setServers(v),
      (e) => notify(toAppError(e).message, "err"),
    );
  const ask = (text: string) => {
    setPanel("chat");
    void sendPage(server.id, text);
  };
  const fields = fieldsOf(current_?.inputSchema);

  const saveBox = async (b: McpSavedCall) => {
    try {
      setSaved(await mcpServersApi.savedSave(b));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const removeBox = async (b: McpSavedCall) => {
    if (!(await confirmDialog({ title: `Togliere «${b.title}»?`, body: "Solo il box della dashboard: sul server non cambia nulla.", confirmLabel: "Togli", danger: true }))) return;
    setSaved(await mcpServersApi.savedDelete(b.id));
  };
  const addBox = async () => {
    if (!current_ || !sel) return;
    const old = sel.boxId ? saved.find((c) => c.id === sel.boxId) : undefined;
    if (old) {
      await saveBox({ ...old, values });
      setKicks((k) => ({ ...k, [old.id]: (k[old.id] ?? 0) + 1 }));
      return notify("Box aggiornato");
    }
    const v = await formDialog({
      title: "Aggiungi alla dashboard",
      body: "Con i valori del modulo. Scrivi {{nome}} in un campo per farti chiedere il valore ogni volta. I box sono anche in ⌘K.",
      fields: [{ name: "title", label: "Nome", value: toolTitle(current_) }],
      confirmLabel: "Aggiungi",
    });
    if (!v) return;
    await saveBox({ id: "", serverId: server.id, tool: current_.name, title: v.title, values, view: "auto", w: 2, h: 2, refreshMin: 0 });
    notify("Aggiunto alla dashboard");
  };
  const runForm = async () => {
    if (!current_) return;
    setResult({ running: true });
    setResult((await callTool(server, current_, values)) ?? null);
  };

  const shownTools = (t?.list ?? []).filter((x) => !filter.trim() || `${x.name} ${x.title ?? ""} ${x.description ?? ""}`.toLowerCase().includes(filter.trim().toLowerCase()));

  return (
    <div ref={setRoot} className="flex h-full min-h-0">
      <section className={`min-w-0 flex-1 flex-col overflow-hidden ${panelOnly ? "hidden" : "flex"}`}>
        <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
          <Plug className="size-4 shrink-0 text-violet-600" />
          <span className="min-w-0 truncate font-semibold">{server.name}</span>
          <span className="min-w-0 truncate text-xs text-zinc-500">{server.target}</span>
          <span className="flex-1" />
          {server.kind === "http" && (
            <button className="btn px-2 py-0.5 text-xs" disabled={!boxes.length} title="Aggiorna tutti i box" onClick={() => setKicks((k) => ({ ...k, ...Object.fromEntries(boxes.filter((b) => selfRunning(b, ctx)).map((b) => [b.id, (k[b.id] ?? 0) + 1])) }))}>
              <RefreshCw className="size-3.5" /> Aggiorna
            </button>
          )}
          <button className={`btn px-2 py-0.5 text-xs ${panel ? "btn-primary" : ""}`} aria-label="Pannello" onClick={() => setPanel(panel ? null : server.kind !== "http" && lastTab === "tools" ? "chat" : lastTab)} title={panel ? "Chiudi il pannello" : "Apri il pannello: chat, strumenti e registro"}>
            {panel ? <PanelRightClose className="size-3.5" /> : <PanelRightOpen className="size-3.5" />}
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-auto bg-zinc-50 p-3 dark:bg-zinc-950">
          {server.kind !== "http" ? (
            <p className="p-6 text-center text-sm text-zinc-500">«{server.name}» è un server {server.kind === "stdio" ? "avviato con un comando" : "SSE"}: Skipper non lo chiama direttamente, quindi niente box; usalo dalla <button className="text-sky-600 hover:underline" onClick={() => setPanel("chat")}>chat</button>.</p>
          ) : t?.error ? (
            <div className="p-6 text-center text-sm">
              <p className="text-red-600">{t.error}</p>
              <button className="btn mt-3" onClick={() => void loadTools(server.id, true)}>
                Riprova
              </button>
            </div>
          ) : !boxes.length ? (
            <div className="mx-auto max-w-md p-6 text-center text-sm text-zinc-500">
              <p>La dashboard è vuota. Chiedi alla <b>Chat</b> di costruirti un box («i miei task in corso, per priorità», «le ore di oggi come grafico»), oppure apri <b>Strumenti</b>, prova uno strumento e premi <b>Aggiungi</b>: da lì in poi i box si aggiornano da soli o con un clic, senza Claude.</p>
              <div className="mt-3 flex justify-center gap-2">
                <button className="btn" onClick={() => setPanel("chat")}>
                  <MessageSquare className="size-3.5" /> Apri la chat
                </button>
                <button className="btn" onClick={() => setPanel("tools")}>
                  <Wrench className="size-3.5" /> Apri gli strumenti
                </button>
              </div>
            </div>
          ) : (
            <BoxGrid
              boxes={boxes}
              ctx={ctx}
              kicks={kicks}
              onAsk={ask}
              onSave={(nb) => void saveBox(nb)}
              onRemove={(b) => void removeBox(b)}
              onReorder={(ids) => void mcpServersApi.savedReorder(ids).then(setSaved, (err) => notify(toAppError(err).message, "err"))}
              onEdit={(b) => {
                setPanel("tools");
                setSel({ tool: b.tool, boxId: b.id });
                setValues(b.values);
                setResult(null);
              }}
            />
          )}
        </div>
      </section>
      {panel && (
        <aside className={`relative flex min-w-0 flex-col border-zinc-200 dark:border-zinc-800 ${panelOnly ? "flex-1" : "shrink-0 border-l"}`} style={panelOnly ? undefined : { width: panelW }}>
          {!panelOnly && panelHandle}
          <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
            <button className={`flex items-center gap-1 rounded px-2 py-0.5 text-xs font-semibold ${panel === "chat" ? "bg-zinc-200 dark:bg-zinc-700" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setPanel("chat")}>
              <MessageSquare className="size-3.5" /> Chat
            </button>
            {server.kind === "http" && (
              <button className={`flex items-center gap-1 rounded px-2 py-0.5 text-xs font-semibold ${panel === "tools" ? "bg-zinc-200 dark:bg-zinc-700" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setPanel("tools")}>
                <Wrench className="size-3.5" /> Strumenti
              </button>
            )}
            <button className={`flex items-center gap-1 rounded px-2 py-0.5 text-xs font-semibold ${panel === "log" ? "bg-zinc-200 dark:bg-zinc-700" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setPanel("log")}>
              <ScrollText className="size-3.5" /> Registro
            </button>
            <span className="flex-1" />
            {panel === "tools" && (
              <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Ricarica gli strumenti" onClick={() => void loadTools(server.id, true)}>
                <RefreshCw className={`size-3.5 ${t?.loading ? "animate-spin" : ""}`} />
              </button>
            )}
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi" onClick={() => setPanel(null)}>
              <X className="size-3.5" />
            </button>
          </div>
          {panel === "log" ? (
            <McpLog key={server.id} server={server.id} />
          ) : panel === "chat" || server.kind !== "http" ? (
            <McpChat key={server.id} server={server.id} name={server.name} />
          ) : !current_ || !sel ? (
            <div className="flex min-h-0 flex-1 flex-col">
              <div className="p-2">
                <input className="field w-full text-xs" placeholder="Cerca uno strumento…" value={filter} onChange={(e) => setFilter(e.target.value)} />
              </div>
              <div className="min-h-0 flex-1 overflow-auto px-1 pb-2">
                {t?.loading && !t.list && (
                  <p className="flex items-center gap-1.5 px-2 text-xs text-zinc-500">
                    <Loader2 className="size-3 animate-spin" /> Collegamento…
                  </p>
                )}
                {shownTools.map((x) => (
                  <div key={x.name} className="flex items-start gap-1 rounded px-2 py-1 hover:bg-zinc-100 dark:hover:bg-zinc-800">
                    <button
                      className="min-w-0 flex-1 text-left"
                      onClick={() => {
                        setSel({ tool: x.name });
                        setValues({});
                        setResult(null);
                      }}
                    >
                      <div className="flex items-center gap-1 text-xs font-medium">
                        <span className="min-w-0 flex-1 truncate">{toolTitle(x)}</span>
                        {!readOnly(x) && <span className="shrink-0 text-[10px] font-normal text-amber-600">modifica</span>}
                      </div>
                      {x.description && <div className="line-clamp-2 text-[11px] text-zinc-500">{x.description}</div>}
                    </button>
                    <PermSelect value={mcpPerm(server, x.name)} onChange={(v) => setPerm(x.name, v)} />
                  </div>
                ))}
              </div>
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col">
              <div className="relative flex shrink-0 flex-col border-b border-zinc-200 dark:border-zinc-800" style={{ height: formH }}>
                {formHandle}
                <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
                  <button className="rounded px-1 text-xs text-sky-600 hover:underline" onClick={() => (setSel(null), setResult(null))}>
                    ← Strumenti
                  </button>
                  <span className="min-w-0 flex-1 truncate text-xs font-semibold" title={current_.name}>
                    {sel.boxId ? saved.find((c) => c.id === sel.boxId)?.title : toolTitle(current_)}
                  </span>
                  <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void addBox()} title={sel.boxId ? "Salva questi valori nel box" : "Aggiungi alla dashboard con questi valori"}>
                    <BookmarkPlus className="size-3.5" /> {sel.boxId ? "Aggiorna il box" : "Aggiungi"}
                  </button>
                  <button className="btn btn-primary px-1.5 py-0.5 text-xs" disabled={result?.running} onClick={() => void runForm()} title="Esegui (⌘↵)">
                    <Play className="size-3.5" />
                  </button>
                </div>
                <div
                  className="min-h-0 flex-1 space-y-2 overflow-auto px-2 py-2"
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                      e.preventDefault();
                      void runForm();
                    }
                  }}
                >
                  <div className="flex items-center gap-2 text-[11px] text-zinc-500">
                    <span className="flex-1">{!readOnly(current_) ? <span className="text-amber-600">Lo strumento non si dichiara di sola lettura: può modificare dati.</span> : "Strumento di sola lettura."}</span>
                    <PermSelect value={mcpPerm(server, current_.name)} onChange={(v) => setPerm(current_.name, v)} />
                  </div>
                  {current_.description && <p className="text-xs whitespace-pre-wrap text-zinc-500">{current_.description}</p>}
                  {fields.length ? fields.map((f) => <Field key={f.name} f={f} value={values[f.name] ?? ""} onChange={(v) => setValues((x) => ({ ...x, [f.name]: v }))} />) : <p className="text-xs text-zinc-500">Nessun parametro.</p>}
                </div>
              </div>
              <div className="min-h-0 flex-1">{result && <McpResult r={result} />}</div>
            </div>
          )}
        </aside>
      )}
    </div>
  );
}
