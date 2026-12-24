import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { listenExternal, toggleChat } from "./features/ai/chatStore";
import { ChatPanel } from "./features/ai/ChatPanel";
import { AiPanelHost } from "./features/ai/AiPanel";
import { ConnectionForm } from "./features/connections/ConnectionForm";
import { ServerForm } from "./features/servers/ServerForm";
import { ServerWorkspace, TOOL_SECTIONS, type Section } from "./features/servers/ServerWorkspace";
import { LockScreen, useLocked } from "./features/lock/LockScreen";
import { Sidebar } from "./features/connections/Sidebar";
import { agentsAllowed, api, emptyConnection, RESOURCES_CLOSED, errMsg, emptyServer, serverConn, setAgentsAllowed, type ConnectionConfig, type ServerConfig } from "./lib/api";
import { confirmDialog, DialogHost } from "./lib/dialog";
import { BoardPresent } from "./features/boards/BoardPresent";
import { JobsPanel } from "./features/tools/JobsPanel";
import { notify } from "./lib/notify";
import { CommandPalette } from "./features/palette/CommandPalette";
import { OpenSwitcher } from "./features/home/OpenSwitcher";
import { NAV_EVENT, navigate, OPEN_TOOL_EVENT, takeNav, type NavRequest } from "./lib/nav";
import { alertBoards, BOARD_SIDE_EVENT, boardIdOf, boardPane, BOARD_PREFIX, openBoard, useBoardAlerts, useBoards } from "./lib/boards";
import { PW_EVENT } from "./lib/passwords";
import { NOTES_EVENT, openNotes } from "./lib/notes";
import { FREE_PROMPT_EVENT, PROMPT_EVENT } from "./lib/prompts";
import { PromptsView } from "./features/prompts/PromptsView";
import { openHelp, showTour } from "./lib/help";
import { diagApi } from "./lib/diaglog";
import { setTheme } from "./lib/theme";
import { pastePlain } from "./lib/pastePlain";
import { selectAll } from "./lib/selectAll";
import { NoteReminders } from "./features/notes/NoteReminders";
import { WorklogReminder } from "./features/worklog/WorklogReminder";
import { NewsBackground } from "./features/news/NewsBackground";
import { MENUBAR_OPEN_EVENT, type MenubarTarget } from "./lib/menubar";
import { gotoSettingsCat } from "./lib/settingsNav";
import { SplitPicker, type SplitChoice } from "./features/servers/SplitPicker";
import { PinsContext, type PinsApi } from "./features/pins/pins";
import { applyRestoredUi } from "./lib/backup";
import { ActiveContext, PaneContext, SideContext } from "./lib/active";
import { TourHost } from "./features/help/TourDialog";
import { ProposalHost } from "./features/terminal/ProposalDialog";
import { BatchHost } from "./features/procedures/BatchHost";
import { InvestigationHost } from "./features/agents/InvestigationDialog";
import { describeReport, refreshTeamStatus, syncTeam, TEAM_SYNCED } from "./features/team/team";
import { autoCheck, checkUpdateNow } from "./features/update/update";
import { listen } from "@tauri-apps/api/event";
import { PanelRightOpen } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { monitorApi } from "./lib/monitor";
import { appZoom, installPinchZoom, setAppZoom } from "./lib/gestures";
import { dropOtherSessions, loadAppSession, loadLeft, loadRightTabs, loadSections, reopenAll, restoreEnabled, restoresSession, saveAppSession, saveLeft, saveRightTabs, saveSections, setRestoreEnabled, touchRecentItem } from "./lib/session";
import { capturable, captureLayout, cleanLayout, currentLayout, layoutResources, setCurrentLayout } from "./lib/startupLayout";

import type { SyncReport } from "./lib/api";
import { DragGhost, setDropHandlers } from "./lib/dnd";
import { CONNECTIONS_CHANGED, openQuickCopy, QuickCopyHost } from "./features/tools/QuickCopy";
import { supports } from "./lib/capabilities";
import { BoardView, BoardsView, ProjectsView, CopyProfilesView, DataDiffView, MultiCommandView, HelpView, MultiQueryView, McpView, AssistanceView, NewsView, NotesView, PasswordsView, ProceduresView, ProdLogView, SchemaDiffView, SettingsView } from "./features/views";
import { PROCEDURES_EVENT } from "./features/procedures/procApi";
import { MULTICMD_EVENT } from "./features/sinlog/multiCmdNav";
import { hasLaravel } from "./features/laravel/apps";
import { HomeView } from "./features/home/HomeView";
import { BraveBar, openBrave } from "./features/terminal/BravePanel";
import { HelpdeskPills } from "./features/helpdesk/HelpdeskPills";
import { LOCAL_ID, LocalWorkspace } from "./features/local/LocalWorkspace";
import { getSettings, setSetting, useSettings } from "./lib/settings";
import { createBackstack } from "./lib/backstack";
import { WEB_KEY_EVENT, badgeOf, listedPages, claimWebPage, editWebPage, shortPath, webPageInView, forgetWebPage, reloadWebPages, useWebPages, webApi, webIdOf, webPageHere, webPane, WEB_PREFIX } from "./lib/webpages";
import { ensurePageTunnel, OPEN_WEB_EVENT, tunnelApi } from "./lib/tunnels";
import { forgetTerminalTabs } from "./features/terminal/openTerminals";
import { focusOpen, GO_OPEN_EVENT, openKey, openSnapshot, publishOpen, removeOpen, setPaneInfo, touchOpen, type OpenItem } from "./lib/openitems";
import { WebPageView } from "./features/web/WebPageView";
import { ToolPane } from "./features/tools/ToolPane";
import { isSplitTool, SPLIT_TOOLS, splitTools, toolOfPane, toolPane, TOOL_PREFIX, type SplitTool } from "./lib/toolPanes";
import { WEB_CLOSED } from "./features/web/WebPagesSection";
import { RightTabs } from "./features/servers/RightTabs";
import { paneLabel, paneServerId, setTabName, useTabNames } from "./lib/rightTabs";
import { isMainWindow, WINDOW_RESTORED, windowApi } from "./lib/window";
import { textsHere } from "./lib/textsOwner";
import { serverDot } from "./features/servers/kinds";

/** «Indietro»: the screens shown in this session. */
const backstack = createBackstack();

/** Narrowest pane of the side-by-side view, in px. */
const MIN_PANE = 420;

type Tool = "dashboard" | "multi" | "multicmd" | "procedures" | "diff" | "datadiff" | "profiles" | "prodlog" | "help" | "settings" | "home" | "local" | "passwords" | "notes" | "prompts" | "assistance" | "news" | "mcp" | "projects";
type View =
  | { mode: "edit"; conn: ConnectionConfig; copyFrom?: string }
  | { mode: "server"; server: ServerConfig; copyFrom?: string; focus?: "brave" | "agents" }
  /** `id`: a server (each pane shows one server, on the section remembered for it). */
  | { mode: "workspace"; id: string }
  | { mode: "tool"; tool: Tool }
  /** A «Pagina web» (its id). */
  | { mode: "web"; id: string }
  | { mode: "empty" };

/** Resources whose server is missing (failed migration): a stand-in server each, so they stay usable. */
function withOrphans(servers: ServerConfig[], resources: ConnectionConfig[]): ServerConfig[] {
  const known = new Set(servers.map((s) => s.id));
  const extra = new Map<string, ServerConfig>();
  for (const r of resources) {
    if (known.has(r.serverId)) continue;
    const id = r.serverId || `orphan:${r.id}`;
    if (!extra.has(id)) extra.set(id, { ...emptyServer(r.group), id, name: `${r.name} (senza server)`, ssh: r.ssh, production: r.production, color: r.color });
  }
  return [...servers, ...extra.values()];
}

