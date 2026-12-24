import { ArrowLeft, LifeBuoy, FolderGit2, Home, KeyRound, MessageSquareText, NotebookPen, Newspaper, Laptop, Settings, AlertTriangle, Briefcase, ChevronRight, Flame, OctagonAlert, ScrollText, SquareTerminal, BookmarkCheck, BookOpen, Diff, Download, GitCompare, Loader2, Monitor, Moon, Sun, Sparkles, X, Layers, LayoutDashboard, PanelLeftClose, PanelLeftOpen, Plus, RefreshCw, Search, Server, Star, Users, Wrench, Lock, ListChecks, Plug, Folder, Bookmark, Heart, Zap, Globe, Flag, Shield, Database, Wrench as WrenchIcon, Users as UsersIcon, Briefcase as BriefcaseIcon, Star as StarIcon, Building2, Rocket, FileCode, ExternalLink, SlidersHorizontal, EyeOff, Filter, Inbox } from "lucide-react";
import { tunnelApi, useActiveTunnels } from "../../lib/tunnels";
import { setSetting, useSettings } from "../../lib/settings";
import { addFolder, addItem, cleanUrl, editFolder, editItem, isHidden, isItemsFolder, isShortcut, itemOf, MCP_GROUP, normalizeLayout, placeGroup, placeTool, removeFolder, removeItem, setHidden, toolGroup, WEB_GROUP, type Shortcut, type SidebarFolder, type SidebarItem, type SidebarLayout } from "../../lib/sidebarLayout";
import { agentTabTitle, navigate } from "../../lib/nav";
import { loadRecent, RECENT_CHANGED } from "../../lib/session";
import { filterLabel, groupShown, NO_GROUP, normalizePrefs, orderGroups, orderServers, passesFilter, placeGroupName, placeServer, toggleHiddenGroup, type ServerFilter, type ServerListPrefs, type ServerSort } from "../../lib/serverList";
import { termApi } from "../terminal/termApi";
import { ChoiceIcon, SplitPicker } from "../servers/SplitPicker";
import { openUrl } from "@tauri-apps/plugin-opener";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { McpSection } from "../mcp/McpSection";
import { useMcpCurrent } from "../../lib/mcpSaved";
import { toggleChat } from "../ai/chatStore";
import { useEffect, useMemo, useRef, useState } from "react";
import { markVersionSeen, openHelp, showTour, useUnseenVersion } from "../../lib/help";
import { tourFor } from "../help/tour";
import { AGENT_NAMES, agentsAllowed, braveApi, formatWhen, serverConn, toAppError, toolsApi, type ConnectionConfig, type DbKind, type ServerConfig } from "../../lib/api";
import { setTheme, useTheme, type Theme } from "../../lib/theme";
import { TeamSettings } from "../team/TeamSettings";
import { syncTeam, useTeam, type TeamState } from "../team/team";
import { braveOn, braveTitle, useBrave } from "../../lib/brave";
import { extendGrant, offerReport, openBrave, openBraveReport, startOnMac } from "../terminal/BravePanel";
import { launchOnServer, SERVER_AGENTS } from "../terminal/agentStart";
import { notify } from "../../lib/notify";
import { teamInvestigationsTitle, useTeamInvestigations } from "../../lib/teamInvestigations";
import { useHelpdesk, waiting as helpdeskWaiting } from "../../lib/helpdesk";
import { OPEN_EVENT as HELPDESK_OPEN } from "../helpdesk/HelpdeskPills";
import { openInvestigation } from "../agents/InvestigationDialog";
import { UpdateDialog } from "../update/UpdateDialog";
import { dismissUpdate, pendingVersion, showUpdate, useUpdate } from "../update/update";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { dropClass, useDrag } from "../../lib/dnd";
import { isSplitTool, toolPane, type SplitTool } from "../../lib/toolPanes";
import { openQuickCopy } from "../tools/QuickCopy";
import { isDesktop, isFiles, isSql, KIND_SHORT, supports } from "../../lib/capabilities";
import { usePaneWidth } from "../../lib/colwidths";
import { maintenanceOf, plannedMaintenanceOf, setWatched, useMonitor } from "../../lib/monitor";
import { useDockerDetected } from "../../lib/docker";
import { maintenanceItems, untilLabel } from "../../lib/maintenance";
import { HealthBadge, worstLevel } from "../servers/HealthBadge";
import { KindIcon, serverDot, serverTarget } from "../servers/kinds";
import { WebPagesSection } from "../web/WebPagesSection";
import { pinMenuItem, usePins } from "../pins/pins";
import { hasLaravel } from "../laravel/apps";
import { alertBoards, useBoardAlerts } from "../../lib/boards";
import { useNewsCounts } from "../../lib/news";

const KIND_LABEL: Record<DbKind, string> = KIND_SHORT;

interface Props {
  servers: ServerConfig[];
  /** Resources (flattened, with serverId). */
  connections: ConnectionConfig[];
  openIds: Set<string>;
  /** Resource in front, or the server. */
  selectedId: string | null;
  /** Server shown in the main pane. */
  currentServer: string | null;
  /** Click: a server (its overview) or a resource. */
  onSelect: (id: string) => void;
  /** Double click: a resource is started; a server opens its default resource. */
  onConnect: (id: string) => void;
  onNewServer: (group?: string) => void;
  onNewResource: (serverId: string) => void;
  /** `focus` opens the form at «Modalità brave» or at «Accesso degli agenti». */
  onEditServer: (id: string, focus?: "brave" | "agents") => void;
  onEditResource: (id: string) => void;
  onDuplicateServer: (id: string) => void;
  onDuplicateResource: (id: string) => void;
  onServerTool: (serverId: string, tool: "home" | "files" | "terminal" | "host" | "laravel" | "logs" | "docker" | "tunnels" | "timeline" | "api") => void;
  /** Makes the resource the server's default (opened by a double click on the server), or clears it. */
  onToggleDefault?: (resourceId: string) => void;
  /** Disconnects these resources. */
  onDisconnect?: (resourceIds: string[]) => void;
  /** «Chiudi tutto» on a server: resources, Terminale, File, tunnels. */
  onCloseServer?: (serverId: string) => void;
  /** Offer the resource to the agents (MCP), or exclude it. */
  onToggleAgents?: (resourceId: string) => void;
  /** "Apri affiancata": shows the resource / server on the right of the current one. */
  onSplit?: (id: string) => void;
  tool: string | null;
  /** «Pagine web»: the one in front, those open, and how to show one. */
  webPage: string | null;
  openWebPages: string[];
  onWebPage: (id: string) => void;
  onTool: (t: "dashboard" | "multi" | "multicmd" | "procedures" | "diff" | "datadiff" | "profiles" | "prodlog" | "help" | "settings" | "home" | "local" | "passwords" | "notes" | "prompts" | "assistance" | "news" | "mcp" | "projects") => void;
  collapsed: boolean;
  onToggle: () => void;
  /** «Indietro»: back to the previous screen. */
  canBack: boolean;
  onBack: () => void;
}

type ToolId = Parameters<Props["onTool"]>[0];
/** Tools of the top of the sidebar: always visible ones, then folders by purpose (closed folders
 *  still show the active tool). Their order and folders are chosen by dragging (lib/sidebarLayout). */
const TOOL_INFO: Record<string, [typeof Home, string]> = {
  home: [Home, "Home"],
  projects: [FolderGit2, "Multitasking"],
  local: [Laptop, "Questo Mac"],
  dashboard: [LayoutDashboard, "Dashboard"],
  passwords: [KeyRound, "Password"],
  notes: [NotebookPen, "Note"],
  prompts: [MessageSquareText, "Prompt"],
  assistance: [LifeBuoy, "Assistenza"],
  news: [Newspaper, "Notizie"],
  mcp: [Plug, "Servizi MCP"],
  multi: [Layers, "Query multi-server"],
  multicmd: [SquareTerminal, "Comandi su più server"],
  diff: [GitCompare, "Confronto schemi"],
  datadiff: [Diff, "Confronto dati"],
  profiles: [BookmarkCheck, "Profili di copia"],
  procedures: [ListChecks, "Procedure"],
  prodlog: [ScrollText, "Registro produzione"],
};
const GROUP_LABELS: Record<string, string> = { multi: "Più server", compare: "Confronti e copie", prod: "Produzione", web: "Pagine web", mcp: "Servizi MCP" };
/** Icons a folder can have (chosen in «Rinomina…»). */
const FOLDER_ICONS: Record<string, [typeof Home, string]> = {
  folder: [Folder, "Cartella"],
  star: [StarIcon, "Stella"],
  bookmark: [Bookmark, "Segnalibro"],
  heart: [Heart, "Cuore"],
  zap: [Zap, "Fulmine"],
  flag: [Flag, "Bandiera"],
  briefcase: [BriefcaseIcon, "Valigetta"],
  building: [Building2, "Edificio"],
  users: [UsersIcon, "Persone"],
  database: [Database, "Database"],
  globe: [Globe, "Mondo"],
  shield: [Shield, "Scudo"],
  wrench: [WrenchIcon, "Chiave inglese"],
  rocket: [Rocket, "Razzo"],
};
/** Default icon of a shortcut, by kind (a «pane» shortcut uses the icon of what it opens). */
const SHORTCUT_ICON = { query: FileCode, cmd: SquareTerminal, url: ExternalLink } as const;
const folderLabel = (g: SidebarFolder) => g.label ?? GROUP_LABELS[g.id] ?? "Cartella";
const folderIcon = (g: SidebarFolder, cls = "size-3 shrink-0") => {
  const I = g.icon ? FOLDER_ICONS[g.icon]?.[0] : null;
  return I ? <I className={cls} /> : null;
};

const TOOL_FOLDERS = "connector:sidebar:toolgroups";
function loadToolFolders(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(TOOL_FOLDERS) ?? "{}");
  } catch {
    return {};
  }
}

const THEMES: [Theme, typeof Sun, string][] = [
  ["light", Sun, "Tema chiaro"],
  ["dark", Moon, "Tema scuro"],
  ["system", Monitor, "Tema del sistema"],
];

/** Light / dark / system switch for the sidebar footer. */
function ThemePicker() {
  const { theme } = useTheme();
  return (
    <div className="flex rounded-md border border-zinc-200 p-0.5 dark:border-zinc-800" role="radiogroup" aria-label="Tema">
      {THEMES.map(([t, Icon, label]) => (
        <button
          key={t}
          role="radio"
          aria-checked={theme === t}
          title={label}
          className={`rounded p-0.5 ${theme === t ? "bg-zinc-200 text-zinc-900 dark:bg-zinc-700 dark:text-zinc-100" : "text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"}`}
          onClick={() => setTheme(t)}
        >
          <Icon className="size-3" />
        </button>
      ))}
    </div>
  );
}

/** Rail button: cycles light → dark → system. */
function ThemeCycle() {
  const { theme } = useTheme();
  const i = THEMES.findIndex(([t]) => t === theme);
  const [, Icon, label] = THEMES[i];
  const next = THEMES[(i + 1) % THEMES.length];
  return (
    <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title={`${label} · clic: ${next[2].toLowerCase()}`} onClick={() => setTheme(next[0])}>
      <Icon className="size-4" />
    </button>
  );
}

