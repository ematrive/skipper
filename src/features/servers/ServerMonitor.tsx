/**
 * The monitoring of a server, shared by Host (the full block), the Panoramica (one summary line) and the Dashboard
 * (charts, «Indaga»): verdict of the last check of the server and of its watched resources, maintenance, NetBird,
 * charts of the last 24 h / 7 / 30 days and the 30-day heatmap.
 */
import { Bot, Network, Wrench } from "lucide-react";
import { useEffect, useState } from "react";
import type { ConnectionConfig } from "../../lib/api";
import { maintenanceOf, monitorApi, setMaintenance, shownLevel, useMonitor, type HealthSample, type Level, type LocalPeer, type MonitorEntry, type NetbirdPeerView } from "../../lib/monitor";
import { startMaintenance, untilLabel } from "../../lib/maintenance";
import { StatusHeatmap } from "../../lib/StatusHeatmap";
import { Sparkline } from "../../lib/Sparkline";
import { LIMITS } from "../../lib/thresholds";
import { openInvestigation } from "../agents/InvestigationDialog";
import { HealthBadge } from "./HealthBadge";

const pct = (v: number) => `${Math.round(v)}%`;
const num = (v: number) => (v >= 10_000 ? `${Math.round(v / 1000)}k` : String(Math.round(v)));
const LEVEL_TEXT: Record<Level, string> = { ok: "a posto", warn: "attenzione", bad: "problemi" };
const LEVEL_CLASS: Record<Level, string> = {
  ok: "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300",
  warn: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
  bad: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300",
};

/** Last 24 h / 7 / 30 days of a connection, from the background checks. */
export function HealthHistory({ id, hours, version, latency }: { id: string; hours: number; version: number | null; latency?: boolean }) {
  const [samples, setSamples] = useState<HealthSample[] | null>(null);
  useEffect(() => {
    let live = true;
    monitorApi
      .history(id, hours)
      .then((s) => live && setSamples(s))
      .catch(() => live && setSamples([]));
    return () => {
      live = false;
    };
  }, [id, hours, version]);
  if (!samples || samples.length < 2) return null;
  const series = (f: (s: HealthSample) => number | null) => samples.map((s) => [s.ts, f(s)] as [number, number | null]);
  const has = (f: (s: HealthSample) => number | null) => samples.some((s) => f(s) != null);
  // API checks: only their response time.
  if (latency)
    return (
      <div className="mt-2 space-y-0.5" onClick={(e) => e.stopPropagation()}>
        {has((s) => s.latencyMs) && <Sparkline label="tempo" points={series((s) => s.latencyMs)} format={(v) => `${Math.round(v)} ms`} />}
      </div>
    );
  return (
    <div className="mt-2 space-y-0.5" onClick={(e) => e.stopPropagation()}>
      {has((s) => s.diskPct) && <Sparkline label="disco" points={series((s) => s.diskPct)} format={pct} max={100} threshold={LIMITS.diskPct.warn} />}
      {has((s) => s.loadPerCpu) && <Sparkline label="carico" points={series((s) => s.loadPerCpu)} format={(v) => `${v.toFixed(1)}×`} threshold={LIMITS.loadPerCpu.warn} />}
      {has((s) => s.memAvailPct) && <Sparkline label="mem. libera" points={series((s) => s.memAvailPct)} format={pct} max={100} threshold={LIMITS.memFreePct.warn} />}
      {has((s) => s.redisMemPct) && <Sparkline label="Redis" points={series((s) => s.redisMemPct)} format={pct} max={100} threshold={LIMITS.redisMemPct.warn} />}
      {has((s) => s.jobsPending) && <Sparkline label="job in coda" points={series((s) => s.jobsPending)} format={num} />}
    </div>
  );
}

