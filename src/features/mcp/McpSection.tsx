/** «Servizi MCP» in the sidebar: a folder with the MCP servers switched on; each opens its dashboard. */
import { ChevronRight, Plug, Plus, Terminal } from "lucide-react";
import { useEffect, useState, type MouseEvent } from "react";
import { mcpServersApi, toAppError, type McpServer } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { MCP_SERVERS_EVENT, mcpServersChanged, openMcpServer } from "../../lib/mcpSaved";
import { openTool } from "../../lib/nav";
import { notify } from "../../lib/notify";
import { gotoSettingsCat } from "../../lib/settingsNav";
import { toolPane } from "../../lib/toolPanes";

const FOLD = "connector:sidebar:mcp";
const settings = () => (openTool("settings"), gotoSettingsCat("assistente"));

export function McpSection(p: {
  /** The server shown, when «Servizi MCP» is in front. */
  current: string | null;
  onSplit?: (pane: string) => void;
  rail?: boolean;
  header?: { onPointerDown: (e: React.PointerEvent) => void; onContextMenu: (e: React.MouseEvent, extra?: MenuItem[]) => void; clicked: () => boolean; label?: string; icon?: React.ReactNode };
}) {
  const [servers, setServers] = useState<McpServer[]>([]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [folded, setFolded] = useState(() => {
    try {
      return localStorage.getItem(FOLD) === "1";
    } catch {
      return false;
    }
  });
  useEffect(() => {
    const load = () => void mcpServersApi.list().then((v) => setServers(v.filter((s) => s.enabled)), () => {});
    load();
    window.addEventListener(MCP_SERVERS_EVENT, load);
    return () => window.removeEventListener(MCP_SERVERS_EVENT, load);
  }, []);
  const toggle = () => {
    setFolded(!folded);
    try {
      localStorage.setItem(FOLD, folded ? "0" : "1");
    } catch {
      /* not persisted */
    }
  };
  const serverMenu = (s: McpServer) => (e: MouseEvent) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: s.name },
        { label: "Apri", onClick: () => openMcpServer(s.id) },
        ...(p.onSplit ? [{ label: "Apri affiancato", hint: "A destra di quello corrente", onClick: () => (openMcpServer(s.id), p.onSplit!(toolPane("mcp"))) }] : []),
        { label: "Modifica nelle Impostazioni…", onClick: settings },
        {
          label: "Spegni",
          hint: "Sparisce da qui e dalla chat",
          onClick: () =>
            void mcpServersApi.enable(s.id, false).then(
              () => mcpServersChanged(),
              (err) => notify(toAppError(err).message, "err"),
            ),
        },
        "sep",
        { label: "Aggiungi server MCP…", onClick: settings },
      ],
    });
  };
  const menuEl = menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />;
  const Icon = (s: McpServer) => (s.kind === "stdio" ? Terminal : Plug);

  if (p.rail) {
    if (!servers.length) return null;
    return (
      <div className="flex flex-col items-center gap-1">
        <div className="my-0.5 w-4 border-t border-zinc-300 dark:border-zinc-700" title="Servizi MCP" />
        {servers.map((s) => {
          const I = Icon(s);
          return (
            <button key={s.id} title={`${s.name} · Servizi MCP`} className={`rounded-md p-1.5 ${p.current === s.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={() => openMcpServer(s.id)} onContextMenu={serverMenu(s)}>
              <I className="size-4" />
            </button>
          );
        })}
        {menuEl}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-0.5">
      <button
        className="flex items-center gap-1.5 rounded-md px-2 pt-1.5 pb-0.5 text-left text-[11px] font-semibold tracking-wide text-zinc-500 uppercase hover:text-zinc-800 dark:hover:text-zinc-200"
        title={`${folded ? "Apri la cartella" : "Chiudi la cartella"}${p.header ? " · trascina per spostarla" : ""}`}
        aria-expanded={!folded}
        onPointerDown={p.header?.onPointerDown}
        onContextMenu={(e) => (p.header ? p.header.onContextMenu(e, [{ label: "Aggiungi server MCP…", onClick: settings }]) : undefined)}
        onClick={() => (!p.header || p.header.clicked()) && toggle()}
      >
        <ChevronRight className={`size-3 transition-transform ${folded ? "" : "rotate-90"}`} />
        {p.header?.icon}
          <span className="flex-1 truncate">{p.header?.label ?? "Servizi MCP"}</span>
        {folded && servers.length > 0 && <span className="font-normal tabular-nums opacity-70">{servers.length}</span>}
      </button>
      {!folded &&
        servers.map((s) => {
          const I = Icon(s);
          return (
            <button
              key={s.id}
              className={`flex items-center gap-2 rounded-md py-1 pr-2 pl-5 text-left ${p.current === s.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
              title={`${s.target} · tasto destro per affiancarlo, modificarlo o spegnerlo`}
              onClick={() => openMcpServer(s.id)}
              onContextMenu={serverMenu(s)}
            >
              <I className="size-4 shrink-0" />
              <span className="min-w-0 flex-1 truncate">{s.name}</span>
            </button>
          );
        })}
      {!folded && (
        <button className="flex items-center gap-2 rounded-md py-1 pr-2 pl-5 text-left text-xs text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={settings} title="Impostazioni → Assistente → Server MCP">
          <Plus className="size-3.5" /> {servers.length ? "Aggiungi server MCP" : "Aggiungi un server MCP"}
        </button>
      )}
      {menuEl}
    </div>
  );
}
