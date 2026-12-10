import { BellRing, Eraser, Pause, Play, Search, X } from "lucide-react";
import { useAiContext } from "../../lib/aiContext";
import { useEffect, useMemo, useRef, useState } from "react";
import { agentsAllowed, errMsg, sinlogApi, type ConnectionConfig, type LogSource, type Service, type ServiceAction } from "../../lib/api";
import { ServiceButtons } from "./services";
import { STATE_COLORS } from "./ServerView";
import { monitorApi } from "../../lib/monitor";
import { AiButton } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";

/** Assistente: «Analizza» on log lines (the last `max`). */
export function analyzeLogs(conn: { name: string; production?: boolean }, title: string, lines: string[], max = 400) {
  const last = lines.slice(-max);
  openAiPanel({
    title: `Analisi: ${title}`,
    task: "logAnalysis",
    context: `Server: ${conn.name}${conn.production ? " (PRODUZIONE)" : ""}\nLog: ${title}\n\n${last.join("\n")}`,
    contextLabel: `ultime ${last.length} righe di ${title}`,
    production: !!conn.production,
  });
}

const MAX_LINES = 5000;
const ERR = /error|exception|fatal|critical|failed|emerg|alert/i;
const WARN = /warn/i;
/** Lines worth a notification: Laravel levels (`production.ERROR:`), PHP fatals, uppercase levels in the journal. */
export const NOTIFY = /\.(ERROR|CRITICAL|ALERT|EMERGENCY):|PHP Fatal error|\b(ERROR|CRITICAL|FATAL|EMERG)\b/;
const NOTIFY_GAP_MS = 60_000;