/** Short team status for the sidebar footer. */
function teamLabel(t: TeamState): { text: string; tone: "ok" | "warn" | "idle" } {
  if (!t.status?.settings) return { text: "Condividi con il team", tone: "idle" };
  if (!t.status.joined) return { text: "Collega questo computer", tone: "idle" };
  if (t.syncing) return { text: "Sincronizzazione…", tone: "ok" };
  if (t.error) return { text: "Team non raggiungibile", tone: "warn" };
  if (t.lastSync) return { text: `Sincronizzato ${formatWhen(t.lastSync.toISOString()).split(" ").pop()}`, tone: "ok" };
  return { text: "Team", tone: "ok" };
}

const EXPANDED = "connector:sidebar:expanded";
function loadExpanded(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(EXPANDED) ?? "{}");
  } catch {
    return {};
  }
}
/** Workspaces closed by hand (open by default). */
const CLOSED_GROUPS = "connector:sidebar:workspaces";
function loadClosedGroups(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(CLOSED_GROUPS) ?? "{}");
  } catch {
    return {};
  }
}

export function Sidebar(props: Props) {
  const { servers, connections, openIds, selectedId, currentServer, onSelect, onConnect, onSplit, tool, webPage, openWebPages, onWebPage, onTool, collapsed, onToggle, canBack, onBack } = props;
  const mcpShown = useMcpCurrent();
  // An alert of a personal dashboard holds: a red dot on Dashboard.
  const alerting = alertBoards(useBoardAlerts()).size > 0;
  // News arrived since Notizie was last looked at: a blue number (not an alarm).
  const freshNews = useNewsCounts().fresh;
  const dot = (id: string) =>
    (id === "dashboard" && alerting && <span className="absolute top-0.5 right-0.5 size-2 rounded-full bg-red-600 ring-2 ring-zinc-100 dark:ring-zinc-900" data-alert-dot aria-hidden />) ||
    (id === "news" && freshNews > 0 && tool !== "news" && <span className="absolute top-0.5 right-0.5 size-2 rounded-full bg-sky-500 ring-2 ring-zinc-100 dark:ring-zinc-900" data-news-dot aria-hidden />);
  const mcpCurrent = tool === "mcp" ? mcpShown : null;
  const onNew = () => props.onNewServer();
  const { aiEnabled } = useSettings();
  const [q, setQ] = useState("");
  // Draggable right edge, so long connection names fit (double click: back to the default).
  const pane = usePaneWidth("sidebar", 256, 200, 560);
  const unseen = useUnseenVersion();
  const markSeen = markVersionSeen;
  const upd = useUpdate();
  const newVersion = pendingVersion(upd);
  const setUpdOpen = showUpdate;
  const updModal = upd.open && upd.check?.latest && <UpdateDialog info={upd.check.latest} current={upd.check.current} onClose={() => showUpdate(false)} />;
  const team = useTeam();
  const brave = useBrave();
  const teamInv = useTeamInvestigations();
  const helpdesk = useHelpdesk();
  const waitingAll = helpdeskWaiting(helpdesk).length;
  const requests = useMemo(() => {
    const m: Record<string, number> = {};
    for (const r of helpdeskWaiting(helpdesk)) if (r.serverId) m[r.serverId] = (m[r.serverId] ?? 0) + 1;
    return m;
  }, [helpdesk]);
  const [teamOpen, setTeamOpen] = useState(false);
  const teamInfo = teamLabel(team);
  const teamModal = teamOpen && <TeamSettings onClose={() => setTeamOpen(false)} />;
  const showNotes = () => {
    markSeen();
    if (tourFor(__APP_VERSION__)) showTour(__APP_VERSION__);
    // The manual (and the changelog) are loaded only now, not at startup.
    else void import("../help/manual").then((m) => openHelp(m.versionTopic(__APP_VERSION__)));
  };
  const drag = useDrag();
  const mon = useMonitor();
  const dockerOn = useDockerDetected();
  const tunnelsOn = useActiveTunnels();
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  // Servers expanded by hand (true/false); otherwise open when selected or with something connected.
  const [expanded, setExpanded] = useState<Record<string, boolean>>(loadExpanded);
  const toggle = (id: string, open: boolean) =>
    setExpanded((e) => {
      const next = { ...e, [id]: open };
      try {
        localStorage.setItem(EXPANDED, JSON.stringify(next));
      } catch {
        /* not persisted */
      }
      return next;
    });
  const [closedGroups, setClosedGroups] = useState<Record<string, boolean>>(loadClosedGroups);
  const toggleGroup = (g: string) =>
    setClosedGroups((c) => {
      const next = { ...c };
      if (next[g]) delete next[g];
      else next[g] = true;
      try {
        localStorage.setItem(CLOSED_GROUPS, JSON.stringify(next));
      } catch {
        /* not persisted */
      }
      return next;
    });
  // Tool folders opened by hand (closed by default).
  const [folders, setFolders] = useState<Record<string, boolean>>(loadToolFolders);
  const toggleFolder = (id: string) =>
    setFolders((f) => {
      const next = { ...f, [id]: !f[id] };
      try {
        localStorage.setItem(TOOL_FOLDERS, JSON.stringify(next));
      } catch {
        /* not persisted */
      }
      return next;
    });
  // Order of the tools and folders, chosen by dragging (pointer events: HTML drag and drop is
  // unreliable in the webview), as the tool tabs of a server.
  const { sidebarLayout, projectsView } = useSettings();
  const layout = useMemo(() => normalizeLayout(sidebarLayout), [sidebarLayout]);
  const layoutRef = useRef<SidebarLayout>(layout);
  layoutRef.current = layout;
  // Hidden tools and folders are not drawn (still reachable from ⌘K).
  // «Multitasking» only for who switched it on (Impostazioni → Multitasking).
  const visible = (ids: string[]) => ids.filter((id) => !isHidden(layout, id) && (id !== "projects" || projectsView));
  const shownGroups = layout.groups.filter((g) => !isHidden(layout, g.id));
  // Nothing moves while dragging: a line shows where it will go (`mark`), the move happens on release.
  type Drop = { group: string; before: string | null } | null;
  type Mark = { at: string; pos: "before" | "after" | "into" } | null;
  const sbDrag = useRef<{ kind: "tool" | "group"; id: string; y0: number; moved: boolean; drop: Drop } | null>(null);
  const [sbDragging, setSbDragging] = useState<string | null>(null);
  const [mark, setMark] = useState<Mark>(null);
  const spring = useRef<{ group: string; timer: number } | null>(null);
  const openFolder = (g: string) => setFolders((f) => (f[g] ? f : { ...f, [g]: true }));
  /** Where the dragged tool or folder would go with the pointer at (x, y), and the mark showing it. */
  const dropAt = (kind: "tool" | "group", id: string, x: number, y: number): [Drop, Mark] => {
    const el = document.elementFromPoint(x, y) as HTMLElement | null;
    const L = layoutRef.current;
    const half = (n: HTMLElement) => {
      const r = n.getBoundingClientRect();
      return y > r.top + r.height / 2;
    };
    const groupEl = el?.closest<HTMLElement>("[data-sb-group]");
    const overGroup = groupEl?.dataset.sbGroup;
    if (kind === "group") {
      if (!groupEl || !overGroup || overGroup === id) return [null, null];
      const ids = L.groups.map((g) => g.id);
      // On the tools at the top: before the first folder.
      if (overGroup === "top") return ids[0] === id ? [null, null] : [{ group: "", before: ids[0] }, { at: `grp:${ids[0]}`, pos: "before" }];
      const after = half(groupEl);
      const rest = ids.filter((g) => g !== id);
      const before = after ? (rest[rest.indexOf(overGroup) + 1] ?? null) : overGroup;
      return [{ group: "", before }, { at: `grp:${overGroup}`, pos: after ? "after" : "before" }];
    }
    const toolEl = el?.closest<HTMLElement>("[data-sb-tool]");
    const overTool = toolEl?.dataset.sbTool;
    if (toolEl && overTool) {
      if (overTool === id) return [null, null];
      const group = toolGroup(L, overTool)!;
      const list = (group === "top" ? L.top : L.groups.find((g) => g.id === group)!.tools).filter((t) => t !== id);
      const after = half(toolEl);
      return [{ group, before: after ? (list[list.indexOf(overTool) + 1] ?? null) : overTool }, { at: overTool, pos: after ? "after" : "before" }];
    }
    if (!overGroup || isItemsFolder(overGroup)) return [null, null];
    // Below the last tool at the top: at its end.
    if (overGroup === "top") {
      const rest = L.top.filter((t) => t !== id);
      const last = rest[rest.length - 1];
      return [{ group: "top", before: null }, last ? { at: last, pos: "after" } : { at: "grp:top", pos: "into" }];
    }
    // On a folder (its title, or its empty space): at its end.
    return [{ group: overGroup, before: null }, { at: `hdr:${overGroup}`, pos: "into" }];
  };
  const startDrag = (e: React.PointerEvent, kind: "tool" | "group", id: string) => {
    if (e.button !== 0) return;
    sbDrag.current = { kind, id, y0: e.clientY, moved: false, drop: null };
    const stopSpring = () => {
      if (spring.current) window.clearTimeout(spring.current.timer);
      spring.current = null;
    };
    const move = (ev: PointerEvent) => {
      const d = sbDrag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientY - d.y0) < 5) return;
      d.moved = true;
      setSbDragging(d.id);
      const [drop, m] = dropAt(d.kind, d.id, ev.clientX, ev.clientY);
      d.drop = drop;
      setMark((cur) => (cur?.at === m?.at && cur?.pos === m?.pos ? cur : m));
      // Held on a closed folder: it opens, to drop between its tools.
      const into = d.kind === "tool" && m?.pos === "into" && m.at.startsWith("hdr:") ? m.at.slice(4) : null;
      if (spring.current?.group !== into) {
        stopSpring();
        if (into) spring.current = { group: into, timer: window.setTimeout(() => openFolder(into), 600) };
      }
    };
    const end = (apply: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", esc, true);
      stopSpring();
      const d = sbDrag.current;
      if (apply && d?.moved && d.drop) {
        const L = layoutRef.current;
        const next = d.kind === "tool" ? placeTool(L, d.id, d.drop.group, d.drop.before) : placeGroup(L, d.id, d.drop.before);
        if (next !== L) {
          layoutRef.current = next;
          setSetting("sidebarLayout", next);
          // Dropped in a closed folder: it opens, so the tool is in sight.
          if (d.kind === "tool" && d.drop.group !== "top") openFolder(d.drop.group);
        }
      }
      setSbDragging(null);
      setMark(null);
      // The click that ends a drag does not open the tool (or fold the folder).
      if (d?.moved) setTimeout(() => (sbDrag.current = null), 0);
      else sbDrag.current = null;
    };
    const up = () => end(true);
    // Esc: the drag is cancelled, nothing moves.
    const esc = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape" || !sbDrag.current?.moved) return;
      ev.preventDefault();
      ev.stopPropagation();
      end(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("keydown", esc, true);
  };
  const dragClicked = () => !sbDrag.current?.moved;
  const dragRing = (id: string) => (sbDragging === id ? "opacity-50" : "");
  /** The line before / after (or the ring around) what is under the pointer while dragging. */
  const markCls = (at: string) =>
    mark?.at !== at
      ? ""
      : mark.pos === "into"
        ? "ring-2 ring-sky-500"
        : `relative ${mark.pos === "before" ? "before:-top-[2px]" : "before:-bottom-[2px]"} before:pointer-events-none before:absolute before:inset-x-1 before:h-0.5 before:rounded before:bg-sky-500`;
  const pins = usePins();
  const saveLayout = (next: SidebarLayout) => {
    if (next === layoutRef.current) return;
    layoutRef.current = next;
    setSetting("sidebarLayout", next);
  };
  const resetItem = {
    label: "Ripristina il menu predefinito…",
    hint: "Ordine, nomi, cartelle tue e nascosti",
    disabled: !sidebarLayout,
    onClick: () =>
      void (async () => {
        const folders = layoutRef.current.groups.filter((g) => g.custom).length;
        const items = layoutRef.current.items?.length ?? 0;
        const lost = [folders && `le tue cartelle (${folders})`, items && `le tue voci (${items})`].filter(Boolean).join(" e ");
        if (lost && !(await confirmDialog({ title: "Ripristinare il menu?", body: `Vengono eliminate ${lost}; gli strumenti tornano al loro posto e i nascosti tornano visibili.`, confirmLabel: "Ripristina", danger: true }))) return;
        setSetting("sidebarLayout", null);
      })(),
  };
  const iconOptions = [{ value: "", label: "Nessuna" }, ...Object.entries(FOLDER_ICONS).map(([value, [, label]]) => ({ value, label }))];
  const newFolder = async () => {
    const v = await formDialog({ title: "Nuova cartella", body: "Poi trascinaci dentro gli strumenti.", fields: [{ name: "label", label: "Nome", placeholder: "es. Clienti" }, { name: "icon", label: "Icona", value: "folder", options: iconOptions }], confirmLabel: "Crea" });
    if (!v?.label.trim()) return;
    const [next, id] = addFolder(layoutRef.current, v.label, v.icon);
    saveLayout(next);
    openFolder(id);
  };
  const renameFolder = async (g: SidebarFolder) => {
    const v = await formDialog({
      title: "Rinomina la cartella",
      body: g.custom ? undefined : `Vuoto: torna «${GROUP_LABELS[g.id]}».`,
      fields: [{ name: "label", label: "Nome", value: folderLabel(g) }, { name: "icon", label: "Icona", value: g.icon ?? "", options: iconOptions }],
    });
    if (v) saveLayout(editFolder(layoutRef.current, g.id, v.label === GROUP_LABELS[g.id] ? "" : v.label, v.icon));
  };
  const deleteFolder = async (g: SidebarFolder) => {
    if (g.tools.length && !(await confirmDialog({ title: `Eliminare «${folderLabel(g)}»?`, body: "Gli strumenti che contiene tornano in alto.", confirmLabel: "Elimina", danger: true }))) return;
    saveLayout(removeFolder(layoutRef.current, g.id));
  };
  /** A new shortcut in `group`, opened in sight. */
  const addShortcut = (item: Shortcut & { label: string; icon?: string }, group = "top") => {
    const [next, id] = addItem(layoutRef.current, item, group);
    if (!id) return;
    saveLayout(next);
    if (group !== "top") openFolder(group);
  };
  const [picker, setPicker] = useState<{ x: number; y: number; group: string } | null>(null);
  const pickQuery = async (group: string) => {
    const saved = await toolsApi.savedList(null).catch(() => []);
    if (!saved.length) return void confirmDialog({ title: "Nessuna query salvata", body: "Salva prima una query dall'editor SQL (⌘S), poi aggiungila qui." });
    const sqlRes = connections.filter((c) => isSql(c.kind));
    const resName = (id: string | null) => connections.find((c) => c.id === id)?.name;
    const v = await formDialog({
      title: "Query salvata nel menu",
      body: "Il clic apre la query nell'editor della risorsa, senza eseguirla.",
      fields: [
        { name: "q", label: "Query", value: saved[0].id, options: saved.map((q) => ({ value: q.id, label: q.connId ? `${q.name} · ${resName(q.connId) ?? "?"}` : q.name })) },
        { name: "conn", label: "Risorsa (per le query senza una risorsa)", value: sqlRes[0]?.id ?? "", options: sqlRes.map((c) => ({ value: c.id, label: c.name })) },
      ],
      confirmLabel: "Aggiungi",
    });
    const q = v && saved.find((x) => x.id === v.q);
    const connId = q?.connId ?? v?.conn;
    if (q && connId) addShortcut({ kind: "query", queryId: q.id, connId, label: q.name }, group);
  };
  const pickCommand = async (group: string) => {
    const ssh = servers.filter((x) => x.ssh);
    if (!ssh.length) return void confirmDialog({ title: "Nessun server SSH", body: "I comandi rapidi girano nel Terminale di un server con tunnel SSH." });
    const a = await formDialog({ title: "Comando rapido nel menu", fields: [{ name: "srv", label: "Server", value: (currentServer && ssh.some((x) => x.id === currentServer) ? currentServer : ssh[0].id) ?? "", options: ssh.map((x) => ({ value: x.id, label: x.name })) }], confirmLabel: "Avanti" });
    const srv = a && ssh.find((x) => x.id === a.srv);
    if (!srv) return;
    const cmds = await termApi.quickList(srv.id).catch(() => []);
    if (!cmds.length) return void confirmDialog({ title: "Nessun comando rapido", body: `Crea prima un comando rapido nel Terminale di ${srv.name} (⚡), poi aggiungilo qui.` });
    const b = await formDialog({
      title: `Comando rapido su ${srv.name}`,
      body: srv.production ? "Server di produzione: al clic Skipper chiede conferma prima di eseguire il comando." : "Il clic esegue il comando nel Terminale del server, come dal menu ⚡.",
      fields: [{ name: "c", label: "Comando", value: cmds[0].id, options: cmds.map((c) => ({ value: c.id, label: `${c.name} · ${c.command.slice(0, 50)}` })) }],
      confirmLabel: "Aggiungi",
    });
    const c = b && cmds.find((x) => x.id === b.c);
    if (c) addShortcut({ kind: "cmd", commandId: c.id, serverId: srv.id, label: `${c.name} · ${srv.name}` }, group);
  };
  const pickUrl = async (group: string) => {
    const v = await formDialog({ title: "Link nel menu", body: "Si apre nel browser. Per tenere un sito dentro Skipper usa le Pagine web.", fields: [{ name: "label", label: "Nome", placeholder: "es. Jira" }, { name: "url", label: "Indirizzo", placeholder: "https://…" }], confirmLabel: "Aggiungi" });
    if (!v) return;
    const url = cleanUrl(v.url);
    if (!url) return void confirmDialog({ title: "Indirizzo non valido", body: "Serve un indirizzo http o https." });
    addShortcut({ kind: "url", url, label: v.label.trim() || new URL(url).hostname, icon: "globe" }, group);
  };
  /** «Aggiungi una voce»: a shortcut of the user, at the end of `group`. */
  const addMenu = (group: string): MenuItem => ({
    label: "Aggiungi una voce",
    children: [
      { label: "Risorsa, sezione o pagina…", hint: "Come i Fissati: una risorsa, «Server · Log», una pagina web, una dashboard", disabled: !pins.api, onClick: () => setPicker({ x: menu?.x ?? 80, y: menu?.y ?? 80, group }) },
      { label: "Query salvata…", onClick: () => void pickQuery(group) },
      { label: "Comando rapido…", onClick: () => void pickCommand(group) },
      { label: "Link…", hint: "Un sito nel browser", onClick: () => void pickUrl(group) },
    ],
  });
  /** «Aggiungi al menu di sinistra» for what the «Fissati» can hold. */
  const addPaneItem = (target: string, label: string): MenuItem => ({ label: "Aggiungi al menu di sinistra", hint: "In fondo agli strumenti; poi trascinala dove vuoi", onClick: () => addShortcut({ kind: "pane", target, label }) });
  const choiceOf = (target: string) => pins.api?.choices.find((c) => c.id === target);
  /** Whether a shortcut still points at something. */
  const itemAlive = (it: SidebarItem) =>
    it.kind === "pane" ? !!choiceOf(it.target) : it.kind === "query" ? connections.some((c) => c.id === it.connId) : it.kind === "cmd" ? servers.some((x) => x.id === it.serverId) : true;
  const itemActive = (it: SidebarItem) => it.kind === "pane" && !!pins.api && pins.api.current === it.target && !tool;
  const runItem = async (it: SidebarItem) => {
    if (!itemAlive(it)) return void confirmDialog({ title: `«${it.label}» non c'è più`, body: "Ciò che apriva è stato eliminato. Toglila dal menu col tasto destro." });
    if (it.kind === "pane") return pins.api?.open(it.target, false);
    if (it.kind === "url") return void openUrl(it.url).catch(() => {});
    if (it.kind === "query") {
      const q = (await toolsApi.savedList(null).catch(() => [])).find((x) => x.id === it.queryId);
      if (!q) return void confirmDialog({ title: "Query non trovata", body: `La query salvata di «${it.label}» è stata eliminata.` });
      return navigate({ type: "query", connId: it.connId, sql: q.sql, title: q.name });
    }
    const srv = servers.find((x) => x.id === it.serverId)!;
    const c = (await termApi.quickList(srv.id).catch(() => [])).find((x) => x.id === it.commandId);
    if (!c) return void confirmDialog({ title: "Comando non trovato", body: `Il comando rapido di «${it.label}» è stato eliminato.` });
    // The Terminal's own path, as its ⚡ menu: parameters asked, {app} expanded, confirmation on production.
    navigate({ type: "terminal", connId: srv.id, command: c.command });
  };
  const renameItem = async (it: SidebarItem) => {
    const v = await formDialog({ title: "Rinomina la voce", fields: [{ name: "label", label: "Nome", value: it.label }, { name: "icon", label: "Icona", value: it.icon ?? "", options: [{ value: "", label: "Quella di ciò che apre" }, ...iconOptions.slice(1)] }] });
    if (v) saveLayout(editItem(layoutRef.current, it.id, v.label, v.icon));
  };
  const itemDetail = (it: SidebarItem) => {
    if (it.kind === "pane") return choiceOf(it.target) ? [choiceOf(it.target)!.label, choiceOf(it.target)!.detail].filter(Boolean).join(" · ") : "non c'è più";
    if (it.kind === "url") return it.url;
    if (it.kind === "query") return `query salvata su ${connections.find((c) => c.id === it.connId)?.name ?? "?"}`;
    const srv = servers.find((x) => x.id === it.serverId);
    return `comando rapido su ${srv?.name ?? "?"}${srv?.production ? " (produzione: chiede conferma)" : ""}`;
  };
  const itemMenu = (it: SidebarItem) => (e: React.MouseEvent) => {
    e.preventDefault();
    const g = toolGroup(layoutRef.current, it.id) ?? "top";
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: it.label },
        { label: "Apri", hint: itemDetail(it), onClick: () => void runItem(it) },
        ...(it.kind === "pane" && onSplit && itemAlive(it) ? [{ label: "Apri affiancata", hint: "A destra", onClick: () => pins.api?.open(it.target, true) }] : []),
        { label: "Rinomina…", hint: "Nome e icona", onClick: () => void renameItem(it) },
        { label: "Togli dal menu", onClick: () => saveLayout(removeItem(layoutRef.current, it.id)) },
        "sep",
        ...layoutItems(g),
      ],
    });
  };
  const itemIcon = (it: SidebarItem, cls: string) => {
    const I = it.icon ? FOLDER_ICONS[it.icon]?.[0] : null;
    if (I) return <I className={cls} />;
    if (it.kind === "pane") {
      const c = choiceOf(it.target);
      return c ? <ChoiceIcon c={c} className={cls} /> : <Folder className={cls} />;
    }
    const D = SHORTCUT_ICON[it.kind];
    return <D className={cls} />;
  };
  /** «Mostra nascosti»: a submenu with what is hidden, each shown again with a click. */
  const hiddenItem = (): MenuItem[] => {
    const L = layoutRef.current;
    const hid = L.hidden ?? [];
    if (!hid.length) return [];
    const name = (id: string) => TOOL_INFO[id]?.[1] ?? (L.groups.find((g) => g.id === id) ? `Cartella «${folderLabel(L.groups.find((g) => g.id === id)!)}»` : id);
    return [
      {
        label: `Mostra nascosti (${hid.length})`,
        children: [...hid.map((id) => ({ label: name(id), onClick: () => saveLayout(setHidden(layoutRef.current, id, false)) })), "sep", { label: "Mostra tutti", onClick: () => saveLayout(hid.reduce((l, id) => setHidden(l, id, false), layoutRef.current)) }],
      },
    ];
  };
  /** The common end of the menus of tools and folders. */
  const layoutItems = (group = "top"): MenuItem[] => [addMenu(group), { label: "Nuova cartella…", onClick: () => void newFolder() }, ...hiddenItem(), resetItem, "sep", { label: "Trascina strumenti e cartelle per riordinarli", disabled: true }];
  /** Right click on a folder: its own actions (`extra`, e.g. «Aggiungi pagina web…»), name, icon, hide, then the layout. */
  const groupMenu = (id: string) => (e: React.MouseEvent, extra: MenuItem[] = []) => {
    e.preventDefault();
    const g = layoutRef.current.groups.find((x) => x.id === id);
    if (!g) return;
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: folderLabel(g) },
        ...extra,
        ...(extra.length ? ["sep" as const] : []),
        { label: "Rinomina…", hint: "Nome e icona", onClick: () => void renameFolder(g) },
        g.custom ? { label: "Elimina la cartella…", onClick: () => void deleteFolder(g) } : { label: "Nascondi la cartella", hint: "La rimetti da «Mostra nascosti» nel menu col tasto destro", onClick: () => saveLayout(setHidden(layoutRef.current, g.id, true)) },
        "sep",
        ...layoutItems(isItemsFolder(g.id) ? "top" : g.id),
      ],
    });
  };
  /** Right click on the empty space of the tools: the layout's actions. */
  const areaMenu = (e: React.MouseEvent) => {
    // A tool, a folder or a shortcut has its own menu (it prevented the default first).
    if (e.defaultPrevented) return;
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY, items: [{ header: "Menu di sinistra" }, ...layoutItems()] });
  };
  const byServer = useMemo(() => {
    const m = new Map<string, ConnectionConfig[]>();
    for (const c of connections) m.set(c.serverId, [...(m.get(c.serverId) ?? []), c]);
    return m;
  }, [connections]);
  const resOf = (s: ServerConfig) => byServer.get(s.id) ?? [];
  const isOpenServer = (s: ServerConfig) => openIds.has(s.id) || resOf(s).some((r) => openIds.has(r.id));

  /** Drop target (spring-loaded) and context menu of a resource. */
  const resProps = (c: ConnectionConfig) => ({
    "data-drop-conn": c.id,
    "data-drop-spring": "",
    onContextMenu: (e: React.MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      setMenu({
        x: e.clientX,
        y: e.clientY,
        items: [
          { header: c.name },
          { label: openIds.has(c.id) ? "Apri" : "Avvia", onClick: () => onConnect(c.id) },
          ...(openIds.has(c.id) && props.onDisconnect ? [{ label: "Disconnetti", hint: "Chiude la connessione (e il tunnel SSH, se non serve ad altro)", onClick: () => props.onDisconnect!([c.id]) }] : []),
          { label: "Modifica…", onClick: () => props.onEditResource(c.id) },
          { label: "Duplica…", hint: "Stesse impostazioni e password, da salvare con un altro nome", onClick: () => props.onDuplicateResource(c.id) },
          ...(props.onToggleDefault
            ? [
                servers.find((s) => s.id === c.serverId)?.defaultResource === c.id
                  ? { label: "Non più predefinita", onClick: () => props.onToggleDefault!(c.id) }
                  : { label: "Imposta come predefinita", hint: "Si apre con doppio clic sul server", onClick: () => props.onToggleDefault!(c.id) },
              ]
            : []),
          ...(props.onToggleAgents && !isFiles(c.kind) && servers.find((s) => s.id === c.serverId)?.agents
            ? [
                agentsAllowed(c)
                  ? { label: "Escludi dagli agenti", hint: "Gli agenti avviati sul server non la vedranno (es. il database di un fornitore)", onClick: () => props.onToggleAgents!(c.id) }
                  : { label: "Rendi disponibile agli agenti", hint: "In sola lettura, con il mascheramento impostato", onClick: () => props.onToggleAgents!(c.id) },
              ]
            : []),
          "sep",
          ...(onSplit ? [{ label: "Apri affiancata", hint: c.id === selectedId ? "Una seconda volta, a destra" : "A destra di quella corrente", onClick: () => onSplit(c.id) }] : []),
          pinMenuItem(pins, c.id),
          addPaneItem(c.id, c.name),
          {
            label: "Importa tabelle da altra connessione…",
            disabled: !supports(c.kind, "copy"),
            onClick: () => openQuickCopy({ source: {}, target: { connId: c.id }, pick: "source" }),
          },
          ...(isDesktop(c.kind)
            ? []
            : [
                mon?.watched.includes(c.id)
                  ? { label: "Smetti di monitorare", onClick: () => void setWatched(c.id, false) }
                  : { label: "Monitora", hint: "Controlli in background e notifiche", onClick: () => void setWatched(c.id, true) },
              ]),
        ],
      });
    },
  });
  /** «Avvia agente» in the server's menu: the agents of the Terminale's «Agente» button, without
   *  looking for them on the server (the menu opens at once), or the form when the access is off. */
  const agentItems = (s: ServerConfig): MenuItem[] => {
    if (!s.agents) return [{ label: "Avvia agente…", hint: "Da abilitare nel modulo del server: Accesso degli agenti", onClick: () => props.onEditServer(s.id, "agents") }];
    const run = (what: string, p: Promise<unknown>) => void p.catch((e) => notify(`${what}: ${toAppError(e).message}`, "err"));
    const onServer = async (agent: string) => {
      const l = await launchOnServer(serverConn(s), agent);
      if (l) navigate({ type: "terminal", connId: s.id, command: l.command, agentSession: l.id, title: agentTabTitle(s.name) });
    };
    return [
      {
        label: "Avvia agente",
        children: [
          { header: "Su questo Mac" },
          { label: "Claude Code del Mac", hint: "Gira su questo Mac e raggiunge il server tramite Skipper: i comandi che non sono letture li approvi tu", onClick: () => run("Claude Code del Mac", startOnMac(serverConn(s), !!braveOn(brave, s.id))) },
          "sep",
          { header: "Sul server · sola lettura" },
          ...SERVER_AGENTS.map((a) => ({ key: a, label: AGENT_NAMES[a], hint: "Deve essere installato sul server: versioni e installazione nel pulsante Agente del Terminale", onClick: () => run(AGENT_NAMES[a], onServer(a)) })),
          "sep",
          { label: "Nuova indagine…", hint: "La mail e gli screenshot del cliente: l'agente parte con il brief già pronto", onClick: () => openInvestigation({ serverId: s.id }) },
        ],
      },
    ];
  };
  /** «Modalità brave» in the server's menu: the window, the quick actions while sudo is on, or
   *  the form at «Modalità brave» when it isn't enabled for the server. */
  const braveItems = (s: ServerConfig): MenuItem[] => {
    const b = braveOn(brave, s.id);
    const enabled = !!(s.agents && s.brave);
    if (!enabled && !b) return [{ label: "Modalità brave…", hint: "Da abilitare nel modulo del server (serve l'accesso degli agenti)", onClick: () => props.onEditServer(s.id, "brave") }];
    const at = b ? new Date(b.until).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" }) : "";
    const mine = brave.mine[s.id];
    if (b?.mine && mine) {
      const run = (what: string, p: Promise<unknown>) => void p.catch((e) => notify(`${what}: ${toAppError(e).message}`, "err"));
      return [
        {
          label: `Brave attivo fino alle ${at}`,
          hint: b.services ? "solo servizi" : "sudo senza password",
          children: [
            { label: "Revoca ora", onClick: () => run("Revoca", braveApi.disable(s.id).then(() => offerReport(s.id))) },
            { label: "+15 min", onClick: () => run("Prolunga", extendGrant(mine, 15)) },
            { label: "+30 min", onClick: () => run("Prolunga", extendGrant(mine, 30)) },
            "sep",
            { label: "Avvia Claude Code del Mac", hint: "Con sudo senza password attivo", onClick: () => run("Claude Code del Mac", startOnMac(serverConn(s), true)) },
            { label: "Rapporto d'intervento…", onClick: () => openBraveReport(s.id) },
            { label: "Apri la finestra Brave…", onClick: () => openBrave(s.id) },
          ],
        },
      ];
    }
    return [
      ...(b ? [{ label: `Brave acceso da ${b.by ?? "un collega"} fino alle ${at}`, disabled: true }] : []),
      { label: "Modalità brave…", hint: enabled ? "sudo senza password a tempo, per le emergenze" : "Da abilitare nel modulo del server", onClick: () => (enabled ? openBrave(s.id) : props.onEditServer(s.id, "brave")) },
    ];
  };
  /** Context menu of a server. */
  const serverMenu = (s: ServerConfig) => (e: React.MouseEvent) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: s.name },
        { label: "Panoramica", onClick: () => props.onServerTool(s.id, "home") },
        ...(s.ssh ? [...agentItems(s), ...braveItems(s)] : []),
        ...(tunnelsOn.some((t) => t.serverId === s.id)
          ? [
              {
                label: `Spegni i tunnel (${tunnelsOn.filter((t) => t.serverId === s.id).length})`,
                hint: tunnelsOn.filter((t) => t.serverId === s.id).map((t) => t.label).join(", "),
                onClick: () => void tunnelApi.stopAll(s.id),
              },
            ]
          : []),
        ...(props.onCloseServer && (isOpenServer(s) || tunnelsOn.some((t) => t.serverId === s.id))
          ? [
              {
                label: "Chiudi tutto",
                hint: [
                  ...resOf(s).filter((r) => openIds.has(r.id)).map((r) => r.name),
                  ...(openIds.has(s.id) ? ["Terminale"] : []),
                  ...(tunnelsOn.some((t) => t.serverId === s.id) ? [`tunnel (${tunnelsOn.filter((t) => t.serverId === s.id).length})`] : []),
                ].join(", ") || "Terminale, File e strumenti aperti",
                onClick: () => props.onCloseServer!(s.id),
              },
            ]
          : []),
        ...(s.ssh ? maintenanceItems(mon, s.id, s.name) : []),
        { label: "Aggiungi risorsa…", hint: "Database, Redis o S3 raggiungibili da questo server", onClick: () => props.onNewResource(s.id) },
        { label: "Modifica server…", onClick: () => props.onEditServer(s.id) },
        { label: "Duplica server…", hint: "Stesso tunnel SSH, senza risorse", onClick: () => props.onDuplicateServer(s.id) },
        ...(s.ssh
          ? [
              "sep" as const,
              { label: "File", hint: serverTarget(s), onClick: () => props.onServerTool(s.id, "files") },
              { label: "Terminale", hint: serverTarget(s), onClick: () => props.onServerTool(s.id, "terminal") },
              { label: "Host", hint: "carico, servizi, grafici dal vivo", onClick: () => props.onServerTool(s.id, "host") },
              ...(hasLaravel(s, resOf(s)) ? [{ label: "Laravel", hint: "stato, code, migrazioni, Artisan", onClick: () => props.onServerTool(s.id, "laravel") }] : []),
              { label: "Log", hint: "errori Laravel, ricerca, nginx", onClick: () => props.onServerTool(s.id, "logs") },
              ...(dockerOn[s.id]?.installed ? [{ label: "Docker", hint: "container, log, azioni", onClick: () => props.onServerTool(s.id, "docker") }] : []),
              { label: "Tunnel", hint: (s.tunnels?.length ?? 0) > 0 ? `${s.tunnels!.length} device della rete del cliente` : "device della rete del cliente", onClick: () => props.onServerTool(s.id, "tunnels") },
            ]
          : ["sep" as const]),
        { label: "Timeline", hint: "cosa è successo e quando", onClick: () => props.onServerTool(s.id, "timeline") },
        { label: "API", hint: s.ssh ? "Chiamate HTTP tramite il server" : "Chiamate HTTP da questo computer", onClick: () => props.onServerTool(s.id, "api") },
        ...(onSplit
          ? [
              "sep" as const,
              {
                label: "Apri affiancato",
                hint: s.id === currentServer ? "Una seconda volta, a destra" : "A destra",
                children: [
                  ...(
                    [
                      ...(s.ssh
                        ? ([["terminal", "Terminale"], ["files", "File"], ["host", "Host"], ...(hasLaravel(s, resOf(s)) ? ([["laravel", "Laravel"]] as const) : []), ["logs", "Log"], ...(dockerOn[s.id]?.installed ? ([["docker", "Docker"]] as const) : []), ["tunnels", "Tunnel"]] as const)
                        : []),
                      ["timeline", "Timeline"],
                      ["api", "API"],
                      ["home", "Panoramica"],
                    ] as const
                  ).map(([sec, label]) => ({ label, onClick: () => onSplit(`${s.id}#${sec}`) })),
                ],
              },
            ]
          : []),
        {
          label: "Fissa in alto",
          hint: "Accanto ad «Affianca», nell'intestazione in alto",
          children: [
            ...(s.ssh ? ([["terminal", "Terminale"], ["files", "File"], ["host", "Host"], ...(hasLaravel(s, resOf(s)) ? ([["laravel", "Laravel"]] as const) : []), ["logs", "Log"], ["docker", "Docker"], ["tunnels", "Tunnel"]] as const) : []),
            ["timeline", "Timeline"] as const,
            ["api", "API"] as const,
            ["home", "Panoramica"] as const,
          ].map(([sec, label]) => {
            const id = `${s.id}#${sec}`;
            const on = pins.has(id);
            return { label: on ? `✓ ${label}` : label, hint: on ? "Clic per toglierlo" : undefined, disabled: !on && pins.full, onClick: () => pins.toggle(id) };
          }),
        },
        {
          label: "Aggiungi al menu di sinistra",
          hint: "In fondo agli strumenti; poi trascinala dove vuoi",
          children: [
            ...(s.ssh ? ([["terminal", "Terminale"], ["files", "File"], ["host", "Host"], ...(hasLaravel(s, resOf(s)) ? ([["laravel", "Laravel"]] as const) : []), ["logs", "Log"], ["docker", "Docker"], ["tunnels", "Tunnel"]] as const) : []),
            ["timeline", "Timeline"] as const,
            ["api", "API"] as const,
            ["home", "Panoramica"] as const,
          ].map(([sec, label]) => ({ label, onClick: () => addShortcut({ kind: "pane", target: `${s.id}#${sec}`, label: `${s.name} · ${label}` }) })),
        },
        "sep",
        { label: "Nuovo server in questo workspace…", onClick: () => props.onNewServer(s.group) },
      ],
    });
  };
  const menuEl = (
    <>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {picker && pins.api && (
        <SplitPicker
          mode="menu"
          x={picker.x}
          y={picker.y}
          pct={50}
          choices={pins.api.choices}
          onPick={(id) => {
            const c = choiceOf(id);
            if (c) addShortcut({ kind: "pane", target: id, label: c.label }, picker.group);
            setPicker(null);
          }}
          onClose={() => setPicker(null)}
        />
      )}
    </>
  );
  /** Right click on a tool: «Apri affiancato» for those that can go side by side (Questo Mac too), the order. */
  const toolMenu = (id: string, label: string) => (e: React.MouseEvent) => {
    e.preventDefault();
    const split = onSplit && (id === "local" || isSplitTool(id)) && tool !== id;
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: label },
        { label: "Apri", onClick: () => onTool(id as ToolId) },
        ...(split ? [{ label: "Apri affiancato", hint: "A destra", onClick: () => onSplit(id === "local" ? "local" : toolPane(id as SplitTool)) }] : []),
        ...(id === "local" || isSplitTool(id) ? [pinMenuItem(pins, id === "local" ? "local" : toolPane(id as SplitTool))] : []),
        "sep",
        { label: "Nascondi dal menu", hint: "Resta raggiungibile con ⌘K; la rimetti da «Mostra nascosti»", onClick: () => saveLayout(setHidden(layoutRef.current, id, true)) },
        ...layoutItems(toolGroup(layoutRef.current, id) ?? "top"),
      ],
    });
  };
  const needle = q.trim().toLowerCase();
  // The list of servers as the user wants it (lib/serverList): order, hidden workspaces, filter, rows.
  const { sidebarServers } = useSettings();
  const sl = useMemo(() => normalizePrefs(sidebarServers), [sidebarServers]);
  const slRef = useRef<ServerListPrefs>(sl);
  slRef.current = sl;
  const saveSl = (next: ServerListPrefs) => {
    if (next === slRef.current) return;
    slRef.current = next;
    setSetting("sidebarServers", next);
  };
  // «Ultimi usati»: the order follows the recent list, written by App after a server is opened.
  const [recentGen, setRecentGen] = useState(0);
  useEffect(() => {
    if (sl.sort !== "recent") return;
    const bump = () => setRecentGen((n) => n + 1);
    window.addEventListener(RECENT_CHANGED, bump);
    return () => window.removeEventListener(RECENT_CHANGED, bump);
  }, [sl.sort]);
  const tags = useMemo(() => [...new Set([...servers.flatMap((s) => s.tags), ...connections.flatMap((c) => c.tags)])].sort((a, b) => a.localeCompare(b)), [servers, connections]);
  /** Workspaces hidden and not shown now (for the hint at the bottom). */
  const [groups, hiddenNow] = useMemo((): [[string, { server: ServerConfig; resources: ConnectionConfig[] }[]][], number] => {
    const match = (xs: (string | undefined | null)[]) => xs.some((x) => (x ?? "").toLowerCase().includes(needle));
    const map = new Map<string, { server: ServerConfig; resources: ConnectionConfig[] }[]>();
    for (const s of servers) {
      const res = byServer.get(s.id) ?? [];
      const own = !needle || match([s.name, s.group, s.ssh?.host, ...s.tags]);
      const hits = own ? res : res.filter((c) => match([c.name, c.host, c.database, ...c.tags]));
      if (!own && !hits.length) continue;
      if (sl.filter) {
        const level = maintenanceOf(mon, s.id) ? null : worstLevel(mon, [s.id, ...res.map((r) => r.id)]);
        const facts = { production: !!s.production || res.some((c) => c.production), open: openIds.has(s.id) || res.some((r) => openIds.has(r.id)), alert: level === "bad" || level === "warn", tags: [...s.tags, ...res.flatMap((c) => c.tags)] };
        if (!passesFilter(sl.filter, facts)) continue;
      }
      const g = s.group || NO_GROUP;
      map.set(g, [...(map.get(g) ?? []), { server: s, resources: hits }]);
    }
    const recent = sl.sort === "recent" ? loadRecent() : [];
    const names = orderGroups([...map.keys()], sl);
    const shown = names.filter((g) => groupShown(sl, g, !!needle));
    return [
      shown.map((g) => {
        const items = map.get(g)!;
        const order = orderServers(items.map((i) => i.server), sl, recent, (id) => (byServer.get(id) ?? []).map((c) => c.id));
        return [g, order.map((s) => items.find((i) => i.server === s)!)];
      }),
      names.length - shown.length,
    ];
  }, [servers, byServer, needle, sl, mon, openIds, recentGen]);

  // Workspaces and servers (with «A mano») dragged in the list, as the tools at the top.
  const slDrag = useRef<{ kind: "ws" | "srv"; id: string; group: string; y0: number; moved: boolean; before: string | null | undefined } | null>(null);
  const [slMark, setSlMark] = useState<{ at: string; pos: "before" | "after" } | null>(null);
  const groupsRef = useRef(groups);
  groupsRef.current = groups;
  const startSlDrag = (e: React.PointerEvent, kind: "ws" | "srv", id: string, group: string) => {
    // Searching or filtering only part of the list is shown: its order would push the rest to the end.
    if (e.button !== 0 || needle || slRef.current.filter) return;
    if (kind === "srv" && slRef.current.sort !== "manual") return;
    slDrag.current = { kind, id, group, y0: e.clientY, moved: false, before: undefined };
    const move = (ev: PointerEvent) => {
      const d = slDrag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientY - d.y0) < 5) return;
      d.moved = true;
      setSbDragging(d.id);
      const el = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>(d.kind === "ws" ? "[data-sl-ws]" : `[data-sl-grp="${CSS.escape(d.group)}"] [data-sl-srv]`);
      const over = el ? (d.kind === "ws" ? el.dataset.slWs! : el.dataset.slSrv!) : null;
      if (!el || !over || over === d.id) {
        d.before = undefined;
        setSlMark(null);
        return;
      }
      const r = el.getBoundingClientRect();
      const after = ev.clientY > r.top + r.height / 2;
      const list = d.kind === "ws" ? groupsRef.current.map(([g]) => g) : (groupsRef.current.find(([g]) => g === d.group)?.[1] ?? []).map((i) => i.server.id);
      const rest = list.filter((x) => x !== d.id);
      d.before = after ? (rest[rest.indexOf(over) + 1] ?? null) : over;
      setSlMark((cur) => (cur?.at === over && cur.pos === (after ? "after" : "before") ? cur : { at: over, pos: after ? "after" : "before" }));
    };
    const end = (apply: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", esc, true);
      const d = slDrag.current;
      if (apply && d?.moved && d.before !== undefined) {
        if (d.kind === "ws") saveSl(placeGroupName(slRef.current, groupsRef.current.map(([g]) => g), d.id, d.before));
        else saveSl(placeServer(slRef.current, (groupsRef.current.find(([g]) => g === d.group)?.[1] ?? []).map((i) => i.server.id), d.id, d.before));
      }
      setSbDragging(null);
      setSlMark(null);
      if (d?.moved) setTimeout(() => (slDrag.current = null), 0);
      else slDrag.current = null;
    };
    const up = () => end(true);
    const esc = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape" || !slDrag.current?.moved) return;
      ev.preventDefault();
      ev.stopPropagation();
      end(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("keydown", esc, true);
  };
  const slClicked = () => !slDrag.current?.moved;
  const slMarkCls = (at: string) =>
    slMark?.at !== at ? "" : `relative ${slMark.pos === "before" ? "before:-top-[2px]" : "before:-bottom-[2px]"} before:pointer-events-none before:absolute before:inset-x-1 before:h-0.5 before:rounded before:bg-sky-500`;
  const check = (on: boolean, label: string) => (on ? `✓ ${label}` : label);
  /** «Elenco dei server»: filter, order, rows, hidden workspaces. */
  const listItems = (): MenuItem[] => {
    const p = slRef.current;
    const setFilter = (filter: ServerFilter | null) => saveSl({ ...p, filter });
    const same = (f: ServerFilter) => JSON.stringify(p.filter) === JSON.stringify(f);
    const sorts: [ServerSort, string, string][] = [
      ["name", "Per nome", "A→Z, i numeri in ordine (web 2 prima di web 10)"],
      ["recent", "Ultimi usati", "Prima i server (e le risorse) aperti di recente"],
      ["manual", "A mano", "Trascina i server per metterli in ordine"],
    ];
    const bits: [keyof ServerListPrefs["row"], string][] = [
      ["kind", "Tipo di risorsa (MySQL, Redis…)"],
      ["count", "Numero di risorse"],
      ["team", "Icona «condiviso con il team»"],
      ["lock", "Lucchetto della sola lettura"],
    ];
    return [
      {
        label: p.filter ? `Mostra: ${filterLabel(p.filter)}` : "Mostra: tutti",
        children: [
          { label: check(!p.filter, "Tutti i server"), onClick: () => setFilter(null) },
          "sep",
          ...(["prod", "open", "alert"] as const).map((k) => ({ label: check(same({ kind: k }), filterLabel({ kind: k })), onClick: () => setFilter({ kind: k }) })),
          ...(tags.length ? ["sep" as const, { header: "Tag" }, ...tags.map((t) => ({ label: check(same({ kind: "tag", tag: t }), t), onClick: () => setFilter({ kind: "tag", tag: t }) }))] : []),
        ],
      },
      { label: `Ordina: ${sorts.find((x) => x[0] === p.sort)![1]}`, children: sorts.map(([k, label, hint]) => ({ label: check(p.sort === k, label), hint, onClick: () => saveSl({ ...p, sort: k }) })) },
      { label: check(p.compact, "Righe compatte"), onClick: () => saveSl({ ...p, compact: !p.compact }) },
      { label: "Sulla riga", children: bits.map(([k, label]) => ({ label: check(p.row[k], label), onClick: () => saveSl({ ...p, row: { ...p.row, [k]: !p.row[k] } }) })) },
      ...(p.hiddenGroups.length
        ? [
            {
              label: `Workspace nascosti (${p.hiddenGroups.length})`,
              children: [
                { label: check(p.showHidden, "Mostrali comunque (attenuati)"), onClick: () => saveSl({ ...p, showHidden: !p.showHidden }) },
                "sep" as const,
                ...p.hiddenGroups.map((g) => ({ label: `Rimetti «${g}»`, onClick: () => saveSl(toggleHiddenGroup(slRef.current, g)) })),
              ],
            },
          ]
        : []),
      "sep",
      { label: "Ordine dei workspace per nome", disabled: !p.groupOrder.length, onClick: () => saveSl({ ...p, groupOrder: [] }) },
      { label: "Trascina i workspace per riordinarli", disabled: true },
    ];
  };
  const listMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setMenu({ x: r.left, y: r.bottom + 4, items: [{ header: "Elenco dei server" }, ...listItems(), "sep", { header: "Strumenti in alto" }, addMenu("top"), ...hiddenItem(), resetItem] });
  };
  /** Right click on a workspace: hide it, add a server, the list's options. */
  const wsMenu = (g: string) => (e: React.MouseEvent) => {
    e.preventDefault();
    const hidden = slRef.current.hiddenGroups.includes(g);
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: g },
        { label: `Nuovo server in ${g}…`, onClick: () => props.onNewServer(g === NO_GROUP ? "" : g) },
        hidden ? { label: "Non nascondere più", onClick: () => saveSl(toggleHiddenGroup(slRef.current, g)) } : { label: "Nascondi il workspace", hint: "Per esempio un cliente chiuso: la ricerca lo trova comunque", onClick: () => saveSl(toggleHiddenGroup(slRef.current, g)) },
        "sep",
        ...listItems(),
      ],
    });
  };

  /** A tool of the top of the sidebar (`nested`: inside a folder). Dragged to reorder. */
  const toolButton = (id: string, nested: boolean) => {
    if (isShortcut(id)) {
      const it = itemOf(layout, id);
      if (!it) return null;
      const alive = itemAlive(it);
      const active = itemActive(it);
      return (
        <button
          key={id}
          data-sb-tool={id}
          data-sb-item={it.kind}
          title={`${it.label} · ${itemDetail(it)} · trascina per spostarla`}
          className={`flex items-center gap-2 rounded-md py-1 pr-2 text-left ${nested ? "pl-5" : "pl-2"} ${active ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${alive ? "" : "line-through opacity-50"} ${dragRing(id)} ${markCls(id)}`}
          onPointerDown={(e) => startDrag(e, "tool", id)}
          onClick={() => dragClicked() && void runItem(it)}
          onContextMenu={itemMenu(it)}
        >
          {itemIcon(it, "size-3.5 shrink-0 opacity-70")}
          <span className="truncate">{it.label}</span>
        </button>
      );
    }
    const [Icon, label] = TOOL_INFO[id];
    return (
      <button
        key={id}
        data-sb-tool={id}
        className={`flex items-center gap-2 rounded-md py-1 pr-2 text-left ${nested ? "pl-5" : "pl-2"} ${tool === id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${dragRing(id)} ${markCls(id)}`}
        onPointerDown={(e) => startDrag(e, "tool", id)}
        onClick={() => dragClicked() && onTool(id as ToolId)}
        onContextMenu={toolMenu(id, label)}
      >
        <span className="relative">
          <Icon className="size-3.5 opacity-70" />
          {id === "dashboard" && alerting && <span className="absolute -top-1 -right-1 size-1.5 rounded-full bg-red-600" data-alert-dot aria-hidden />}
        </span>{" "}
        {label}
        {id === "assistance" && waitingAll > 0 && (
          <span className="ml-auto rounded-full bg-violet-600 px-1.5 text-[10px] leading-4 font-semibold text-white tabular-nums" title="Richieste di assistenza in attesa" data-assistance-count>
            {waitingAll > 99 ? "99+" : waitingAll}
          </span>
        )}
        {id === "news" && freshNews > 0 && tool !== "news" && (
          <span className="ml-auto rounded-full bg-sky-600 px-1.5 text-[10px] leading-4 font-semibold text-white tabular-nums" title="Notizie arrivate dall'ultima volta che hai aperto Notizie" data-news-count>
            {freshNews > 99 ? "99+" : freshNews}
          </span>
        )}
      </button>
    );
  };

  if (collapsed) {
    // Narrow rail: tools plus the servers in use (and the current one); while dragging data,
    // every SQL resource, so any can receive the drop.
    const rail = servers.filter((s) => isOpenServer(s) || s.id === currentServer);
    const dropRes = drag ? connections.filter((c) => supports(c.kind, "copy")) : [];
    return (
      <aside className="flex h-full w-11 shrink-0 flex-col items-center gap-1 border-r border-zinc-200 bg-zinc-100/60 py-2 dark:border-zinc-800 dark:bg-zinc-900/60">
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 disabled:opacity-40 disabled:hover:bg-transparent dark:hover:bg-zinc-800" title="Indietro (schermata precedente)" disabled={!canBack} onClick={onBack}>
          <ArrowLeft className="size-4" />
        </button>
        <button className="rounded-md p-1.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Mostra server (⌘B)" onClick={onToggle}>
          <PanelLeftOpen className="size-4" />
        </button>
        <button className="rounded-md p-1.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Nuovo server" onClick={onNew}>
          <Plus className="size-4" />
        </button>
        <div className="my-1 w-6 border-t border-zinc-300 dark:border-zinc-700" />
        {[{ id: "top", tools: visible(layout.top) } as SidebarFolder, ...shownGroups.map((g) => ({ ...g, tools: visible(g.tools) }))].map((g, i) =>
          g.id === WEB_GROUP ? (
            <WebPagesSection key={g.id} rail current={webPage} open={openWebPages} servers={servers} onOpen={onWebPage} onSplit={onSplit} />
          ) : g.id === MCP_GROUP ? (
            <McpSection key={g.id} rail current={mcpCurrent} onSplit={onSplit} />
          ) : (
            g.tools.length > 0 && (
              <div key={g.id} className="flex flex-col items-center gap-1">
                {i > 0 && <div className="my-0.5 w-4 border-t border-zinc-300 dark:border-zinc-700" title={folderLabel(g)} />}
                {g.tools.map((id) => {
                  const it = isShortcut(id) ? itemOf(layout, id) : undefined;
                  if (it)
                    return (
                      <button
                        key={id}
                        title={`${it.label} · ${itemDetail(it)}`}
                        className={`relative rounded-md p-1.5 ${itemActive(it) ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${itemAlive(it) ? "" : "opacity-40"}`}
                        onClick={() => void runItem(it)}
                        onContextMenu={itemMenu(it)}
                      >
                        {itemIcon(it, "size-4")}
                      </button>
                    );
                  if (isShortcut(id)) return null;
                  const [Icon, label] = TOOL_INFO[id];
                  return (
                    <button
                      key={id}
                      title={g.id !== "top" ? `${label} · ${folderLabel(g)}` : label}
                      className={`relative rounded-md p-1.5 ${tool === id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
                      onClick={() => onTool(id as ToolId)}
                      onContextMenu={toolMenu(id, label)}
                    >
                      <Icon className="size-4" />
                      {dot(id)}
                    </button>
                  );
                })}
              </div>
            )
          ),
        )}
        <div className="my-1 w-6 border-t border-zinc-300 dark:border-zinc-700" />
        <div className="flex min-h-0 flex-1 flex-col items-center gap-1 overflow-y-auto">
          {rail.map((s) => (
            <button
              key={s.id}
              title={`${s.name}${s.group && s.group !== s.name ? ` — ${s.group}` : ""} · ${serverTarget(s)}${s.production ? " · PRODUZIONE" : ""}${s.share ? " · condiviso con il team" : ""}`}
              onClick={() => onSelect(s.id)}
              onDoubleClick={() => onConnect(s.id)}
              onContextMenu={serverMenu(s)}
              className={`relative flex size-8 shrink-0 items-center justify-center rounded-md text-xs font-bold ${
                currentServer === s.id ? "bg-sky-600 text-white" : "bg-white hover:bg-zinc-200 dark:bg-zinc-800 dark:hover:bg-zinc-700"
              }`}
            >
              {s.name.trim().charAt(0).toUpperCase() || "?"}
              <span className={`absolute top-0.5 left-0.5 size-1.5 rounded-full ${currentServer === s.id ? "ring-1 ring-white" : ""}`} style={{ background: serverDot(s) }} />
              {isOpenServer(s) && <span className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-emerald-500" />}
              {braveOn(brave, s.id) && (
                <span
                  role="button"
                  className="absolute -right-0.5 -bottom-0.5 rounded-full bg-red-600 p-px text-white"
                  title={`${braveTitle(braveOn(brave, s.id)!)} · clic per la finestra Brave`}
                  onClick={(e) => {
                    e.stopPropagation();
                    openBrave(s.id);
                  }}
                >
                  <Flame className="brave-flicker size-2.5" />
                </span>
              )}
            </button>
          ))}
          {dropRes.map((c) => (
            <button
              key={c.id}
              title={`${c.name} (${KIND_LABEL[c.kind]})`}
              onClick={() => onSelect(c.id)}
              {...resProps(c)}
              className={`relative flex size-8 shrink-0 items-center justify-center rounded-md bg-white text-xs dark:bg-zinc-800 ${dropClass(drag, { connId: c.id }, c.production)}`}
            >
              <KindIcon kind={c.kind} className="size-3.5" />
            </button>
          ))}
        </div>
        {newVersion && (
          <button className="rounded-md p-1.5 text-emerald-600 hover:bg-zinc-200 dark:hover:bg-zinc-800" title={`Skipper ${newVersion} disponibile`} onClick={() => setUpdOpen(true)}>
            <Download className="size-4" />
          </button>
        )}
        {updModal}
        <button
          className="relative rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"
          title={`${teamInfo.text}${team.error ? `: ${team.error}` : ""}`}
          onClick={() => setTeamOpen(true)}
        >
          <Users className="size-4" />
          {teamInfo.tone !== "idle" && <span className={`absolute top-0.5 right-0.5 size-1.5 rounded-full ${teamInfo.tone === "warn" ? "bg-amber-500" : "bg-emerald-500"}`} />}
        </button>
        {teamModal}
        {menuEl}
        <ThemeCycle />
        {aiEnabled && (
          <button className="rounded-md p-1.5 text-violet-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Assistente (⌘J)" onClick={toggleChat}>
            <Sparkles className="size-4" />
          </button>
        )}
        <button className={`rounded-md p-1.5 ${tool === "settings" ? "bg-sky-600 text-white" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} title="Impostazioni (⌘,)" onClick={() => onTool("settings")}>
          <Settings className="size-4" />
        </button>
        <button
          className={`relative rounded-md p-1.5 ${tool === "help" ? "bg-sky-600 text-white" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
          title={unseen ? `Aggiornato alla v${__APP_VERSION__}: vedi le novità` : `Guida (F1) · Skipper v${__APP_VERSION__}`}
          onClick={() => (unseen ? showNotes() : onTool("help"))}
        >
          <BookOpen className="size-4" />
          {unseen && <span className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-sky-500" />}
        </button>
      </aside>
    );
  }

  return (
    <aside className="relative flex h-full shrink-0 flex-col border-r border-zinc-200 bg-zinc-100/60 dark:border-zinc-800 dark:bg-zinc-900/60" style={{ width: pane.width }}>
      {pane.handle}
      <div className="flex items-center gap-2 p-2">
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 disabled:opacity-40 disabled:hover:bg-transparent dark:hover:bg-zinc-800" title="Indietro (schermata precedente)" disabled={!canBack} onClick={onBack}>
          <ArrowLeft className="size-4" />
        </button>
        <div className="relative flex-1">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field pr-7 pl-7" placeholder="Cerca…" value={q} onChange={(e) => setQ(e.target.value)} />
          <button
            className={`absolute top-1/2 right-1 -translate-y-1/2 rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700 ${sl.filter ? "text-sky-600" : "text-zinc-400"}`}
            title="Elenco dei server: filtro, ordine, righe, workspace nascosti"
            onClick={listMenu}
            onContextMenu={listMenu}
          >
            <SlidersHorizontal className="size-3.5" />
            {sl.filter && <span className="absolute top-0 right-0 size-1.5 rounded-full bg-sky-500" />}
          </button>
        </div>
        <button className="btn px-2" title="Nuovo server (tunnel SSH o questo computer), poi le sue risorse" onClick={onNew}>
          <Plus className="size-4" />
        </button>

        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Nascondi server (⌘B)" onClick={onToggle}>
          <PanelLeftClose className="size-4" />
        </button>
      </div>
      <div className="flex flex-col gap-0.5 border-b border-zinc-200 px-2 pb-2 dark:border-zinc-800" onContextMenu={areaMenu}>
        {/* Tools and folders: dragged to reorder them, also from a folder to another. */}
        <div data-sb-group="top" className={`flex flex-col gap-0.5 rounded-md pb-1 ${markCls("grp:top")}`}>
          {visible(layout.top).map((id) => toolButton(id, false))}
        </div>
        {shownGroups.map((g) => {
          if (g.id === MCP_GROUP)
            return (
              <div key={g.id} data-sb-group={g.id} className={`rounded-md ${dragRing(g.id)} ${markCls(`grp:${g.id}`)}`}>
                <McpSection current={mcpCurrent} onSplit={onSplit} header={{ onPointerDown: (e) => startDrag(e, "group", g.id), onContextMenu: groupMenu(g.id), clicked: dragClicked, label: g.label, icon: folderIcon(g) }} />
              </div>
            );
          if (g.id === WEB_GROUP)
            return (
              <div key={g.id} data-sb-group={g.id} className={`rounded-md ${dragRing(g.id)} ${markCls(`grp:${g.id}`)}`}>
                <WebPagesSection
                  current={webPage}
                  open={openWebPages}
                  servers={servers}
                  onOpen={onWebPage}
                  onSplit={onSplit}
                  header={{ onPointerDown: (e) => startDrag(e, "group", g.id), onContextMenu: groupMenu(g.id), clicked: dragClicked, label: g.label, icon: folderIcon(g) }}
                />
              </div>
            );
          const open = !!folders[g.id];
          const tools = visible(g.tools);
          const shown = open ? tools : tools.filter((id) => id === tool);
          return (
            <div key={g.id} data-sb-group={g.id} className={`flex flex-col gap-0.5 rounded-md ${dragRing(g.id)} ${markCls(`grp:${g.id}`)}`}>
              <button
                className={`flex items-center gap-1.5 rounded-md px-2 pt-1.5 pb-0.5 text-left text-[11px] font-semibold tracking-wide text-zinc-500 uppercase hover:text-zinc-800 dark:hover:text-zinc-200 ${markCls(`hdr:${g.id}`)}`}
                title={`${open ? "Chiudi la cartella" : tools.map((id) => TOOL_INFO[id]?.[1] ?? itemOf(layout, id)?.label).join(" · ") || "Cartella vuota"} · trascina per spostarla`}
                aria-expanded={open}
                onPointerDown={(e) => startDrag(e, "group", g.id)}
                onClick={() => dragClicked() && toggleFolder(g.id)}
                onContextMenu={groupMenu(g.id)}
              >
                <ChevronRight className={`size-3 transition-transform ${open ? "rotate-90" : ""}`} />
                {folderIcon(g)}
                <span className="flex-1 truncate">{folderLabel(g)}</span>
                {!open && <span className="font-normal tabular-nums opacity-70">{tools.length}</span>}
              </button>
              {shown.map((id) => toolButton(id, true))}
              {open && !tools.length && <p className="py-0.5 pl-5 text-[11px] text-zinc-400 italic">vuota: trascina qui uno strumento</p>}
            </div>
          );
        })}
      </div>
      <nav className="flex-1 overflow-y-auto px-2 pb-4">
        {sl.filter && (
          <div className="mt-2 flex items-center gap-1.5 rounded-md bg-sky-50 px-2 py-1 text-xs text-sky-700 dark:bg-sky-950/50 dark:text-sky-300">
            <Filter className="size-3 shrink-0" />
            <span className="flex-1 truncate">{filterLabel(sl.filter)}</span>
            <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" title="Mostra tutti i server" onClick={() => saveSl({ ...slRef.current, filter: null })}>
              <X className="size-3" />
            </button>
          </div>
        )}
        {groups.length === 0 && (
          <p className="px-2 py-6 text-center text-zinc-500">{!servers.length ? "Nessun server. Creane uno con +" : sl.filter && !needle ? "Nessun server con questo filtro." : "Nessun risultato."}</p>
        )}
        {groups.map(([group, items]) => {
          // Searching or dragging data opens every workspace, like the servers.
          const groupOpen = !closedGroups[group] || !!needle || !!drag;
          const groupLevel = groupOpen ? null : worstLevel(mon, items.flatMap(({ server: s }) => (maintenanceOf(mon, s.id) ? [] : [s.id, ...resOf(s).map((r) => r.id)])));
          const groupBrave = !groupOpen && items.some(({ server: s }) => braveOn(brave, s.id));
          const wsHidden = sl.hiddenGroups.includes(group);
          return (
          <div key={group} data-sl-ws={group} data-sl-grp={group} className={`${sl.compact ? "mt-2" : "mt-3"} ${wsHidden ? "opacity-60" : ""} ${dragRing(group)} ${slMarkCls(group)}`}>
            <div
              role="button"
              tabIndex={0}
              aria-expanded={groupOpen}
              title={`${groupOpen ? "Clic: chiudi il workspace" : "Clic: apri il workspace"} · trascina per spostarlo${wsHidden ? " · nascosto" : ""}`}
              onPointerDown={(e) => startSlDrag(e, "ws", group, group)}
              onContextMenu={wsMenu(group)}
              onClick={() => slClicked() && toggleGroup(group)}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), toggleGroup(group))}
              className="group/g flex cursor-default items-center gap-1.5 rounded-md px-2 py-0.5 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase hover:bg-zinc-200/60 dark:hover:bg-zinc-800/60"
            >
              <ChevronRight className={`size-3 shrink-0 transition-transform ${groupOpen ? "rotate-90" : ""}`} />
              <Briefcase className="size-3 shrink-0" /> <span className="flex-1 truncate">{group}</span>
              {wsHidden && <EyeOff className="size-3 shrink-0" aria-label="nascosto" />}
              {!groupOpen && (
                <>
                  {groupBrave && <Flame className="brave-flicker size-3 shrink-0 text-red-600" />}
                  {groupLevel === "bad" ? <OctagonAlert className="size-3 shrink-0 text-red-600" /> : groupLevel === "warn" ? <AlertTriangle className="size-3 shrink-0 text-amber-500" /> : null}
                  <span className="font-normal tabular-nums normal-case opacity-70">{items.length}</span>
                </>
              )}
              <button
                className="rounded p-0.5 opacity-0 group-hover/g:opacity-70 hover:bg-zinc-200 hover:opacity-100 dark:hover:bg-zinc-800"
                title={`Nuovo server per ${group}`}
                onClick={(e) => {
                  e.stopPropagation();
                  props.onNewServer(group === NO_GROUP ? "" : group);
                }}
              >
                <Plus className="size-3" />
              </button>
            </div>
            {groupOpen && items.map(({ server: s, resources }) => {
              const all = resOf(s);
              // While dragging data every resource is a drop target: servers open up.
              const open = !!needle || (!!drag && all.some((r) => supports(r.kind, "copy"))) || (expanded[s.id] ?? (s.id === currentServer || isOpenServer(s)));
              const maint = maintenanceOf(mon, s.id);
              // The host of the server is checked under the server's id.
              const level = maint ? null : worstLevel(mon, [s.id, ...all.map((r) => r.id)]);
              const selected = selectedId === s.id;
              return (
                <div key={s.id} data-sl-srv={s.id} className={`${dragRing(s.id)} ${slMarkCls(s.id)}`}>
                  <div
                    role="button"
                    tabIndex={0}
                    onPointerDown={(e) => startSlDrag(e, "srv", s.id, group)}
                    onClick={() => slClicked() && onSelect(s.id)}
                    onDoubleClick={() => onConnect(s.id)}
                    onKeyDown={(e) => e.key === "Enter" && onConnect(s.id)}
                    onContextMenu={serverMenu(s)}
                    title={`${serverTarget(s)}${s.production ? " · produzione" : ""} · clic: l'ultima pagina aperta (di nuovo: panoramica) · doppio clic: ${s.defaultResource && all.some((r) => r.id === s.defaultResource) ? `apre «${all.find((r) => r.id === s.defaultResource)!.name}»` : "panoramica"}`}
                    className={`flex w-full cursor-default items-center gap-1.5 rounded-md ${sl.compact ? "py-0.5" : "py-1.5"} pr-2 pl-0.5 text-left ${
                      selected ? "bg-sky-600 text-white" : s.id === currentServer ? "bg-zinc-200/70 dark:bg-zinc-800/70" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"
                    }`}
                  >
                    <button
                      className="rounded p-0.5 opacity-60 hover:opacity-100"
                      title={open ? "Comprimi" : "Espandi"}
                      onClick={(e) => {
                        e.stopPropagation();
                        toggle(s.id, !open);
                      }}
                      onDoubleClick={(e) => e.stopPropagation()}
                    >
                      <ChevronRight className={`size-3.5 transition-transform ${open ? "rotate-90" : ""}`} />
                    </button>
                    <span className={`size-2 shrink-0 rounded-full ${selected ? "ring-2 ring-white" : ""}`} style={{ background: serverDot(s) }} />
                    <Server className="size-3.5 shrink-0 opacity-60" />
                    <span className="flex-1 truncate font-medium" title={s.name}>
                      {s.name}
                    </span>
                    {braveOn(brave, s.id) && (
                      <span
                        role="button"
                        className="rounded hover:bg-red-600/20"
                        title={`${braveTitle(braveOn(brave, s.id)!)} · clic per la finestra Brave`}
                        onClick={(e) => {
                          e.stopPropagation();
                          openBrave(s.id);
                        }}
                      >
                        <Flame className={`brave-flicker size-3.5 shrink-0 ${selected ? "text-white" : "text-red-600"}`} />
                      </span>
                    )}
                    {requests[s.id] > 0 && (
                      <span
                        role="button"
                        className={`flex shrink-0 items-center gap-0.5 rounded px-0.5 text-[10px] font-semibold tabular-nums ${selected ? "text-white" : "text-amber-600 hover:bg-amber-100 dark:text-amber-400 dark:hover:bg-amber-950"}`}
                        title={`${requests[s.id] === 1 ? "Una richiesta" : `${requests[s.id]} richieste`} di assistenza in attesa da helpdesk: clic per vederle`}
                        onClick={(e) => {
                          e.stopPropagation();
                          window.dispatchEvent(new Event(HELPDESK_OPEN));
                        }}
                        onDoubleClick={(e) => e.stopPropagation()}
                      >
                        <Inbox className="size-3" />
                        {requests[s.id]}
                      </span>
                    )}
                    {teamInv[s.id] && (
                      <span
                        role="button"
                        className={`flex shrink-0 items-center gap-0.5 rounded px-0.5 text-[10px] font-semibold tabular-nums ${selected ? "text-white" : "text-violet-600 hover:bg-violet-100 dark:text-violet-400 dark:hover:bg-violet-950"}`}
                        title={teamInvestigationsTitle(teamInv[s.id])}
                        onClick={(e) => {
                          e.stopPropagation();
                          openInvestigation({ id: teamInv[s.id][0].id });
                        }}
                        onDoubleClick={(e) => e.stopPropagation()}
                      >
                        <Search className="size-3" />
                        {teamInv[s.id].length}
                      </span>
                    )}
                    {maint ? (
                      <span title={`In manutenzione fino a ${untilLabel(maint.until)}${maint.note ? `: ${maint.note}` : ""}${maint.event ? " (nel calendario)" : ""}`}>
                        <Wrench className={`size-3.5 shrink-0 ${selected ? "text-white" : "text-sky-600"}`} />
                      </span>
                    ) : (
                      plannedMaintenanceOf(mon, s.id) && (
                        <span title={`Manutenzione dal calendario: da ${untilLabel(plannedMaintenanceOf(mon, s.id)!.from!)} a ${untilLabel(plannedMaintenanceOf(mon, s.id)!.until)}`}>
                          <Wrench className={`size-3.5 shrink-0 opacity-50 ${selected ? "text-white" : "text-zinc-400"}`} />
                        </span>
                      )
                    )}
                    {level === "bad" ? <OctagonAlert className="size-3.5 shrink-0 text-red-600" /> : level === "warn" ? <AlertTriangle className="size-3.5 shrink-0 text-amber-500" /> : null}
                    {s.share && sl.row.team && (
                      <span title={`Condiviso con il team${s.share.updatedBy ? ` · ultima modifica: ${s.share.updatedBy}, ${formatWhen(s.share.updatedAt)}` : ""}`}>
                        <Users className="size-3 shrink-0 opacity-60" />
                      </span>
                    )}
                    {!open && all.length > 0 && sl.row.count && <span className="text-[10px] opacity-60">{all.length}</span>}
                    {isOpenServer(s) && <span className="size-1.5 rounded-full bg-emerald-500" title="Qualcosa è connesso" />}
                  </div>
                  {open && (
                    <div className="ml-4 border-l border-zinc-200 pl-1 dark:border-zinc-800">
                      {resources.map((c) => (
                        <button
                          key={c.id}
                          onClick={() => onSelect(c.id)}
                          onDoubleClick={() => onConnect(c.id)}
                          {...resProps(c)}
                          className={`flex w-full items-center gap-2 rounded-md px-2 ${sl.compact ? "py-0.5" : "py-1"} text-left ${
                            selectedId === c.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"
                          } ${dropClass(drag, { connId: c.id }, c.production)}`}
                        >
                          <KindIcon kind={c.kind} className="size-3.5 shrink-0 opacity-60" />
                          <span className="flex-1 truncate" title={c.name}>
                            {c.name}
                          </span>
                          {s.defaultResource === c.id && <Star className="size-3 shrink-0 fill-current opacity-50" aria-label="predefinita" />}
                          <HealthBadge mon={mon} id={c.id} />
                          {c.readOnly && sl.row.lock && (
                            <span title="Sola lettura: Skipper rifiuta ogni modifica">
                              <Lock className="size-3 shrink-0 opacity-60" />
                            </span>
                          )}
                          {sl.row.kind && <span className="text-[10px] opacity-60">{KIND_LABEL[c.kind]}</span>}
                          {openIds.has(c.id) && <span className="size-1.5 rounded-full bg-emerald-500" title="Connessa" />}
                        </button>
                      ))}
                      {!needle && (
                        <button className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-xs text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => props.onNewResource(s.id)} title="Database, Redis o S3 raggiungibili da questo server">
                          <Plus className="size-3.5" /> Aggiungi risorsa
                        </button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
          );
        })}
        {hiddenNow > 0 && (
          <button
            className="mt-3 flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11px] text-zinc-400 hover:bg-zinc-200 hover:text-zinc-600 dark:hover:bg-zinc-800 dark:hover:text-zinc-300"
            title="Mostra anche i workspace nascosti, attenuati (si cambia dal pulsante Elenco dei server, in alto)"
            onClick={() => saveSl({ ...slRef.current, showHidden: true })}
          >
            <EyeOff className="size-3 shrink-0" /> {hiddenNow === 1 ? "1 workspace nascosto" : `${hiddenNow} workspace nascosti`} · mostra
          </button>
        )}
      </nav>
      <div className="border-t border-zinc-200 p-2 dark:border-zinc-800">
        {newVersion && (
          <div className="mb-2 flex items-start gap-2 rounded-md border border-emerald-300 bg-emerald-50 p-2 text-xs dark:border-emerald-800 dark:bg-emerald-950/50">
            <Download className="mt-0.5 size-3.5 shrink-0 text-emerald-600" />
            <button className="min-w-0 flex-1 text-left" onClick={() => setUpdOpen(true)}>
              <span className="font-semibold">Skipper {newVersion} disponibile</span>
              <span className="block text-emerald-700 underline-offset-2 hover:underline dark:text-emerald-400">Novità e aggiornamento</span>
            </button>
            <button className="rounded p-0.5 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200" title="Più tardi" onClick={dismissUpdate}>
              <X className="size-3.5" />
            </button>
          </div>
        )}
        {updModal}
        {unseen && (
          <div className="mb-2 flex items-start gap-2 rounded-md border border-sky-300 bg-sky-50 p-2 text-xs dark:border-sky-800 dark:bg-sky-950/50">
            <Sparkles className="mt-0.5 size-3.5 shrink-0 text-sky-600" />
            <button className="min-w-0 flex-1 text-left" onClick={showNotes}>
              <span className="font-semibold">Aggiornato alla v{__APP_VERSION__}</span>
              <span className="block text-sky-700 underline-offset-2 hover:underline dark:text-sky-400">Vedi le novità</span>
            </button>
            <button className="rounded p-0.5 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200" title="Chiudi" onClick={markSeen}>
              <X className="size-3.5" />
            </button>
          </div>
        )}
        <div className="flex items-center">
          <button
            className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-2 py-1 text-left text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"
            title={team.error ?? "Connessioni condivise con il team"}
            onClick={() => setTeamOpen(true)}
          >
            <Users className="size-3.5 shrink-0 opacity-70" />
            <span className={`truncate ${teamInfo.tone === "warn" ? "text-amber-600 dark:text-amber-500" : ""}`}>{teamInfo.text}</span>
          </button>
          {team.status?.joined && (
            <button className="rounded-md p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Sincronizza ora" onClick={() => syncTeam()} disabled={team.syncing}>
              {team.syncing ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
            </button>
          )}
        </div>
        {teamModal}
        {menuEl}
        {aiEnabled && (
          <button className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800" onClick={toggleChat} title="Chiedi all'Assistente: server, dati, come si usa Skipper">
            <Sparkles className="size-3.5 text-violet-500" /> Assistente
            <kbd className="ml-auto text-[10px] opacity-60">⌘J</kbd>
          </button>
        )}
        <button
          className={`flex w-full items-center gap-2 rounded-md px-2 py-1 text-left ${tool === "help" ? "bg-sky-600 text-white" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"}`}
          onClick={() => onTool("help")}
        >
          <BookOpen className="size-3.5 opacity-70" /> Guida
          <kbd className="ml-auto text-[10px] opacity-60">F1</kbd>
        </button>
        <div className="mt-0.5 flex items-center gap-2 pr-1">
          <button className="min-w-0 flex-1 truncate px-2 text-left text-[11px] text-zinc-400 hover:text-sky-600" title="Novità di questa versione" onClick={showNotes}>
            Skipper v{__APP_VERSION__} · novità
          </button>
          <ThemePicker />
          <button className={`rounded p-0.5 ${tool === "settings" ? "text-sky-600" : "text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"}`} title="Impostazioni (⌘,)" onClick={() => onTool("settings")}>
            <Settings className="size-3.5" />
          </button>
        </div>
      </div>
    </aside>
  );
}