/** «Indaga»: a new investigation with the alarm already written in. */
function investigate(serverId: string, name: string, e: MonitorEntry) {
  const at = new Date(e.at * 1000).toLocaleString("it", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
  const level = e.check.level === "bad" ? "problemi" : "attenzione";
  const notes = e.check.notes.length ? e.check.notes.map((n) => `- ${n}`).join("\n") : "- (nessun dettaglio)";
  openInvestigation({
    serverId,
    title: `Allarme: ${name} (${level})`,
    text: `Allarme del monitoraggio di Skipper su «${name}», ${at}: ${level}.\n${notes}\n\nControlla cosa sta succedendo (stato del server, errori nei log, code, ultimi rilasci), trova la causa e proponi come risolvere.`,
  });
}

export function InvestigateButton({ serverId, name, entry }: { serverId: string; name: string; entry: MonitorEntry | undefined }) {
  const l = shownLevel(entry);
  if (!entry || !l || l === "ok") return null;
  return (
    <button
      className="rounded p-0.5 text-violet-600 hover:bg-zinc-100 dark:hover:bg-zinc-800"
      title="Indaga: apri una Nuova indagine con questo allarme per un agente sul server"
      onClick={(ev) => {
        ev.stopPropagation();
        investigate(serverId, name, entry);
      }}
    >
      <Bot className="size-3.5" />
    </button>
  );
}

/** A peer as this Mac's NetBird client sees it: «P2P · 12 ms», «inattivo», «in connessione». */
function LocalPeerState({ peer }: { peer: LocalPeer }) {
  const st = peer.status.toLowerCase();
  if (st === "idle") return <span title="Connessione pigra di NetBird: si apre al primo uso">inattivo (si collega al primo uso)</span>;
  if (st !== "connected") return <span className="text-amber-600">{st === "connecting" ? "in connessione" : peer.status}</span>;
  const relayed = peer.connectionType.toLowerCase().startsWith("relay");
  return (
    <span title={relayed ? "Il traffico passa da un relay di NetBird: più lento di un collegamento diretto" : "Collegamento diretto"}>
      <span className="text-emerald-600">connesso</span> · {relayed ? <span className="text-amber-600">relay</span> : "diretto (P2P)"}
      {peer.latencyMs != null ? ` · ${peer.latencyMs} ms` : ""}
    </span>
  );
}

/** NetBird peer of the server: as the NetBird API sees it and as this Mac's client sees it. */
function NetbirdLines({ serverId, sshHost }: { serverId: string; sshHost: string | undefined }) {
  const mon = useMonitor();
  const entry = mon?.entries[serverId];
  const [view, setView] = useState<NetbirdPeerView | undefined>(undefined);
  const netbirdApi = !!mon?.settings.netbird?.enabled && !!mon?.netbirdToken;
  useEffect(() => {
    if (!sshHost) return setView(undefined);
    let live = true;
    monitorApi
      .netbirdPeer(serverId)
      .then((v) => live && setView(v))
      .catch(() => live && setView(undefined));
    return () => {
      live = false;
    };
  }, [serverId, sshHost, netbirdApi, entry?.at]);
  const peer = view?.api;
  const local = view?.local;
  const seen = peer?.lastSeen ? new Date(peer.lastSeen).toLocaleString("it", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : null;
  return (
    <>
      {view?.apiOn && (
        <p className="flex items-center gap-1.5 text-xs text-zinc-500">
          <Network className="size-3.5" />
          {peer ? (
            <>
              NetBird:{" "}
              {peer.loginExpired ? (
                <span className="text-red-600" title="Va rifatto il login di NetBird sul server, oppure tolta la scadenza del login del peer nella console di NetBird">
                  login scaduto
                </span>
              ) : (
                <span className={peer.connected ? "text-emerald-600" : "text-red-600"}>{peer.connected ? "connesso" : "offline"}</span>
              )}{" "}
              · {peer.name} ({peer.ip})
              {seen && (!peer.connected || peer.loginExpired) ? ` · visto il ${seen}` : ""}
              {peer.version ? ` · client ${peer.version}` : ""}
            </>
          ) : (
            <>NetBird: nessun peer corrisponde a {sshHost}. Indicalo nel server (campo «Peer NetBird»).</>
          )}
        </p>
      )}
      {local && (
        <p className="flex items-center gap-1.5 text-xs text-zinc-500">
          <Network className="size-3.5" />
          Da questo Mac: <LocalPeerState peer={local} />
        </p>
      )}
    </>
  );
}

export function MaintenanceButton({ serverId, name, small }: { serverId: string; name: string; small?: boolean }) {
  const mon = useMonitor();
  const maint = maintenanceOf(mon, serverId);
  const cls = `btn ${small ? "px-2 py-1 text-xs" : ""}`;
  const icon = small ? "size-3.5" : "size-4";
  return maint ? (
    <button className={cls} onClick={() => void setMaintenance(serverId, 0)} title={maint.note || undefined}>
      <Wrench className={`${icon} text-sky-600`} /> Termina la manutenzione
    </button>
  ) : (
    <button className={cls} onClick={() => void startMaintenance(serverId, name)} title="Nessuna notifica né messaggio ntfy per questo server per qualche ora">
      <Wrench className={icon} /> Manutenzione…
    </button>
  );
}

/** Watched resources of the server with a warning or a problem. */
function troubled(mon: ReturnType<typeof useMonitor>, resources: ConnectionConfig[]) {
  return resources.filter((r) => {
    if (!mon?.watched.includes(r.id)) return false;
    const l = shownLevel(mon.entries[r.id]);
    return l === "warn" || l === "bad";
  });
}

/** The monitoring block at the top of Host: shown even while the server does not answer over SSH. */
export function HostMonitor({ conn, resources }: { conn: ConnectionConfig; resources: ConnectionConfig[] }) {
  const mon = useMonitor();
  const [hours, setHours] = useState(24);
  const id = conn.id;
  const entry = mon?.entries[id];
  const d = entry?.check;
  const maint = maintenanceOf(mon, id);
  const level = shownLevel(entry);
  const watched = !!mon?.servers.some((s) => s.id === id);
  const bad = troubled(mon, resources);
  if (!watched && !entry)
    return (
      <section className="mb-4 rounded-lg border border-zinc-200 bg-white p-3 text-xs text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/40">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-zinc-800 dark:text-zinc-200">Monitoraggio</h3>
          <span className="flex-1">non attivo: monitora una risorsa del server (l'occhio nella Panoramica) per avere controlli in background, notifiche, grafici e lo stato degli ultimi 30 giorni.</span>
          <MaintenanceButton serverId={id} name={conn.name} small />
        </div>
        <NetbirdLines serverId={id} sshHost={conn.ssh?.host} />
      </section>
    );
  return (
    <section className="mb-4 rounded-lg border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900/40">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="font-semibold">Monitoraggio</h3>
        {maint ? (
          <span className="rounded px-1.5 py-0.5 text-xs font-medium text-sky-700 dark:text-sky-400">in manutenzione</span>
        ) : level ? (
          <span className={`rounded px-1.5 py-0.5 text-xs font-medium ${LEVEL_CLASS[level]}`}>{LEVEL_TEXT[level]}</span>
        ) : (
          <span className="text-xs text-zinc-500">{mon?.running ? "controllo in corso…" : "non ancora controllato"}</span>
        )}
        {entry && <span className="text-xs text-zinc-500">controllo delle {new Date(entry.at * 1000).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>}
        <InvestigateButton serverId={id} name={conn.name} entry={entry} />
        <div className="flex-1" />
        <MaintenanceButton serverId={id} name={conn.name} small />
      </div>
      <div className="mt-1 space-y-0.5 text-xs">
        {maint && (
          <p className="text-sky-700 dark:text-sky-400">
            In manutenzione fino a {untilLabel(maint.until)}
            {maint.note ? `: ${maint.note}` : ""}. Le notifiche di questo server sono sospese.
          </p>
        )}
        {entry?.confirmed && entry.confirmed !== d?.level && d && <p className="text-zinc-500">ultimo controllo: {LEVEL_TEXT[d.level]}, in attesa di conferma</p>}
        {d?.notes.map((n, i) => (
          <p key={i} className={d.level === "bad" ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}>
            {n}
          </p>
        ))}
        {bad.map((r) => (
          <p key={r.id} className="flex items-center gap-1.5 text-zinc-600 dark:text-zinc-400">
            <HealthBadge mon={mon} id={r.id} />
            <span className="font-medium">{r.name}</span>
            <span className="truncate">{mon?.entries[r.id]?.check.notes[0] ?? mon?.entries[r.id]?.check.error ?? ""}</span>
          </p>
        ))}
        {entry?.diskFullDays != null && entry.diskFullDays < 30 && (
          <p className={entry.diskFullDays < 7 ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}>
            disco pieno fra circa {Math.max(1, Math.ceil(entry.diskFullDays))} giorni, al ritmo degli ultimi 7 giorni
          </p>
        )}
        <NetbirdLines serverId={id} sshHost={conn.ssh?.host} />
      </div>
      <div className="mt-3 grid gap-4 lg:grid-cols-2">
        <div>
          <div className="flex items-center gap-2 text-xs text-zinc-500">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">Andamento</span>
            <select className="field w-auto py-0.5 text-xs" title="Periodo dei grafici" value={hours} onChange={(e) => setHours(Number(e.target.value))}>
              <option value={24}>ultime 24 ore</option>
              <option value={168}>ultimi 7 giorni</option>
              <option value={720}>ultimi 30 giorni</option>
            </select>
          </div>
          <HealthHistory id={id} hours={hours} version={entry?.at ?? null} />
        </div>
        <div>
          <p className="mb-1 text-xs font-medium text-zinc-700 dark:text-zinc-300">
            Ultimi 30 giorni <span className="font-normal text-zinc-500">· server e risorse monitorate, ora per ora</span>
          </p>
          <StatusHeatmap id={id} version={entry?.at ?? mon?.lastRound} maintenanceUntil={maint?.until} />
        </div>
      </div>
    </section>
  );
}

/** One line in the Panoramica: the state of the server and its watched resources, maintenance, and the way to Host. */
export function ServerStatusLine({ serverId, name, resources, onHost }: { serverId: string; name: string; resources: ConnectionConfig[]; onHost: () => void }) {
  const mon = useMonitor();
  const entry = mon?.entries[serverId];
  const maint = maintenanceOf(mon, serverId);
  const own = shownLevel(entry);
  const bad = troubled(mon, resources);
  const worst: Level | null = own === "bad" || bad.some((r) => shownLevel(mon?.entries[r.id]) === "bad") ? "bad" : own === "warn" || bad.length ? "warn" : own;
  const note = entry?.check.notes[0] ?? (bad[0] ? `${bad[0].name}: ${mon?.entries[bad[0].id]?.check.notes[0] ?? ""}` : null);
  const watched = !!mon?.servers.some((s) => s.id === serverId);
  return (
    <section className="flex flex-wrap items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3 py-2 text-sm dark:border-zinc-800 dark:bg-zinc-900/40">
      <span className="font-semibold">Stato</span>
      {maint ? (
        <span className="text-sky-700 dark:text-sky-400">
          in manutenzione fino a {untilLabel(maint.until)}
          {maint.note ? `: ${maint.note}` : ""}
        </span>
      ) : worst ? (
        <>
          <span className={`rounded px-1.5 py-0.5 text-xs font-medium ${LEVEL_CLASS[worst]}`}>{LEVEL_TEXT[worst]}</span>
          {worst !== "ok" && note && <span className="min-w-0 truncate text-xs text-zinc-600 dark:text-zinc-400">{note}</span>}
        </>
      ) : (
        <span className="text-xs text-zinc-500">{watched ? "non ancora controllato" : "monitoraggio non attivo"}</span>
      )}
      <button className="text-xs text-sky-600 hover:underline" onClick={onHost} title="Host: numeri dal vivo, controlli del monitoraggio, grafici e ultimi 30 giorni">
        dettagli in Host
      </button>
      <div className="flex-1" />
      <MaintenanceButton serverId={serverId} name={name} small />
    </section>
  );
}
