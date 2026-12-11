/**
 * Workspace of a server: a bar with «Panoramica», the resources started from it (databases,
 * Redis, S3), and the tools of the server itself (File, Terminale, Host, API). Everything opened
 * stays mounted while switching, so tabs, queries, folders and shells survive. «Docker» appears on
 * servers where Docker was detected (Host overview, monitor, or a probe once an SSH tool is open).
 */
import { Box, Columns2, Cpu, Flame, FolderOpen, GanttChart, Home, NotebookText, Pencil, ScrollText, SquareTerminal, Users, Waypoints, Webhook, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, emptyConnection, formatWhen, serverConn, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { ActiveContext, useActive } from "../../lib/active";
import { NAV_EVENT, takeNav, type NavRequest } from "../../lib/nav";
import { ApiWorkspace, DockerView, FileBrowser, LaravelView, TerminalWorkspace } from "../views";
import { hasLaravel, laravelApps } from "../laravel/apps";
import { Markdown } from "../help/Markdown";
import { HelpButton } from "../help/HelpButton";
import { ServerView } from "../sinlog/ServerView";
import type { TermRequest } from "../terminal/TerminalWorkspace";
import { RESOURCES_CLOSED } from "../../lib/api";
import { openUrl } from "@tauri-apps/plugin-opener";
import { KindIcon, serverTarget } from "./kinds";
import { ResourceWorkspace } from "./ResourceWorkspace";
import { ServerHome } from "./ServerHome";
import { LogExplorer } from "./LogExplorer";
import { TimelineView } from "./TimelineView";
import { TunnelsView } from "../tunnels/TunnelsView";
import { useActiveTunnels } from "../../lib/tunnels";
import { probeDockerOnce, useDockerDetected } from "../../lib/docker";
import { useToolOrder } from "../../lib/toolOrder";
import { setPaneInfo, usePublishOpen } from "../../lib/openitems";
import { usePane } from "../../lib/active";
import { PinBar } from "../pins/pins";

/** «home», a server tool, or a resource id. */
export type Section = string;

/** Manual chapter of each section of the server bar (resources and the Panoramica: «connessioni»). */
const HELP_TOPIC: Record<string, string> = {
  files: "file",
  terminal: "terminale",
  host: "server-e-code#host",
  laravel: "server-e-code#laravel",
  logs: "server-e-code#log",
  docker: "docker",
  tunnels: "tunnel",
  timeline: "server-e-code#timeline",
  api: "api",
};
export const TOOL_SECTIONS = ["home", "files", "terminal", "host", "laravel", "logs", "docker", "tunnels", "timeline", "api"] as const;

interface Props {
  server: ServerConfig;
  resources: ConnectionConfig[];
  openIds: Set<string>;
  section: Section;
  onSection: (s: Section) => void;
  /** Start a resource and show it. */
  onStart: (id: string) => void;
  /** Resource to connect as soon as its workspace is mounted (in this pane). */
  connectReq: string | null;
  onAutoConnect: () => void;
  onEditServer: () => void;
  onEditResource: (c: ConnectionConfig) => void;
  onNewResource: () => void;
  onChanged: () => void;
  compact?: boolean;
  /** Second pane of a server already shown on the left. */
  secondary?: boolean;
  /** The pane that takes the requests (lib/nav) instead of the server's own: a workspace hosted elsewhere (a project's tab). */
  navKey?: string;
  onSplit?: (e: React.MouseEvent) => void;
  onCloseSplit?: () => void;
}

export function ServerWorkspace(p: Props) {
  const { server, resources, openIds, section, onSection } = p;
  const active = useActive();
  const sc = useMemo(() => serverConn(server), [server]);
  const hasSsh = !!server.ssh;
  const laravel = useMemo(() => hasLaravel(server, resources), [server, resources]);
  const apps = useMemo(() => laravelApps(server, resources), [server, resources]);
  const docker = useDockerDetected()[server.id];
  // Resources shown in the bar: started ones, plus those visited in this pane.
  const [visited, setVisited] = useState<string[]>([]);
  const [seen, setSeen] = useState<Set<string>>(new Set(["home"]));
  useEffect(() => {
    if (resources.some((r) => r.id === section)) setVisited((v) => (v.includes(section) ? v : [...v, section]));
    setSeen((s) => (s.has(section) ? s : new Set([...s, section])));
  }, [section, resources]);
  const tabs = resources.filter((r) => openIds.has(r.id) || visited.includes(r.id) || r.id === section);
  // A resource removed (or a tool no longer available) falls back to the overview.
  useEffect(() => {
    const ok = section === "home" || section === "api" || section === "timeline" || (hasSsh && (section === "files" || section === "terminal" || section === "host" || section === "logs" || section === "docker" || section === "tunnels")) || (laravel && section === "laravel") || resources.some((r) => r.id === section);
    if (!ok) onSection("home");
  }, [section, resources, hasSsh, laravel, onSection]);

  // «Mostra nei File», «Apri terminale qui», ⌘K: requests addressed to this server.
  const [termReq, setTermReq] = useState<TermRequest | null>(null);
  const [filesGoto, setFilesGoto] = useState<{ path: string; n: number } | null>(null);
  const [apiGoto, setApiGoto] = useState<{ requestId?: string; n: number } | null>(null);
  const [diskReq, setDiskReq] = useState(0);
  const [procsReq, setProcsReq] = useState(0);
  // The same server shown twice: the right one (`<id>~2`) takes only the requests addressed to it.
  const navKey = p.navKey ?? (p.secondary ? `${server.id}~2` : server.id);
  useEffect(() => {
    const take = () => {
      const r = takeNav(navKey);
      if (r?.type === "files") {
        if (r.path) setFilesGoto({ path: r.path, n: Date.now() });
        onSection("files");
      } else if (r?.type === "terminal") {
        setTermReq({ n: Date.now(), cwd: r.cwd, command: r.command, agentSession: r.agentSession, firstMessage: r.firstMessage, typeOnly: r.typeOnly, artisan: r.artisan, title: r.title, tmux: r.tmux });
        onSection("terminal");
      } else if (r?.type === "host") {
        if (r.disk) setDiskReq(Date.now());
        if (r.procs) setProcsReq(Date.now());
        onSection("host");
      } else if (r?.type === "laravel") {
        onSection("laravel");
      } else if (r?.type === "docker") {
        onSection("docker");
      } else if (r?.type === "tunnels") {
        onSection("tunnels");
      } else if (r?.type === "api") {
        setApiGoto({ requestId: r.requestId, n: Date.now() });
        onSection("api");
      }
    };
    take();
    const on = (e: Event) => {
      const d = (e as CustomEvent<NavRequest>).detail;
      if (d.connId === server.id && (d.pane ?? server.id) === navKey) take();
    };
    window.addEventListener(NAV_EVENT, on);
    return () => window.removeEventListener(NAV_EVENT, on);
  }, [server.id, navKey, onSection]);

  // «Disconnetti» from the sidebar: the closed resources leave the bar of this server.
  useEffect(() => {
    const on = (e: Event) => {
      const ids = (e as CustomEvent<string[]>).detail;
      setVisited((v) => v.filter((x) => !ids.includes(x)));
      if (ids.includes(section)) onSection("home");
    };
    window.addEventListener(RESOURCES_CLOSED, on);
    return () => window.removeEventListener(RESOURCES_CLOSED, on);
  }, [section, onSection]);

  // Unknown Docker: probe once an SSH tool is open (its session exists, nothing new to connect).
  const sshUsed = hasSsh && ["files", "terminal", "host", "logs"].some((t) => seen.has(t));
  useEffect(() => {
    if (sshUsed) void probeDockerOnce(server.id);
  }, [sshUsed, server.id]);
  const showDocker = hasSsh && (!!docker?.installed || seen.has("docker"));
  const tunnelsOn = useActiveTunnels().filter((t) => t.serverId === server.id).length;

  const [showNotes, setShowNotes] = useState(false);
  const closeTab = async (id: string) => {
    if (openIds.has(id)) await api.closeConnection(id);
    setVisited((v) => v.filter((x) => x !== id));
    if (section === id) onSection("home");
    p.onChanged();
  };

  const tabBtn = (id: Section, label: string, icon: React.ReactNode, extra?: React.ReactNode, title?: string, tool?: boolean) => (
    <div
      key={id}
      {...(tool ? order.props(id) : {})}
      className={`group flex shrink-0 items-center rounded-md ${section === id ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${order.dragging === id ? "opacity-60 ring-1 ring-sky-500" : ""}`}
    >
      <button className="flex max-w-56 items-center gap-1.5 px-2.5 py-1" onClick={() => order.clicked() && onSection(id)} title={title ?? label}>
        {icon}
        <span className="truncate">{label}</span>
        {extra}
      </button>
    </div>
  );

  // Tools of the bar (File, Terminale, Host…): reordered by dragging, the order shared by every
  // server and Questo Mac.
  const order = useToolOrder(
    [
      ...(hasSsh
        ? [
            { id: "files", label: "File", icon: <FolderOpen className="size-3.5" />, title: `File del server (${serverTarget(server)})` },
            { id: "terminal", label: "Terminale", icon: <SquareTerminal className="size-3.5" />, title: `Terminale sul server (${serverTarget(server)})` },
            { id: "host", label: "Host", icon: <Cpu className="size-3.5" />, title: "Carico, memoria, dischi, servizi e log del server" },
            ...(laravel ? [{ id: "laravel", label: "Laravel", icon: <Flame className="size-3.5" />, title: "App Laravel: stato e azioni, code e migrazioni, log, Artisan" }] : []),
            { id: "logs", label: "Log", icon: <ScrollText className="size-3.5" />, title: "Errori Laravel raggruppati, ricerca nei log, statistiche nginx" },
            ...(showDocker ? [{ id: "docker", label: "Docker", icon: <Box className="size-3.5" />, title: `Container, log e azioni Docker${docker?.version ? ` (Docker ${docker.version})` : ""}` }] : []),
          ]
        : []),
      { id: "timeline", label: "Timeline", icon: <GanttChart className="size-3.5" />, title: "Cosa è successo sul server: modifiche, agenti, monitoraggio, indagini, commit" },
      { id: "api", label: "API", icon: <Webhook className="size-3.5" />, title: hasSsh ? "Chiamate HTTP: tramite il server o da questo computer" : "Chiamate HTTP da questo computer" },
      ...(hasSsh
        ? [{ id: "tunnels", label: "Tunnel", icon: <Waypoints className="size-3.5" />, title: "Device nella rete del cliente (desktop remoto, Node-RED, pannelli web) raggiunti tramite il server", extra: tunnelsOn > 0 ? <span className="size-1.5 shrink-0 rounded-full bg-emerald-500" title={`${tunnelsOn} accesi`} /> : undefined }]
        : []),
    ],
  );
  const tools = order.tools;

  // «In corso» (Home, ⌘K): the resources of the bar and the tools opened in this pane.
  const pane = usePane();
  useEffect(() => {
    setPaneInfo(pane, { title: p.secondary ? `${server.name} (a destra)` : server.name, color: server.color, production: server.production });
  }, [pane, server.name, server.color, server.production, p.secondary]);
  useEffect(() => () => setPaneInfo(pane, null), [pane]);
  usePublishOpen(
    "",
    [
      ...tabs.map((r) => ({
        section: r.id,
        icon: `kind:${r.kind}`,
        title: r.name,
        status: openIds.has(r.id) ? ("connected" as const) : undefined,
        statusText: openIds.has(r.id) ? "Connessa" : undefined,
        focus: () => onSection(r.id),
        close: () => void closeTab(r.id),
        onlyWithTabs: !openIds.has(r.id),
      })),
      ...tools
        .filter((t) => seen.has(t.id) || (t.id === "tunnels" && tunnelsOn > 0))
        .map((t) => ({
          section: t.id,
          icon: `tool:${t.id}`,
          title: t.label,
          focus: () => onSection(t.id),
          onlyWithTabs: t.id === "terminal",
          ...(t.id === "tunnels" && tunnelsOn > 0 ? { status: "connected" as const, statusText: tunnelsOn === 1 ? "1 tunnel acceso" : `${tunnelsOn} tunnel accesi` } : {}),
        })),
    ],
    section,
  );

  const section_ = (id: Section, node: React.ReactNode) => (
    <div key={id} className={`absolute inset-0 ${section === id ? "" : "hidden"}`}>
      <ActiveContext.Provider value={active && section === id}>{node}</ActiveContext.Provider>
    </div>
  );

  return (
    <div className={`flex h-full flex-col ${server.production ? "border-t-4 border-red-600" : ""}`}>
      <header className="flex items-center gap-3 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="min-w-0 shrink truncate font-semibold" title={server.group ? `${server.group} › ${server.name}` : server.name}>
          {server.group && server.group !== server.name && !p.compact && <span className="font-normal text-zinc-500">{server.group} › </span>}
          {server.name}
        </h1>
        {server.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
        {server.share && (
          <span className="flex items-center gap-1 rounded bg-sky-600 px-1.5 text-[11px] font-bold text-white" title={server.share.updatedBy ? `Ultima modifica: ${server.share.updatedBy}, ${formatWhen(server.share.updatedAt)}` : "Condiviso con il team"}>
            <Users className="size-3" /> TEAM
          </span>
        )}
        {!p.compact && <span className="min-w-0 truncate text-zinc-500">{serverTarget(server)}</span>}
        <div className="flex-1" />
        {p.onSplit && <PinBar />}
        {p.onSplit && (
          <button className="btn" onClick={p.onSplit} title="Affianca un'altra risorsa a destra (anche dal tasto destro nella barra laterale o da ⌘K)">
            <Columns2 className="size-4" /> {p.compact ? "" : "Affianca"}
          </button>
        )}
        {server.notes?.trim() && (
          <button className={`btn ${showNotes ? "border-sky-500" : ""}`} onClick={() => setShowNotes(!showNotes)} title="Note sul server">
            <NotebookText className="size-4" /> {p.compact ? "" : "Note"}
          </button>
        )}
        <button className="btn" onClick={p.onEditServer} title="Modifica il server (tunnel SSH, workspace, produzione, condivisione)">
          <Pencil className="size-4" /> {p.compact ? "" : "Server"}
        </button>
        {p.onCloseSplit && (
          <button className="-mr-1.5 rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={p.onCloseSplit} title="Chiudi la vista affiancata">
            <X className="size-4" />
          </button>
        )}
      </header>
      {showNotes && server.notes?.trim() && (
        <div className="anim-slide-down max-h-[40%] shrink-0 overflow-auto border-b border-amber-200 bg-amber-50/70 px-4 py-2 text-sm select-text dark:border-amber-900 dark:bg-amber-950/30">
          <div className="mb-1 flex items-center gap-2 text-xs text-zinc-500">
            <NotebookText className="size-3.5" /> Note su {server.name}
            <button className="ml-auto underline hover:text-zinc-700 dark:hover:text-zinc-300" onClick={p.onEditServer}>
              modifica
            </button>
          </div>
          <Markdown source={server.notes} ctx={{ image: () => undefined, link: (href) => /^https?:\/\//.test(href) && void openUrl(href) }} />
        </div>
      )}
      <nav className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-zinc-200 bg-zinc-100/60 py-1 pr-3.5 pl-2 dark:border-zinc-800 dark:bg-zinc-900/60" aria-label="Risorse e strumenti del server">
        {tabBtn("home", p.compact ? "" : "Panoramica", <Home className="size-3.5" />, undefined, "Panoramica del server: risorse da avviare")}
        {tabs.length > 0 && <span className="mx-1 h-4 border-l border-zinc-300 dark:border-zinc-700" />}
        {tabs.map((r) =>
          tabBtn(
            r.id,
            r.name,
            <KindIcon kind={r.kind} className="size-3.5 shrink-0" />,
            <>
              {openIds.has(r.id) && <span className="size-1.5 shrink-0 rounded-full bg-emerald-500" title="Connessa" />}
              <span
                role="button"
                className="-mr-1 rounded p-0.5 opacity-0 group-hover:opacity-60 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700"
                title={openIds.has(r.id) ? "Disconnetti e togli dalla barra" : "Togli dalla barra"}
                onClick={(e) => {
                  e.stopPropagation();
                  void closeTab(r.id);
                }}
              >
                <X className="size-3" />
              </span>
            </>,
            `${r.name}${openIds.has(r.id) ? " · connessa" : ""}`,
          ),
        )}
        <div className="flex-1" />
        {tools.map((t) => tabBtn(t.id, t.label, t.icon, "extra" in t ? t.extra : undefined, `${t.title} · trascina per riordinare`, true))}
        <HelpButton topic={HELP_TOPIC[section] ?? "connessioni"} />
      </nav>
      {order.menu}
      <div className="relative min-h-0 flex-1">
        {section_(
          "home",
          <ServerHome
            server={server}
            resources={resources}
            openIds={openIds}
            onStart={p.onStart}
            onEditResource={p.onEditResource}
            onNewResource={p.onNewResource}
            onTool={onSection}
            onChanged={p.onChanged}
          />,
        )}
        {resources
          .filter((r) => tabs.includes(r))
          .map((r) =>
            section_(
              r.id,
              <ResourceWorkspace
                conn={r}
                isOpen={openIds.has(r.id)}
                onEdit={p.onEditResource}
                onChanged={p.onChanged}
                autoConnect={p.connectReq === r.id}
                onAutoConnect={p.onAutoConnect}
                compact={p.compact}
                secondary={p.secondary}
              />,
            ),
          )}
        {hasSsh && seen.has("files") && section_("files", <FileBrowser fsId={server.id} conn={sc} goto={filesGoto} />)}
        {hasSsh && seen.has("terminal") && section_("terminal", <TerminalWorkspace conn={sc} apps={apps} request={termReq} agents={!!server.agents} brave={!!server.agents && !!server.brave} secondary={!!p.secondary} />)}
        {hasSsh && seen.has("host") && section_("host", <ServerView conn={sc} apps={resources} onDocker={() => onSection("docker")} diskRequest={diskReq} procsRequest={procsReq} />)}
        {laravel && seen.has("laravel") && section_("laravel", <LaravelView server={server} resources={resources} onSection={onSection} onChanged={p.onChanged} />)}
        {hasSsh && seen.has("logs") && section_("logs", <LogExplorer server={server} resources={resources} />)}
        {hasSsh && seen.has("docker") && section_("docker", <DockerView conn={sc} />)}
        {hasSsh && seen.has("tunnels") && section_("tunnels", <TunnelsView server={server} onChanged={p.onChanged} onNewDesktop={(t, kind) => p.onEditResource({ ...emptyConnection(server), kind, name: t.label, host: t.remoteHost, port: t.remotePort })} />)}
        {seen.has("timeline") && section_("timeline", <TimelineView server={server} />)}
        {seen.has("api") && section_("api", <ApiWorkspace server={server} resources={resources} goto={apiGoto} />)}
      </div>
    </div>
  );
}
