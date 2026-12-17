/**
 * ⌘K: jump to something already open («Aperte»), a connection, a table (favourites and recent
 * first), a saved query or a tool, by typing a few letters of it.
 */
import { windowApi } from "../../lib/window";
import { splitTools, toolPane } from "../../lib/toolPanes";
import { fuzzy } from "../../lib/fuzzy";
import { useAiBlocked } from "../ai/AiButton";
import { openChat } from "../ai/chatStore";
import { LifeBuoy, FolderGit2, MessageSquareText, NotebookPen, Newspaper, Cable, Activity, BookOpen, Box, BookmarkCheck, Bot, Clock, Columns2, Database, Diff, Download, Eye, FileCode, FolderOpen, GitCompare, Globe, History, Home, KeyRound, Layers, LayoutDashboard, ListChecks, Play, Plus, RefreshCw, ScrollText, Search, Server, Settings, Sparkles, SquareTerminal, Star, Table2, Webhook, Wrench, Zap, ZoomIn, ZoomOut, Plug, Maximize2, Flame } from "lucide-react";
import { useSettings } from "../../lib/settings";
import { useEffect, useMemo, useRef, useState } from "react";
import { connLabel, mcpServersApi, toolsApi, type ConnectionConfig, type McpSavedCall, type McpServer, type SavedQuery } from "../../lib/api";
import { openMcpServer, runSavedCall } from "../../lib/mcpSaved";
import { openBoard, presentBoard, useBoards } from "../../lib/boards";
import { restoreEnabled } from "../../lib/session";
import { loadedTables, navigate, useTableLists, type TableRef } from "../../lib/nav";
import { profilesApi, profileTables, runProfile, type CopyProfile } from "../../lib/profiles";
import { isFiles, isSql } from "../../lib/capabilities";
import { expandCommand, termApi, type QuickCommand } from "../terminal/termApi";
import { openInvestigation } from "../agents/InvestigationDialog";
import { startFleet } from "../terminal/BravePanel";
import { maintenanceOf, setMaintenance, useMonitor } from "../../lib/monitor";
import { startMaintenance } from "../../lib/maintenance";
import { listedPages, useWebPages, webPane } from "../../lib/webpages";
import { recentOpen, useOpenItems, type OpenItem } from "../../lib/openitems";
import { openIcon } from "../home/OpenNow";
import { copyPassword, loginHost, openPasswords, usePasswords } from "../../lib/passwords";
import { openNotes, useNotes } from "../../lib/notes";
import { openFreePrompts } from "../../lib/prompts";
import { matches as noteMatches, noteTitle, snippet as noteSnippet, KIND_LABEL } from "../../lib/noteText";

export interface PaletteActions {
  connect: (id: string) => void;
  split: (id: string) => void;
  tool: (t: "dashboard" | "multi" | "multicmd" | "procedures" | "diff" | "datadiff" | "profiles" | "prodlog" | "help" | "settings" | "home" | "local" | "passwords" | "notes" | "prompts" | "assistance" | "news" | "mcp" | "projects") => void;
  newConnection: () => void;
  newResource: (serverId: string) => void;
  /** The Brave window of a server, or its form at «Modalità brave» when it isn't enabled. */
  brave: (serverId: string) => void;
  checkUpdate: () => void;
  checkMonitored: () => void;
  toggleRestore: () => void;
  captureStartup: () => void;
  otherSide: () => void;
  /** Puts the right side of «Affianca» away or brings it back. */
  toggleSplit: () => void;
  zoom: (dir: 1 | -1 | 0) => void;
  /** Shows a «Pagina web». */
  web: (id: string) => void;
  /** Adds a «Pagina web». */
  newWeb: () => void;
  /** Brings an open item («Aperte») in front. */
  open: (it: OpenItem) => void;
}

interface Item {
  key: string;
  section: string;
  icon: typeof Table2;
  label: string;
  detail?: string;
  /** Extra text matched by the search but not shown. */
  terms?: string;
  prod?: boolean;
  run: () => void;
}


