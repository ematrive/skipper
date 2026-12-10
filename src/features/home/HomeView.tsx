/**
 * Home (startup page, and «Home» in the sidebar / palette): search across servers and
 * resources, what is open right now («In corso»), the Claude Code sessions of the Mac, today's events (Google Calendar), problems of the monitored resources, where you
 * left off, recently opened, default resources and favourite tables.
 */
import { AlertTriangle, ArrowRight, Bot, Clock, FileText, FolderOpen, Laptop, LayoutDashboard, OctagonAlert, Plus, Search, Server, SquareTerminal, Star, Table2 } from "lucide-react";
import { useMemo, useRef, useState, type ReactNode } from "react";
import { connLabel, matchConn, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { KIND_SHORT } from "../../lib/capabilities";
import { shownLevel, useMonitor } from "../../lib/monitor";
import { StatusStrip } from "../../lib/StatusHeatmap";
import { navigate, useTableLists } from "../../lib/nav";
import { loadAppSession, loadRecent } from "../../lib/session";
import { openInvestigation } from "../agents/InvestigationDialog";
import { startFleet } from "../terminal/BravePanel";
import { HelpButton } from "../help/HelpButton";
import { KindIcon, serverDot } from "../servers/kinds";
import type { OpenItem } from "../../lib/openitems";
import { ClaudeSessions } from "./ClaudeSessions";
import { OpenNow } from "./OpenNow";
import { NewsCard } from "./NewsCard";
import { HelpdeskCard } from "./HelpdeskCard";
import { TodayCard } from "./TodayCard";

interface Props {
  /** Servers listed at least once (before that, no «Nessun server»). */
  loaded: boolean;
  servers: ServerConfig[];
  connections: ConnectionConfig[];
  openIds: Set<string>;
  /** Opens a resource (connecting it) or a server (its default resource or overview). */
  onOpen: (id: string) => void;
  onDashboard: () => void;
  /** Brings an open item («In corso») in front. */
  onGoOpen: (it: OpenItem) => void;
  onNewServer: () => void;
}

type Item = { kind: "server"; s: ServerConfig } | { kind: "res"; c: ConnectionConfig };

function Card({ title, icon, children, action }: { title: string; icon: ReactNode; children: ReactNode; action?: ReactNode }) {
  return (
    <section className="rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:border-zinc-800">
        {icon}
        {title}
        <span className="ml-auto normal-case">{action}</span>
      </header>
      <div className="p-1">{children}</div>
    </section>
  );
}

export function HomeView({ loaded, servers, connections, openIds, onOpen, onDashboard, onGoOpen, onNewServer }: Props) {
  const mon = useMonitor();
  const { favorites } = useTableLists();
  const [q, setQ] = useState("");
  const [cursor, setCursor] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const srv = (id: string) => servers.find((s) => s.id === id);
  const res = (id: string) => connections.find((c) => c.id === id);
  const item = (id: string): Item | null => {
    const c = res(id);
    if (c) return { kind: "res", c };
    const s = srv(id);
    return s ? { kind: "server", s } : null;
  };

  const results = useMemo(() => {
    const n = q.trim();
    if (!n) return [];
    const ss: Item[] = servers.filter((s) => [s.name, s.group, ...(s.tags ?? [])].some((x) => x.toLowerCase().includes(n.toLowerCase()))).map((s) => ({ kind: "server", s }));
    const cs: Item[] = connections.filter((c) => matchConn(c, n)).map((c) => ({ kind: "res", c }));
    return [...ss, ...cs].slice(0, 30);
  }, [q, servers, connections]);

  const problems = useMemo(
    () =>
      (mon?.watched ?? [])
        .map((id) => ({ c: res(id), e: mon?.entries[id], l: shownLevel(mon?.entries[id]) }))
        .filter((x): x is { c: ConnectionConfig; e: NonNullable<typeof x.e>; l: "warn" | "bad" } => !!x.c && !!x.e && (x.l === "warn" || x.l === "bad"))
        .sort((a, b) => (a.l === b.l ? 0 : a.l === "bad" ? -1 : 1)),
    [mon, connections], // eslint-disable-line react-hooks/exhaustive-deps
  );

  const session = loadAppSession();
  const last = session?.current ? item(session.current) : null;
  const recent = loadRecent()
    .map(item)
    .filter((x): x is Item => !!x)
    .slice(0, 10);
  const defaults = servers.filter((s) => s.defaultResource && res(s.defaultResource)).map((s) => res(s.defaultResource!)!);
  const favTables = favorites.filter((t) => res(t.connId)).slice(0, 12);

  const row = (it: Item, i?: number, hint?: ReactNode) => {
    const id = it.kind === "res" ? it.c.id : it.s.id;
    const active = i !== undefined && i === cursor && q.trim();
    return (
      <button
        key={id}
        className={`flex w-full items-center gap-2 rounded px-2 py-1 text-left ${active ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
        onClick={() => onOpen(id)}
        title={it.kind === "res" ? `Apri ${connLabel(it.c)}` : `Apri ${it.s.name} (risorsa predefinita o Panoramica)`}
      >
        {it.kind === "res" ? (
          <>
            <span className="size-2 shrink-0 rounded-full" style={{ background: serverDot({ color: it.c.color ?? null }) }} />
            <KindIcon kind={it.c.kind} className="size-3.5 shrink-0 opacity-60" />
            <span className="min-w-0 flex-1 truncate">
              <span className={active ? "opacity-80" : "text-zinc-500"}>{(it.c.serverName || srv(it.c.serverId)?.name) ? `${it.c.serverName || srv(it.c.serverId)?.name} / ` : ""}</span>
              {it.c.name}
            </span>
            <span className="text-[10px] opacity-60">{KIND_SHORT[it.c.kind]}</span>
          </>
        ) : (
          <>
            <span className="size-2 shrink-0 rounded-full" style={{ background: serverDot(it.s) }} />
            <Server className="size-3.5 shrink-0 opacity-60" />
            <span className="min-w-0 flex-1 truncate">
              {it.s.name} <span className={active ? "opacity-80" : "text-zinc-500"}>{it.s.group}</span>
            </span>
            {mon?.servers.some((h) => h.id === it.s.id) && <StatusStrip id={it.s.id} version={mon?.lastRound} />}
          </>
        )}
        {hint}
        {openIds.has(id) && <span className="size-1.5 shrink-0 rounded-full bg-emerald-500" title="Connessa" />}
      </button>
    );
  };

  if (!loaded) return null;
  if (!servers.length)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 text-zinc-500">
        <p>Nessun server: inizia aggiungendone uno.</p>
        <button className="btn btn-primary" onClick={onNewServer}>
          <Plus className="size-4" /> Nuovo server
        </button>
        <HelpButton topic="connessioni" />
      </div>
    );

  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto max-w-4xl space-y-4 p-6">
        <div className="relative">
          <Search className="absolute top-2.5 left-3 size-4 text-zinc-400" />
          <input
            ref={input}
            autoFocus
            className="field py-2 pl-9 text-sm"
            placeholder="Cerca un server o una risorsa (nome, workspace, tag) · Invio per aprire"
            value={q}
            onChange={(e) => {
              setQ(e.target.value);
              setCursor(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") (e.preventDefault(), setCursor((c) => Math.min(results.length - 1, c + 1)));
              else if (e.key === "ArrowUp") (e.preventDefault(), setCursor((c) => Math.max(0, c - 1)));
              else if (e.key === "Enter" && results[cursor]) {
                const r = results[cursor];
                onOpen(r.kind === "res" ? r.c.id : r.s.id);
              } else if (e.key === "Escape") setQ("");
            }}
          />
        </div>
        {!q.trim() && (
          <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-500">
            <Laptop className="size-3.5" /> Questo Mac:
            <button className="btn px-2 py-0.5 text-xs" onClick={() => navigate({ type: "terminal", connId: "local" })}>
              <SquareTerminal className="size-3.5" /> Terminale
            </button>
            <button className="btn px-2 py-0.5 text-xs" onClick={() => navigate({ type: "files", connId: "local" })}>
              <FolderOpen className="size-3.5" /> File
            </button>
            <button className="btn px-2 py-0.5 text-xs" onClick={() => navigate({ type: "texts", connId: "local" })}>
              <FileText className="size-3.5" /> Testi
            </button>
            {servers.some((s) => s.agents) && (
              <>
                <span className="ml-3" />
                <button className="btn px-2 py-0.5 text-xs" onClick={() => openInvestigation()} title="La mail e gli screenshot di un cliente a un agente sul server">
                  <Bot className="size-3.5" /> Nuova indagine
                </button>
                <button className="btn px-2 py-0.5 text-xs" onClick={() => void startFleet().catch(() => {})} title="Claude Code del Mac, in sola lettura su tutti i server con l'accesso degli agenti">
                  <Bot className="size-3.5" /> Agente su tutti i server
                </button>
              </>
            )}
          </div>
        )}
        {!q.trim() && <OpenNow onGo={onGoOpen} />}
        {!q.trim() && <ClaudeSessions onGo={onGoOpen} />}
        {!q.trim() && <HelpdeskCard />}
        {!q.trim() && <TodayCard servers={servers} onOpen={onOpen} />}
        {!q.trim() && <NewsCard />}
        {q.trim() ? (
          <Card title={`Risultati (${results.length})`} icon={<Search className="size-3.5" />}>
            {results.length ? results.map((r, i) => row(r, i)) : <p className="px-2 py-1 text-zinc-500">Nessun server o risorsa contiene «{q.trim()}».</p>}
          </Card>
        ) : (
          <div className="grid gap-4 md:grid-cols-2">
            {(problems.length > 0 || (mon?.watched.length ?? 0) > 0) && (
              <div className="md:col-span-2">
                <Card
                  title="Risorse monitorate"
                  icon={problems.length ? <AlertTriangle className="size-3.5 text-amber-500" /> : <LayoutDashboard className="size-3.5" />}
                  action={
                    <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={onDashboard}>
                      Dashboard <ArrowRight className="size-3" />
                    </button>
                  }
                >
                  {problems.length ? (
                    problems.map(({ c, e, l }) =>
                      row(
                        { kind: "res", c },
                        undefined,
                        <span className={`flex max-w-[50%] items-center gap-1 truncate text-xs ${l === "bad" ? "text-red-600" : "text-amber-600"}`} title={e.check.notes.join(" · ")}>
                          {l === "bad" ? <OctagonAlert className="size-3.5 shrink-0" /> : <AlertTriangle className="size-3.5 shrink-0" />}
                          <span className="truncate">{e.check.notes[0] ?? e.check.error ?? (l === "bad" ? "problemi" : "attenzione")}</span>
                        </span>,
                      ),
                    )
                  ) : (
                    <p className="px-2 py-1 text-emerald-600">Tutte le {mon?.watched.length} risorse monitorate sono a posto.</p>
                  )}
                </Card>
              </div>
            )}
            <Card title="Recenti" icon={<Clock className="size-3.5" />}>
              {last && (
                <div className="mb-1 border-b border-zinc-100 pb-1 dark:border-zinc-800">
                  {row(last, undefined, <span className="text-[10px] text-sky-600">riprendi</span>)}
                </div>
              )}
              {recent.filter((r) => (r.kind === "res" ? r.c.id : r.s.id) !== session?.current).map((r) => row(r))}
              {!recent.length && !last && <p className="px-2 py-1 text-zinc-500">I server e le risorse che apri compaiono qui.</p>}
            </Card>
            <Card title="Preferite" icon={<Star className="size-3.5" />}>
              {defaults.map((c) => row({ kind: "res", c }))}
              {favTables.map((t) => {
                const c = res(t.connId)!;
                return (
                  <button
                    key={`${t.connId}|${t.schema}|${t.table}`}
                    className="flex w-full items-center gap-2 rounded px-2 py-1 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
                    onClick={() => navigate({ type: "table", ...t })}
                    title={`Apri la tabella ${t.table} in ${connLabel(c)}`}
                  >
                    <Table2 className="size-3.5 shrink-0 text-amber-500" />
                    <span className="min-w-0 flex-1 truncate font-mono text-xs">{t.table}</span>
                    <span className="truncate text-xs text-zinc-500">{connLabel(c)}</span>
                  </button>
                );
              })}
              {!defaults.length && !favTables.length && <p className="px-2 py-1 text-zinc-500">Le risorse predefinite dei server (la stella) e le tabelle preferite compaiono qui.</p>}
            </Card>
          </div>
        )}
        <p className="text-center text-xs text-zinc-400">
          ⌘K palette dei comandi · ⌃Tab passa tra le cose aperte · ⌘, impostazioni · ⌘⇧H torna qui · <HelpButton className="inline-flex align-middle" topic="introduzione#home" />
        </p>
      </div>
    </div>
  );
}
