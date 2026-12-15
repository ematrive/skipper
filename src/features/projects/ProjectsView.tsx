/**
 * «Multitasking» (personal, Impostazioni → Multitasking; «Progetti» while it was being developed): one grid with a card for every project configured
 * (a customer's, a library such as the core), open or not. Each card shows the project's folder on
 * the development server with branch and changes, its tmux sessions and Claude Code with
 * their state, and its servers. «Apri» opens the project in a tab of its own inside the page, next
 * to «Progetti»: there its terminal (always a tmux session, with Claude Code started in it), its files, its sessions and its
 * servers, each with its whole workspace (ServerWorkspace) hosted in the tab, and nothing of the
 * other projects. While a project's tab is in front, the requests to its servers (lib/nav: «Mostra
 * nei File», «Apri terminale qui», a table…) are taken here, so the page is never left. Closing the tab closes what the project had open. The sessions
 * that are no project's close the grid, so none stays open unnoticed. Logic in lib/projects
 * (tested), calls in projectsApi (src-tauri/src/projects.rs).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Bot, FolderGit2, FolderOpen, GitBranch, LayoutGrid, MessageSquareText, PanelLeft, Pencil, Plus, RefreshCw, Search, Server, SquareTerminal, Star, Trash2, X } from "lucide-react";
import { api, errMsg, RESOURCES_CLOSED, serverConn, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { ActiveContext, PaneContext, useActive, useActiveSide } from "../../lib/active";
import { usePaneSize } from "../../lib/colwidths";
import { navigate, openTool, setNavInterceptor, type NavRequest } from "../../lib/nav";
import { useSettings } from "../../lib/settings";
import { gotoSettingsCat } from "../../lib/settingsNav";
import { absOf, ago, cardOrder, claudeState, emptyProject, inside, KINDS, kindLabel, orphanSessions, projectTmux, suggestFolders, suggestServers, wantsClaude, workOf, type ClaudeProc, type DevStatus, type Project, type Session } from "../../lib/projects";
import { termApi } from "../terminal/termApi";
import type { TermRequest } from "../terminal/TerminalWorkspace";
import { FileBrowser, TerminalWorkspace } from "../views";
import { HelpButton } from "../help/HelpButton";
import { ServerWorkspace, type Section } from "../servers/ServerWorkspace";
import { projectsApi } from "./projectsApi";
import { PromptsPane } from "../prompts/PromptsPane";
import { PROMPT_EVENT, takePromptRequest, type PromptRequest } from "../../lib/prompts";

/** Seconds between two reads of the development server while the page is shown. */
const REFRESH_S = 30;
/** The tab of the sessions that are no project's (not a project id). */
const OTHERS = "@altre";
/** The pane (lib/nav, «In corso») of a server hosted in a project's tab. */
const paneOf = (project: string, server: string) => `proj:${project}:${server}`;

/** What the forms of the app do for a server hosted here (they are the shell's). */
interface Editing {
  onEditServer: (id: string) => void;
  onEditResource: (c: ConnectionConfig) => void;
  onNewResource: (serverId: string) => void;
  /** A resource started or closed here: the shell reads its lists again (sidebar, «In corso»). */
  onChanged: () => void;
}