/** Live journal / Laravel log of a server, stopped when closed or unmounted. */
export function LogPanel({
  conn,
  source,
  title,
  onClose,
  service,
  extra,
  appPath,
}: {
  conn: ConnectionConfig;
  /** Laravel log: the app whose log is read (default: the connection's). */
  appPath?: string;
  source: LogSource;
  title: string;
  onClose: () => void;
  /** A service's journal: its state and actions in the bar. */
  service?: { s: Service; busy: string | null; run: (a: ServiceAction) => void; onEdit: () => void };
  /** Other controls after the title (a container's state and actions). */
  extra?: React.ReactNode;
}) {
  const [lines, setLines] = useState<string[]>([]);
  const [paused, setPaused] = useState(false);
  const [filter, setFilter] = useState("");
  const [onlyErrors, setOnlyErrors] = useState(false);
  const pausedRef = useRef(false);
  pausedRef.current = paused;
  // «notifica gli errori»: new error lines while Skipper is in the background, at most one notification a minute.
  const [notifyErrors, setNotifyErrors] = useState(false);
  const notifyRef = useRef({ on: false, startedAt: 0, last: 0, pending: 0, sample: "" });
  notifyRef.current.on = notifyErrors;
  const bottom = useRef<HTMLDivElement>(null);
  const key = source.type === "unit" ? source.unit : source.type === "docker" ? `docker:${source.container}` : "laravel";

  useEffect(() => {
    const id = crypto.randomUUID();
    let alive = true;
    setLines([]);
    notifyRef.current.startedAt = Date.now();
    sinlogApi
      .logsStart(conn.id, id, source, 300, (batch) => {
        if (!alive) return;
        const n = notifyRef.current;
        // The first seconds bring the last 300 lines: old news.
        if (n.on && Date.now() - n.startedAt > 4000) {
          const errs = batch.filter((l) => NOTIFY.test(l));
          if (errs.length) {
            n.pending += errs.length;
            n.sample ||= errs[0];
            if (Date.now() - n.last >= NOTIFY_GAP_MS) {
              const body = n.sample.replace(/\s+/g, " ").slice(0, 200);
              void monitorApi.notifyIfBackground(`⚠️ ${conn.name}: ${n.pending === 1 ? "nuovo errore" : `${n.pending} nuovi errori`} in ${title}`, body);
              n.last = Date.now();
              n.pending = 0;
              n.sample = "";
            }
          }
        }
        if (pausedRef.current) return;
        setLines((ls) => {
          const next = ls.concat(batch);
          return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
        });
      }, appPath)
      .catch((e) => setLines([`[errore] ${errMsg(e)}`]));
    return () => {
      alive = false;
      sinlogApi.logsStop(id).catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn.id, key, appPath]);

  const aiCtx = useAiContext(`log ${title} (${conn.name})`, () => `Log ${title} di ${conn.name}${conn.production ? " (PRODUZIONE)" : ""}, ultime righe mostrate:\n${shownRef.current.slice(-300).join("\n")}`, agentsAllowed(conn));
  const shownRef = useRef<string[]>([]);
  const shown = useMemo(() => {
    const f = filter.toLowerCase();
    return lines.filter((l) => (!f || l.toLowerCase().includes(f)) && (!onlyErrors || ERR.test(l)));
  }, [lines, filter, onlyErrors]);

  shownRef.current = shown;
  useEffect(() => {
    if (!paused) bottom.current?.scrollIntoView({ block: "end" });
  }, [shown, paused]);

  return (
    <div className="flex h-full min-h-0 flex-col" {...aiCtx}>
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="inline-block size-2 animate-pulse rounded-full bg-emerald-500" />
        <span className="font-semibold">{title}</span>
        {service && (
          <>
            <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${STATE_COLORS[service.s.active] ?? STATE_COLORS.inactive}`}>
              {service.s.active} · {service.s.sub}
            </span>
            <ServiceButtons s={service.s} busy={service.busy} run={service.run} onEdit={service.onEdit} />
            <span className="mx-0.5 h-4 border-l border-zinc-300 dark:border-zinc-700" />
          </>
        )}
        {extra && (
          <>
            {extra}
            <span className="mx-0.5 h-4 border-l border-zinc-300 dark:border-zinc-700" />
          </>
        )}
        <button className="btn px-2 py-1" onClick={() => setPaused(!paused)} title={paused ? "Riprendi il log" : "Sospendi il log"}>
          {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />}
        </button>
        <button className="btn px-2 py-1" onClick={() => setLines([])} title="Pulisci">
          <Eraser className="size-3.5" />
        </button>
        <div className="relative w-48 xl:w-64">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field py-1 pl-7" placeholder="filtra" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <label className="flex items-center gap-1 text-xs">
          <input type="checkbox" checked={onlyErrors} onChange={(e) => setOnlyErrors(e.target.checked)} /> solo errori
        </label>
        <label
          className="flex items-center gap-1 text-xs"
          title="Notifica di macOS quando arrivano nuovi errori (ERROR, CRITICAL, PHP Fatal…) e Skipper non è in primo piano; al massimo una al minuto. Funziona finché questo pannello resta aperto."
        >
          <input type="checkbox" checked={notifyErrors} onChange={(e) => setNotifyErrors(e.target.checked)} />
          <BellRing className="size-3.5" /> notifica gli errori
        </label>
        <AiButton
          conn={conn}
          title={`Analizza con l'Assistente le ultime ${Math.min(400, shown.length)} righe mostrate: errori raggruppati, causa probabile, cosa controllare`}
          disabled={shown.length ? null : "Nessuna riga da analizzare"}
          onPanel={() => analyzeLogs(conn, title, shown)}
          className="btn px-2 py-1 text-xs text-violet-700 disabled:opacity-40 dark:text-violet-300"
        >
          Analizza
        </AiButton>
        <span className="ml-auto text-xs text-zinc-500">
          {shown.length} / {lines.length} righe
        </span>
        <button className="rounded p-1 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi log">
          <X className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto bg-white p-2 font-mono text-[11px] leading-4 select-text dark:bg-zinc-950">
        {shown.map((l, i) => (
          <div
            key={i}
            className={`break-all whitespace-pre-wrap ${l.startsWith("[") && (l.startsWith("[log]") || l.startsWith("[errore]")) ? "text-amber-600" : ERR.test(l) ? "text-red-700 dark:text-red-400" : WARN.test(l) ? "text-amber-700 dark:text-amber-400" : ""}`}
          >
            {l}
          </div>
        ))}
        <div ref={bottom} />
      </div>
    </div>
  );
}