export default function App() {
  const [rawConnections, setConnections] = useState<ConnectionConfig[]>([]);
  const [rawServers, setServers] = useState<ServerConfig[]>([]);
  const servers = useMemo(() => withOrphans(rawServers, rawConnections), [rawServers, rawConnections]);
  // Orphans point at their stand-in server.
  const connections = useMemo(() => {
    const known = new Set(rawServers.map((s) => s.id));
    return rawConnections.map((c) => (known.has(c.serverId) ? c : { ...c, serverId: c.serverId || `orphan:${c.id}` }));
  }, [rawServers, rawConnections]);
  const [openIds, setOpenIds] = useState<Set<string>>(new Set());
  // The Home first; the startup page (startupLayout.ts) is shown once servers and web pages are known.
  const [view, setView] = useState<View>({ mode: "tool", tool: "home" });
  /** `showTool`, for the handlers registered before it (it is defined further down). */
  const showToolRef = useRef<(t: Tool) => void>((tool) => setView({ mode: "tool", tool }));
  const [collapsed, setCollapsed] = useState(() => {
    try {
      return localStorage.getItem("sidebar:collapsed") === "1";
    } catch {
      return false;
    }
  });
  const toggleSidebar = useCallback(() => {
    setCollapsed((c) => {
      try {
        localStorage.setItem("sidebar:collapsed", c ? "0" : "1");
      } catch {
        /* not persisted */
      }
      return !c;
    });
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // defaultPrevented: an editor used the key (⌘B = grassetto in the Note).
      if (!e.defaultPrevented && (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "b") {
        e.preventDefault();
        toggleSidebar();
      } else if ((e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === "h") {
        e.preventDefault();
        setView({ mode: "tool", tool: "home" });
      } else if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key === ",") {
        e.preventDefault();
        setView({ mode: "tool", tool: "settings" });
      }
    };
    window.addEventListener("keydown", onKey);
    // «Password» asked by a page (🔑) or by ⌘K; «Procedure» from a server's home: where they are
    // shown side by side, else on the active side.
    const onPw = () => showToolRef.current("passwords");
    window.addEventListener(PW_EVENT, onPw);
    const onProc = () => showToolRef.current("procedures");
    window.addEventListener(PROCEDURES_EVENT, onProc);
    const onMulti = () => showToolRef.current("multicmd");
    window.addEventListener(MULTICMD_EVENT, onMulti);
    const onNotes = () => showToolRef.current("notes");
    window.addEventListener(NOTES_EVENT, onNotes);
    // A prompt opened from «Note» or ⌘K: written in its project, in «Multitasking».
    const onPrompt = () => showToolRef.current("projects");
    window.addEventListener(PROMPT_EVENT, onPrompt);
    const onFreePrompt = () => showToolRef.current("prompts");
    window.addEventListener(FREE_PROMPT_EVENT, onFreePrompt);
    const onTool = (e: Event) => showToolRef.current((e as CustomEvent<Tool>).detail);
    window.addEventListener(OPEN_TOOL_EVENT, onTool);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener(PW_EVENT, onPw);
      window.removeEventListener(PROCEDURES_EVENT, onProc);
      window.removeEventListener(MULTICMD_EVENT, onMulti);
      window.removeEventListener(NOTES_EVENT, onNotes);
      window.removeEventListener(PROMPT_EVENT, onPrompt);
      window.removeEventListener(FREE_PROMPT_EVENT, onFreePrompt);
      window.removeEventListener(OPEN_TOOL_EVENT, onTool);
    };
  }, [toggleSidebar]);

  // Manual: F1 / ⌘? anywhere, or a "?" button via openHelp(topic).
  const [helpTopic, setHelpTopic] = useState<{ value?: string; n: number }>({ n: 0 });
  useEffect(() => {
    const show = (value?: string) => {
      setHelpTopic((t) => ({ value, n: t.n + 1 }));
      showToolRef.current("help");
    };
    const onHelp = (e: Event) => show((e as CustomEvent<string | undefined>).detail);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "F1" || ((e.metaKey || e.ctrlKey) && e.key === "?")) {
        e.preventDefault();
        show();
      }
    };
    window.addEventListener("connector:help", onHelp);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("connector:help", onHelp);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const [loaded, setLoaded] = useState(false);
  const [localSeen, setLocalSeen] = useState(false);
  // «Pagine web» opened in this session: kept mounted (their native page stays loaded) until closed.
  const webState = useWebPages();
  const { pages: webPages, alive: webAlive, ready: webReady } = webState;
  const [webSeen, setWebSeen] = useState<string[]>([]);
  const seeWeb = useCallback((id: string) => setWebSeen((v) => (v.includes(id) ? v : [...v, id])), []);
  if (view.mode === "web" && !webSeen.includes(view.id)) setWebSeen([...webSeen, view.id]);
  // «Questo Mac» stays mounted once shown, however it was opened (sidebar, ⌘K, a link): its
  // terminals and editors keep living while another server or tool is in front.
  if (!localSeen && view.mode === "tool" && view.tool === "local") setLocalSeen(true);
  const { projectsView } = useSettings();
  const [projectsSeen, setProjectsSeen] = useState(false);
  const onProjects = view.mode === "tool" && view.tool === "projects";
  if (!projectsSeen && onProjects) setProjectsSeen(true);
  const reload = useCallback(async () => {
    const [list, srv, open] = await Promise.all([api.listConnections(), api.listServers(), api.listOpen()]);
    setConnections(list);
    setServers(srv);
    setOpenIds(new Set(open));
    setLoaded(true);
  }, []);

  useEffect(() => {
    reload();
    const onChanged = () => reload();
    window.addEventListener(CONNECTIONS_CHANGED, onChanged);
    return () => window.removeEventListener(CONNECTIONS_CHANGED, onChanged);
  }, [reload]);

  // «Accesso da Claude Code» hands queries, commands, views and texts over to the main window.
  useEffect(() => {
    if (isMainWindow()) listenExternal();
  }, []);

  // The app was called Connector: while the old one is still in Applicazioni, a reminder at
  // startup to trash it (data, passwords and settings are kept outside the app).
  useEffect(() => {
    if (!isMainWindow()) return;
    void invoke<boolean>("old_app_present")
      .then((old) => old && notify("Connector ora si chiama Skipper: puoi cestinare Connector dalla cartella Applicazioni. Connessioni, password e impostazioni restano.", "info", { key: "old-app" }))
      .catch(() => {});
  }, []);

  // Team: sync at startup, every 2 minutes (Impostazioni → Attività in background: 2, 10, 30 or
  // only at startup and by hand) and when the window comes back (at most every 30 s).
  useEffect(() => {
    // Another window (⌘⇧N): no sync and no update check (the main one does them, once); it reads
    // servers and resources again when it comes to the front, to see what a sync changed.
    if (!isMainWindow()) {
      void refreshTeamStatus();
      const onFocus = () => void reload().then(reloadWebPages);
      window.addEventListener("focus", onFocus);
      return () => window.removeEventListener("focus", onFocus);
    }
    let last = 0;
    // New versions (the GitHub releases, signed): at startup, then at most once an hour, with
    // «Cerca aggiornamenti da solo» (Impostazioni → Aggiornamenti); its own timer, not the team's,
    // which may be «a mano». Not in development: the running build is not a release.
    const update = (minGap: number) => !import.meta.env.DEV && void autoCheck(minGap);
    const updates = window.setInterval(() => update(3_600_000), 60_000);
    const tick = (minGap: number) => {
      if (Date.now() - last < minGap) return;
      last = Date.now();
      syncTeam();
    };
    refreshTeamStatus().then(() => {
      update(0);
      tick(0);
    });
    // Checked every minute, so a new choice applies without restarting; 5 s of slack for the timer.
    const timer = window.setInterval(() => {
      const min = getSettings().teamSyncMin;
      if (min) tick(min * 60_000 - 5_000);
    }, 60_000);
    // Back to the front: what another window (⌘⇧N) opened, closed or changed, then the team.
    const onFocus = () => {
      void reload().then(reloadWebPages);
      if (getSettings().teamSyncMin) tick(30_000);
    };
    const onSynced = (e: Event) => {
      reload();
      notify(`Team: ${describeReport((e as CustomEvent<SyncReport>).detail)}`, "info", { key: "team-sync" });
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener(TEAM_SYNCED, onSynced);
    return () => {
      window.clearInterval(timer);
      window.clearInterval(updates);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener(TEAM_SYNCED, onSynced);
    };
  }, [reload]);

  const groups = useMemo(() => [...new Set(servers.map((c) => c.group).filter(Boolean))].sort(), [servers]);
  const currentWs = view.mode === "workspace" ? view.id : null;
  // Left pane of the side-by-side view: a server, «Questo Mac», a web page (`web:<id>`) or a tool (`tool:<name>`).
  // «empty» shows the Home too.
  const leftTool = view.mode === "empty" ? "home" : view.mode === "tool" && isSplitTool(view.tool) ? view.tool : null;
  const leftId = currentWs ?? (view.mode === "tool" && view.tool === "local" ? LOCAL_ID : view.mode === "web" ? webPane(view.id) : leftTool ? toolPane(leftTool) : null);
  // Section shown by each pane (pane = server id, or `<id>~2` for the same server on the right).
  const [sections, setSections] = useState<Record<string, Section>>({});
  const setSection = useCallback((pane: string, s: Section) => setSections((cur) => (cur[pane] === s ? cur : { ...cur, [pane]: s })), []);
  const currentSection = currentWs ? (sections[currentWs] ?? "home") : null;
  /** Highlighted in the sidebar: the resource in front, else the server. */
  const selectedId =
    view.mode === "workspace"
      ? currentSection && !(TOOL_SECTIONS as readonly string[]).includes(currentSection)
        ? currentSection
        : view.id
      : view.mode === "edit"
        ? view.conn.id
        : view.mode === "server"
          ? view.server.id
          : null;
  // Servers whose workspace has been shown, in first-visit order.
  const [visited, setVisited] = useState<string[]>([]);
  // Bumped by «Chiudi tutto» on the server in front: its workspace mounts again, empty.
  const [wsGen, setWsGen] = useState<Record<string, number>>({});
  // Resource to open as soon as its workspace is mounted (double click in the sidebar).
  // `pane`: the workspace that connects it (the right one may show the same server).
  const [connectReq, setConnectReq] = useState<{ id: string; pane: string } | null>(null);
  // Side-by-side view: a second server pane on the right of the current one.
  const [split, setSplit] = useState<string | null>(null);
  // Tabs of the right side (like tmux windows): the pages kept open there; `split` is the one shown.
  const [rightTabs, setRightTabs] = useState<string[]>([]);
  // The right side put away (its tabs stay, kept alive): a strip on the right edge brings it back.
  const [splitHidden, setSplitHidden] = useState(false);
  // The same server on both sides is allowed (two terminals, two databases, two tables of one);
  // «Questo Mac» is one (its terminals), and so are a web page and a tool: never on both sides.
  const showSplit = leftId && split && !(split === leftId && (split === LOCAL_ID || split.startsWith(WEB_PREFIX) || split.startsWith(TOOL_PREFIX) || split.startsWith(BOARD_PREFIX))) && !splitHidden ? split : null;
  // `<id>~2`: a second, independent copy of a server (its own workspace), kept as long as it is on
  // the right, whatever the left side shows.
  const dupSplit = !!showSplit && showSplit.endsWith("~2");
  if (!projectsSeen && showSplit === toolPane("projects")) setProjectsSeen(true);
  const rightPane = showSplit;
  // The side clicked last: the sidebar, ⌘K and the links open there.
  const [activeSide, setActiveSide] = useState<"left" | "right">("left");
  const activeRight = activeSide === "right" && !!showSplit;
  useEffect(() => {
    if (!showSplit) setActiveSide("left");
  }, [showSplit]);
  /** The server shown on the right (its id, also for a second copy), else null. */
  const rightServer = showSplit && showSplit !== LOCAL_ID && !webIdOf(showSplit) && !toolOfPane(showSplit) && !boardIdOf(showSplit) ? showSplit.replace(/~2$/, "") : null;
  // Width of the left pane in %, adjustable with the divider (remembered).
  const [splitPct, setSplitPct] = useState(() => {
    try {
      return Number(localStorage.getItem("split:pct")) || 50;
    } catch {
      return 50;
    }
  });
  const panesRef = useRef<HTMLDivElement>(null);
  const saveSplitPct = (v: number) => {
    setSplitPct(v);
    try {
      localStorage.setItem("split:pct", String(v));
    } catch {
      /* not persisted */
    }
  };
  /** The size chosen in «Affianca» (index) and the % it gave, to show it chosen while the divider stays there. */
  const [splitSize, setSplitSize] = useState<{ i: number; pct: number } | null>(() => {
    try {
      return JSON.parse(localStorage.getItem("split:size") ?? "null");
    } catch {
      return null;
    }
  });
  const chooseSplitSize = (pct: number, i: number) => {
    const v = clampPct(pct);
    saveSplitPct(v);
    if (i < 0) return;
    setSplitSize({ i, pct: v });
    try {
      localStorage.setItem("split:size", JSON.stringify({ i, pct: v }));
    } catch {
      /* not persisted */
    }
  };
  // Each pane keeps at least its object list plus some data (~420 px), and 20%.
  const clampPct = (v: number, width = panesRef.current?.getBoundingClientRect().width ?? 0) => {
    const min = width > 0 ? Math.max(20, (MIN_PANE / width) * 100) : 20;
    const max = Math.min(80, 100 - min);
    return Math.round(Math.max(min, Math.min(max, v)) * 10) / 10;
  };
  const divider = (
    <div
      className="order-2 w-1.5 shrink-0 cursor-col-resize bg-zinc-300 hover:bg-sky-500/70 active:bg-sky-500 dark:bg-zinc-700"
      title="Trascina per regolare la divisione · doppio clic: metà e metà"
      onDoubleClick={() => saveSplitPct(50)}
      onPointerDown={(e) => {
        e.preventDefault();
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        const r = panesRef.current!.getBoundingClientRect();
        let last = splitPct;
        // Only the CSS variable while dragging (no render of App and of every pane), the state at the end.
        const move = (ev: PointerEvent) => {
          last = clampPct(((ev.clientX - r.left) / r.width) * 100, r.width);
          panesRef.current?.style.setProperty("--split", `${last}%`);
        };
        const up = () => {
          el.removeEventListener("pointermove", move);
          el.removeEventListener("pointerup", up);
          el.removeEventListener("pointercancel", up);
          saveSplitPct(last);
        };
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", up);
      }}
    />
  );
  useEffect(() => {
    for (const id of [currentWs, dupSplit ? null : rightServer]) if (id) setVisited((v) => (v.includes(id) ? v : [...v, id]));
  }, [currentWs, rightServer, dupSplit]);
  const stateRef = useRef({ currentWs, leftId, split, showSplit, openIds, connections, servers, webPages, activeRight, dupSplit, rightPane, rightServer, sections, rightTabs });
  stateRef.current = { currentWs, leftId, split, showSplit, openIds, connections, servers, webPages, activeRight, dupSplit, rightPane, rightServer, sections, rightTabs };
  /** Server and section for an id (resource or server). */
  const resolve = useCallback((id: string): { server: string; section: Section | null; resource: boolean } | null => {
    const { connections: cs, servers: ss } = stateRef.current;
    const r = cs.find((c) => c.id === id);
    if (r) return { server: r.serverId, section: r.id, resource: true };
    if (ss.some((s) => s.id === id)) return { server: id, section: null, resource: false };
    return null;
  }, []);
  /**
   * Shows a resource (its server, on that resource) or a server (on `section`, else where it
   * was). Side by side: where it already is (that side becomes the active one), else on the
   * active side; `active` (a click on a server): a server always on the active side, on the
   * page it was on unless a section is asked. `connect`: also start the resource.
   */
  const select = useCallback(
    (id: string, opts: { connect?: boolean; section?: Section; active?: boolean } = {}) => {
      const t = resolve(id);
      if (!t) return;
      const { currentWs: cur, showSplit: sp, openIds: open, activeRight: ar, rightPane: rp, rightServer: rs } = stateRef.current;
      const sec = t.section ?? opts.section;
      if (sp && !t.resource && opts.active) {
        // A server: on the active side (where it is if that side shows it), on the page it was on unless a section is asked.
        if (ar ? t.server === rs : t.server === cur) {
          const pane = ar ? rp! : cur!;
          if (sec) setSection(pane, sec);
          return;
        }
        if (ar) {
          openSplitRef.current(sec ? `${t.server}#${sec}` : t.server, false, "replace");
          return;
        }
        // Left side active, the server on the right as its main pane: the right one becomes its second copy.
        if (rp === t.server) {
          const { rightTabs: tabs, sections: secs } = stateRef.current;
          const dup = `${t.server}~2`;
          setRightTabs(tabs.includes(dup) ? tabs.filter((x) => x !== rp) : tabs.map((x) => (x === rp ? dup : x)));
          setSections((c) => ({ ...c, [dup]: secs[t.server] ?? "home" }));
          setSplit(dup);
        }
        setView({ mode: "workspace", id: t.server });
        if (sec) setSection(t.server, sec);
        return;
      }
      if (sp) {
        // A resource: where it is already (both, for the same server twice: the active one).
        const pane = t.server === cur && t.server === rs ? (ar ? rp : cur) : t.server === rs ? rp : t.server === cur ? cur : null;
        if (pane) {
          setActiveSide(pane === cur ? "left" : "right");
          if (sec) setSection(pane, sec);
          if (opts.connect && t.resource && !open.has(id)) setConnectReq({ id, pane });
          return;
        }
        if (ar) {
          openSplitRef.current(sec && !t.resource ? `${t.server}#${sec}` : id, !!opts.connect, "replace");
          return;
        }
      }
      setView({ mode: "workspace", id: t.server });
      if (sec) setSection(t.server, sec);
      if (opts.connect && t.resource && !open.has(id)) setConnectReq({ id, pane: t.server });
    },
    [resolve, setSection],
  );
  const openSplitRef = useRef<(id: string, connect?: boolean, mode?: "add" | "replace") => void>(() => {});
  /** Double click on a server: its default resource, or the page it was on. */
  const openServer = useCallback(
    (id: string) => {
      const s = stateRef.current.servers.find((x) => x.id === id);
      const def = s?.defaultResource && stateRef.current.connections.some((c) => c.id === s.defaultResource) ? s.defaultResource : null;
      if (def) select(def, { connect: true });
      else select(id, { active: true });
    },
    [select],
  );
  /** Side by side, a pane (Questo Mac, a web page, a tool) goes where it is, else on the active side; true if done. */
  const placeSingle = useCallback((pane: string) => {
    const { leftId: cur, showSplit: sp, activeRight: ar } = stateRef.current;
    if (!sp) return false;
    if (sp === pane) return (setActiveSide("right"), true);
    if (cur === pane) return (setActiveSide("left"), true);
    if (ar) return (openSplitRef.current(pane, true, "replace"), true);
    return false;
  }, []);
  /** «Questo Mac»: where it is, else on the active side. */
  const showLocal = useCallback(() => {
    if (placeSingle(LOCAL_ID)) return;
    setView({ mode: "tool", tool: "local" });
  }, [placeSingle]);
  /** A web page: where it is, else on the active side. */
  // A page opened «in Skipper» from a tunnel: the tunnel is switched on before showing it.
  const showWeb = useCallback(
    (id: string) => {
      const show = () => {
        // Here by choice: the page moves to this window if another one has it (⌘⇧N).
        claimWebPage(id);
        seeWeb(id);
        if (placeSingle(webPane(id))) return;
        setView({ mode: "web", id });
      };
      const { webPages: pages, servers: srv } = stateRef.current;
      const pg = pages.find((p) => p.id === id);
      if (pg) void ensurePageTunnel(pg, srv).then(show);
      else show();
    },
    [seeWeb, placeSingle],
  );
  /** A tool: the ones that can go side by side where they are (or on the active side); the others in front. */
  // (assigned below, after its definition)
  const showTool = useCallback(
    (tool: Tool) => {
      if (tool === "local") return showLocal();
      if (isSplitTool(tool) && placeSingle(toolPane(tool))) return;
      setView({ mode: "tool", tool });
    },
    [showLocal, placeSingle],
  );
  showToolRef.current = showTool;
  const closeTabRef = useRef<(pane: string) => void>(() => {});
  /** A web page closed (or deleted): out of the panes, and out of the front if it was there. */
  const webClosed = useCallback((id: string) => {
    setWebSeen((v) => v.filter((x) => x !== id));
    closeTabRef.current(webPane(id));
    setView((v) => (v.mode === "web" && v.id === id ? { mode: "tool", tool: "home" } : v));
  }, []);
  useEffect(() => {
    const on = (e: Event) => webClosed((e as CustomEvent<string>).detail);
    window.addEventListener(WEB_CLOSED, on);
    return () => window.removeEventListener(WEB_CLOSED, on);
  }, [webClosed]);
  /**
   * Puts `pane` in the tabs of the right side and shows it: where it is if already a tab, else
   * in a new tab after the current one (`add`) or in place of the current one (`replace`).
   */
  const showTab = useCallback((pane: string, mode: "add" | "replace") => {
    const { split: sp } = stateRef.current;
    setRightTabs((tabs) => {
      if (tabs.includes(pane)) return tabs;
      const i = sp ? tabs.indexOf(sp) : -1;
      if (i < 0) return [...tabs, pane];
      return mode === "replace" ? tabs.map((t, j) => (j === i ? pane : t)) : [...tabs.slice(0, i + 1), pane, ...tabs.slice(i + 1)];
    });
    setSplit(pane);
    setSplitHidden(false);
  }, []);
  /**
   * Shows `id` on the right: a resource, a server (`<server>#<section>` for a section of it),
   * Questo Mac, a web page or a tool (`tool:<name>`). The right side becomes the active one.
   * `mode`: a new tab (Affianca, +) or the current tab (the right side active, navigating).
   */
  const openSplit = useCallback(
    (raw: string, connect = true, mode: "add" | "replace" = "add") => {
      const { leftId: cur, openIds: open } = stateRef.current;
      const [id, wanted] = raw.split("#") as [string, Section | undefined];
      if (!cur) return;
      const single = webIdOf(id) || id === LOCAL_ID || toolOfPane(id) || boardIdOf(id);
      if (single) {
        if (cur === id) return;
        const web = webIdOf(id);
        if (web) (claimWebPage(web), seeWeb(web));
        if (id === LOCAL_ID) setLocalSeen(true);
        showTab(id, mode);
        setActiveSide("right");
        return;
      }
      const t = resolve(id);
      if (!t) return;
      // The server on the left too: a second copy (it stays even if the left side changes later).
      const pane = t.server === cur ? `${cur}~2` : t.server;
      showTab(pane, mode);
      setActiveSide("right");
      // A server keeps the section it had (a request may just have set it), unless one is asked.
      const sec = t.section ?? wanted;
      if (sec) setSection(pane, sec);
      else setSections((c) => (c[pane] ? c : { ...c, [pane]: "home" }));
      if (connect && t.resource && !open.has(id)) setConnectReq({ id, pane });
    },
    [resolve, setSection, seeWeb, showTab],
  );
  openSplitRef.current = openSplit;
  /** Closes a tab of the right side (its connections stay open): the next one shows, or none. */
  const closeTab = useCallback((pane: string) => {
    const { rightTabs: tabs, split: sp } = stateRef.current;
    const i = tabs.indexOf(pane);
    if (i < 0) return void (sp === pane && setSplit(null));
    const next = tabs.filter((t) => t !== pane);
    setRightTabs(next);
    if (!next.length) setSplitHidden(false);
    if (sp === pane) setSplit(next[Math.min(i, next.length - 1)] ?? null);
  }, []);
  closeTabRef.current = closeTab;
  const closeOtherTabs = useCallback((pane: string) => {
    setRightTabs([pane]);
    setSplit(pane);
  }, []);
  const closeAllTabs = useCallback(() => {
    setRightTabs([]);
    setSplit(null);
    setSplitHidden(false);
  }, []);
  /**
   * «Chiudi tutto» (right click on a server): disconnects its resources, closes Terminale, File and
   * the other tools, switches its tunnels off. The workspace unmounts (the one in front mounts again
   * on Panoramica, empty) and its terminal tabs are not reopened next time.
   */
  const closeServer = useCallback(
    async (id: string) => {
      const dirty = openSnapshot().items.filter((it) => (it.pane === id || it.pane === `${id}~2`) && it.status === "dirty");
      if (dirty.length && !(await confirmDialog({ title: "Chiudere tutto?", body: `Modifiche non salvate: ${dirty.map((d) => d.title).join(", ")}. Andranno perse.`, confirmLabel: "Chiudi tutto", danger: true }))) return;
      const { leftId: left, rightTabs: tabs, split: sp, openIds: open, connections: conns } = stateRef.current;
      for (const p of [id, `${id}~2`]) if (tabs.includes(p) || sp === p) closeTab(p);
      if (left === id) {
        setSection(id, "home");
        setWsGen((g) => ({ ...g, [id]: (g[id] ?? 0) + 1 }));
      } else setVisited((v) => v.filter((x) => x !== id));
      setSections((c) => (c[`${id}~2`] ? Object.fromEntries(Object.entries(c).filter(([k]) => k !== `${id}~2`)) : c));
      forgetTerminalTabs(id);
      const ids = conns.filter((c) => c.serverId === id && open.has(c.id)).map((c) => c.id);
      await tunnelApi.stopAll(id).catch((e) => notify(errMsg(e), "err"));
      for (const r of [...ids, id]) await api.closeConnection(r).catch((e) => notify(errMsg(e), "err"));
      window.dispatchEvent(new CustomEvent(RESOURCES_CLOSED, { detail: ids }));
      await reload();
    },
    [closeTab, setSection, reload],
  );
  /** Shows a tab: the server on the left too opens as its second copy; one shown on the left (Questo Mac, a page, a tool) cannot. */
  const switchTab = useCallback(
    (pane: string) => {
      const { leftId: left, rightTabs: tabs, sections: secs } = stateRef.current;
      if (pane === left && !paneServerId(pane)) return;
      let p = pane;
      if (pane === left) {
        p = `${pane}~2`;
        setRightTabs(tabs.includes(p) ? tabs.filter((t) => t !== pane) : tabs.map((t) => (t === pane ? p : t)));
        setSections((c) => (c[p] ? c : { ...c, [p]: secs[pane] ?? "home" }));
      }
      const web = webIdOf(p);
      if (web) (claimWebPage(web), seeWeb(web));
      if (p === LOCAL_ID) setLocalSeen(true);
      setSplit(p);
      setActiveSide("right");
    },
    [seeWeb],
  );
  // A tab of the right side went to the left: a server shown there stays on the right as its
  // second copy; Questo Mac, a page or a tool (one each) moved: out of the right tabs (the next
  // one shows, or the side-by-side view closes), so it does not come back there later by itself.
  useEffect(() => {
    if (!leftId) return;
    if (split === leftId && paneServerId(split)) return switchTab(split);
    if (!paneServerId(leftId) && rightTabs.includes(leftId)) closeTab(leftId);
  }, [split, leftId, rightTabs, switchTab, closeTab]);
  // A server deleted: out of the tabs.
  useEffect(() => {
    if (!loaded) return;
    const gone = rightTabs.filter((t) => {
      const sid = paneServerId(t);
      return sid && !servers.some((s) => s.id === sid);
    });
    for (const t of gone) closeTab(t);
  }, [loaded, servers, rightTabs, closeTab]);
  // Personal dashboards (Dashboard → pills): a deleted one goes out of the tabs.
  const boards = useBoards();
  const boardAlerting = alertBoards(useBoardAlerts());
  useEffect(() => {
    if (!boards) return;
    for (const t of rightTabs) {
      const b = boardIdOf(t);
      if (b && !boards.some((x) => x.id === b)) closeTab(t);
    }
  }, [boards, rightTabs, closeTab]);
  useEffect(() => {
    const on = (e: Event) => openSplitRef.current((e as CustomEvent<string>).detail, false, "add");
    window.addEventListener(BOARD_SIDE_EVENT, on);
    return () => window.removeEventListener(BOARD_SIDE_EVENT, on);
  }, []);
  // Tabs and last page of each server: saved once restored (declared before the restore, which
  // flips the flag: in its render these still see the startup state).
  const layoutReady = useRef(false);
  useEffect(() => {
    if (layoutReady.current) saveRightTabs({ tabs: rightTabs, cur: Math.max(0, split ? rightTabs.indexOf(split) : 0), hidden: splitHidden || undefined });
  }, [rightTabs, split, splitHidden]);
  useEffect(() => {
    if (layoutReady.current) saveSections(sections);
  }, [sections]);
  /** The session saved at the last exit, read once before anything rewrites it (null: not restored). */
  const [bootSession] = useState(() => (restoresSession() ? loadAppSession() : null));
  /** Shows a location of the back stack (assigned below, where `select` and `showWeb` are). */
  const goToLocRef = useRef<(key: string) => void>(() => {});
  // Startup (Impostazioni → All'avvio mostra): the left page first (the right side is shown only
  // next to a page), then the right tabs: as at the last exit, or from the chosen layout.
  useEffect(() => {
    if (!loaded || !webReady || layoutReady.current) return;
    layoutReady.current = true;
    // Another window (⌘⇧N) starts from the Home; reopened at startup, it comes back as it was.
    if (!isMainWindow() && !WINDOW_RESTORED) return;
    const st = getSettings();
    const startup = isMainWindow() ? st.startup : "last";
    const startupLayout = isMainWindow() ? st.startupLayout : null;
    // The main window brings back the other windows of the last exit («Come alla chiusura»), then
    // drops the saved sessions of windows that are gone.
    if (isMainWindow())
      void windowApi
        .restore(startup === "last" && restoreEnabled())
        .then(() => windowApi.ids())
        .then(dropOtherSessions)
        .catch(() => {});
    const { servers: srv, webPages: pages, connections: conns, openIds: open } = stateRef.current;
    const known = { server: (id: string) => srv.some((s) => s.id === id), web: (id: string) => pages.some((p) => p.id === id) };
    const isRes = (id: string) => conns.some((c) => c.id === id);
    const chosen = startup === "layout" && startupLayout ? cleanLayout(startupLayout, known) : null;
    const left = chosen ? chosen.left : startup === "last" ? loadLeft() : null;
    // The last page of each server only with the session restore (its resources reconnect with it).
    const lastPages = restoreEnabled() ? loadSections() : {};
    setSections((s) => ({ ...lastPages, ...s, ...(chosen?.sections ?? {}) }));
    if (left && left !== "tool\thome" && capturable(left)) {
      const clean = cleanLayout({ left, right: [], cur: 0, sections: {} }, known).left;
      const [kind, , sec] = clean.split("\t");
      // A resource nobody reopens (no session restore): connected now, as a click would.
      if (!chosen && kind === "ws" && isRes(sec) && !bootSession) select(sec, { connect: true });
      else if (clean !== "tool\thome") goToLocRef.current(clean);
    }
    // A chosen layout connects the resources it shows (the session reopens its own).
    if (chosen) {
      const already = new Set(bootSession?.open ?? []);
      const ids = layoutResources(chosen, isRes).filter((id) => !open.has(id) && !already.has(id));
      if (ids.length)
        void reopenAll(ids, (id) => api.openConnection(id)).then(async (failed) => {
          await reload();
          if (failed.length) notify(`Non connesse all'avvio: ${failed.map((id) => conns.find((c) => c.id === id)?.name ?? id).join(", ")} (apri per vedere l'errore)`, "warn", { key: "startup-layout" });
        });
    }
    const rt = chosen ? { tabs: chosen.right, cur: chosen.cur } : loadRightTabs();
    const tabs = (rt?.tabs ?? []).filter((t) => {
      if (t.startsWith(WEB_PREFIX)) return known.web(t.slice(WEB_PREFIX.length));
      const sid = paneServerId(t);
      return !sid || known.server(sid);
    });
    if (!tabs.length) return;
    const shown = tabs[Math.min(rt!.cur, tabs.length - 1)] ?? tabs[0];
    setRightTabs(tabs);
    setSplit(shown);
    if (!chosen && loadRightTabs()?.hidden) setSplitHidden(true);
    const web = webIdOf(shown);
    if (web) seeWeb(web);
    if (shown === LOCAL_ID) setLocalSeen(true);
    if (shown.endsWith("~2")) setSections((c) => (c[shown] ? c : { ...c, [shown]: "home" }));
  }, [loaded, webReady, seeWeb, reload, select, bootSession]);
  /** Names given to the right tabs (double click on a tab). */
  const tabNames = useTabNames();
  /** Last element focused in each pane, to give it the keyboard back when its tab comes in front. */
  const lastFocus = useRef(new Map<string, HTMLElement>());
  /**
   * After a switch of the right tab (a click on it, ⌘⌥← ⌘⌥→): the keyboard goes into the pane
   * shown, where it was (a terminal, an editor), or into its terminal or editor in view. Not when
   * the pane took the focus by itself meanwhile.
   */
  const focusPaneSoon = useCallback((pane: string) => {
    // A web page is a native view of its own: the keyboard goes into it.
    const web = webIdOf(pane);
    if (web) return void webApi.action(web, "focus").catch(() => {});
    const before = document.activeElement;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const box = document.querySelector<HTMLElement>(`[data-pane-key="${CSS.escape(pane)}"]`);
        if (!box || !box.getClientRects().length) return;
        const now = document.activeElement;
        if (now && now !== before && box.contains(now)) return;
        const visible = (el: Element | null | undefined): el is HTMLElement => !!el && el.isConnected && box.contains(el) && (el.closest(".xterm") ?? el).getClientRects().length > 0;
        const last = lastFocus.current.get(pane);
        // Nothing to type in on view (Note in preview, a dashboard): the pane itself, so the
        // keyboard leaves the other side (a terminal there would keep getting the keys).
        const target = (last !== box && visible(last) ? last : null) ?? [...box.querySelectorAll<HTMLElement>(".xterm-helper-textarea, .cm-content")].find(visible) ?? box;
        target.focus({ preventScroll: true });
      }),
    );
  }, []);
  /** ⌘\ and ⌘K: the other side of the side-by-side view becomes the active one, with the keyboard. */
  const otherSide = useCallback(() => {
    const { showSplit: sp, leftId: left, activeRight: ar } = stateRef.current;
    if (!sp || !left) return;
    setActiveSide(ar ? "left" : "right");
    focusPaneSoon(ar ? left : sp);
  }, [focusPaneSoon]);
  const otherSideRef = useRef(otherSide);
  /** Puts the right side away or brings it back (⌘⇧\, the strip on the right edge): its tabs stay. The keyboard goes to the side in view. */
  const toggleSplit = useCallback(() => {
    const { rightTabs: tabs, showSplit: sp, split: cur, leftId: left } = stateRef.current;
    if (!tabs.length) return;
    setSplitHidden(!!sp);
    const to = sp ? left : cur;
    if (to) focusPaneSoon(to);
  }, [focusPaneSoon]);
  otherSideRef.current = otherSide;
  /** The previous (-1) or next (1) tab of the right side, with the keyboard in it; false if none. */
  const cycleTab = useCallback(
    (dir: 1 | -1) => {
      const { rightTabs: tabs, showSplit: sp, leftId: left } = stateRef.current;
      if (!sp || tabs.length < 2) return false;
      const d = dir === 1 ? 1 : tabs.length - 1;
      const i = tabs.indexOf(sp);
      for (let k = 1; k < tabs.length; k++) {
        const t = tabs[(i + d * k) % tabs.length];
        if (t !== left || paneServerId(t)) {
          switchTab(t);
          focusPaneSoon(t);
          return true;
        }
      }
      return false;
    },
    [switchTab, focusPaneSoon],
  );
  // ⌘⌥← / ⌘⌥→: previous / next tab of the right side; ⌘\: the other side (with the keyboard).
  // Capture: before terminals and editors.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // ⌘⇧\: the right side put away / back (on a US keyboard the key is «|» with ⇧).
      if (e.metaKey && !e.altKey && !e.ctrlKey && e.shiftKey && (e.key === "\\" || e.key === "|")) {
        if (!stateRef.current.rightTabs.length) return;
        e.preventDefault();
        e.stopPropagation();
        toggleSplit();
        return;
      }
      if (e.metaKey && !e.altKey && !e.ctrlKey && !e.shiftKey && e.key === "\\") {
        if (!stateRef.current.showSplit) return;
        e.preventDefault();
        e.stopPropagation();
        otherSideRef.current();
        return;
      }
      // ⌘1…⌘8: the right tab with that number, ⌘9 the last (as in a browser). Only with tabs on
      // the right (put away: it comes back).
      // (The key's code; from a web page the key arrives rebuilt, with only its character.)
      const digit = !e.metaKey || e.altKey || e.ctrlKey || e.shiftKey ? 0 : /^Digit[1-9]$/.test(e.code) ? Number(e.code.slice(5)) : /^[1-9]$/.test(e.key) ? Number(e.key) : 0;
      if (digit) {
        const { rightTabs: tabs, leftId: left } = stateRef.current;
        if (!tabs.length) return;
        e.preventDefault();
        e.stopPropagation();
        const t = digit === 9 ? tabs[tabs.length - 1] : tabs[digit - 1];
        // Missing, already in front, or the page shown on the left (one of a kind): nothing.
        if (!t || (t === left && !paneServerId(t))) return;
        setSplitHidden(false);
        switchTab(t);
        focusPaneSoon(t);
        return;
      }
      if (!e.metaKey || !e.altKey || e.ctrlKey || e.shiftKey || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
      const { rightTabs: tabs, showSplit: sp } = stateRef.current;
      if (!sp || tabs.length < 2) return;
      e.preventDefault();
      e.stopPropagation();
      cycleTab(e.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [cycleTab, switchTab, focusPaneSoon, toggleSplit]);
  // «In corso» (Home, ⌘K): the web pages open; jumping to any open item.
  useEffect(() => {
    const ids = [...new Set([...webSeen, ...webAlive])];
    publishOpen(
      "app:web",
      ids.flatMap((id): OpenItem[] => {
        const pg = webPages.find((x) => x.id === id);
        if (!pg) return [];
        const pane = webPane(id);
        const unread = badgeOf(webState, id);
        return [
          {
            key: openKey(pane, ""),
            pane,
            // On one line: docs:check reads lines like `x: "word",` in this file as help topics.
            section: "", icon: "web",
            title: pg.name,
            detail: webState.titles[id] && webState.titles[id] !== pg.name ? webState.titles[id] : undefined,
            status: unread ? "done" : undefined,
            statusText: unread ? `${unread} da leggere` : undefined,
            lastActive: 0,
            close: () => {
              void webApi.close(id).catch(() => {});
              forgetWebPage(id);
              window.dispatchEvent(new CustomEvent(WEB_CLOSED, { detail: id }));
            },
          },
        ];
      }),
    );
  }, [webSeen, webAlive, webPages, webState]);
  useEffect(() => () => removeOpen("app:web"), []);
  // Resources connected whose server is not mounted yet (its workspace publishes them once shown).
  useEffect(() => {
    const extra = connections.filter((c) => openIds.has(c.id) && !visited.includes(c.serverId));
    for (const c of extra) {
      const srv = servers.find((s) => s.id === c.serverId);
      if (srv) setPaneInfo(srv.id, { title: srv.name, color: srv.color, production: srv.production });
    }
    publishOpen(
      "app:resources",
      extra.map((c) => ({
        key: openKey(c.serverId, c.id),
        pane: c.serverId,
        section: c.id,
        icon: `kind:${c.kind}`,
        title: c.name,
        status: "connected" as const,
        statusText: "Connessa",
        lastActive: 0,
        close: () =>
          void api
            .closeConnection(c.id)
            .then(() => window.dispatchEvent(new CustomEvent(RESOURCES_CLOSED, { detail: [c.id] })))
            .catch((e) => notify(errMsg(e), "err"))
            .then(reload),
      })),
    );
  }, [connections, servers, openIds, visited, reload]);
  useEffect(() => () => removeOpen("app:resources"), []);
  const webInFront = view.mode === "web" ? view.id : null;
  useEffect(() => {
    if (webInFront) touchOpen(openKey(webPane(webInFront), ""));
  }, [webInFront]);
  const goOpen = useCallback(
    (it: OpenItem) => {
      // In a tab of the right side: that tab comes in front, the left side stays.
      const st = stateRef.current;
      if (st.leftId && it.pane !== st.leftId && st.rightTabs.includes(it.pane)) {
        setSplitHidden(false);
        switchTab(it.pane);
        if (paneServerId(it.pane) && it.section) setSection(it.pane, it.section);
        focusOpen(it);
        return;
      }
      const web = webIdOf(it.pane);
      const tool = toolOfPane(it.pane);
      if (web) showWeb(web);
      // A terminal or the files of a project's tab: «Multitasking» where it is, else in front.
      else if (tool) showTool(tool);
      else if (it.pane === LOCAL_ID) {
        if (stateRef.current.showSplit !== LOCAL_ID) showLocal();
      } else if (it.pane.endsWith("~2")) {
        setSection(it.pane, it.section);
        setActiveSide("right");
      } else select(it.pane, it.section ? { section: it.section } : {});
      focusOpen(it);
    },
    [select, showLocal, showWeb, showTool, setSection, switchTab],
  );
  // Asked from a page (the free «Prompt» sending to a tab of Questo Mac).
  useEffect(() => {
    const on = (e: Event) => goOpen((e as CustomEvent<OpenItem>).detail);
    window.addEventListener(GO_OPEN_EVENT, on);
    return () => window.removeEventListener(GO_OPEN_EVENT, on);
  }, [goOpen]);

  // «Indietro»: a tool, or a server on a section; forms are not screens to go back to.
  const locKey =
    view.mode === "workspace" ? `ws\t${view.id}\t${currentSection}` : view.mode === "tool" ? `tool\t${view.tool}` : view.mode === "web" ? `web\t${view.id}` : view.mode === "empty" ? "tool\thome" : null;
  const locRef = useRef(locKey);
  locRef.current = locKey;
  const backSnap = useSyncExternalStore(backstack.subscribe, backstack.snapshot);
  const canBack = backstack.canBack(backSnap, locKey);
  /** A location that still exists (its server, resource or web page). */
  const locValid = useCallback((key: string) => {
    const [kind, id, sec] = key.split("\t");
    if (kind === "web") return stateRef.current.webPages.some((p) => p.id === id);
    if (kind !== "ws") return true;
    const { servers: ss, connections: cs } = stateRef.current;
    return ss.some((s) => s.id === id) && ((TOOL_SECTIONS as readonly string[]).includes(sec) || cs.some((c) => c.id === sec && c.serverId === id));
  }, []);
  const goToLoc = useCallback(
    (key: string) => {
      if (!locValid(key)) return;
      const [kind, id, sec] = key.split("\t");
      if (kind === "ws") select(id, { section: sec });
      else if (kind === "web") showWeb(id);
      // «runbook» in an old back stack is now «procedures».
      else setView({ mode: "tool", tool: (id === "runbook" ? "procedures" : id) as Tool });
    },
    [locValid, select, showWeb],
  );
  goToLocRef.current = goToLoc;
  const goBack = useCallback(() => {
    const key = backstack.back(locRef.current, locValid, Date.now());
    if (key) goToLoc(key);
  }, [locValid, goToLoc]);
  // The left page, for «Come alla chiusura» (once the startup page is shown: the Home before it
  // must not take its place), and the arrangement on screen for «Usa la disposizione attuale».
  const lastLeft = useRef("tool\thome");
  if (capturable(locKey)) lastLeft.current = locKey;
  useEffect(() => {
    if (layoutReady.current && capturable(locKey)) saveLeft(locKey);
  }, [locKey]);
  useEffect(() => {
    setCurrentLayout({ left: lastLeft.current, right: rightTabs, cur: Math.max(0, split ? rightTabs.indexOf(split) : 0), sections });
  }, [locKey, rightTabs, split, sections]);
  useEffect(() => {
    // The mouse's «back» button.
    const onUp = (e: MouseEvent) => {
      if (e.button !== 3) return;
      e.preventDefault();
      goBack();
    };
    window.addEventListener("mouseup", onUp);
    return () => window.removeEventListener("mouseup", onUp);
  }, [goBack]);

  // Pinch on the trackpad: zoom of the whole window (remembered).
  useEffect(() => installPinchZoom(), []);

  // Session: reopen the connections that were open at the last exit (in the background, a few at a time)
  // and show the one that was in front. Saved again on every change once the restore is done.
  const sessionReady = useRef(false);
  useEffect(() => {
    if (sessionReady.current || !connections.length) return;
    sessionReady.current = true;
    const saved = bootSession;
    if (!saved) return;
    // Only resources: a server's File and Terminale open again when used, not at every start.
    const known = new Set(connections.map((c) => c.id));
    const ids = saved.open.filter((id) => known.has(id) && !stateRef.current.openIds.has(id));
    if (!ids.length) return;
    // Mount their workspaces (hidden) so each restores its tabs as soon as it is connected.
    const srvOf = (id: string) => connections.find((c) => c.id === id)?.serverId ?? id;
    const panes = [...new Set(ids.map(srvOf))];
    setVisited((v) => [...v, ...panes.filter((id) => !v.includes(id))]);
    // Each server shows the resource it had in front (the first reopened one).
    for (const id of ids) if (srvOf(id) !== id) setSections((s) => (s[srvOf(id)] ? s : { ...s, [srvOf(id)]: id }));
    notify(`Riapro ${ids.length === 1 ? "la connessione" : `${ids.length} connessioni`} della sessione precedente…`, "info", { key: "reopen" });
    void reopenAll(ids, (id) => api.openConnection(id)).then(async (failed) => {
      await reload();
      if (failed.length) {
        const names = failed.map((id) => connections.find((c) => c.id === id)?.name ?? servers.find((s) => s.id === id)?.name ?? id).join(", ");
        notify(`Non riaperte: ${names} (apri per vedere l'errore)`, "warn", { key: "reopen" });
      }
    });
  }, [connections, servers, reload, bootSession]);
  useEffect(() => {
    if (!sessionReady.current) return;
    // Outside the workspaces (Home, Dashboard…) the last resource in front stays the one to resume.
    const current = view.mode === "workspace" ? (selectedId ?? currentWs) : (currentWs ?? loadAppSession()?.current ?? null);
    // The resources of this window (its servers), not those other windows (⌘⇧N) opened.
    const mine = new Set(visited);
    const serverOf = (id: string) => connections.find((c) => c.id === id)?.serverId ?? id;
    saveAppSession({ open: [...openIds].filter((id) => mine.has(serverOf(id)) || mine.has(id)), current });
  }, [openIds, currentWs, selectedId, view.mode, visited, connections]);
  // Recorded once the previous session is restored: the Home shown meanwhile is not a step.
  useEffect(() => {
    if (locKey && loaded && (sessionReady.current || !connections.length)) backstack.visit(locKey, Date.now());
  }, [locKey, loaded, connections.length]);
  // Recently opened (Home).
  useEffect(() => {
    if (view.mode === "workspace" && (selectedId ?? currentWs)) touchRecentItem((selectedId ?? currentWs)!);
  }, [view.mode, selectedId, currentWs]);

  // Menu bar icon: «Dashboard» or a customer with problems.
  // (Only in the main window, which the backend brings forward: not in every window at once.)
  useEffect(() => {
    if (!isMainWindow()) return;
    const un = listen<string>("monitor:open", async (e) => {
      if (e.payload === "dashboard") return setView({ mode: "tool", tool: "dashboard" });
      // A saved API request checked by the monitor: its server's API tool.
      const api = (await monitorApi.status().catch(() => null))?.apiChecks.find((a) => a.id === e.payload);
      if (api) navigate({ type: "api", connId: api.serverId, requestId: api.id });
      else select(e.payload, { connect: true, active: true });
    });
    return () => void un.then((f) => f()).catch(() => {});
  }, [select]);
  // Tunnels: one of the menu bar's (its server's «Tunnel» tool), a page opened «in Skipper»,
  // and the green dot of the servers with tunnels on.
  useEffect(() => {
    const unOpen = listen<string>("tunnels:open", (e) => isMainWindow() && navigate({ type: "tunnels", connId: e.payload }));
    const unChanged = listen("tunnels:changed", () => void reload());
    // Tunnels or resources added by an approved proposal of Claude Code (mcp/setup.rs).
    const unServers = listen("servers:changed", () => void reload());
    const onWeb = (e: Event) => {
      const id = (e as CustomEvent<string>).detail;
      void reloadWebPages().then(() => showWeb(id));
    };
    window.addEventListener(OPEN_WEB_EVENT, onWeb);
    return () => {
      void unOpen.then((f) => f()).catch(() => {});
      void unChanged.then((f) => f()).catch(() => {});
      void unServers.then((f) => f()).catch(() => {});
      window.removeEventListener(OPEN_WEB_EVENT, onWeb);
    };
  }, [reload, showWeb]);
  // A menu bar widget's menu: «Apri CPU e memoria…», «Apri Spazio su disco…», its settings.
  useEffect(() => {
    if (!isMainWindow()) return;
    const un = listen<MenubarTarget>(MENUBAR_OPEN_EVENT, (e) => {
      if (e.payload === "settings" || e.payload === "background") {
        setView({ mode: "tool", tool: "settings" });
        gotoSettingsCat(e.payload === "settings" ? "barra" : "background");
      } else if (e.payload === "conns" || e.payload === "blocks") navigate({ type: "connections", connId: LOCAL_ID, blocks: e.payload === "blocks" });
      else navigate({ type: "host", connId: LOCAL_ID, procs: e.payload === "procs", disk: e.payload === "disk" });
    });
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  // «Apri con Skipper» from the Finder: files waiting since the start, then each new batch.
  // To the window that has Testi (the main one while nobody has them: src/lib/textsOwner.ts).
  useEffect(() => {
    const take = () =>
      textsHere() &&
      void invoke<string[]>("texts_opened")
        .then((paths) => paths.length && navigate({ type: "texts", connId: LOCAL_ID, paths }))
        .catch(() => {});
    take();
    const un = listen("texts:opened", take);
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  const [splitMenu, setSplitMenu] = useState<{ x: number; y: number } | null>(null);
  const splitChoices = (): SplitChoice[] => {
    const rank = (c: ConnectionConfig) => (openIds.has(c.id) ? 0 : 1);
    const cur = connections.find((c) => c.id === currentSection);
    const srvName = (c: ConnectionConfig) => servers.find((s) => s.id === c.serverId)?.name ?? "";
    // Pages of the server in front first, then the others.
    const curServer = currentWs ?? null;
    const pages = listedPages(webPages).filter((pg) => webPane(pg.id) !== leftId).sort((a, b) => Number(b.serverId === curServer && !!curServer) - Number(a.serverId === curServer && !!curServer) || a.name.localeCompare(b.name));
    return [
      ...(leftId !== LOCAL_ID ? [{ id: LOCAL_ID, label: "Questo Mac", detail: "terminale, file e testi", group: "Questo Mac", local: true }] : []),
      ...pages.map((pg) => ({ id: webPane(pg.id), label: pg.name, detail: pg.url.replace(/^https?:\/\//, "").replace(/\/$/, ""), group: "Pagine web", web: true, icon: pg.icon, open: webSeen.includes(pg.id) })),
      ...(cur ? [{ id: cur.id, label: `${cur.name} — la stessa, per altre tabelle`, group: "Questa risorsa", kind: cur.kind, open: openIds.has(cur.id) }] : []),
      ...connections
        .filter((c) => c.id !== cur?.id)
        .sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name))
        .map((c) => ({ id: c.id, label: c.name, detail: [c.group && c.group !== srvName(c) ? c.group : "", srvName(c)].filter(Boolean).join(" / "), group: "Risorse", kind: c.kind, open: openIds.has(c.id) })),
      // Every server, the one in front too (a second, independent copy): straight on a section.
      ...servers
        .filter((s) => s.ssh)
        .flatMap((s) => {
          const detail = [s.group && s.group !== s.name ? s.group : "", s.id === currentWs ? "lo stesso, una seconda volta" : ""].filter(Boolean).join(" · ");
          return [
            { id: `${s.id}#terminal`, label: `${s.name} · Terminale`, detail, group: "Server", section: "terminal" as Section, keywords: "term shell" },
            { id: `${s.id}#files`, label: `${s.name} · File`, detail, group: "Server", section: "files" as Section },
            { id: `${s.id}#host`, label: `${s.name} · Host`, detail, group: "Server", section: "host" as Section },
            ...(hasLaravel(s, connections.filter((c) => c.serverId === s.id)) ? [{ id: `${s.id}#laravel`, label: `${s.name} · Laravel`, detail, group: "Server", section: "laravel" as Section, keywords: "artisan code migrazioni horizon" }] : []),
            { id: `${s.id}#docker`, label: `${s.name} · Docker`, detail, group: "Server", section: "docker" as Section },
            ...((s.tunnels?.length ?? 0) > 0 ? [{ id: `${s.id}#tunnels`, label: `${s.name} · Tunnel`, detail, group: "Server", section: "tunnels" as Section, keywords: "rdp node-red device" }] : []),
            { id: `${s.id}#home`, label: `${s.name} · Panoramica`, detail, group: "Server", section: "home" as Section },
          ];
        }),
      ...splitTools(projectsView).filter((t) => toolPane(t.id) !== leftId).map((t) => ({ id: toolPane(t.id), label: t.label, group: "Strumenti", tool: t.id, keywords: `${t.words} strumento` })),
      ...(boards ?? []).map((b) => ({ id: boardPane(b.id), label: b.name, detail: "dashboard personale", group: "Dashboard", tool: "dashboard", keywords: "dashboard personale box grafici", open: rightTabs.includes(boardPane(b.id)) })),
    ];
  };

  // «Fissati»: everything that can be pinned (unlike splitChoices, also what is on the left).
  const pinChoices = useMemo((): SplitChoice[] => {
    const srvName = (c: ConnectionConfig) => servers.find((s) => s.id === c.serverId)?.name ?? "";
    return [
      { id: LOCAL_ID, label: "Questo Mac", detail: "terminale, file e testi", group: "Questo Mac", local: true },
      ...listedPages(webPages).sort((a, b) => a.name.localeCompare(b.name)).map((pg) => ({ id: webPane(pg.id), label: pg.name, detail: pg.url.replace(/^https?:\/\//, "").replace(/\/$/, ""), group: "Pagine web", web: true, icon: pg.icon })),
      ...[...connections]
        .sort((a, b) => a.name.localeCompare(b.name))
        .map((c) => ({ id: c.id, label: c.name, detail: [c.group && c.group !== srvName(c) ? c.group : "", srvName(c)].filter(Boolean).join(" / "), group: "Risorse", kind: c.kind })),
      ...[...servers]
        .sort((a, b) => a.name.localeCompare(b.name))
        .flatMap((s) => {
          const detail = s.group && s.group !== s.name ? s.group : "";
          const sec = (section: Section, label: string, keywords?: string) => ({ id: `${s.id}#${section}`, label: `${s.name} · ${label}`, detail, group: "Server", section, color: s.color || undefined, keywords });
          return [
            ...(s.ssh ? [sec("terminal", "Terminale", "term shell"), sec("files", "File"), sec("host", "Host"), ...(hasLaravel(s, connections.filter((c) => c.serverId === s.id)) ? [sec("laravel", "Laravel", "artisan code migrazioni horizon")] : []), sec("logs", "Log"), sec("docker", "Docker"), sec("tunnels", "Tunnel", "rdp node-red device")] : []),
            sec("timeline", "Timeline"),
            sec("api", "API", "http"),
            sec("home", "Panoramica"),
          ];
        }),
      ...splitTools(projectsView).map((t) => ({ id: toolPane(t.id), label: t.label, group: "Strumenti", tool: t.id, keywords: `${t.words} strumento` })),
      ...(boards ?? []).map((b) => ({ id: boardPane(b.id), label: b.name, detail: "dashboard personale", group: "Dashboard", tool: "dashboard", keywords: "dashboard personale box grafici" })),
    ];
  }, [connections, servers, webPages, boards, projectsView]);
  const openPin = useCallback(
    (id: string, side: boolean) => {
      if (side) return openSplitRef.current(id, true, "add");
      const web = webIdOf(id);
      const tool = toolOfPane(id);
      const board = boardIdOf(id);
      if (board) openBoard(board);
      else if (id === LOCAL_ID) showLocal();
      else if (web) showWeb(web);
      else if (tool) showTool(tool);
      else if (id.includes("#")) {
        const [srv, section] = id.split("#") as [string, Section];
        select(srv, { section, active: true });
      } else select(id, { connect: true });
    },
    [showLocal, showWeb, showTool, select],
  );
  const leftSection = currentWs ? (sections[currentWs] ?? "home") : null;
  const pinCurrent = currentWs ? (connections.some((c) => c.id === leftSection) ? leftSection : `${currentWs}#${leftSection}`) : leftId;
  const pinsApi = useMemo<PinsApi>(() => ({ choices: pinChoices, open: openPin, current: pinCurrent }), [pinChoices, openPin, pinCurrent]);

  // The first start after «Ripristina da un backup»: its interface preferences, then a reload.
  useEffect(() => void (isMainWindow() && applyRestoredUi()), []);

  // ⌘K: command palette. Palette (and other) requests to open a table or a query.
  const [palette, setPalette] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // defaultPrevented: the SQL editor used the key (Ctrl-K = delete to end of line on macOS).
      if (!e.defaultPrevented && (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((p) => !p);
      }
    };
    // ⌘J: the Assistente's chat from anywhere. Capture phase, before editors, terminals and the
    // panes that stop the key (in the editors joining lines is ⌃J).
    const onJ = (e: KeyboardEvent) => {
      if (e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "j" && getSettings().aiEnabled) {
        e.preventDefault();
        e.stopPropagation();
        setPalette(false);
        toggleChat();
      }
    };
    const onNav = (e: Event) => {
      const r = (e as CustomEvent<NavRequest>).detail;
      // Taken by the view that hosts the workspace (a project's tab): the view stays as it is.
      if (r.embedded) return;
      // «Questo Mac»: its view takes the request (where it is, if already on the right).
      if (r.connId === LOCAL_ID) {
        setLocalSeen(true);
        if (stateRef.current.showSplit !== LOCAL_ID) showLocal();
        return;
      }
      const t = resolve(r.connId);
      if (!t) return;
      const st = stateRef.current;
      // Addressed to a pane already (the same server on the right): that side becomes the active one.
      if (r.pane) {
        // A tab of the right side not in front: it comes in front.
        if (r.pane !== st.rightPane && r.pane !== st.currentWs && st.rightTabs.includes(r.pane)) (setSplitHidden(false), switchTab(r.pane), focusPaneSoon(r.pane));
        else setActiveSide(r.pane === st.rightPane ? "right" : "left");
        return;
      }
      // A second copy of the server on the right, active (or the only one shown): its requests go there.
      if (!t.resource && st.dupSplit && t.server === st.rightServer && (st.activeRight || st.currentWs !== t.server) && r.type !== "overview") {
        e.stopImmediatePropagation();
        takeNav(r.connId);
        navigate({ ...r, pane: `${t.server}~2` });
        return;
      }
      // File / Terminale belong to the server: re-addressed to it (its workspace takes the request).
      if ((r.type === "files" || r.type === "terminal" || r.type === "api" || r.type === "host" || r.type === "laravel" || r.type === "docker") && t.resource) {
        takeNav(r.connId);
        navigate({ ...r, connId: t.server });
        return;
      }
      if (r.type === "overview") {
        takeNav(r.connId);
        select(r.connId, t.resource ? { connect: true } : { section: "home" });
        return;
      }
      select(r.connId, { connect: true });
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keydown", onJ, true);
    // Capture: before the workspaces' listeners (a request may be readdressed to the right pane).
    window.addEventListener(NAV_EVENT, onNav, true);
    // ⌘K / ⌘J typed with the focus inside a web page (it has its own keyboard).
    const unWeb = listen<{ id: string; key: string }>("web:key", (e) => {
      // Keys typed in a page belong to the window that has it.
      if (!webPageHere(e.payload.id)) return;
      // A click in a page side by side (its clicks never reach this interface): its side is the active one.
      if (e.payload.key === "focus") {
        const { showSplit: sp, leftId: l } = stateRef.current;
        if (sp && sp === webPane(e.payload.id)) setActiveSide("right");
        else if (sp && l === webPane(e.payload.id)) setActiveSide("left");
        return;
      }
      // A shortcut of Skipper typed in a page (⌃Tab, ⌘⌥←/→, ⌘,, F1): the keyboard is back here, the same key goes to the interface.
      if (e.payload.key.startsWith("press:")) {
        const [, m, k] = e.payload.key.split(":");
        const key = decodeURIComponent(k ?? "");
        document.body.dispatchEvent(new KeyboardEvent("keydown", { key, code: key === "Tab" ? "Tab" : "", metaKey: m.includes("m"), ctrlKey: m.includes("c"), altKey: m.includes("a"), shiftKey: m.includes("s"), bubbles: true, cancelable: true }));
        return;
      }
      if (e.payload.key === "k") setPalette((p) => !p);
      else if (e.payload.key === "b") toggleSidebar();
      else if (e.payload.key === "j" && getSettings().aiEnabled) {
        setPalette(false);
        toggleChat();
      }
    });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keydown", onJ, true);
      window.removeEventListener(NAV_EVENT, onNav, true);
      void unWeb.then((f) => f()).catch(() => {});
    };
  }, [select, resolve, showLocal, toggleSidebar, switchTab, focusPaneSoon]);
  const newResource = useCallback((serverId: string) => {
    const s = stateRef.current.servers.find((x) => x.id === serverId);
    if (s) setView({ mode: "edit", conn: emptyConnection(s) });
  }, []);
  const paletteActions = useMemo(
    () => ({
      connect: (id: string) => (stateRef.current.servers.some((s) => s.id === id) ? openServer(id) : select(id, { connect: true })),
      split: openSplit,
      tool: showTool,
      web: showWeb,
      newWeb: () => void editWebPage(null, stateRef.current.servers).then((pg) => pg && showWeb(pg.id)),
      newConnection: () => setView({ mode: "server", server: emptyServer() }),
      newResource,
      brave: (serverId: string) => {
        const s = stateRef.current.servers.find((x) => x.id === serverId);
        if (!s?.ssh) return;
        if (s.agents && s.brave) openBrave(s.id);
        else setView({ mode: "server", server: s, focus: "brave" });
      },
      zoom: (dir: 1 | -1 | 0) => {
        setAppZoom(dir === 0 ? 1 : appZoom() * (dir > 0 ? 1.1 : 1 / 1.1));
        notify(`Zoom ${Math.round(appZoom() * 100)}%`, "info", { key: "zoom" });
      },
      otherSide,
      toggleSplit,
      captureStartup: () => {
        const c = currentLayout();
        if (!c) return;
        setSetting("startupLayout", captureLayout(c.left, c.right, c.cur, c.sections));
        setSetting("startup", "layout");
        notify("All'avvio Skipper mostrerà questa disposizione (Impostazioni → Avvio e comportamento)", "info", { key: "startup-layout" });
      },
      toggleRestore: () => {
        const on = !restoreEnabled();
        setRestoreEnabled(on);
        notify(on ? "All'avvio Skipper riaprirà connessioni, query e terminali" : "All'avvio Skipper non riaprirà più connessioni, query e terminali", "info", { key: "restore-session" });
      },
      checkMonitored: () => {
        setView({ mode: "tool", tool: "dashboard" });
        void monitorApi.runNow();
      },
      checkUpdate: () => void checkUpdateNow().then((msg) => msg && notify(msg, "info")),
      open: goOpen,
    }),
    [select, openSplit, openServer, newResource, showTool, showWeb, goOpen, otherSide, toggleSplit],
  );

  // Skipper's macOS menu (src-tauri/src/appmenu.rs): its choices reach the window in front.
  useEffect(() => {
    const zoom = (dir: 1 | -1 | 0) => {
      // The keyboard in a web page (its native view has the focus): the page's zoom, as ⌘+ there.
      const page = !document.hasFocus() ? webPageInView() : null;
      if (page) window.dispatchEvent(new CustomEvent(WEB_KEY_EVENT, { detail: { id: page, key: dir === 1 ? "zoom-in" : dir === -1 ? "zoom-out" : "zoom-reset" } }));
      else paletteActions.zoom(dir);
    };
    const run: Record<string, () => void> = {
      settings: () => setView({ mode: "tool", tool: "settings" }),
      "paste-plain": () => void pastePlain(),
      "select-all": selectAll,
      "check-update": paletteActions.checkUpdate,
      "new-server": paletteActions.newConnection,
      // On the server in front (the active side's).
      "new-resource": () => {
        const { activeRight: ar, rightServer: rs, currentWs: cw } = stateRef.current;
        const srv = (ar ? rs : cw) ?? cw ?? rs;
        if (srv) paletteActions.newResource(srv);
        else notify("Apri prima il server a cui aggiungere la risorsa", "info");
      },
      "new-web": paletteActions.newWeb,
      "new-note": () => openNotes({ create: "note" }),
      "new-text": () => navigate({ type: "texts", connId: LOCAL_ID, create: true }),
      palette: () => setPalette(true),
      sidebar: toggleSidebar,
      assistant: () => (getSettings().aiEnabled ? toggleChat() : notify("L'Assistente è spento: si accende in Impostazioni → Assistente", "info")),
      "theme-light": () => setTheme("light"),
      "theme-dark": () => setTheme("dark"),
      "theme-system": () => setTheme("system"),
      "zoom-in": () => zoom(1),
      "zoom-out": () => zoom(-1),
      "zoom-reset": () => zoom(0),
      home: () => showTool("home"),
      back: goBack,
      dashboard: () => showTool("dashboard"),
      local: () => showTool("local"),
      notes: () => showTool("notes"),
      passwords: () => showTool("passwords"),
      "other-side": otherSide,
      "tab-prev": () => void cycleTab(-1),
      "tab-next": () => void cycleTab(1),
      help: () => openHelp(),
      "whats-new": () => openHelp("novita"),
      tour: () => showTour(__APP_VERSION__),
      "export-log": () =>
        void diagApi
          .export()
          .then((path) => {
            notify(`Log esportato in ${shortPath(path)}`);
            return import("@tauri-apps/plugin-opener").then((o) => o.revealItemInDir(path));
          })
          .catch((e) => notify(errMsg(e), "err")),
    };
    const un = listen<string>("menu:action", (e) => run[e.payload]?.());
    return () => void un.then((f) => f()).catch(() => {});
  }, [paletteActions, toggleSidebar, showTool, goBack, otherSide, cycleTab]);

  // Drag & drop of tables / rows onto a connection: quick copy; hovering a connection
  // in the sidebar opens it, so the drop can land on one of its tables.
  const dndRef = useRef({ connections, openIds });
  dndRef.current = { connections, openIds };
  useEffect(() => {
    setDropHandlers({
      drop: (p, target) =>
        openQuickCopy({
          source: p.kind === "rows" ? { connId: p.connId, schema: p.schema, table: p.table, keys: p.keys } : { connId: p.connId, schema: p.schema, tables: p.tables },
          target, pick: "target",
        }),
      // The right pane is already visible: no need to switch.
      spring: (id) => {
        const srv = stateRef.current.connections.find((c) => c.id === id)?.serverId;
        if (srv && srv === stateRef.current.rightServer && srv !== stateRef.current.currentWs) return;
        select(id, { connect: true });
      },
      rejects: (id) => {
        const k = dndRef.current.connections.find((c) => c.id === id)?.kind;
        return !k || !supports(k, "copy");
      },
    });
  }, [select]);

  const editServer = (id: string, focus?: "brave" | "agents") => {
    const srv = rawServers.find((x) => x.id === id);
    if (srv) setView({ mode: "server", server: srv, focus });
  };
  const editResource = (conn: ConnectionConfig) => setView({ mode: "edit", conn });
  /** Leaves a form: back to what was being edited, if it still exists. */
  const backTo = (id: string) => {
    if (id && resolve(id)) select(id);
    else setView({ mode: "empty" });
  };
  // For «Comandi su più server»: the tags of the resources too (the filter searches them).
  const sshServers = useMemo(
    () => servers.filter((s) => s.ssh).map((s) => ({ ...serverConn(s), tags: [...new Set([...s.tags, ...connections.filter((c) => c.serverId === s.id).flatMap((c) => c.tags)])] })),
    [servers, connections],
  );
  const paletteConns = useMemo(() => [...connections, ...servers.map(serverConn)], [connections, servers]);

  // What the active side shows: the sidebar and ⌘K highlight it and act on it.
  const rightSel = rightServer && rightPane ? (((TOOL_SECTIONS as readonly string[]).includes(sections[rightPane] ?? "home") ? rightServer : sections[rightPane]) ?? rightServer) : null;
  const activeSelectedId = activeRight ? rightSel : selectedId;
  const activeServer = activeRight ? rightServer : currentWs;
  const activeTool = activeRight ? (toolOfPane(showSplit) ?? (showSplit === LOCAL_ID ? "local" : null)) : view.mode === "tool" ? view.tool : null;
  const activeWeb = activeRight ? (showSplit ? webIdOf(showSplit) : null) : view.mode === "web" ? view.id : null;
  const labelCtx = { servers, resources: connections, webPages, sections, boards: boards ?? [] };
  const tabBar = rightTabs.map((t) => {
    const srv = servers.find((s) => s.id === paneServerId(t));
    const b = boardIdOf(t);
    // A personal dashboard with an alert that holds: a red dot.
    const w = webIdOf(t);
    return { key: t, label: paneLabel(t, labelCtx), name: tabNames[t], dot: srv ? serverDot(srv) : b && boardAlerting.has(b) ? "#dc2626" : null, production: !!srv?.production, unread: w ? badgeOf(webState, w) : 0, disabled: t === leftId && !paneServerId(t) };
  });
  const tabsUnread = tabBar.reduce((n, t) => n + t.unread, 0);
  /** A pane of the side-by-side view: its width, and a click in it makes its side the active one (blue line on top). */
  const paneBox = (key: string, left: boolean, right: boolean, children: React.ReactNode) => {
    const shown = left || right;
    const active = !!showSplit && ((left && !activeRight) || (right && activeRight));
    return (
      <div
        key={key}
        className={shown ? `relative h-full min-w-0 overflow-hidden outline-none ${right ? "order-3 flex-1" : "order-1"} ${left && !showSplit ? "flex-1" : ""}` : "hidden"}
        style={left && showSplit ? { flex: "0 1 var(--split)", minWidth: Math.min(MIN_PANE, 400) } : right ? { minWidth: Math.min(MIN_PANE, 400) } : undefined}
        onPointerDownCapture={showSplit && shown ? () => setActiveSide(right ? "right" : "left") : undefined}
        onFocusCapture={(e) => {
          if (!(e.target as HTMLElement).closest("[role=tablist]")) lastFocus.current.set(key, e.target as HTMLElement);
        }}
        data-pane-box
        data-pane-key={key}
        tabIndex={-1}
      >
        {showSplit && shown && <div className={`pointer-events-none absolute inset-x-0 top-0 z-30 h-0.5 ${active ? "bg-sky-500" : "bg-transparent"}`} title={active ? "Lato attivo" : undefined} />}
        {/* Same structure on both sides (the pane is not remounted when it changes side). */}
        <div className={`absolute inset-x-0 top-0 ${right ? "bottom-6" : "bottom-0"}`}>
          <SideContext.Provider value={!showSplit || active}>{children}</SideContext.Provider>
        </div>
        {right && (
          <div className="absolute inset-x-0 bottom-0">
            <RightTabs
              tabs={tabBar}
              cur={rightTabs.indexOf(key)}
              onPick={(i) => (switchTab(rightTabs[i]), focusPaneSoon(rightTabs[i]))}
              onRename={(i, name) => setTabName(rightTabs[i], name)}
              onAdd={(e) => setSplitMenu({ x: e.clientX, y: e.clientY })}
              onClose={(i) => closeTab(rightTabs[i])}
              onCloseOthers={(i) => closeOtherTabs(rightTabs[i])}
              onCloseAll={closeAllTabs}
              onHide={toggleSplit}
              onMove={(from, to) =>
                setRightTabs((tabs) => {
                  const next = [...tabs];
                  next.splice(to, 0, next.splice(from, 1)[0]);
                  return next;
                })
              }
            />
          </div>
        )}
      </div>
    );
  };
  const toolView = (t: SplitTool, shown: boolean) => {
    switch (t) {
      case "home":
        return (
          <HomeView
            loaded={loaded}
            servers={servers}
            connections={connections}
            openIds={openIds}
            onOpen={(id) => (servers.some((s) => s.id === id) ? openServer(id) : select(id, { connect: true }))}
            onDashboard={() => showTool("dashboard")}
            onGoOpen={goOpen}
            onNewServer={() => setView({ mode: "server", server: emptyServer() })}
          />
        );
      case "projects":
        return <ProjectsView onEditServer={editServer} onEditResource={editResource} onNewResource={newResource} onChanged={() => void reload()} />;
      case "dashboard":
        return <BoardsView connections={connections} onOpen={(id) => (select(id), reload())} />;
      case "multi":
        return <MultiQueryView connections={connections} />;
      case "multicmd":
        return <MultiCommandView connections={sshServers} />;
      case "procedures":
        return <ProceduresView connections={sshServers} active={shown} />;
      case "prodlog":
        return <ProdLogView connections={paletteConns} />;
      case "passwords":
        return <PasswordsView />;
      case "notes":
        return <NotesView />;
      case "prompts":
        return <PromptsView />;
      case "assistance":
        return <AssistanceView />;
      case "news":
        return <NewsView />;
      case "mcp":
        return <McpView />;
      case "help":
        return <HelpView topic={helpTopic} />;
      case "diff":
        return <SchemaDiffView connections={connections} />;
      case "datadiff":
        return <DataDiffView connections={connections} />;
      case "profiles":
        return <CopyProfilesView connections={connections} />;
    }
  };

  const locked = useLocked();
  return (
    <>
    <LockScreen />
    <PinsContext.Provider value={pinsApi}>
    <div className="flex h-full" inert={locked}>
      <Sidebar
        servers={servers}
        connections={connections}
        openIds={openIds}
        selectedId={activeSelectedId}
        currentServer={activeServer}
        // A server: the page it was on (clicked again while in front: its overview).
        onSelect={(id) => (servers.some((s) => s.id === id) && activeServer === id ? select(id, { section: "home" }) : select(id, { active: true }))}
        onConnect={(id) => (servers.some((s) => s.id === id) ? openServer(id) : select(id, { connect: true }))}
        onSplit={leftId ? openSplit : undefined}
        onNewServer={(group) => setView({ mode: "server", server: emptyServer(group) })}
        onNewResource={newResource}
        onEditServer={editServer}
        onEditResource={(id) => {
          const conn = connections.find((c) => c.id === id);
          if (conn) editResource(conn);
        }}
        onDuplicateServer={(id) => {
          const srv = rawServers.find((x) => x.id === id);
          // A private copy: the team share and the identity stay with the original.
          if (srv) setView({ mode: "server", server: { ...srv, id: "", name: `${srv.name} (copia)`, share: null, defaultResource: null }, copyFrom: id });
        }}
        onDuplicateResource={(id) => {
          const conn = connections.find((c) => c.id === id);
          if (conn) setView({ mode: "edit", conn: { ...conn, id: "", name: `${conn.name} (copia)` }, copyFrom: id });
        }}
        onServerTool={(id, tool) => select(id, { section: tool })}
        onDisconnect={(ids) => {
          void (async () => {
            for (const id of ids) await api.closeConnection(id).catch((e) => notify(errMsg(e), "err"));
            window.dispatchEvent(new CustomEvent(RESOURCES_CLOSED, { detail: ids }));
            await reload();
          })();
        }}
        onCloseServer={(id) => void closeServer(id)}
        onToggleAgents={(rid) => {
          const res = connections.find((c) => c.id === rid);
          if (res) void setAgentsAllowed(res, !agentsAllowed(res)).then(reload, (e) => notify(errMsg(e), "err"));
        }}
        onToggleDefault={(rid) => {
          const res = connections.find((c) => c.id === rid);
          const srv = res && rawServers.find((x) => x.id === res.serverId);
          if (srv) void api.saveServer({ ...srv, defaultResource: srv.defaultResource === rid ? null : rid }).then(reload, (e) => notify(errMsg(e), "err"));
        }}
        tool={activeTool}
        webPage={activeWeb}
        onWebPage={showWeb}
        openWebPages={[...new Set([...webSeen, ...webAlive])]}
        onTool={showTool}
        collapsed={collapsed}
        onToggle={toggleSidebar}
        canBack={canBack}
        onBack={goBack}
      />
      <main className="min-w-0 flex-1 overflow-hidden">
        {view.mode === "tool" && view.tool === "settings" && <SettingsView />}
        <TourHost />
        <ProposalHost />
        <BatchHost />
        <BraveBar />
        <HelpdeskPills />
        <InvestigationHost />
        {view.mode === "server" && (
          <ServerForm
            initial={view.server}
            copyFrom={view.copyFrom}
            focus={view.focus}
            groups={groups}
            resources={connections.filter((c) => c.serverId === view.server.id)}
            onSaved={async (srv, isNew) => {
              await reload();
              // A new server: straight to its first resource.
              if (isNew && !view.copyFrom) setView({ mode: "edit", conn: emptyConnection(srv) });
              else {
                setView({ mode: "workspace", id: srv.id });
                if (isNew) setSection(srv.id, "home");
              }
            }}
            onCancel={() => backTo(view.server.id)}
            onDeleted={async () => {
              await reload();
              setView({ mode: "empty" });
            }}
          />
        )}
        {view.mode === "edit" && (
          <ConnectionForm
            initial={view.conn}
            copyFrom={view.copyFrom}
            servers={rawServers}
            onSaved={async (c) => {
              await reload();
              setView({ mode: "workspace", id: c.serverId });
              setSection(c.serverId, c.id);
            }}
            onCancel={() => backTo(view.conn.id || view.conn.serverId)}
            onDeleted={async () => {
              await reload();
              if (view.conn.serverId) select(view.conn.serverId, { section: "home" });
              else setView({ mode: "empty" });
            }}
          />
        )}
        {/* Servers stay mounted (hidden) so open databases, tabs, query sessions, folders and
            shells survive switching between them. */}
        <div ref={panesRef} className={leftId ? "flex h-full" : "hidden"} style={{ "--split": `${splitPct}%` } as React.CSSProperties}>
          {[
            ...visited.map((id) => ({ pane: id, id })),
            // Same server on both sides: a second, independent workspace on the right.
            // (Kept mounted while a tab of the right side has it: its terminals survive switching tabs.)
            ...[...new Set([split, ...rightTabs].filter((p): p is string => !!p?.endsWith("~2")))].map((pane) => ({ pane, id: pane.slice(0, -2) })),
          ].map(({ pane, id }) => {
            const server = servers.find((s) => s.id === id);
            if (!server) return null;
            const left = pane === leftId;
            const right = pane === rightPane;
            const shown = left || right;
            return paneBox(
              wsGen[id] ? `${pane}#${wsGen[id]}` : pane,
              left,
              right,
                <ActiveContext.Provider value={shown}>
                  <PaneContext.Provider value={pane}>
                    <ServerWorkspace
                      server={server}
                      resources={connections.filter((c) => c.serverId === id)}
                      openIds={openIds}
                      section={sections[pane] ?? "home"}
                      onSection={(sec) => setSection(pane, sec)}
                      onStart={(rid) => {
                        setSection(pane, rid);
                        if (!openIds.has(rid)) setConnectReq({ id: rid, pane });
                      }}
                      connectReq={connectReq?.pane === pane ? connectReq.id : null}
                      onAutoConnect={() => setConnectReq(null)}
                      onEditServer={() => editServer(id)}
                      onEditResource={editResource}
                      onNewResource={() => newResource(id)}
                      onChanged={reload}
                      compact={!!showSplit}
                      secondary={pane.endsWith("~2")}
                      onSplit={right ? undefined : (e) => setSplitMenu({ x: e.clientX, y: e.clientY })}
                      onCloseSplit={right ? () => split && closeTab(split) : undefined}
                    />
                  </PaneContext.Provider>
                </ActiveContext.Provider>,
            );
          })}
          {/* «Questo Mac»: one instance, kept mounted once opened (its terminals stay alive), on
              its own, on the left or on the right of a server. */}
          {(localSeen || leftId === LOCAL_ID || showSplit === LOCAL_ID) &&
            (() => {
              const left = leftId === LOCAL_ID;
              const right = showSplit === LOCAL_ID;
              const shown = left || right;
              return paneBox(
                LOCAL_ID,
                left,
                right,
                  <ActiveContext.Provider value={shown}>
                    <PaneContext.Provider value={LOCAL_ID}>
                      <LocalWorkspace
                        compact={!!showSplit}
                        onSplit={left ? (e) => setSplitMenu({ x: e.clientX, y: e.clientY }) : undefined}
                        onCloseSplit={right ? () => split && closeTab(split) : undefined}
                      />
                    </PaneContext.Provider>
                  </ActiveContext.Provider>,
              );
            })()}
          {/* «Pagine web»: one instance each, kept mounted once opened (the page stays loaded), on
              its own, on the left or on the right. */}
          {/* Web pages: a native view each, in the window that shows it last (⌘⇧N). */}
          {webSeen.map((wid) => {
            const pg = webPages.find((x) => x.id === wid);
            if (!pg) return null;
            const pane = webPane(wid);
            const left = leftId === pane;
            const right = showSplit === pane;
            const shown = left || right;
            return paneBox(
              pane,
              left,
              right,
                <ActiveContext.Provider value={shown}>
                  <PaneContext.Provider value={pane}>
                    <WebPageView
                      page={pg}
                      servers={servers}
                      compact={!!showSplit}
                      onSplit={left ? (e) => setSplitMenu({ x: e.clientX, y: e.clientY }) : undefined}
                      onCloseSplit={right ? () => split && closeTab(split) : undefined}
                      onClosed={() => webClosed(wid)}
                    />
                  </PaneContext.Provider>
                </ActiveContext.Provider>,
            );
          })}
          {/* Tools: one instance each, kept mounted (results survive switching away), on their own,
              on the left or on the right; Registro and Password only while shown. */}
          {SPLIT_TOOLS.map(({ id }) => {
            const pane = toolPane(id);
            const left = leftId === pane;
            const right = showSplit === pane;
            const shown = left || right;
            // Home only while shown (its timers); «Multitasking» from its first visit on, so the
            // projects open in it (terminals, files, servers) survive a visit elsewhere.
            if ((id === "prodlog" || id === "passwords" || id === "home") && !shown) return null;
            if (id === "projects" && !shown && !projectsSeen) return null;
            return paneBox(
              pane,
              left,
              right,
              <ActiveContext.Provider value={shown}>
                <PaneContext.Provider value={pane}>
                  <ToolPane tool={id} compact={!!showSplit} onSplit={left ? (e) => setSplitMenu({ x: e.clientX, y: e.clientY }) : undefined} onCloseSplit={right ? () => split && closeTab(split) : undefined}>
                    {toolView(id, shown)}
                  </ToolPane>
                </PaneContext.Provider>
              </ActiveContext.Provider>,
            );
          })}
          {/* Personal dashboards opened on the right («Apri a lato»): one pane each while it is a tab. */}
          {rightTabs
            .filter((t) => boardIdOf(t))
            .map((pane) => {
              const right = showSplit === pane;
              return paneBox(
                pane,
                false,
                right,
                <ActiveContext.Provider value={right}>
                  <PaneContext.Provider value={pane}>
                    <ToolPane tool="dashboard" compact={!!showSplit} onCloseSplit={right ? () => split && closeTab(split) : undefined}>
                      <BoardView id={boardIdOf(pane)!} side />
                    </ToolPane>
                  </PaneContext.Provider>
                </ActiveContext.Provider>,
              );
            })}
          {showSplit && divider}
          {splitHidden && rightTabs.length > 0 && (
            <button
              className="order-3 flex w-5 shrink-0 flex-col items-center gap-1 border-l border-zinc-200 bg-zinc-100 pt-2 text-[10px] text-zinc-500 tabular-nums hover:bg-zinc-200 hover:text-zinc-900 dark:border-zinc-800 dark:bg-zinc-900 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
              title={`Mostra la vista affiancata (⌘⇧\\) · ${tabBar.map((t) => t.name || t.label).join(", ")}${tabsUnread > 0 ? ` · ${tabsUnread} da leggere` : ""}`}
              onClick={toggleSplit}
            >
              <PanelRightOpen className="size-3.5" />
              {rightTabs.length}
              {tabsUnread > 0 && <span className="rounded-full bg-red-500 px-1 text-[9px] font-semibold text-white">{tabsUnread}</span>}
            </button>
          )}
        </div>
        {splitMenu && <SplitPicker {...splitMenu} choices={splitChoices()} pct={splitPct} chosen={splitSize && Math.abs(splitSize.pct - splitPct) < 0.2 ? splitSize.i : undefined} onPick={(id, pct, i) => (chooseSplitSize(pct, i), openSplit(id))} onClose={() => setSplitMenu(null)} onSize={split ? chooseSplitSize : undefined} />}
      </main>
      {/* Before DialogHost: its confirmations must stack above the quick copy. */}
      <QuickCopyHost />
      <NoteReminders />
      {isMainWindow() && <WorklogReminder />}
      {isMainWindow() && <NewsBackground />}
      {/* A dashboard full screen: under the dialogs, over everything else. */}
      <BoardPresent />
      <DialogHost />
      <DragGhost />
      {/* ⌃Tab: the first open thing is the one in front only when something open is shown. */}
      <OpenSwitcher onGo={goOpen} fromItem={view.mode === "workspace" || view.mode === "web" || (view.mode === "tool" && view.tool === "local")} />
      {palette && <CommandPalette connections={paletteConns} openIds={openIds} currentId={activeSelectedId} actions={paletteActions} onClose={() => setPalette(false)} />}
      <JobsPanel />
      <AiPanelHost />
      <ChatPanel />
    </div>
    </PinsContext.Provider>
    </>
  );
}