export function ProjectsView(editing: Editing) {
  const { projectsDevServer: dev, projectsClaude } = useSettings();
  const active = useActive();
  const [projects, setProjects] = useState<Project[]>([]);
  const [servers, setServers] = useState<ServerConfig[]>([]);
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [st, setSt] = useState<DevStatus | null>(null);
  const [stErr, setStErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [edit, setEdit] = useState<Project | null>(null);
  const [q, setQ] = useState("");
  const [kind, setKind] = useState("");
  const [onlyOpen, setOnlyOpen] = useState(false);
  // The projects open in a tab of their own (ids, or OTHERS), the one in front («grid»: the cards)
  // and the tmux session last asked to each tab's terminal.
  const [opened, setOpened] = useState<string[]>([]);
  const [cur, setCur] = useState("grid");
  const [reqs, setReqs] = useState<Record<string, TermRequest>>({});
  // In each project's tab: what is in front («terminal», «files» or a server's id), the folder
  // asked to its files, and the resource asked to one of its servers (by pane).
  const [subs, setSubs] = useState<Record<string, string>>({});
  const [fileReqs, setFileReqs] = useState<Record<string, { path: string; n: number }>>({});
  const [resReqs, setResReqs] = useState<Record<string, { id: string; n: number }>>({});
  const setSub = (id: string, s: string) => setSubs((v) => ({ ...v, [id]: s }));
  // The prompt asked to each project's «Prompt» (from «Note» or ⌘K).
  const [promptSel, setPromptSel] = useState<Record<string, { id?: string; n: number }>>({});

  const devServer = servers.find((s) => s.id === dev) ?? null;
  const devConn = useMemo(() => (devServer?.ssh ? serverConn(devServer) : null), [devServer]);

  const loadLists = useCallback(async () => {
    try {
      const [c, s, r] = await Promise.all([projectsApi.list(), api.listServers(), api.listConnections()]);
      setProjects(c);
      setServers(s);
      setConns(r);
    } catch (e) {
      setError(errMsg(e));
    }
  }, []);
  useEffect(() => {
    void loadLists();
    const un = listen("servers:changed", () => void loadLists());
    return () => void un.then((f) => f()).catch(() => {});
  }, [loadLists]);

  // Another development server: what was open on the old one no longer applies.
  useEffect(() => {
    setOpened([]);
    setReqs({});
    setCur("grid");
    setSt(null);
  }, [dev]);

  const paths = useMemo(() => [...new Set(projects.map((c) => c.devPath).filter(Boolean))], [projects]);
  const pathsKey = paths.join("\n");
  const refresh = useCallback(async () => {
    if (!dev) return;
    setLoading(true);
    try {
      setSt(await projectsApi.status(dev, pathsKey ? pathsKey.split("\n") : []));
      setStErr(null);
    } catch (e) {
      setStErr(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [dev, pathsKey]);
  useEffect(() => {
    if (!active || !dev) return;
    void refresh();
    const t = setInterval(() => void refresh(), REFRESH_S * 1000);
    return () => clearInterval(t);
  }, [active, dev, refresh]);

  const save = async (c: Project) => {
    setError(null);
    try {
      const saved = await projectsApi.save(c);
      await loadLists();
      return saved;
    } catch (e) {
      setError(errMsg(e));
      return null;
    }
  };

  const now = st?.now ?? Math.floor(Date.now() / 1000);

  // ---------- the tabs of the projects ----------

  const ask = (id: string, tmux: string, cwd?: string, command?: string) => setReqs((r) => ({ ...r, [id]: { n: Date.now(), tmux, cwd, command } }));
  /**
   * Opens the project in its tab (or shows it). Its terminal is always a tmux session: `tmux` if
   * given (a session's «Apri»), else the project's own, else the last used of those it already
   * has, so a second one is never created by mistake. Opening the project also starts Claude Code
   * in that session, unless it is already there or the session is busy with something else.
   */
  const openProject = (c: Project, tmux?: string, sub?: string) => {
    if (!devConn) return;
    const isOpen = opened.includes(c.id);
    if (tmux) ask(c.id, tmux);
    else if (!isOpen) {
      const ss = workOf(c, projects, st).sessions;
      const own = projectTmux(c);
      const name = ss.some((s) => s.name === own) ? own : (ss[0]?.name ?? own);
      ask(c.id, name, absOf(c, st) ?? undefined, projectsClaude && wantsClaude(name, st) ? "claude" : undefined);
    }
    if (!isOpen) {
      setOpened((o) => [...o, c.id]);
      void save({ ...c, openedAt: Math.floor(Date.now() / 1000) });
    }
    if (sub || tmux) setSub(c.id, sub ?? "terminal");
    setEdit(null);
    setCur(c.id);
  };
  /** A session that is no project's: in the tab of the «other sessions». */
  const openOther = (tmux: string) => {
    if (!devConn) return;
    ask(OTHERS, tmux);
    setOpened((o) => (o.includes(OTHERS) ? o : [...o, OTHERS]));
    setCur(OTHERS);
  };
  const dropTab = (id: string) => {
    setOpened((o) => o.filter((x) => x !== id));
    setReqs((r) => Object.fromEntries(Object.entries(r).filter(([k]) => k !== id)));
    setCur((v) => (v === id ? "grid" : v));
  };

  const claudeLine = (x: ClaudeProc) => `Claude Code ${claudeState(x, now).label}`;
  /** Closes tmux sessions after one confirmation (Claude Code at work is said first). */
  const killSessions = async (list: Session[], title: string, intro: string) => {
    if (!dev || !list.length) return;
    const lines = list.map((s) => `• ${s.name}${s.attached ? " (agganciata)" : ""}${s.claude.length ? ` — ${s.claude.map(claudeLine).join(", ")}` : ""}`);
    const busy = list.some((s) => s.claude.some((x) => claudeState(x, now).busy));
    const ok = await confirmDialog({
      title,
      body: `${intro}\n\n${lines.join("\n")}\n\n${busy ? "Attenzione: Claude Code sta lavorando in almeno una di queste sessioni e verrebbe interrotto.\n\n" : ""}Quello che gira nelle sessioni viene chiuso; le modifiche ai file restano.`,
      confirmLabel: list.length === 1 ? "Chiudi la sessione" : `Chiudi ${list.length} sessioni`,
      danger: true,
    });
    if (!ok) return;
    const errs: string[] = [];
    for (const s of list) await termApi.tmuxKill(dev, s.name).catch((e) => errs.push(`${s.name}: ${errMsg(e)}`));
    if (errs.length) setError(errs.join("\n"));
    void refresh();
  };
  /** The ✕ of a project's tab: its terminal and files go, and its tmux sessions too, once confirmed. */
  const closeTab = async (id: string) => {
    dropTab(id);
    const c = projects.find((p) => p.id === id);
    if (!c) return;
    await killSessions(workOf(c, projects, st).sessions, `Chiudi anche le sessioni tmux di «${c.name}»?`, `La scheda del progetto è chiusa, ma queste sessioni tmux sono ancora aperte sul server di sviluppo. Le chiudo? «Annulla» le lascia aperte: le ritrovi sulla scheda del progetto.`);
  };
  /** Ends a Claude Code that is in no tmux session, after a confirmation that says what it is. */
  const stopClaude = async (x: ClaudeProc) => {
    if (!dev) return;
    const busy = claudeState(x, now).busy;
    const what = x.background ? `la sessione in background${x.name ? ` «${x.name}»` : ""}` : "questo Claude Code";
    const ok = await confirmDialog({
      title: x.background ? `Chiudi la sessione in background${x.name ? ` «${x.name}»` : ""}` : "Chiudi Claude Code",
      body: `Chiudo ${what} sul server di sviluppo?\n\n• ${x.cwd} — ${claudeLine(x)}\n\n${busy ? "Attenzione: sta lavorando e verrebbe interrotto.\n\n" : ""}${x.background ? `È una conversazione di Claude Code che gira senza terminale${x.job ? `: Skipper la ferma con «claude stop ${x.job}»` : ""}.` : "Gira in un terminale fuori da tmux: Skipper chiude il processo, come chiudendo quel terminale."} La conversazione resta e si riprende con «claude --resume»; le modifiche ai file restano.`,
      confirmLabel: "Chiudi",
      danger: true,
    });
    if (!ok) return;
    await projectsApi.claudeStop(dev, x.pid).catch((e) => setError(errMsg(e)));
    void refresh();
  };
  /** A Claude Code that is in no tmux session: what it is, and (not on a card) the ✕ that ends it. */
  const looseLine = (x: ClaudeProc, plain: boolean) => (
    <>
      <span title={x.background ? `Una conversazione che Claude Code tiene aperta senza terminale (avviata con «claude --bg» o mandata in background). Da un terminale del server di sviluppo${x.job ? `: «claude attach ${x.job}» la riapre, «claude stop ${x.job}» la chiude` : " si vede con «claude agents»"}.` : "Gira in un terminale che non è una sessione tmux: per esempio una connessione SSH aperta altrove."}>
        {x.background ? `sessione in background${x.name ? ` «${x.name}»` : ""}: gira senza terminale` : "fuori da tmux"}
      </span>
      {!plain && (
        <>
          <div className="flex-1" />
          <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void stopClaude(x)} title={x.background ? "Chiude la sessione in background: la conversazione resta" : "Chiude questo Claude Code: la conversazione resta"}>
            <X className="size-3" />
          </button>
        </>
      )}
    </>
  );
  const remove = async (c: Project) => {
    if (!(await confirmDialog({ title: `Elimina «${c.name}»`, body: "Il progetto esce dall'elenco. La cartella, le sessioni e i server non vengono toccati.", confirmLabel: "Elimina", danger: true }))) return;
    try {
      await projectsApi.delete(c.id);
      setEdit(null);
      dropTab(c.id);
      await loadLists();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  // ---------- the grid ----------

  const ordered = useMemo(() => cardOrder(projects, st, now), [projects, st, now]);
  const ql = q.trim().toLowerCase();
  const shown = ordered.filter((c) => {
    if (kind && c.kind !== kind) return false;
    if (ql && !`${c.name} ${c.devPath} ${kindLabel(c.kind)}`.toLowerCase().includes(ql)) return false;
    if (onlyOpen) {
      const w = workOf(c, projects, st);
      if (!w.sessions.length && !w.claude.length) return false;
    }
    return true;
  });
  const openCount = projects.filter((c) => {
    const w = workOf(c, projects, st);
    return w.sessions.length || w.claude.length;
  }).length;
  const orphans = useMemo(() => orphanSessions(projects, st), [projects, st]);
  // Claude Code outside tmux and outside every project's folder.
  const looseClaude = (st?.claude ?? []).filter((x) => !x.session && !projects.some((c) => { const a = absOf(c, st); return a && inside(x.cwd, a); }));
  const serverName = (id: string) => servers.find((s) => s.id === id)?.name ?? "server eliminato";

  const claudeChip = (x: ClaudeProc) => {
    const cs = claudeState(x, now);
    return (
      <span key={x.pid} className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium ${cs.busy ? "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300" : "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300"}`} title={`${x.cwd} (pid ${x.pid})`}>
        {cs.busy && <span className="inline-block size-1.5 animate-pulse rounded-full bg-emerald-500" />}
        <Bot className="size-3" /> Claude Code {cs.label}
      </span>
    );
  };

  /** A tmux session; `owner`: the project it belongs to (none: in the tab of the other sessions). */
  const sessionLine = (s: Session, owner?: Project, plain = false) => {
    // On a card of the grid: only what is open, nothing to press (the card itself opens).
    if (plain)
      return (
        <div key={s.name} className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1">
          <span className="flex min-w-0 items-center gap-1 font-mono text-xs">
            <SquareTerminal className="size-3 shrink-0 text-zinc-400" /> <span className="truncate">{s.name}</span>
          </span>
          <span className="text-[11px] text-zinc-500">{s.attached ? "agganciata" : "staccata"} · {ago(now - s.activity)} fa</span>
          {s.claude.length ? s.claude.map(claudeChip) : <span className="text-[11px] text-zinc-400">senza Claude Code</span>}
        </div>
      );
    const tabId = owner?.id ?? OTHERS;
    const go = () => (owner ? openProject(owner, s.name) : openOther(s.name));
    // Already the one in the terminal of the tab in front: nothing to open.
    const here = cur === tabId && opened.includes(tabId) && (subs[tabId] ?? "terminal") === "terminal" && reqs[tabId]?.tmux === s.name;
    return (
      <div key={s.name} className={`-mx-1 flex flex-wrap items-center gap-x-2 gap-y-1 rounded px-1 py-1 ${here ? "bg-sky-500/10" : ""}`}>
        <button className="flex min-w-0 items-center gap-1 font-mono text-xs hover:underline disabled:no-underline" disabled={!devConn} onClick={go} title={`Sessione tmux «${s.name}» sul server di sviluppo: resta attiva anche chiudendo il terminale e Skipper, finché non la chiudi con la ✕`}>
          <SquareTerminal className="size-3 shrink-0 text-zinc-400" /> <span className="truncate">{s.name}</span>
        </button>
        <span className="text-[11px] text-zinc-500" title={s.attached ? "Un terminale la sta mostrando, qui o altrove" : "Nessun terminale la sta mostrando: gira da sola sul server"}>{s.attached ? "agganciata" : "staccata"} · {ago(now - s.activity)} fa</span>
        {s.claude.length ? s.claude.map(claudeChip) : <span className="text-[11px] text-zinc-400">senza Claude Code</span>}
        <div className="flex-1" />
        {here ? (
          <span className="text-[11px] text-sky-700 dark:text-sky-400">nel terminale qui accanto</span>
        ) : (
          <button className="btn px-2 py-0.5 text-xs" disabled={!devConn} onClick={go} title={owner ? `Mostra la sessione nel terminale della scheda di «${owner.name}»` : "Apre la sessione nella scheda «Altre sessioni», dentro la pagina"}>
            <SquareTerminal className="size-3" /> {cur === tabId ? "Mostra" : "Apri"}
          </button>
        )}
        <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void killSessions([s], `Chiudi la sessione «${s.name}»`, `Chiudo questa sessione tmux sul server di sviluppo?`)} title="Chiude la sessione tmux: quello che ci gira viene chiuso">
          <X className="size-3" />
        </button>
      </div>
    );
  };

  /** Kind, tmux and Claude Code of a project: the labels next to its name. */
  const badges = (c: Project) => {
    const w = workOf(c, projects, st);
    const busy = w.claude.some((x) => claudeState(x, now).busy);
    return (
      <>
        {kindLabel(c.kind) && <span className="rounded bg-zinc-100 px-1.5 text-[10px] tracking-wide text-zinc-600 uppercase dark:bg-zinc-800 dark:text-zinc-300">{kindLabel(c.kind)}</span>}
        {w.sessions.length > 0 && (
          <span className="rounded bg-sky-600/15 px-1.5 text-[10px] font-semibold text-sky-700 dark:text-sky-400" title={`Sessioni tmux aperte sul server di sviluppo: ${w.sessions.map((s) => s.name).join(", ")}`}>
            tmux{w.sessions.length > 1 ? ` ×${w.sessions.length}` : ""}
          </span>
        )}
        {w.claude.length > 0 && (
          <span className={`inline-flex items-center gap-1 rounded px-1.5 text-[10px] font-semibold text-white ${busy ? "bg-emerald-600" : "bg-amber-500"}`} title={busy ? "Claude Code sta lavorando in questo progetto" : "Claude Code è aperto in questo progetto, ma fermo: ha finito o aspetta una risposta"}>
            <Bot className="size-3" /> Claude{w.claude.length > 1 ? ` ×${w.claude.length}` : ""}
          </span>
        )}
      </>
    );
  };

  /** Branch and changes of the project's folder, its sessions and its Claude Code: on the card and in its tab. */
  const work = (c: Project, plain = false) => {
    const repo = st?.repos.find((r) => r.path === c.devPath);
    const w = workOf(c, projects, st);
    // Claude Code of the project not in one of its own sessions: outside tmux, or in a shared session.
    const loose = w.claude.filter((x) => !w.sessions.some((s) => s.name === x.session));
    return (
      <>
        {repo && (repo.exists ? (
          <div className="mt-1.5 flex items-center gap-1 text-xs text-zinc-600 dark:text-zinc-400">
            <GitBranch className="size-3" /> {repo.branch ?? "non è un repository git"}
            {repo.branch && (repo.changes > 0 ? <span className="text-amber-600">· {repo.changes} modificati</span> : <span>· pulito</span>)}
          </div>
        ) : (
          <div className="mt-1.5 text-xs text-red-600">La cartella non esiste sul server di sviluppo.</div>
        ))}
        <div className="mt-2 border-t border-zinc-100 pt-1 dark:border-zinc-800">
          {w.sessions.map((s) => sessionLine(s, c, plain))}
          {loose.map((x) => (
            <div key={x.pid} className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1 text-[11px] text-zinc-500">
              {claudeChip(x)}
              {x.session ? (
                <>
                  <span>nella sessione «{x.session}», condivisa</span>
                  <div className="flex-1" />
                  {!plain && (
                    <button className="btn px-2 py-0.5 text-xs" disabled={!devConn} onClick={() => openOther(x.session!)}>
                      <SquareTerminal className="size-3" /> Apri
                    </button>
                  )}
                </>
              ) : (
                looseLine(x, plain)
              )}
            </div>
          ))}
          {!w.sessions.length && !w.claude.length && <div className="py-1 text-xs text-zinc-400">{st ? "Nessuna sessione tmux aperta" : dev ? "…" : ""}</div>}
          {!plain && w.sessions.length > 1 && (
            <button className="btn mt-1 px-2 py-0.5 text-xs" onClick={() => void killSessions(w.sessions, `Chiudi le sessioni di «${c.name}»`, `Chiudo queste sessioni sul server di sviluppo?`)}>
              <X className="size-3" /> Chiudi tutte
            </button>
          )}
        </div>
      </>
    );
  };

  const serverChips = (c: Project, plain = false) =>
    c.servers.length > 0 && (
      <div className="mt-1 flex flex-wrap gap-1">
        {c.servers.map((id) => {
          const s = servers.find((x) => x.id === id);
          if (plain)
            return (
              <span key={id} className="flex items-center gap-1 rounded border border-zinc-200 px-1.5 text-[11px] text-zinc-600 dark:border-zinc-700 dark:text-zinc-300">
                <Server className="size-3" /> {serverName(id)}
                {s?.production && <span className="size-1.5 rounded-full bg-red-600" title="Produzione" />}
              </span>
            );
          return (
            <button key={id} className={`flex items-center gap-1 rounded border px-1.5 text-[11px] text-zinc-600 hover:border-sky-500 disabled:opacity-50 dark:text-zinc-300 ${subs[c.id] === id && cur === c.id ? "border-sky-500" : "border-zinc-200 dark:border-zinc-700"}`} disabled={!s || !devConn} onClick={() => openProject(c, undefined, id)} title="Apre il server dentro la scheda del progetto: Panoramica, risorse, File, Terminale, Host…">
              <Server className="size-3" /> {serverName(id)}
              {s?.production && <span className="size-1.5 rounded-full bg-red-600" title="Produzione" />}
            </button>
          );
        })}
      </div>
    );

  /**
   * A card of the grid: what the project is and what it has open, and one thing to do, opening it
   * (a click anywhere on the card). The rest is done in its tab. A project open in a tab is marked.
   */
  const card = (c: Project) => {
    const w = workOf(c, projects, st);
    const busy = w.claude.some((x) => claudeState(x, now).busy);
    const open = w.sessions.length > 0 || w.claude.length > 0;
    const inTab = opened.includes(c.id);
    const frame = inTab ? "border-emerald-500 ring-2 ring-emerald-500/40" : busy ? "border-emerald-500/70" : open ? "border-sky-500/60" : "border-zinc-200 dark:border-zinc-800";
    // Without the development server there is no tab to open: the click opens the form.
    const go = () => (devConn ? openProject(c) : setEdit({ ...c }));
    return (
      <div
        key={c.id}
        role="button"
        tabIndex={0}
        className={`flex cursor-pointer flex-col rounded-lg border bg-white p-3 text-left hover:bg-zinc-50 focus-visible:outline-2 focus-visible:outline-sky-500 dark:bg-zinc-900 dark:hover:bg-zinc-800/60 ${frame}`}
        onClick={go}
        onKeyDown={(e) => {
          if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
          e.preventDefault();
          go();
        }}
        title={inTab ? "Aperto in una scheda: clic per tornarci" : devConn ? `Clic per aprire il progetto in una scheda sua: terminale tmux${projectsClaude ? " con Claude Code" : ""}, file e server` : "Clic per modificare il progetto"}
      >
        <div className="flex items-start gap-2">
          <FolderGit2 className={`mt-0.5 size-4 shrink-0 ${open ? "text-sky-600" : "text-zinc-400"}`} />
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-medium">{c.name}</span>
              {badges(c)}
            </div>
            <div className="truncate font-mono text-[11px] text-zinc-500">{c.devPath || "nessuna cartella"}</div>
          </div>
          {c.active && <Star className="mt-0.5 size-4 shrink-0 text-amber-500" fill="currentColor" aria-label="In corso" />}
          {inTab && (
            <span className="flex shrink-0 items-center gap-1 rounded bg-emerald-600/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-400">
              <span className="size-2 animate-pulse rounded-full bg-emerald-500" /> APERTO
            </span>
          )}
        </div>
        {work(c, true)}
        {c.notes && <div className="mt-1 line-clamp-2 text-[11px] whitespace-pre-wrap text-zinc-500">{c.notes}</div>}
        {serverChips(c, true)}
      </div>
    );
  };

  /** The column of a project's tab: what the card says, in full. */
  const side = (c: Project) => (
    <>
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="font-semibold">{c.name}</span>
            {badges(c)}
          </div>
          <div className="font-mono text-[11px] break-all text-zinc-500">{c.devPath || "nessuna cartella"}</div>
        </div>
        <button className={`p-0.5 ${c.active ? "text-amber-500" : "text-zinc-300 hover:text-zinc-500 dark:text-zinc-600"}`} onClick={() => void save({ ...c, active: !c.active })} title={c.active ? "In corso: tra i primi nella griglia anche senza sessioni aperte. Clic per toglierlo" : "Segna in corso: tra i primi nella griglia anche senza sessioni aperte"}>
          <Star className="size-4" fill={c.active ? "currentColor" : "none"} />
        </button>
        <button
          className="p-0.5 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
          onClick={() => {
            setEdit({ ...c });
            setCur("grid");
          }}
          title="Modifica"
        >
          <Pencil className="size-3.5" />
        </button>
      </div>
      {work(c)}
      <div className="mt-3 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">Server</div>
      {serverChips(c) || <div className="text-xs text-zinc-400">Nessun server: si aggiungono dalla matita.</div>}
      {c.notes && (
        <>
          <div className="mt-3 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">Note</div>
          <div className="text-xs whitespace-pre-wrap text-zinc-600 dark:text-zinc-400">{c.notes}</div>
        </>
      )}
    </>
  );

  /** The sessions that are no project's and the Claude Code outside every project: on their card (plain) and in their tab. */
  const othersList = (plain: boolean) => (
    <>
      {orphans.map((s) => sessionLine(s, undefined, plain))}
      {looseClaude.map((x) => (
        <div key={x.pid} className="flex flex-wrap items-center gap-2 py-1 text-[11px] text-zinc-500">
          {claudeChip(x)} <span className="truncate font-mono">{x.cwd}</span> {looseLine(x, plain)}
        </div>
      ))}
    </>
  );
  const othersIn = opened.includes(OTHERS);
  const othersGo = () => (othersIn ? setCur(OTHERS) : orphans.length ? openOther(orphans[0].name) : undefined);
  const othersCard = (orphans.length > 0 || looseClaude.length > 0) && (
    <div
      role="button"
      tabIndex={0}
      className={`flex flex-col rounded-lg border border-dashed p-3 ${orphans.length || othersIn ? "cursor-pointer hover:bg-zinc-50 dark:hover:bg-zinc-800/60" : ""} ${othersIn ? "border-emerald-500 ring-2 ring-emerald-500/40" : "border-zinc-300 dark:border-zinc-700"}`}
      onClick={othersGo}
      onKeyDown={(e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        othersGo();
      }}
      title={othersIn ? "Aperte in una scheda: clic per tornarci" : orphans.length ? "Clic per aprirle in una scheda: da lì si mostrano e si chiudono" : undefined}
    >
      <div className="flex items-center gap-2 font-medium text-zinc-600 dark:text-zinc-300">
        <SquareTerminal className="size-4 text-zinc-400" /> <span className="flex-1">Altre sessioni sul server di sviluppo</span>
        {othersIn && (
          <span className="flex shrink-0 items-center gap-1 rounded bg-emerald-600/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-400">
            <span className="size-2 animate-pulse rounded-full bg-emerald-500" /> APERTO
          </span>
        )}
      </div>
      <div className="text-[11px] text-zinc-500">Non sono di nessun progetto: hanno un altro nome o finestre in più cartelle.</div>
      <div className="mt-2 border-t border-zinc-100 pt-1 dark:border-zinc-800">{othersList(true)}</div>
    </div>
  );
  const othersSide = (
    <>
      <div className="font-semibold">Altre sessioni sul server di sviluppo</div>
      <div className="text-[11px] text-zinc-500">Non sono di nessun progetto: hanno un altro nome o finestre in più cartelle.</div>
      <div className="mt-2 border-t border-zinc-100 pt-1 dark:border-zinc-800">
        {othersList(false)}
        {!orphans.length && !looseClaude.length && <div className="py-1 text-xs text-zinc-400">Nessuna sessione.</div>}
      </div>
    </>
  );

  const grid = (
    <div className="h-full overflow-y-auto p-4">
      {!dev && (
        <div className="mb-4 flex flex-wrap items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200">
          <span className="min-w-0 flex-1">Scegli in Impostazioni → Multitasking il server dove sviluppi i progetti: Skipper ci legge le sessioni tmux, Claude Code e lo stato dei repository, e ci apre terminale e file.</span>
          <button className="btn" onClick={() => (openTool("settings"), gotoSettingsCat("multitasking"))}>
            Apri le Impostazioni
          </button>
        </div>
      )}
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <div className="relative">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field w-56 py-1 pl-7 text-xs" placeholder="Cerca un progetto" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <div className="flex gap-1 text-xs">
          {[{ id: "", label: "Tutti" }, ...KINDS].map((k) => (
            <button key={k.id} className={`rounded-full px-2 py-0.5 ${kind === k.id ? "bg-sky-600 text-white" : "bg-zinc-100 hover:bg-zinc-200 dark:bg-zinc-800 dark:hover:bg-zinc-700"}`} onClick={() => setKind(k.id)}>
              {k.label}
            </button>
          ))}
        </div>
        <label className="flex items-center gap-1 text-xs text-zinc-600 dark:text-zinc-400">
          <input type="checkbox" checked={onlyOpen} onChange={(e) => setOnlyOpen(e.target.checked)} /> Solo con sessioni aperte
        </label>
      </div>
      {projects.length === 0 ? (
        <p className="text-sm text-zinc-500">Nessun progetto. Premi «Nuovo» per aggiungere il primo: un progetto cliente, una libreria (anche il core).</p>
      ) : (
        <div className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(300px,1fr))]">
          {shown.map(card)}
          {!kind && !ql && othersCard}
        </div>
      )}
      {projects.length > 0 && shown.length === 0 && <p className="text-sm text-zinc-500">Nessun progetto con questi filtri.</p>}
    </div>
  );

  // The tabs still valid: a project deleted elsewhere takes its tab with it.
  const tabs = opened.filter((id) => id === OTHERS || projects.some((c) => c.id === id));
  const front = cur === "grid" || tabs.includes(cur) ? cur : "grid";

  // The requests (lib/nav) to what the project in front holds stay in its tab: the development server's files
  // and terminal, its servers' tools and resources. Anything else goes to the shell as always.
  const navRef = useRef<(r: NavRequest) => boolean>(() => false);
  navRef.current = (r) => {
    const c = projects.find((p) => p.id === front);
    if (!active || !devConn || !c) return false;
    if (r.connId === devConn.id) {
      if (r.type === "files") {
        if (r.path) setFileReqs((v) => ({ ...v, [c.id]: { path: r.path!, n: Date.now() } }));
        setSub(c.id, "files");
        return true;
      }
      if (r.type === "terminal" && !r.agentSession && !r.artisan) {
        setReqs((v) => ({ ...v, [c.id]: { n: Date.now(), cwd: r.cwd, command: r.command, typeOnly: r.typeOnly, title: r.title, tmux: r.tmux } }));
        setSub(c.id, "terminal");
        return true;
      }
      return false;
    }
    const res = conns.find((x) => x.id === r.connId);
    const sid = res ? res.serverId : r.connId;
    if (!c.servers.includes(sid) || !servers.some((s) => s.id === sid)) return false;
    const pane = paneOf(c.id, sid);
    setSub(c.id, sid);
    if (r.type === "files" || r.type === "terminal" || r.type === "host" || r.type === "laravel" || r.type === "docker" || r.type === "tunnels" || r.type === "api") {
      // A tool of the server: its workspace in the tab takes it (ServerWorkspace, navKey).
      navigate({ ...r, connId: sid, pane, embedded: true });
    } else {
      // A resource (or the Panoramica): shown and started in the tab; a table or a query waits for its workspace.
      setResReqs((v) => ({ ...v, [pane]: { id: res ? res.id : "home", n: Date.now() } }));
      if (res && r.type !== "overview") navigate({ ...r, embedded: true });
    }
    return true;
  };
  // Side by side, only on the active side: the other side's requests go there.
  const activeSide = useActiveSide();
  useEffect(() => {
    if (!active || !activeSide) return;
    setNavInterceptor((r) => navRef.current(r));
    return () => setNavInterceptor(null);
  }, [active, activeSide]);

  // A prompt opened from «Note» or ⌘K (lib/prompts.ts): its project's tab, on «Prompt».
  // Taken in an effect, not in useState's initializer: React may call that twice, and the second
  // call would find the request already taken.
  const [promptAsk, setPromptAsk] = useState<PromptRequest | null>(null);
  useEffect(() => {
    const first = takePromptRequest();
    if (first) setPromptAsk(first);
    const on = () => setPromptAsk(takePromptRequest());
    window.addEventListener(PROMPT_EVENT, on);
    return () => window.removeEventListener(PROMPT_EVENT, on);
  }, []);
  useEffect(() => {
    if (!promptAsk || !devConn || !projects.length) return;
    setPromptAsk(null);
    const c = projects.find((p) => p.id === promptAsk.project);
    if (!c) return notify("Il progetto di questo prompt non c'è più in Multitasking", "warn");
    openProject(c, undefined, "prompt");
    setPromptSel((v) => ({ ...v, [c.id]: { id: promptAsk.select, n: Date.now() } }));
  }, [promptAsk, devConn, projects]); // eslint-disable-line react-hooks/exhaustive-deps

  const tab = (id: string, label: React.ReactNode, title?: string, onClose?: () => void) => (
    <div key={id} className={`flex items-center rounded-t-md border-x border-t text-sm ${front === id ? "border-zinc-200 bg-white font-medium dark:border-zinc-800 dark:bg-zinc-950" : "border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"}`}>
      <button className="flex items-center gap-1.5 px-3 py-1" onClick={() => setCur(id)}>
        {label}
      </button>
      {onClose && (
        <button className="mr-1 rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-800" title={title} onClick={onClose}>
          <X className="size-3" />
        </button>
      )}
    </div>
  );
  /** The dot of a project's tab: Claude Code at work, Claude Code idle, tmux only, nothing. */
  const dot = (c: Project) => {
    const w = workOf(c, projects, st);
    const busy = w.claude.some((x) => claudeState(x, now).busy);
    return <span className={`size-2 rounded-full ${busy ? "animate-pulse bg-emerald-500" : w.claude.length ? "bg-amber-500" : w.sessions.length ? "bg-sky-500" : "bg-zinc-300 dark:bg-zinc-600"}`} />;
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="flex items-center gap-2 font-semibold">
          <FolderGit2 className="size-4 text-sky-600" /> Multitasking
        </h1>
        <span className="text-xs text-zinc-500">
          {projects.length} {projects.length === 1 ? "progetto" : "progetti"}
          {st ? ` · ${openCount} con sessioni aperte` : ""}
        </span>
        <div className="flex-1" />
        <button className="btn" disabled={!dev || loading} onClick={() => void refresh()} title={`Rilegge il server di sviluppo (lo fa da sé ogni ${REFRESH_S} s mentre la pagina è aperta)`}>
          <RefreshCw className={`size-4 ${loading ? "animate-spin" : ""}`} /> Aggiorna
        </button>
        <button
          className="btn btn-primary"
          onClick={() => {
            setEdit(emptyProject());
            setCur("grid");
          }}
        >
          <Plus className="size-4" /> Nuovo
        </button>
        <HelpButton topic="multitasking" />
      </header>
      {(error || stErr) && (
        <div className="flex items-start gap-2 border-b border-red-200 bg-red-50 px-4 py-1.5 text-xs whitespace-pre-wrap text-red-700 dark:border-red-900 dark:bg-red-950 dark:text-red-300">
          <span className="flex-1">{error ?? `Lettura del server di sviluppo non riuscita: ${stErr}`}</span>
          {error && (
            <button onClick={() => setError(null)} title="Chiudi">
              <X className="size-3.5" />
            </button>
          )}
        </div>
      )}
      {tabs.length > 0 && (
        <div className="flex flex-wrap items-end gap-1 border-b border-zinc-200 bg-zinc-50 px-3 pt-1.5 dark:border-zinc-800 dark:bg-zinc-900">
          {tab(
            "grid",
            <>
              <LayoutGrid className="size-3.5" /> Progetti
            </>,
          )}
          {tabs.map((id) => {
            const c = projects.find((p) => p.id === id);
            return c
              ? tab(
                  id,
                  <>
                    {dot(c)} {c.name}
                  </>,
                  "Chiude la scheda del progetto con il suo terminale e i suoi file; poi chiede se chiudere anche le sue sessioni tmux",
                  () => void closeTab(id),
                )
              : tab(
                  id,
                  <>
                    <SquareTerminal className="size-3.5" /> Altre sessioni
                  </>,
                  "Chiude la scheda (le sessioni tmux restano aperte sul server di sviluppo)",
                  () => dropTab(id),
                );
          })}
        </div>
      )}
      <div className="relative min-h-0 flex-1">
        <div className={`absolute inset-0 ${front === "grid" ? "" : "hidden"}`}>
          {edit ? (
            <div className="h-full overflow-y-auto">
              <ProjectForm
                key={edit.id || "new"}
                initial={edit}
                all={projects}
                servers={servers}
                dev={dev}
                onCancel={() => setEdit(null)}
                onSave={async (c) => {
                  if (await save(c)) setEdit(null);
                }}
                onDelete={edit.id ? () => void remove(edit) : undefined}
              />
            </div>
          ) : (
            grid
          )}
        </div>
        {devConn &&
          tabs.map((id) => {
            const c = projects.find((p) => p.id === id);
            return (
              <div key={`${devConn.id}:${id}`} className={`absolute inset-0 ${front === id ? "" : "hidden"}`}>
                <ProjectPane
                  conn={devConn}
                  visible={active && front === id}
                  req={reqs[id] ?? null}
                  path={c ? absOf(c, st) : null}
                  filesReq={fileReqs[id] ?? null}
                  side={c ? side(c) : othersSide}
                  sub={subs[id] ?? "terminal"}
                  onSub={(s) => setSub(id, s)}
                  servers={c ? c.servers.flatMap((sid) => servers.filter((s) => s.id === sid)) : []}
                  server={(s) => <ProjectServer server={s} pane={paneOf(id, s.id)} conns={conns} goto={resReqs[paneOf(id, s.id)] ?? null} editing={editing} onChanged={() => (editing.onChanged(), void loadLists())} />}
                  prompts={
                    c && dev ? (
                      <PromptsPane
                        project={c}
                        serverId={dev}
                        sessions={workOf(c, projects, st).sessions}
                        projects={projects}
                        select={promptSel[id] ?? null}
                        onSend={(session, text) => {
                          setReqs((v) => ({ ...v, [id]: { n: Date.now(), tmux: session, paste: text } }));
                          setSub(id, "terminal");
                        }}
                      />
                    ) : null
                  }
                />
              </div>
            );
          })}
      </div>
    </div>
  );
}

/**
 * The inside of a project's tab: on the left what is known of the project (`side`), on the right
 * what is in front (`sub`): its terminal on the development server (the tmux session asked with `req`), its files
 * in `path`, or one of its servers with the whole workspace (`server`). Files and servers are
 * mounted at their first use and then kept. Each tab has its own, so the projects never mix.
 * `secondary`: the saved tabs of the development server's own Terminale are not touched.
 */
function ProjectPane({ conn, visible, req, path, filesReq, side, sub, onSub, servers, server, prompts }: { conn: ConnectionConfig; visible: boolean; req: TermRequest | null; path: string | null; filesReq: { path: string; n: number } | null; side: React.ReactNode; sub: string; onSub: (s: string) => void; servers: ServerConfig[]; server: (s: ServerConfig) => React.ReactNode; /** «Prompt» (a project's tab, not the other sessions'). */ prompts: React.ReactNode }) {
  const pane = usePaneSize("projectSide", { def: 320, min: 220, max: 640 });
  // Narrow (one side of «Affianca»): the project's column only on demand, over the rest.
  const rootRef = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  const [sideOpen, setSideOpen] = useState(false);
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => el.clientWidth && setWidth(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // Less than 480 px left to the terminal next to the column.
  const narrow = width > 0 && width - pane.size < 480;
  // A server removed from the project (or deleted): back to the terminal.
  const shown = sub === "terminal" || sub === "files" || (sub === "prompt" && prompts) || servers.some((s) => s.id === sub) ? sub : "terminal";
  const [seen, setSeen] = useState<string[]>([]);
  useEffect(() => setSeen((v) => (v.includes(shown) ? v : [...v, shown])), [shown]);
  // The folder of the files: the one asked («Mostra nei File»), else the project's when first shown.
  const [first, setFirst] = useState<{ path: string; n: number } | null>(null);
  useEffect(() => {
    if (shown === "files" && !first && path) setFirst({ path, n: 1 });
  }, [shown, first, path]);
  const goto = filesReq ?? first;
  const subTab = (id: string, label: React.ReactNode, title: string, disabled = false) => (
    <button key={id} className={`flex shrink-0 items-center gap-1.5 rounded px-2 py-0.5 text-xs disabled:opacity-40 ${shown === id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} disabled={disabled} onClick={() => (onSub(id), setSideOpen(false))} title={title}>
      {label}
    </button>
  );
  const layer = (id: string, node: React.ReactNode) => (
    <div key={id} className={`absolute inset-0 ${shown === id ? "" : "hidden"}`}>
      <ActiveContext.Provider value={visible && shown === id}>{node}</ActiveContext.Provider>
    </div>
  );
  return (
    <div className="flex h-full" ref={rootRef}>
      {side && !narrow && (
        <aside className="relative shrink-0 border-r border-zinc-200 dark:border-zinc-800" style={{ width: pane.size }}>
          <div className="h-full overflow-y-auto p-3">{side}</div>
          {pane.handle}
        </aside>
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-1 overflow-x-auto border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
          {side && narrow && (
            <button className={`flex shrink-0 items-center rounded px-1.5 py-0.5 text-xs ${sideOpen ? "bg-zinc-200 dark:bg-zinc-800" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={() => setSideOpen((v) => !v)} title="Il progetto: stato, sessioni, Claude Code e server (in un pannello stretto si apre sopra)" data-project-side-toggle>
              <PanelLeft className="size-3.5" />
            </button>
          )}
          {subTab(
            "terminal",
            <>
              <SquareTerminal className="size-3.5" /> Terminale tmux
            </>,
            `Il terminale del progetto su ${conn.name}, in una sessione tmux`,
          )}
          {subTab(
            "files",
            <>
              <FolderOpen className="size-3.5" /> File
            </>,
            `I file del progetto su ${conn.name}`,
            !goto && !path,
          )}
          {prompts &&
            subTab(
              "prompt",
              <>
                <MessageSquareText className="size-3.5" /> Prompt
              </>,
              "I prompt per Claude Code di questo progetto: controlli, suggerimenti, Intervista e invio alla sessione tmux",
            )}
          {servers.length > 0 && <span className="mx-1 h-4 border-l border-zinc-300 dark:border-zinc-700" />}
          {servers.map((s) =>
            subTab(
              s.id,
              <>
                <Server className="size-3.5" /> {s.name}
                {s.production && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
              </>,
              `Il server ${s.name}: Panoramica, risorse, File, Terminale, Host…`,
            ),
          )}
        </div>
        <div className="relative min-h-0 flex-1">
          {side && narrow && sideOpen && (
            <aside className="absolute inset-y-0 left-0 z-20 border-r border-zinc-200 bg-white shadow-lg dark:border-zinc-800 dark:bg-zinc-950" style={{ width: pane.size, maxWidth: "85%" }} onKeyDown={(e) => e.key === "Escape" && setSideOpen(false)}>
              <div className="h-full overflow-y-auto p-3">{side}</div>
              {pane.handle}
            </aside>
          )}
          {layer("terminal", <TerminalWorkspace conn={conn} request={req} secondary />)}
          {goto && seen.includes("files") && layer("files", <FileBrowser fsId={conn.id} conn={conn} goto={goto} />)}
          {prompts && seen.includes("prompt") && layer("prompt", prompts)}
          {servers.filter((s) => seen.includes(s.id)).map((s) => layer(s.id, server(s)))}
        </div>
      </div>
    </div>
  );
}

/**
 * A server of the project, with its whole workspace, hosted in the project's tab. What the shell
 * (App) keeps for the workspaces it shows is kept here: the section in front, the resources
 * started, the one to connect. `pane` is its pane for the requests (lib/nav) and «In corso».
 */
function ProjectServer({ server, pane, conns, goto, editing, onChanged }: { server: ServerConfig; pane: string; conns: ConnectionConfig[]; goto: { id: string; n: number } | null; editing: Editing; onChanged: () => void }) {
  const active = useActive();
  const [section, setSection] = useState<Section>("home");
  const [openIds, setOpenIds] = useState<Set<string>>(new Set());
  const [connectReq, setConnectReq] = useState<string | null>(null);
  const resources = useMemo(() => conns.filter((c) => c.serverId === server.id), [conns, server.id]);
  const reloadOpen = useCallback(() => void api.listOpen().then((o) => setOpenIds(new Set(o)), () => {}), []);
  // Resources are started and closed elsewhere too (the server's own page, the sidebar).
  useEffect(() => {
    if (active) reloadOpen();
  }, [active, reloadOpen]);
  useEffect(() => {
    window.addEventListener(RESOURCES_CLOSED, reloadOpen);
    return () => window.removeEventListener(RESOURCES_CLOSED, reloadOpen);
  }, [reloadOpen]);
  // A resource asked from outside (a table, a query, «Code»): shown and started.
  const gotoN = goto?.n;
  useEffect(() => {
    if (!goto) return;
    setSection(goto.id);
    if (goto.id !== "home") setConnectReq(goto.id);
  }, [gotoN]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <PaneContext.Provider value={pane}>
      <ServerWorkspace
        server={server}
        resources={resources}
        openIds={openIds}
        section={section}
        onSection={setSection}
        onStart={(rid) => {
          setSection(rid);
          if (!openIds.has(rid)) setConnectReq(rid);
        }}
        connectReq={connectReq}
        onAutoConnect={() => setConnectReq(null)}
        onEditServer={() => editing.onEditServer(server.id)}
        onEditResource={editing.onEditResource}
        onNewResource={() => editing.onNewResource(server.id)}
        onChanged={() => {
          reloadOpen();
          onChanged();
        }}
        navKey={pane}
        compact
      />
    </PaneContext.Provider>
  );
}

/** New or changed project: name, kind, folder on the development server (repositories suggested), servers, notes. */
function ProjectForm({ initial, all, servers, dev, onCancel, onSave, onDelete }: { initial: Project; all: Project[]; servers: ServerConfig[]; dev: string; onCancel: () => void; onSave: (c: Project) => void | Promise<void>; onDelete?: () => void }) {
  const [c, setC] = useState(initial);
  const [repos, setRepos] = useState<string[]>([]);
  const [sq, setSq] = useState("");
  useEffect(() => {
    if (dev) void projectsApi.repos(dev).then(setRepos, () => {});
  }, [dev]);
  const dup = all.some((x) => x.id !== c.id && x.name.trim().toLowerCase() === c.name.trim().toLowerCase());
  const folderHints = suggestFolders(c.name, repos).filter((r) => r !== c.devPath);
  // Suggested: by name, or servers of the workspace with the project's name.
  const suggested = [...new Set([...suggestServers(c.name, servers), ...servers.filter((s) => c.name.trim() && s.group.trim().toLowerCase() === c.name.trim().toLowerCase())])].filter((s) => !c.servers.includes(s.id));
  const sql = sq.trim().toLowerCase();
  const listed = servers.filter((s) => !c.servers.includes(s.id) && (!sql || `${s.name} ${s.group}`.toLowerCase().includes(sql))).slice(0, 30);
  const toggle = (id: string) => setC((x) => ({ ...x, servers: x.servers.includes(id) ? x.servers.filter((v) => v !== id) : [...x.servers, id] }));

  return (
    <form
      className="max-w-2xl space-y-4 p-4"
      onSubmit={(e) => {
        e.preventDefault();
        if (c.name.trim() && !dup) void onSave(c);
      }}
    >
      <h2 className="text-lg font-semibold">{initial.id ? `Modifica «${initial.name}»` : "Nuovo progetto"}</h2>
      <label className="block space-y-1">
        <span className="text-sm font-medium">Nome</span>
        <input className="field" autoFocus value={c.name} onChange={(e) => setC({ ...c, name: e.target.value })} placeholder="Acme, Sinlog core…" />
        {dup && <span className="text-xs text-red-600">C'è già un progetto con questo nome.</span>}
      </label>
      <div className="space-y-1">
        <span className="text-sm font-medium">Tipo</span>
        <div className="flex flex-wrap gap-1 text-xs">
          {KINDS.map((k) => (
            <button key={k.id} type="button" className={`rounded-full px-2.5 py-0.5 ${c.kind === k.id ? "bg-sky-600 text-white" : "bg-zinc-100 hover:bg-zinc-200 dark:bg-zinc-800 dark:hover:bg-zinc-700"}`} onClick={() => setC({ ...c, kind: c.kind === k.id ? "" : k.id })}>
              {k.label}
            </button>
          ))}
        </div>
      </div>
      <label className="block space-y-1">
        <span className="text-sm font-medium">Cartella del progetto sul server di sviluppo</span>
        <input className="field font-mono" list="projects-repos" value={c.devPath} onChange={(e) => setC({ ...c, devPath: e.target.value })} placeholder="~/projects/sinlog-v4/sinlog-acme" />
        <datalist id="projects-repos">
          {repos.map((r) => (
            <option key={r} value={r} />
          ))}
        </datalist>
        {folderHints.length > 0 && (
          <span className="flex flex-wrap gap-1 text-xs">
            Forse:
            {folderHints.map((r) => (
              <button key={r} type="button" className="font-mono text-sky-600 hover:underline" onClick={() => setC({ ...c, devPath: r })}>
                {r}
              </button>
            ))}
          </span>
        )}
        {!dev && <span className="text-xs text-zinc-500">Scegli il server di sviluppo in Impostazioni → Multitasking per avere i repository suggeriti.</span>}
      </label>
      <div className="space-y-1">
        <span className="text-sm font-medium">Server del progetto</span>
        <div className="flex flex-wrap gap-1">
          {c.servers.map((id) => (
            <span key={id} className="flex items-center gap-1 rounded bg-sky-100 px-1.5 py-0.5 text-xs text-sky-900 dark:bg-sky-950 dark:text-sky-200">
              {servers.find((s) => s.id === id)?.name ?? "server eliminato"}
              <button type="button" onClick={() => toggle(id)} title="Togli">
                <X className="size-3" />
              </button>
            </span>
          ))}
          {c.servers.length === 0 && <span className="text-xs text-zinc-400">nessuno</span>}
        </div>
        {suggested.length > 0 && (
          <div className="flex flex-wrap items-center gap-1 text-xs">
            Suggeriti:
            {suggested.map((s) => (
              <button key={s.id} type="button" className="rounded border border-dashed border-zinc-300 px-1.5 hover:border-sky-500 dark:border-zinc-700" onClick={() => toggle(s.id)}>
                + {s.name}
              </button>
            ))}
          </div>
        )}
        <input className="field text-xs" placeholder="Cerca un server da aggiungere (nome o workspace)" value={sq} onChange={(e) => setSq(e.target.value)} />
        {sql && (
          <div className="max-h-48 overflow-y-auto rounded-md border border-zinc-200 dark:border-zinc-800">
            {listed.map((s) => (
              <button key={s.id} type="button" className="flex w-full items-center gap-2 px-2 py-1 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => toggle(s.id)}>
                <Plus className="size-3" /> {s.name} <span className="text-xs text-zinc-500">{s.group}</span>
              </button>
            ))}
            {listed.length === 0 && <div className="px-2 py-1 text-xs text-zinc-400">nessun server</div>}
          </div>
        )}
      </div>
      <label className="block space-y-1">
        <span className="text-sm font-medium">Note</span>
        <textarea className="field h-24 resize-y" value={c.notes} onChange={(e) => setC({ ...c, notes: e.target.value })} placeholder="Cosa c'è in corso, branch, referenti…" />
      </label>
      <div className="flex items-center gap-2">
        <button type="submit" className="btn btn-primary" disabled={!c.name.trim() || dup}>
          Salva
        </button>
        <button type="button" className="btn" onClick={onCancel}>
          Annulla
        </button>
        <div className="flex-1" />
        {onDelete && (
          <button type="button" className="btn text-red-600" onClick={onDelete}>
            <Trash2 className="size-4" /> Elimina
          </button>
        )}
      </div>
    </form>
  );
}
