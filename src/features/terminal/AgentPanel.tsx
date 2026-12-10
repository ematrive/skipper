/**
 * Agents (MCP) in the server's terminal: «Agente» starts OpenCode or Codex with read-only access
 * to the server's resources through Skipper; the strip shows the sessions, their calls as they
 * happen, and «Interrompi accesso».
 */
import { listen } from "@tauri-apps/api/event";
import { Bot, ChevronDown, ChevronUp, FileDiff as FileDiffIcon, KeyRound, Loader2, OctagonX, RefreshCw, Undo2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AGENT_NAMES, agentApi, toAppError, type AgentCall, type AgentEvent, type AgentFileChange, type AgentInfo, type ConnectionConfig, type DetectedAgent } from "../../lib/api";
import { useActive } from "../../lib/active";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { openHelp } from "../../lib/help";
import { FileDiff } from "./FileDiff";
import { openInvestigation } from "../agents/InvestigationDialog";
import { startOnMac } from "./BravePanel";
import { braveOn, useBrave } from "../../lib/brave";

const NAMES = AGENT_NAMES;
const time = (iso: string) => new Date(iso).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit", second: "2-digit" });

/** The «Agente» button: picks the agent, opens the access, hands the command to a new terminal. */
export function AgentButton({
  conn,
  enabled,
  onLaunch,
  onCommand,
  onError,
}: {
  conn: ConnectionConfig;
  enabled: boolean;
  onLaunch: (command: string, session: string) => void;
  /** A command typed (not run) in a new terminal: install / update an agent. */
  onCommand: (command: string) => void;
  onError: (msg: string) => void;
}) {
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const braveState = useBrave();

  const startMac = async () => {
    try {
      await startOnMac(conn, !!braveOn(braveState, conn.id));
    } catch (e) {
      onError(`Claude Code del Mac: ${toAppError(e).message}`);
    }
  };

  const start = async (agent: string) => {
    // Before opening anything: a cancel leaves no session nor token behind.
    if (
      conn.production &&
      !(await confirmProd({
        action: `Avviare ${NAMES[agent] ?? agent}`,
        target: conn.name,
        detail: `${NAMES[agent] ?? agent} avrà accesso in sola lettura a database, Redis, MQTT e InfluxDB del server (quelli disponibili agli agenti). Ogni chiamata va nel registro produzione; i dati personali sono mascherati dove impostato.\n\nL'agente ha comunque la shell del server con i permessi dell'utente SSH.`,
        button: "Avvia l'agente",
      }))
    )
      return;
    setBusy(true);
    try {
      const l = await agentApi.launch(conn.id, agent, conn.appPath);
      onLaunch(l.command, l.id);
    } catch (e) {
      onError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const open = async (e: React.MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const at = { x: r.left, y: r.bottom + 2 };
    if (!enabled) {
      setMenu({
        ...at,
        items: [
          { header: "Accesso degli agenti spento" },
          { label: "Si attiva nel server: Server → Agenti", disabled: true },
          { label: "Come funziona…", onClick: () => openHelp("agenti") },
        ],
      });
      return;
    }
    setBusy(true);
    let found: DetectedAgent[] = [];
    const mac = agentApi.detectLocal().catch(() => null);
    try {
      found = await agentApi.detect(conn.id);
    } catch {
      found = Object.keys(NAMES).map((agent) => ({ agent: agent as DetectedAgent["agent"], version: null, latest: null, outdated: false, install: "", update: "" }));
    }
    const macClaude = await mac;
    setBusy(false);
    const maintenance = found.flatMap((f): MenuItem[] => {
      const name = NAMES[f.agent] ?? f.agent;
      if (!f.version && f.install)
        return [{ key: `i-${f.agent}`, label: `Installa ${name}…`, hint: `Scrive nel terminale: ${f.install}`, onClick: () => onCommand(f.install) }];
      if (f.outdated && f.update)
        return [{ key: `u-${f.agent}`, label: `Aggiorna ${name} a ${f.latest}`, hint: `Scrive nel terminale: ${f.update}`, onClick: () => onCommand(f.update) }];
      return [];
    });
    setMenu({
      ...at,
      items: [
        { header: "Su questo Mac" },
        {
          key: "mac",
          label: (
            <span className="flex w-full items-center gap-3">
              <span className="flex-1">Claude Code del Mac</span>
              <span className="text-[11px] opacity-60">{macClaude ? macClaude.replace(/\s*\(Claude Code\)$/, "") : "non trovato"}</span>
            </span>
          ),
          hint: macClaude ? "Gira su questo Mac e raggiunge il server tramite Skipper: i comandi che non sono letture li approvi tu" : "Claude Code non è nel PATH della shell di login di questo Mac",
          disabled: !macClaude,
          onClick: () => void startMac(),
        },
        "sep" as const,
        { header: "Sul server · sola lettura" },
        ...found.map((f) => ({
          key: f.agent,
          label: (
            <span className="flex w-full items-center gap-3">
              <span className="flex-1">{NAMES[f.agent] ?? f.agent}</span>
              <span className="text-[11px] opacity-60">
                {f.version ?? "non trovato"}
                {f.outdated && f.latest && <span className="ml-1 font-semibold text-amber-500">→ {f.latest}</span>}
              </span>
            </span>
          ),
          hint: f.version ? undefined : "Non trovato nel PATH del server: provalo comunque se è installato altrove (nvm, ~/.local/bin…)",
          onClick: () => void start(f.agent),
        })),
        ...(maintenance.length
          ? [
              "sep" as const,
              { header: "Installa e aggiorna (comando nel terminale, da confermare con Invio)" },
              ...maintenance,
              ...(found.some((f) => !f.version && f.agent !== "opencode")
                ? [{ label: <span className="text-[11px]">Serve internet sul server; poi l'accesso: «codex login», o «claude» al primo avvio</span>, disabled: true }]
                : []),
            ]
          : []),
        "sep" as const,
        { label: "Nuova indagine…", hint: "La mail e gli screenshot del cliente: l'agente parte con il brief già pronto", onClick: () => openInvestigation({ serverId: conn.serverId }) },
        { label: "Come funziona…", onClick: () => openHelp("agenti") },
      ],
    });
  };

  return (
    <>
      <button className="btn px-2 py-0.5 text-xs" onClick={(e) => void open(e)} disabled={busy} title="Avvia OpenCode, Codex o Claude Code (sul server o su questo Mac) con accesso in sola lettura a database, Redis, MQTT e InfluxDB (MCP)">
        {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Bot className="size-3.5" />} Agente
      </button>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}

/** Sessions of this server: one line each, calls listed on demand. */
export function AgentStrip({ serverId, onNote }: { serverId: string; onNote: (msg: string, tone: "ok" | "warn" | "err") => void }) {
  const [sessions, setSessions] = useState<AgentInfo[]>([]);
  const [open, setOpen] = useState<"calls" | "files" | null>(null);
  const pane = usePaneSize("agentCalls", { axis: "y", def: 160, min: 60, max: 600 });
  const [changes, setChanges] = useState<Record<string, AgentFileChange[]>>({});
  const ids = sessions.filter((s) => s.app).map((s) => s.id).join(",");
  const sudo = !!braveOn(useBrave(), serverId);
  const active = useActive();
  const refreshing = useRef(false);
  const refreshFiles = useCallback(async () => {
    if (refreshing.current || !ids) return;
    refreshing.current = true;
    try {
      const out: Record<string, AgentFileChange[]> = {};
      for (const id of ids.split(",")) out[id] = await agentApi.changes(id).catch(() => []);
      setChanges(out);
    } finally {
      refreshing.current = false;
    }
  }, [ids]);
  // Files changed: at start, after each call or decision of the agent, and every so often
  // (a command from the shell does not go through Skipper) while in sight.
  useEffect(() => {
    if (!ids) return;
    void refreshFiles();
    let t: number | undefined;
    const soon = () => {
      window.clearTimeout(t);
      t = window.setTimeout(() => void refreshFiles(), 1500);
    };
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => (ev.type === "call" || ev.type === "proposalClosed") && soon());
    const every = active ? window.setInterval(() => void refreshFiles(), open === "files" ? 15_000 : 60_000) : undefined;
    return () => {
      window.clearTimeout(t);
      window.clearInterval(every);
      void un.then((f) => f());
    };
  }, [ids, open, refreshFiles, active]);

  useEffect(() => {
    let alive = true;
    // A tool may connect a resource: the green dots follow (at most once a second).
    let refresh: number | undefined;
    const dots = () => {
      if (refresh) return;
      refresh = window.setTimeout(() => {
        refresh = undefined;
        window.dispatchEvent(new Event("connector:connections-changed"));
      }, 1000);
    };
    const load = () => void agentApi.list(serverId).then((l) => alive && setSessions(l), () => {});
    load();
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => {
      dots();
      if (ev.type === "call") {
        setSessions((cur) => {
          if (!cur.some((s) => s.id === ev.session)) {
            load();
            return cur;
          }
          // The list loaded meanwhile may already have it.
          const same = (c: AgentCall) => c.at === ev.call.at && c.tool === ev.call.tool && c.detail === ev.call.detail && c.ms === ev.call.ms;
          return cur.map((s) => (s.id === ev.session && !s.calls.some(same) ? { ...s, calls: [...s.calls, ev.call] } : s));
        });
      } else if (ev.type === "autoApprove") {
        load();
      } else if (ev.type === "connected") {
        setSessions((cur) => (cur.some((s) => s.id === ev.session) ? cur.map((s) => (s.id === ev.session ? { ...s, client: ev.client } : s)) : (load(), cur)));
      } else if (ev.type === "applyFailed") {
        setSessions((cur) => {
          if (cur.some((s) => s.id === ev.session)) onNote(`Modifica approvata ma NON applicata (${ev.what}): ${ev.message}`, "err");
          return cur;
        });
      } else if (ev.type === "ended") {
        setSessions((cur) => {
          const s = cur.find((x) => x.id === ev.session);
          if (s) onNote(`Accesso di ${NAMES[s.agent] ?? s.agent} terminato (${ev.reason}): l'agente non vede più le risorse.`, "warn");
          return cur.filter((x) => x.id !== ev.session);
        });
      }
    });
    // A session started from this terminal shows up at once.
    const onStart = () => load();
    window.addEventListener("connector:agent-started", onStart);
    return () => {
      alive = false;
      window.clearTimeout(refresh);
      void un.then((f) => f());
      window.removeEventListener("connector:agent-started", onStart);
    };
  }, [serverId]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!sessions.length) return null;
  const calls = sessions.flatMap((s) => s.calls.map((c) => ({ ...c, agent: s.agent }))).sort((a, b) => b.at.localeCompare(a.at));
  const files = sessions.flatMap((s) => (changes[s.id] ?? []).map((c) => ({ ...c, session: s.id })));
  const outside = files.filter((f) => f.origin === "outside").length;
  return (
    <div className="border-b border-violet-300 bg-violet-50/70 text-xs dark:border-violet-900 dark:bg-violet-950/30">
      {sessions.map((s) => (
        <div key={s.id} className="flex items-center gap-2 px-2 py-1">
          <Bot className="size-3.5 shrink-0 text-violet-600" />
          <span className="min-w-0 flex-1 truncate">
            {s.local ? (
              <>
                <b className={sudo ? "text-red-700 dark:text-red-400" : ""}>{NAMES[s.agent] ?? s.agent} sul Mac</b> lancia comandi sul server tramite Skipper{sudo ? " (sudo senza password attivo)" : ""} · dalle {time(s.started)} ·{" "}
                {s.autoUntil && <span className="font-semibold text-red-700 dark:text-red-400">comandi approvati automaticamente fino alle {time(s.autoUntil)} · </span>}
              </>
            ) : (
              <>
                <b>{NAMES[s.agent] ?? s.agent}</b> legge le risorse del server in sola lettura · dalle {time(s.started)} ·{" "}
              </>
            )}
            {s.client ? (
              <span title={`L'agente si è collegato a Skipper (${s.client})`}>collegato</span>
            ) : (
              <span className="text-amber-700 dark:text-amber-400" title="L'agente non si è ancora collegato a Skipper: se è partito da un po', non ha letto la configurazione (vedi la guida)">
                in attesa che si colleghi
              </span>
            )}{" "}
            · {s.calls.length} {s.calls.length === 1 ? "chiamata" : "chiamate"}
            {s.calls.some((c) => c.error) && <span className="text-amber-700 dark:text-amber-400"> · {s.calls.filter((c) => c.error).length} rifiutate o con errore</span>}
          </span>
          {!s.local && <button
            className="flex shrink-0 items-center gap-1 text-[11px] text-amber-700 hover:underline dark:text-amber-400"
            onClick={() => openHelp("agenti")}
            title="L'agente gira con l'utente SSH dell'app: i file con password e token (.env, auth.json, .npmrc…) sono protetti solo dalle regole con cui Skipper lo avvia, non dal sistema. Nella guida: come proteggerli davvero."
          >
            <KeyRound className="size-3" /> segreti: solo regole dell'agente
          </button>}
          {s.app && (
            <button
              className={`btn px-1.5 py-0 text-xs ${(changes[s.id] ?? []).some((f) => f.origin === "outside") ? "border-amber-500 text-amber-700 dark:text-amber-400" : ""}`}
              onClick={() => setOpen(open === "files" ? null : "files")}
              title={`I file dell'app (${s.app}) cambiati da quando l'agente è partito${s.git ? "" : " (senza git: solo quelli approvati in Skipper)"}`}
            >
              <FileDiffIcon className="size-3.5" /> File cambiati ({(changes[s.id] ?? []).length})
            </button>
          )}
          <button className="btn px-1.5 py-0 text-xs" onClick={() => setOpen(open === "calls" ? null : "calls")} title="Le chiamate dell'agente, dalla più recente">
            {open === "calls" ? <ChevronUp className="size-3.5" /> : <ChevronDown className="size-3.5" />} Chiamate
          </button>
          <button className="btn btn-danger px-1.5 py-0 text-xs" onClick={() => void agentApi.stop(s.id)} title={s.local ? "Il token smette di funzionare e, se è l'ultimo Claude Code del server, sudo senza password viene revocato" : "Il token smette di funzionare e la porta sul server si chiude"}>
            <OctagonX className="size-3.5" /> Interrompi accesso
          </button>
        </div>
      ))}
      {open === "files" && <ChangedFiles files={files} outside={outside} onRefresh={() => void refreshFiles()} onNote={onNote} />}
      {open === "calls" && (
        <div className="relative border-t border-violet-200 bg-white font-mono text-[11px] dark:border-violet-900 dark:bg-zinc-950" style={{ height: pane.size }}>
          {pane.handle}
          <div className="h-full overflow-auto select-text">
          {!calls.length && <p className="p-2 font-sans text-zinc-500">Ancora nessuna chiamata.</p>}
          <table className="w-full">
            <tbody>
              {calls.map((c, i) => (
                <tr key={i} className="border-b border-zinc-100 align-top dark:border-zinc-900" title={c.error ?? undefined}>
                  <td className="px-2 py-0.5 whitespace-nowrap text-zinc-500">{time(c.at)}</td>
                  <td className="px-2 py-0.5 whitespace-nowrap">{c.tool}</td>
                  <td className="px-2 py-0.5 whitespace-nowrap text-zinc-500">{c.resource ?? ""}</td>
                  <td className={`w-full px-2 py-0.5 break-all ${c.error ? "text-red-700 dark:text-red-400" : ""}`}>
                    {c.detail}
                    {c.error && <span className="block font-sans">{c.error}</span>}
                  </td>
                  <td className="px-2 py-0.5 text-right whitespace-nowrap text-zinc-500">
                    {c.rows != null ? `${c.rows} righe · ` : ""}
                    {c.ms} ms
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          </div>
        </div>
      )}
    </div>
  );
}

/** The files changed during the sessions: list, diff, «Annulla». */
function ChangedFiles({ files, outside, onRefresh, onNote }: { files: (AgentFileChange & { session: string })[]; outside: number; onRefresh: () => void; onNote: (msg: string, tone: "ok" | "warn" | "err") => void }) {
  const height = usePaneSize("agentFiles", { axis: "y", def: 320, min: 120, max: 900 });
  const list = usePaneSize("agentFilesList", { axis: "x", def: 260, min: 160, max: 600 });
  const [sel, setSel] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const cur = files.find((f) => f.path === sel) ?? files[0];

  const revert = async (f: AgentFileChange & { session: string }) => {
    const what = f.isNew ? "Il file è nuovo: viene cancellato." : f.after == null ? "Il file era stato cancellato: viene ricreato com'era." : "Il file torna com'era prima della sessione dell'agente.";
    if (!(await confirmDialog({ title: `Annullare ${f.rel}?`, body: `${what}\n\n${f.path}`, confirmLabel: "Annulla la modifica", danger: true }))) return;
    setBusy(true);
    try {
      onNote(`${f.rel}: ${await agentApi.revert(f.session, f.path)}`, "ok");
    } catch (e) {
      onNote(`${f.rel}: ${toAppError(e).message}`, "err");
    } finally {
      setBusy(false);
      onRefresh();
    }
  };

  return (
    <div className="relative flex border-t border-violet-200 bg-white dark:border-violet-900 dark:bg-zinc-950" style={{ height: height.size }}>
      {height.handle}
      <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: list.size }}>
        {list.handle}
        <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
          <span className="flex-1">{files.length ? `${files.length} file${outside ? `, ${outside} fuori da Skipper` : ""}` : "Nessun file cambiato"}</span>
          <button className="rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={onRefresh} title="Aggiorna">
            <RefreshCw className="size-3" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          {files.map((f) => (
            <button
              key={f.path}
              className={`block w-full px-2 py-1 text-left font-mono text-[11px] break-all ${cur?.path === f.path ? "bg-violet-100 dark:bg-violet-950/60" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
              onClick={() => setSel(f.path)}
              title={f.path}
            >
              <span className={`mr-1 inline-block size-2 rounded-full ${f.origin === "connector" ? "bg-violet-500" : "bg-amber-500"}`} />
              {f.rel}
              {f.isNew && <span className="ml-1 font-sans text-emerald-600">nuovo</span>}
              {f.after == null && <span className="ml-1 font-sans text-red-600">cancellato</span>}
            </button>
          ))}
        </div>
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        {cur ? (
          <>
            <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-1 text-[11px] dark:border-zinc-800">
              <span className="min-w-0 flex-1 truncate">
                {cur.origin === "connector" ? (
                  <span className="text-violet-700 dark:text-violet-300">approvato in Skipper</span>
                ) : (
                  <span className="text-amber-700 dark:text-amber-400">modificato fuori da Skipper (shell, editor…)</span>
                )}
                {cur.note && <span className="text-zinc-500"> · {cur.note}</span>}
              </span>
              <button className="btn px-1.5 py-0 text-xs" disabled={busy || !cur.revertable} onClick={() => void revert(cur)} title={cur.revertable ? "Riporta il file com'era all'avvio dell'agente" : "Era già modificato prima della sessione: Skipper non sa com'era"}>
                <Undo2 className="size-3.5" /> Annulla
              </button>
            </div>
            <div className="min-h-0 flex-1">
              <FileDiff key={cur.path} name={cur.rel} before={cur.before ?? ""} value={cur.after ?? ""} editable={false} height="100%" />
            </div>
          </>
        ) : (
          <p className="p-3 text-xs text-zinc-500">Quando l'agente cambia un file dell'app (con una proposta approvata, o dalla shell) compare qui, con le differenze e «Annulla».</p>
        )}
      </div>
    </div>
  );
}
