/**
 * «Questo Mac»: the local terminal (zsh, tmux, Claude Code), the files of the Mac, the Testi
 * editor, Host, Connessioni, Docker, API and the serial ports: the same tools as the servers', in the same order (dragging a
 * tab reorders the servers' bars too).
 */
import { Box, Cable, Columns2, Cpu, FileText, FolderOpen, Laptop, Network, SquareTerminal, Webhook, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { emptyConnection, emptyServer, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { ActiveContext, useActive } from "../../lib/active";
import { NAV_EVENT, takeNav, type NavRequest } from "../../lib/nav";
import { claimTexts, useTextsOwner } from "../../lib/textsOwner";
import { useToolOrder } from "../../lib/toolOrder";
import { setPaneInfo, usePublishOpen } from "../../lib/openitems";
import { ApiWorkspace, DockerView, FileBrowser, SerialView, TerminalWorkspace, TextsView } from "../views";
import { LocalHost } from "./LocalHost";
import { LocalConnections } from "./LocalConnections";
import { HelpButton } from "../help/HelpButton";
import type { TermRequest } from "../terminal/TerminalWorkspace";
import type { TextsRequest } from "../texts/TextsView";
import { PinBar } from "../pins/pins";

/** Reserved id (the backend's localenv::LOCAL_ID): terminal and files of this Mac. */
export const LOCAL_ID = "local";
export const LOCAL_CONN: ConnectionConfig = { ...emptyConnection(), id: LOCAL_ID, serverId: LOCAL_ID, name: "Questo Mac", kind: "sftp", port: 0, host: "" };
/** For the API tool: a server without SSH (requests leave from this Mac), never shared. */
export const LOCAL_SERVER: ServerConfig = { ...emptyServer(), id: LOCAL_ID, name: "Questo Mac", ssh: null };

export type LocalSection = "terminal" | "files" | "texts" | "host" | "connections" | "docker" | "api" | "serial";
const SECTIONS: readonly LocalSection[] = ["terminal", "files", "texts", "host", "connections", "docker", "api", "serial"];
const KEY = "connector:local:section";

function loadSection(): LocalSection {
  try {
    const v = localStorage.getItem(KEY);
    // «Disco» and «CPU e memoria» are now in Host.
    if (v === "disk" || v === "procs") return "host";
    return SECTIONS.find((s) => s === v) ?? "terminal";
  } catch {
    return "terminal";
  }
}

export function LocalWorkspace(p: {
  /** Side by side with a server: shorter header. */
  compact?: boolean;
  /** On the left: «Affianca» (opens the picker). */
  onSplit?: (e: React.MouseEvent) => void;
  /** On the right: closes the side-by-side view. */
  onCloseSplit?: () => void;
} = {}) {
  const [section, setSectionState] = useState<LocalSection>(loadSection);
  const active = useActive();
  const [seen, setSeen] = useState<Set<LocalSection>>(() => new Set([loadSection()]));
  const setSection = (s: LocalSection) => {
    setSectionState(s);
    setSeen((v) => (v.has(s) ? v : new Set([...v, s])));
    try {
      localStorage.setItem(KEY, s);
    } catch {
      /* not persisted */
    }
  };

  // «Mostra nei File», «Apri terminale qui», ⌘K: requests addressed to this Mac.
  const [termReq, setTermReq] = useState<TermRequest | null>(null);
  const [filesGoto, setFilesGoto] = useState<{ path: string; n: number } | null>(null);
  const [textsReq, setTextsReq] = useState<TextsRequest | null>(null);
  const [apiGoto, setApiGoto] = useState<{ requestId?: string; n: number } | null>(null);
  const [diskReq, setDiskReq] = useState(0);
  const [procsReq, setProcsReq] = useState(0);
  const [blocksReq, setBlocksReq] = useState(0);
  useEffect(() => {
    const take = () => {
      const r = takeNav(LOCAL_ID);
      if (r?.type === "files") {
        if (r.path) setFilesGoto({ path: r.path, n: Date.now() });
        setSection("files");
      } else if (r?.type === "terminal") {
        if (r.cwd || r.command) setTermReq({ n: Date.now(), cwd: r.cwd, command: r.command, agentSession: r.agentSession, firstMessage: r.firstMessage, braveServer: r.braveServer, typeOnly: r.typeOnly, title: r.title });
        setSection("terminal");
      } else if (r?.type === "texts") {
        if (r.paths?.length || r.create || r.content !== undefined) setTextsReq({ n: Date.now(), paths: r.paths, create: r.create, content: r.content, name: r.name });
        setSection("texts");
      } else if (r?.type === "host") {
        if (r.disk) setDiskReq(Date.now());
        if (r.procs) setProcsReq(Date.now());
        setSection("host");
      } else if (r?.type === "connections") {
        if (r.blocks) setBlocksReq(Date.now());
        setSection("connections");
      } else if (r?.type === "docker") {
        setSection("docker");
      } else if (r?.type === "serial") {
        setSection("serial");
      } else if (r?.type === "api") {
        setApiGoto({ requestId: r.requestId, n: Date.now() });
        setSection("api");
      }
    };
    take();
    const on = (e: Event) => (e as CustomEvent<NavRequest>).detail.connId === LOCAL_ID && take();
    window.addEventListener(NAV_EVENT, on);
    return () => window.removeEventListener(NAV_EVENT, on);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Same tabs as a server's tools (same icons, same order, reordered by dragging).
  const order = useToolOrder<{ id: LocalSection; label: string; icon: ReactNode; title: string }>([
    { id: "files", label: "File", icon: <FolderOpen className="size-3.5" />, title: "File del Mac, con l'editor" },
    { id: "terminal", label: "Terminale", icon: <SquareTerminal className="size-3.5" />, title: "Shell del Mac (la tua zsh, con tmux e Claude Code)" },
    { id: "texts", label: "Testi", icon: <FileText className="size-3.5" />, title: "Editor a schede per i file del Mac e i testi non salvati (come Sublime Text)" },
    { id: "host", label: "Host", icon: <Cpu className="size-3.5" />, title: "Carico, memoria, dischi, grafici dal vivo, servizi di Homebrew, CPU e memoria per app, spazio su disco" },
    { id: "connections", label: "Connessioni", icon: <Network className="size-3.5" />, title: "Le connessioni di rete di ogni app, in entrata e in uscita, con lo storico e gli avvisi per quelle nuove" },
    { id: "docker", label: "Docker", icon: <Box className="size-3.5" />, title: "Container di Docker Desktop o OrbStack: log, statistiche, azioni" },
    { id: "api", label: "API", icon: <Webhook className="size-3.5" />, title: "Chiamate HTTP dal Mac (localhost, ambienti di sviluppo)" },
    { id: "serial", label: "Seriale", icon: <Cable className="size-3.5" />, title: "Porte seriali: console di switch e router, schede, PLC, server seriali di rete" },
  ]);
  // «In corso» (Home, ⌘K): the tools opened on this Mac.
  useEffect(() => {
    setPaneInfo(LOCAL_ID, { title: "Questo Mac" });
    return () => setPaneInfo(LOCAL_ID, null);
  }, []);
  usePublishOpen(
    "",
    order.tools.filter((t) => seen.has(t.id)).map((t) => ({ pane: LOCAL_ID, section: t.id, icon: `tool:${t.id}`, title: t.label, focus: () => setSection(t.id), onlyWithTabs: t.id === "terminal" || t.id === "texts" })),
    section,
  );
  const pane = (id: LocalSection, el: ReactNode) => (
    <div key={id} className={section === id ? "absolute inset-0 flex flex-col" : "hidden"}>
      <ActiveContext.Provider value={active && section === id}>{el}</ActiveContext.Provider>
    </div>
  );

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-3 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="flex min-w-0 shrink items-center gap-2 truncate font-semibold">
          <Laptop className="size-4 shrink-0 text-zinc-500" /> Questo Mac
        </h1>
        {!p.compact && <span className="min-w-0 truncate text-zinc-500">in locale, senza SSH</span>}
        <div className="flex-1" />
        {p.onSplit && <PinBar />}
        {p.onSplit && (
          <button className="btn" onClick={p.onSplit} title="Affianca un server o una risorsa a destra (anche dal tasto destro nella barra laterale)">
            <Columns2 className="size-4" /> {p.compact ? "" : "Affianca"}
          </button>
        )}
        {p.onCloseSplit && (
          <button className="-mr-1.5 rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={p.onCloseSplit} title="Chiudi la vista affiancata">
            <X className="size-4" />
          </button>
        )}
      </header>
      <nav className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-zinc-200 bg-zinc-100/60 py-1 pr-3.5 pl-2 dark:border-zinc-800 dark:bg-zinc-900/60" aria-label="Strumenti di questo Mac">
        {order.tools.map((t) => (
          <div
            key={t.id}
            {...order.props(t.id)}
            className={`group flex shrink-0 items-center rounded-md ${section === t.id ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${order.dragging === t.id ? "opacity-60 ring-1 ring-sky-500" : ""}`}
          >
            <button className="flex max-w-56 items-center gap-1.5 px-2.5 py-1" onClick={() => order.clicked() && setSection(t.id)} title={`${t.title} · trascina per riordinare`}>
              {t.icon}
              <span className="truncate">{t.label}</span>
            </button>
          </div>
        ))}
        <div className="flex-1" />
        <HelpButton topic="questo-mac" />
      </nav>
      {order.menu}
      <div className="relative min-h-0 flex-1">
        {seen.has("terminal") && pane("terminal", <TerminalWorkspace conn={LOCAL_CONN} request={termReq} />)}
        {seen.has("files") && pane("files", <FileBrowser fsId={LOCAL_ID} conn={LOCAL_CONN} goto={filesGoto} />)}
        {seen.has("texts") && pane("texts", <TextsHere request={textsReq} />)}
        {seen.has("host") && pane("host", <LocalHost onDocker={() => setSection("docker")} diskRequest={diskReq} procsRequest={procsReq} />)}
        {seen.has("connections") && pane("connections", <LocalConnections blocksRequest={blocksReq} />)}
        {seen.has("docker") && pane("docker", <DockerView conn={LOCAL_CONN} />)}
        {seen.has("api") && pane("api", <ApiWorkspace server={LOCAL_SERVER} goto={apiGoto} />)}
        {seen.has("serial") && pane("serial", <SerialView />)}
      </div>
    </div>
  );
}

/**
 * Testi here, if this window has them (src/lib/textsOwner.ts): the first window that opens them
 * takes them; a request (a new text, files to open) takes them from another window; otherwise
 * a note with «Mostrali qui». The window that has them saves everything before giving them away.
 */
function TextsHere({ request }: { request: TextsRequest | null }) {
  const { owner, known, mine } = useTextsOwner();
  const [asking, setAsking] = useState(false);
  const claim = () => {
    setAsking(true);
    void claimTexts()
      .catch(() => {})
      .finally(() => setAsking(false));
  };
  // Nobody has them yet: this window takes them.
  useEffect(() => {
    if (known && owner === null && !asking) claim();
  }, [known, owner]); // eslint-disable-line react-hooks/exhaustive-deps
  // A request for Testi here (⌘K, a link): they come to this window.
  useEffect(() => {
    if (request && known && !mine) claim();
  }, [request?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  if (mine) return <TextsView request={request} />;
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm text-zinc-500">
      <FileText className="size-8 text-zinc-400" />
      {asking || !known || owner === null ? (
        <p>Apro i Testi…</p>
      ) : (
        <>
          <p>I Testi sono aperti in un'altra finestra di Skipper.</p>
          <button className="btn" onClick={claim}>
            Mostrali qui
          </button>
        </>
      )}
    </div>
  );
}