export function CommandPalette({
  connections,
  openIds,
  currentId,
  actions,
  onClose,
}: {
  connections: ConnectionConfig[];
  openIds: Set<string>;
  currentId: string | null;
  actions: PaletteActions;
  onClose: () => void;
}) {
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const [saved, setSaved] = useState<SavedQuery[]>([]);
  const [profiles, setProfiles] = useState<CopyProfile[]>([]);
  const [quick, setQuick] = useState<QuickCommand[]>([]);
  const [mcpSaved, setMcpSaved] = useState<McpSavedCall[]>([]);
  const boards = useBoards();
  const [mcpServers, setMcpServers] = useState<McpServer[]>([]);
  const { recent, favorites } = useTableLists();
  const webPages = listedPages(useWebPages().pages);
  const { logins } = usePasswords();
  const { notes } = useNotes();
  const opened = useOpenItems();
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    toolsApi.savedList(null).then(setSaved, () => {});
    mcpServersApi.savedList().then(setMcpSaved, () => {});
    mcpServersApi.list().then((v) => setMcpServers(v.filter((s) => s.enabled)), () => {});
    profilesApi.list().then(setProfiles, () => {});
  }, []);
  const byId = useMemo(() => new Map(connections.map((c) => [c.id, c])), [connections]);
  const current = currentId ? byId.get(currentId) : undefined;
  const mon = useMonitor();
  // Quick commands belong to the server (its terminal).
  const quickOf = current?.serverId || currentId;
  useEffect(() => {
    if (quickOf) termApi.quickList(quickOf).then(setQuick, () => setQuick([]));
  }, [quickOf]);

  // Assistente: a question about the view in front (its context is published by the view).
  const aiOn = !useAiBlocked(current);
  const { projectsView } = useSettings();
  // The chat sends the screen in front by itself (aiContext.ts).
  const askClaude = (question?: string) => openChat(question);

  const items = useMemo(() => {
    const out: Item[] = [];
    const tableItem = (t: TableRef, section: string, icon: typeof Table2): Item | null => {
      const c = byId.get(t.connId);
      if (!c) return null;
      return {
        key: `${section}:${t.connId}:${t.schema}.${t.table}`,
        section,
        icon,
        label: t.table,
        detail: `${connLabel(c)} · ${t.schema}`,
        terms: `${c.name} ${c.group} ${t.schema}`,
        prod: c.production,
        run: () => navigate({ type: "table", ...t }),
      };
    };
    const seen = new Set<string>();
    const push = (it: Item | null) => {
      if (!it) return;
      const id = it.key.slice(it.key.indexOf(":"));
      if (it.section !== "Connessioni" && seen.has(id)) return;
      seen.add(id);
      out.push(it);
    };
    // What is open now, the most recent first: a section with tabs is listed through its tabs.
    {
      const openList = recentOpen(opened.items, opened.panes);
      for (const { it, where } of q.trim() ? openList : openList.slice(0, 8))
        push({
          key: `Aperte:${it.key}`,
          section: "Aperte",
          icon: openIcon(it.icon),
          label: it.title,
          detail: [it.statusText, where, it.detail].filter(Boolean).join(" · "),
          terms: "aperta in corso scheda",
          prod: opened.panes[it.pane]?.production,
          run: () => actions.open(it),
        });
    }
    // Password: only while typing (like saved queries), never the password itself.
    if (q.trim())
      for (const l of logins) {
        const detail = [l.username, loginHost(l)].filter(Boolean).join(" · ");
        push({ key: `Password:${l.id}`, section: "Password", icon: KeyRound, label: l.name, detail, terms: "password accesso login credenziali", run: () => openPasswords({ select: l.id }) });
        push({ key: `Password:copy:${l.id}`, section: "Password", icon: KeyRound, label: `Copia la password di ${l.name}`, detail, terms: "password accesso login credenziali appunti", run: () => void copyPassword(l) });
      }
    // Note: only while typing; found by title, tags or by all the words in their text.
    if (q.trim())
      for (const n of notes) {
        const hit = noteMatches(n, q);
        push({ key: `Note:${n.id}`, section: "Note", icon: NotebookPen, label: noteTitle(n), detail: [KIND_LABEL[n.kind], n.done ? "fatta" : "", n.tags.map((t) => `#${t}`).join(" "), noteSnippet(n.body, 60)].filter(Boolean).join(" · "), terms: hit ? q : "nota appunti", run: () => openNotes({ select: n.id }) });
      }
    favorites.forEach((t) => push(tableItem(t, "Preferite", Star)));
    recent.forEach((t) => push(tableItem(t, "Recenti", Clock)));
    for (const c of connections) {
      // Servers come as their SFTP pseudo-connection (id = serverId).
      const isServer = c.serverId === c.id;
      const server = isServer ? undefined : byId.get(c.serverId);
      push({
        key: `Connessioni:${c.id}`,
        section: "Connessioni",
        icon: isServer ? Server : isFiles(c.kind) ? FolderOpen : Database,
        label: isServer ? `${c.name} (server)` : c.name,
        detail: isServer
          ? `${c.group || "senza workspace"} · ${c.ssh ? `${c.ssh.user}@${c.ssh.host}` : "questo computer"}`
          : `${c.group || "senza workspace"}${server && server.name !== c.group ? ` › ${server.name}` : ""} · ${c.kind}${openIds.has(c.id) ? " · connessa" : ""}`,
        terms: `${c.group} ${c.host} ${c.tags.join(" ")}`,
        prod: c.production,
        run: () => actions.connect(c.id),
      });
    }
    for (const pg of webPages)
      push({ key: `Pagine web:${pg.id}`, section: "Pagine web", icon: Globe, label: pg.name, detail: pg.url.replace(/^https?:\/\//, ""), terms: "pagina web sito browser", run: () => actions.web(pg.id) });
    // Tables of the open workspaces: only when searching (they can be thousands).
    if (q.trim()) loadedTables().forEach((t) => push(tableItem(t, "Tabelle", t.kind === "view" ? Eye : Table2)));
    for (const s of saved) {
      const c = s.connId ? byId.get(s.connId) : current && isSql(current.kind) ? current : undefined;
      if (!c) continue;
      push({
        key: `Query salvate:${s.id}`,
        section: "Query salvate",
        icon: FileCode,
        label: s.name,
        detail: `${s.connId ? c.name : `su ${c.name}`} · ${s.sql.replace(/\s+/g, " ").slice(0, 60)}`,
        terms: s.sql,
        run: () => navigate({ type: "query", connId: c.id, sql: s.sql, title: s.name }),
      });
    }
    for (const p of profiles) {
      const dst = byId.get(p.data.targetId);
      push({
        key: `Profili di copia:${p.id}`,
        section: "Profili di copia",
        icon: Play,
        label: `Esegui: ${p.name}`,
        detail: `${byId.get(p.data.sourceId)?.name ?? "?"} → ${dst?.name ?? "?"}`,
        terms: profileTables(p.data).map((t) => t.source).join(" "),
        prod: dst?.production,
        run: () => void runProfile(p),
      });
    }
    const act = (key: string, icon: typeof Table2, label: string, run: () => void, detail?: string) => push({ key: `Azioni:${key}`, section: "Azioni", icon, label, detail, run });
    if (current && isSql(current.kind)) act("newq", FileCode, `Nuova query su ${current.name}`, () => navigate({ type: "query", connId: current.id, sql: "" }));
    if (current?.ssh && !isFiles(current.kind))
      act("files", FolderOpen, `Sfoglia file sul server di ${current.name}`, () => navigate({ type: "files", connId: current.id }), `${current.ssh.user}@${current.ssh.host}`);
    const canTerm = !!current?.ssh && current.kind !== "s3";
    if (current && canTerm) {
      act("terminal", SquareTerminal, `Terminale su ${current.name}`, () => navigate({ type: "terminal", connId: current.id }), `${current.ssh!.user}@${current.ssh!.host}`);
      for (const qc of quick)
        push({
          key: `Comandi rapidi:${qc.id}`,
          section: "Comandi rapidi",
          icon: Zap,
          label: qc.name,
          detail: `${current.name} · ${expandCommand(qc.command, current.appPath)}`,
          terms: qc.command,
          prod: current.production,
          run: () => navigate({ type: "terminal", connId: current.id, command: qc.command }),
        });
    }
    if (current) act("api", Webhook, `API su ${current.serverName ?? current.name}`, () => navigate({ type: "api", connId: current.serverId || current.id }), "http rest chiamate richieste insomnia postman curl endpoint");
    if (current)
      for (const c of connections.filter((c) => c.id !== current.id && openIds.has(c.id)))
        act(`split-${c.id}`, Columns2, `Affianca ${c.name}`, () => actions.split(c.id), "vista affiancata");
    if (current) act("split-local", Columns2, "Affianca Questo Mac", () => actions.split("local"), "vista affiancata locale terminale mac");
    if (current) for (const pg of webPages) act(`split-web-${pg.id}`, Columns2, `Affianca ${pg.name}`, () => actions.split(webPane(pg.id)), "vista affiancata pagina web sito");
    // Any server straight on its Terminale or File (the one in front too: a second copy), and the tools.
    for (const c of connections.filter((c) => c.serverId === c.id && c.ssh)) {
      act(`split-term-${c.id}`, Columns2, `Affianca ${c.name} · Terminale`, () => actions.split(`${c.id}#terminal`), "vista affiancata terminale shell server");
      act(`split-files-${c.id}`, Columns2, `Affianca ${c.name} · File`, () => actions.split(`${c.id}#files`), "vista affiancata file cartelle server");
    }
    for (const t of splitTools(projectsView)) act(`split-tool-${t.id}`, Columns2, `Affianca ${t.label}`, () => actions.split(toolPane(t.id)), `vista affiancata strumento ${t.words}`);
    if (aiOn) act("ai-ask", Sparkles, "Assistente: chiedi… (⌘J)", () => askClaude(), "assistente ai chat domanda claude code spiega aiuto server guida");
    act("investigation", Bot, current?.serverName ? `Nuova indagine su ${current.serverName}` : "Nuova indagine", () => openInvestigation({ serverId: current?.serverId }), "agente opencode codex segnalazione cliente mail screenshot errore bug");
    if (current?.ssh && current.serverId) act("brave", Flame, `Modalità brave su ${current.serverName ?? current.name}…`, () => actions.brave(current.serverId), "brave sudo root emergenza password senza claude code");
    act("fleet", Bot, "Agente su tutti i server (Claude Code, sola lettura)", () => void startFleet().catch(() => {}), "claude flotta clienti domande confronta tutti");
    act("home", Home, "Home", () => actions.tool("home"), "inizio avvio recenti preferite ⌘⇧H");
    if (projectsView) act("projects", FolderGit2, "Multitasking", () => actions.tool("projects"), "multitasking progetti clienti core librerie server sviluppo tmux sessioni claude code");
    act("local-term", SquareTerminal, "Terminale su Questo Mac", () => navigate({ type: "terminal", connId: "local" }), "locale mac zsh shell tmux claude iterm");
    act("local-texts", FileCode, "Testi (Questo Mac)", () => navigate({ type: "texts", connId: "local" }), "editor sublime note file di testo");
    act("local-new-text", Plus, "Nuovo testo", () => navigate({ type: "texts", connId: "local", create: true }), "editor sublime nota file senza titolo");
    act("local-files", FolderOpen, "File di Questo Mac", () => navigate({ type: "files", connId: "local" }), "locale mac finder cartelle");
    act("local-host", Activity, "Host di Questo Mac", () => navigate({ type: "host", connId: "local" }), "locale mac carico memoria grafici servizi brew homebrew");
    act("local-disk", Activity, "Spazio su disco di Questo Mac", () => navigate({ type: "host", connId: "local", disk: true }), "locale mac disco pieno liberare spazio cartelle node_modules cache");
    act("local-procs", Activity, "CPU e memoria di Questo Mac", () => navigate({ type: "host", connId: "local", procs: true }), "locale mac processi app ram lento memoria");
    act("local-docker", Box, "Docker su Questo Mac", () => navigate({ type: "docker", connId: "local" }), "locale mac container docker desktop orbstack compose");
    act("local-api", Webhook, "API su Questo Mac", () => navigate({ type: "api", connId: "local" }), "locale mac http rest localhost chiamate richieste curl postman");
    act("local-serial", Cable, "Seriale su Questo Mac", () => navigate({ type: "serial", connId: "local" }), "porta seriale usb rs232 rs485 console switch router arduino esp32 plc modbus baud terminale serial");
    act("dashboard", LayoutDashboard, "Dashboard", () => actions.tool("dashboard"));
    act("zoom-in", ZoomIn, "Ingrandisci l'interfaccia", () => actions.zoom(1), "zoom pinch");
    act("zoom-out", ZoomOut, "Rimpicciolisci l'interfaccia", () => actions.zoom(-1), "zoom pinch");
    act("zoom-reset", Search, "Dimensione normale dell'interfaccia (100%)", () => actions.zoom(0), "zoom");
    act("restore", History, restoreEnabled() ? "Non riaprire la sessione all'avvio" : "Riapri connessioni, query e terminali all'avvio", actions.toggleRestore, "sessione ripristino");
    act("new-window", Plus, "Nuova finestra (⌘⇧N)", () => void windowApi.newWindow().catch(() => {}), "finestra nuova seconda altra window schermo monitor");
    act("other-side", Columns2, "Passa all'altro lato della vista affiancata (⌘\\)", actions.otherSide, "affianca lato sinistro destro sinistra destra pannello focus");
    act("toggle-split", Columns2, "Nascondi o mostra la vista affiancata (⌘⇧\\)", actions.toggleSplit, "affianca nascondi mostra riduci comprimi collassa linguette destra pannello");
    act("startup-layout", History, "Usa la disposizione attuale all'avvio", actions.captureStartup, "avvio apertura schede affianca disposizione layout predefinita");
    act("monitor-now", RefreshCw, "Controlla ora le risorse monitorate", actions.checkMonitored, "monitoraggio sorveglianza notifiche");
    act("multi", Layers, "Query multi-server", () => actions.tool("multi"));
    act("multicmd", SquareTerminal, "Comandi su più server", () => actions.tool("multicmd"), "ssh shell");
    act("procedures", ListChecks, "Procedure", () => actions.tool("procedures"), "runbook procedura passi comandi controlli server rapporto nuovo utente sinlog");
    act("diff", GitCompare, "Confronto schemi", () => actions.tool("diff"));
    act("datadiff", Diff, "Confronto dati", () => actions.tool("datadiff"));
    act("profiles", BookmarkCheck, "Profili di copia", () => actions.tool("profiles"));
    act("prodlog", ScrollText, "Registro produzione", () => actions.tool("prodlog"), "audit modifiche");
    act("passwords", KeyRound, "Password", () => actions.tool("passwords"), "accessi login credenziali touch id portachiavi");
    for (const s of mcpServers) act(`mcpsrv:${s.id}`, Plug, s.name, () => openMcpServer(s.id), "Servizi MCP · dashboard");
    for (const c of mcpSaved) {
      const b = c.board ? boards?.find((x) => x.id === c.board) : undefined;
      if (c.board) {
        if (b) act(`mcp:${c.id}`, LayoutDashboard, c.title, () => openBoard(b.id), `Dashboard · ${b.name}`);
      } else act(`mcp:${c.id}`, Plug, c.title, () => runSavedCall(c.id), `Servizi MCP · ${mcpServers.find((s) => s.id === c.serverId)?.name ?? c.tool}`);
    }
    for (const b of boards ?? []) {
      act(`board:${b.id}`, LayoutDashboard, b.name, () => openBoard(b.id), "Dashboard personale · box grafici");
      act(`present:${b.id}`, Maximize2, `${b.name} a schermo intero`, () => presentBoard(b.id), "Dashboard personale · presentazione monitor ufficio TV rotazione");
    }
    act("new-password", KeyRound, "Nuova password…", () => openPasswords({ create: {} }), "accesso login credenziali");
    act("notes", NotebookPen, "Note", () => actions.tool("notes"), "appunti cose da fare riunioni promemoria todo");
    act("prompts", MessageSquareText, "Prompt", () => actions.tool("prompts"), "prompt claude code agenti ai istruzioni");
    act("new-prompt", MessageSquareText, "Nuovo prompt…", () => openFreePrompts({ fresh: true }), "prompt claude code agenti ai istruzioni");
    act("assistance", LifeBuoy, "Assistenza", () => actions.tool("assistance"), "assistenza helpdesk indagini richieste clienti segnalazioni");
    act("news", Newspaper, "Notizie", () => actions.tool("news"), "news feed rss giornali specchietto riassunto");
    act("new-note", NotebookPen, "Nuova nota…", () => openNotes({ create: "note" }), "appunti annotazione");
    act("new-todo", NotebookPen, "Nuove cose da fare…", () => openNotes({ create: "todo" }), "todo attività lista promemoria");
    act("new-meeting", NotebookPen, "Nuova riunione…", () => openNotes({ create: "meeting" }), "verbale incontro meeting partecipanti");
    act("help", BookOpen, "Guida", () => actions.tool("help"));
    act("settings", Settings, "Impostazioni", () => actions.tool("settings"), "preferenze tema accento densità carattere font terminale editor avvio ⌘,");
    act("new", Plus, "Nuovo server", actions.newConnection, "connessione cliente workspace tunnel ssh");
    act("new-web", Globe, "Aggiungi una pagina web…", actions.newWeb, "sito browser tasks ntfy whatsapp url indirizzo");
    if (current?.serverId && current.ssh) {
      const srv = current.serverName || current.name;
      const m = maintenanceOf(mon, current.serverId);
      if (m) act("maint", Wrench, `Termina la manutenzione di ${srv}`, () => void setMaintenance(current.serverId, 0), "monitoraggio notifiche ntfy");
      else act("maint", Wrench, `Manutenzione di ${srv}…`, () => void startMaintenance(current.serverId, srv), "monitoraggio silenzia notifiche ntfy aggiornamento");
    }
    if (current?.serverId) act("newres", Plus, `Aggiungi risorsa a ${byId.get(current.serverId)?.name ?? current.name}`, () => actions.newResource(current.serverId), "database redis s3");
    act("update", Download, "Verifica aggiornamenti di Skipper", actions.checkUpdate, "nuova versione");
    return out;
  }, [favorites, recent, connections, openIds, q, saved, profiles, byId, current, actions, quick, mon, aiOn, projectsView, webPages, opened, logins, notes, mcpSaved, mcpServers, boards]);

  const shown = useMemo(() => {
    const needle = q.trim();
    if (!needle) return items.filter((i) => i.section !== "Query salvate" && i.section !== "Profili di copia" && i.section !== "Password" && i.section !== "Note").slice(0, 60);
    return items
      .map((i) => {
        const main = fuzzy(i.label, needle);
        const extra = fuzzy(`${i.label} ${i.terms ?? ""} ${i.detail ?? ""}`, needle);
        const score = main !== null ? main + 10 : extra;
        return { i, score };
      })
      .filter((x) => x.score !== null)
      .sort((a, b) => b.score! - a.score!)
      .slice(0, 60)
      .map((x) => x.i)
      .concat(aiOn ? [{ key: "Assistente:ask", section: "Assistente", icon: Sparkles, label: `Chiedi all'Assistente: «${needle}»`, run: () => askClaude(needle) }] : []);
  }, [items, q, aiOn]);

  const searching = q.trim() !== "";
  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    list.current?.querySelector(`[data-i="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const pick = (i: Item | undefined) => {
    if (!i) return;
    onClose();
    i.run();
  };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") setSel((s) => Math.min(s + 1, shown.length - 1));
    else if (e.key === "ArrowUp") setSel((s) => Math.max(s - 1, 0));
    else if (e.key === "Enter") pick(shown[sel]);
    else if (e.key === "Escape") onClose();
    else return;
    e.preventDefault();
  };

  return (
    <div className="anim-fade fixed inset-0 z-50 flex justify-center bg-black/30 pt-[12vh]" onClick={onClose}>
      <div
        className="anim-pop flex h-fit max-h-[70vh] w-[640px] max-w-[calc(100vw-32px)] flex-col overflow-hidden rounded-lg border border-zinc-200 bg-white shadow-2xl dark:border-zinc-700 dark:bg-zinc-900"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b border-zinc-200 px-3 dark:border-zinc-800">
          <Search className="size-4 text-zinc-400" />
          <input
            autoFocus
            className="w-full bg-transparent py-3 outline-none"
            placeholder="Connessione, tabella, query salvata, azione…"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={onKey}
          />
          <kbd className="text-[10px] text-zinc-400">esc</kbd>
        </div>
        <div ref={list} className="min-h-0 overflow-y-auto py-1">
          {shown.map((it, i) => (
            <div key={it.key}>
              {!searching && (i === 0 || shown[i - 1].section !== it.section) && (
                <div className="px-3 pt-2 pb-0.5 text-[10px] font-semibold tracking-wide text-zinc-400 uppercase">{it.section}</div>
              )}
              <button
                data-i={i}
                className={`flex w-full items-center gap-2 px-3 py-1.5 text-left ${i === sel ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                onMouseMove={() => setSel(i)}
                onClick={() => pick(it)}
              >
                <it.icon className="size-3.5 shrink-0 opacity-70" />
                <span className="truncate font-medium">{it.label}</span>
                {it.prod && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
                {searching && <span className={`shrink-0 text-[10px] ${i === sel ? "text-sky-100" : "text-zinc-400"}`}>{it.section.toLowerCase()}</span>}
                {it.detail && <span className={`ml-auto truncate pl-3 text-xs ${i === sel ? "text-sky-100" : "text-zinc-500"}`}>{it.detail}</span>}
              </button>
            </div>
          ))}
          {shown.length === 0 && <p className="px-3 py-6 text-center text-zinc-500">Nessun risultato</p>}
        </div>
        <div className="border-t border-zinc-200 px-3 py-1.5 text-[11px] text-zinc-500 dark:border-zinc-800">
          ↑↓ per scegliere · Invio per aprire · le tabelle cercate sono quelle delle connessioni aperte
        </div>
      </div>
    </div>
  );
}
