import { Activity, Bell, BellOff, Eye, EyeOff, RefreshCw, Search, Server, WifiOff, Wrench } from "lucide-react";
import { useEffect, useState } from "react";
import { connLabel, errMsg, matchConn, type ConnectionConfig } from "../../lib/api";
import { fmtSize } from "../../lib/jobs";
import { HelpButton } from "../help/HelpButton";
import { isBroker, isFiles, isTimeseries } from "../../lib/capabilities";
import { maintenanceOf, monitorApi, refreshMonitor, setMaintenance, setWatched, shownLevel, snooze, updateMonitorSettings, useMonitor, type Level, type MonitorEntry, type WatchedServer } from "../../lib/monitor";
import { startMaintenance, untilLabel } from "../../lib/maintenance";
import { StatusStrip } from "../../lib/StatusHeatmap";
import { LIMITS, above, below } from "../../lib/thresholds";
import { HealthHistory, InvestigateButton } from "../servers/ServerMonitor";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { navigate } from "../../lib/nav";
import { API_CHANGED, apiApi } from "../api/apiClient";
import type { ApiCheck } from "../../lib/monitor";

type Shown = Level | "pending";

const BORDER: Record<Shown, string> = {
  ok: "border-l-emerald-500",
  warn: "border-l-amber-500",
  bad: "border-l-red-600",
  pending: "border-l-zinc-300 dark:border-l-zinc-700",
};



function hoursUntilTomorrowMorning(): number {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(8, 0, 0, 0);
  return Math.ceil((d.getTime() - Date.now()) / 3_600_000);
}

/** The host of a server (SSH, disk, load, memory, services, certificates), checked once per round. */
/** «disco N%»: a click opens «Spazio su disco» of the server (what fills it, what can be freed). */
function DiskLink({ id, pct }: { id: string; pct: number }) {
  return (
    <button
      className={`hover:text-sky-600 hover:underline ${{ bad: "font-semibold text-red-600", warn: "text-amber-600", none: "" }[above(pct, LIMITS.diskPct) ?? "none"]}`}
      title="Cosa occupa il disco e cosa si può liberare"
      onClick={(e) => {
        e.stopPropagation();
        navigate({ type: "host", connId: id, disk: true });
      }}
    >
      disco {pct}%
    </button>
  );
}

/** «carico N×» and «mem. libera N%»: a click opens «CPU e memoria» of the server. */
function ProcsLink({ id, children, level }: { id: string; children: React.ReactNode; level?: "warn" | "bad" }) {
  return (
    <button
      className={`hover:text-sky-600 hover:underline ${level === "bad" ? "font-semibold text-red-600" : level === "warn" ? "text-amber-600" : ""}`}
      title="Chi usa la CPU e la memoria"
      onClick={(e) => {
        e.stopPropagation();
        navigate({ type: "host", connId: id, procs: true });
      }}
    >
      {children}
    </button>
  );
}

function HostCard({ h, entry, hours, running, onOpen, onMenu }: { h: WatchedServer; entry: MonitorEntry | undefined; hours: number; running: boolean; onOpen: () => void; onMenu: (m: { x: number; y: number; items: MenuItem[] }) => void }) {
  const mon = useMonitor();
  const d = entry?.check;
  const maint = maintenanceOf(mon, h.id);
  const l: Shown = maint ? "pending" : shownLevel(entry) || "pending";
  const muted = (mon?.settings.snooze[h.id] ?? 0) > Date.now() / 1000 ? mon!.settings.snooze[h.id] : null;
  return (
    <div
      role="button"
      tabIndex={0}
      className={`cursor-pointer rounded-lg border border-l-4 border-zinc-200 bg-zinc-50 p-3 text-left transition-shadow hover:shadow dark:border-zinc-800 dark:bg-zinc-900/60 ${BORDER[l]}`}
      onClick={onOpen}
      onKeyDown={(ev) => ev.key === "Enter" && onOpen()}
    >
      <div className="flex items-center gap-2">
        <Server className="size-3.5 text-zinc-400" />
        <span className="flex-1 truncate font-semibold">{h.name}</span>
        <span className="text-[10px] text-zinc-500">server</span>
        <InvestigateButton serverId={h.id} name={h.name} entry={entry} />
        <button
          className={`rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${maint ? "text-sky-600" : "text-zinc-400"}`}
          title={maint ? `In manutenzione fino a ${untilLabel(maint.until)}${maint.note ? `: ${maint.note}` : ""}${maint.event ? " (nel calendario: termina anche l'evento)" : ""}. Clic per terminarla` : "Manutenzione…"}
          onClick={(ev) => {
            ev.stopPropagation();
            void (maint ? setMaintenance(h.id, 0) : startMaintenance(h.id, h.name));
          }}
        >
          <Wrench className="size-3.5" />
        </button>
        <button
          className={`rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${muted ? "text-amber-600" : "text-zinc-400"}`}
          title={muted ? `Notifiche silenziate fino a ${untilLabel(muted)}` : "Silenzia le notifiche…"}
          onClick={(ev) => {
            ev.stopPropagation();
            onMenu({
              x: ev.clientX,
              y: ev.clientY,
              items: muted
                ? [{ label: "Riattiva le notifiche", onClick: () => void snooze(h.id, 0) }]
                : [
                    { header: "Silenzia le notifiche" },
                    { label: "per 1 ora", onClick: () => void snooze(h.id, 1) },
                    { label: "per 4 ore", onClick: () => void snooze(h.id, 4) },
                    { label: "fino a domani mattina", onClick: () => void snooze(h.id, hoursUntilTomorrowMorning()) },
                  ],
            });
          }}
        >
          {muted ? <BellOff className="size-3.5" /> : <Bell className="size-3.5" />}
        </button>
      </div>
      <div className="mt-1 flex flex-wrap items-center gap-x-3 text-xs text-zinc-500">
        {d?.host && <DiskLink id={h.id} pct={d.host.diskMaxPercent} />}
        {d?.host && (
          <ProcsLink id={h.id} level={above(d.host.loadPerCpu, LIMITS.loadPerCpu)}>
            carico {d.host.loadPerCpu.toFixed(1)}×
          </ProcsLink>
        )}
        {d?.host && (
          <ProcsLink id={h.id} level={below(d.host.memAvailablePercent, LIMITS.memFreePct)}>
            mem. libera {d.host.memAvailablePercent}%
          </ProcsLink>
        )}
        {d?.host?.cert && <span title={`Certificato HTTPS di ${d.host.cert.domain}`}>HTTPS {d.host.cert.daysLeft} gg</span>}
        {!d && <span>{running ? "in attesa…" : "non controllato"}</span>}
        {entry && <span title="Ora del controllo">{new Date(entry.at * 1000).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>}
        <StatusStrip id={h.id} version={entry?.at} />
      </div>
      {maint && (
        <p className="mt-1 text-xs text-sky-700 dark:text-sky-400">
          in manutenzione fino a {untilLabel(maint.until)}
          {maint.note ? `: ${maint.note}` : ""}
        </p>
      )}
      {entry?.netbird && (!entry.netbird.connected || entry.netbird.loginExpired) && !d?.notes.some((n) => n.includes("NetBird")) && !d?.error?.includes("NetBird") && (
        <p className="mt-1 text-xs text-red-700 dark:text-red-400">
          {entry.netbird.loginExpired ? "login NetBird scaduto" : "offline su NetBird"} ({entry.netbird.name})
        </p>
      )}
      {(d?.notes.length ?? 0) > 0 && (
        <ul className="mt-1.5 space-y-0.5 text-xs">
          {d!.notes.map((n, i) => (
            <li key={i} className={`line-clamp-2 ${d?.level === "bad" ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
              {n}
            </li>
          ))}
        </ul>
      )}
      {entry?.diskFullDays != null && entry.diskFullDays < 30 && (
        <p className={`mt-1 text-xs ${entry.diskFullDays < 7 ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
          disco pieno fra circa {Math.max(1, Math.ceil(entry.diskFullDays))} giorni, al ritmo degli ultimi 7 giorni
        </p>
      )}
      <HealthHistory id={h.id} hours={hours} version={entry?.at ?? null} />
    </div>
  );
}

/** Health of every customer at a glance; checks run in the background (see the «Monitoraggio» controls). */
export function DashboardView({ connections, onOpen }: { connections: ConnectionConfig[]; onOpen: (id: string) => void }) {
  const [q, setQ] = useState(() => {
    try {
      return localStorage.getItem("dashboard:q") ?? "";
    } catch {
      return "";
    }
  });
  const search = (v: string) => {
    setQ(v);
    try {
      localStorage.setItem("dashboard:q", v);
    } catch {
      /* not persisted */
    }
  };
  const [hours, setHours] = useState(24);
  const [error, setError] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const mon = useMonitor();
  const list = connections.filter((c) => !isFiles(c.kind) && !isBroker(c.kind) && !isTimeseries(c.kind) && matchConn(c, q));
  const watched = new Set(mon?.watched ?? []);
  const entries: Record<string, MonitorEntry> = mon?.entries ?? {};
  const running = mon?.running ?? false;
  const settings = mon?.settings;
  const now = Date.now() / 1000;

  const ql = q.trim().toLowerCase();
  const apiList = (mon?.apiChecks ?? []).filter((a) => !ql || [a.name, a.serverName, a.group, a.url].some((x) => x.toLowerCase().includes(ql)));
  const run = () => {
    setError(null);
    monitorApi.runNow([...list.filter((c) => watched.has(c.id)).map((c) => c.id), ...apiList.map((a) => a.id)]).catch((e) => setError(errMsg(e)));
  };
  const stopApiCheck = async (a: ApiCheck) => {
    const it = (await apiApi.items(a.serverId)).find((i) => i.id === a.id);
    if (it?.kind !== "request" || !it.data.health) return;
    await apiApi.save([{ ...it, data: { ...it.data, health: { ...it.data.health, enabled: false } } }]);
    window.dispatchEvent(new CustomEvent(API_CHANGED, { detail: a.serverId }));
    await refreshMonitor();
  };
  const save = (p: Parameters<typeof updateMonitorSettings>[0]) => updateMonitorSettings(p).catch((e) => setError(errMsg(e)));

  // Hosts are checked once per server: one card per server, before its resources.
  const hostsOf = (_g: string, cs: ConnectionConfig[]): WatchedServer[] => (mon?.servers ?? []).filter((h) => cs.some((c) => c.serverId === h.id));
  const groups = new Map<string, ConnectionConfig[]>();
  for (const c of list) groups.set(c.group || "Senza workspace", [...(groups.get(c.group || "Senza workspace") ?? []), c]);
  const shownHosts = (mon?.servers ?? []).filter((h) => list.some((c) => c.serverId === h.id));
  const counts = [...shownHosts.map((h) => h.id), ...list.filter((c) => watched.has(c.id)).map((c) => c.id), ...apiList.map((a) => a.id)].reduce((a, id) => ((a[shownLevel(entries[id]) ?? "pending"] += 1), a), { ok: 0, warn: 0, bad: 0, pending: 0 } as Record<Shown, number>);
  const lastRound = mon?.lastRound ? new Date(mon.lastRound * 1000) : null;

  return (
    <div className="flex h-full flex-col">
      <header className="bar flex flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="font-semibold">Dashboard</h1>
        <span className="text-xs">
          <span className="text-emerald-600">{counts.ok} ok</span> · <span className="text-amber-600">{counts.warn} attenzione</span> ·{" "}
          <span className="text-red-600">{counts.bad} problemi</span>
        </span>
        <div className="flex-1" />
        <label className="relative flex items-center">
          <Search className="pointer-events-none absolute left-2 size-3.5 text-zinc-400" />
          <input className="field w-64 pl-7 text-xs" placeholder="Cerca (nome, server, workspace, tag)" value={q} onChange={(e) => search(e.target.value)} />
        </label>
        <select className="field w-auto text-xs" value={hours} onChange={(e) => setHours(Number(e.target.value))} title="Periodo dei grafici">
          <option value={24}>ultime 24 ore</option>
          <option value={168}>ultimi 7 giorni</option>
          <option value={720}>ultimi 30 giorni</option>
        </select>
        {lastRound && <span className="text-xs text-zinc-500" title="Ultimo controllo">{lastRound.toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>}
        <button className="btn btn-primary" onClick={run} disabled={running || (!list.some((c) => watched.has(c.id)) && !apiList.length)} title="Controlla ora le risorse monitorate">
          <RefreshCw className={`size-4 ${running ? "animate-spin" : ""}`} /> {Object.keys(entries).length ? "Ricontrolla" : "Controlla"}
        </button>
        <HelpButton topic="multi-cliente#dashboard" />
      </header>
      {settings && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-zinc-200 bg-zinc-50 px-4 py-1.5 text-xs text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900/50 dark:text-zinc-400">
          <span className="font-medium text-zinc-700 dark:text-zinc-300">Monitoraggio</span>
          <select className="field w-auto py-0.5 text-xs" value={settings.intervalMin} onChange={(e) => save({ intervalMin: Number(e.target.value) })}>
            <option value={0}>disattivata</option>
            <option value={5}>ogni 5 minuti</option>
            <option value={15}>ogni 15 minuti</option>
            <option value={30}>ogni 30 minuti</option>
          </select>
          <span>
            {watched.size} {watched.size === 1 ? "risorsa monitorata" : "risorse monitorate"} <Eye className="inline size-3.5" />
          </span>
          <label className="flex items-center gap-1">
            <input type="checkbox" checked={settings.notify} onChange={(e) => save({ notify: e.target.checked })} /> notifiche
          </label>
          <label className="flex items-center gap-1" title="Chiudendo la finestra Skipper resta nella barra dei menu e continua i controlli; ⌘Q esce">
            <input type="checkbox" checked={settings.keepInTray} onChange={(e) => save({ keepInTray: e.target.checked })} /> resta nella barra dei menu
          </label>
          <HelpButton topic="multi-cliente#monitoraggio-e-notifiche" />
        </div>
      )}
      {mon?.networkOutage && (
        <div className="anim-slide-down flex items-center gap-2 border-b border-amber-300 bg-amber-50 px-4 py-1.5 text-xs text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
          <WifiOff className="size-4" /> Quasi tutte le risorse monitorate non rispondono: controlla la rete e NetBird.
        </div>
      )}
      <NetbirdLocalBanner round={mon?.lastRound ?? null} />
      {error && <div className="border-b border-red-300 bg-red-50 px-4 py-1.5 text-xs text-red-700 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto p-4">
        {!list.length && !apiList.length && <p className="text-zinc-500">{q.trim() ? `Nessuna risorsa corrisponde a «${q.trim()}».` : "Nessuna risorsa."}</p>}
        {!Object.keys(entries).length && list.length > 0 && (
          <p className="mb-4 text-zinc-500">
            Il controllo apre ogni connessione (via SSH dove configurato) e legge: raggiungibilità, code e job falliti, dischi, carico, memoria e servizi
            systemd in errore, replica per le connessioni con tag «replica». Solo letture. Si controllano solo le risorse monitorate (l'occhio), anche in background, e
            avvisano con una notifica quando cambiano stato.
          </p>
        )}
        {[...groups.entries()].map(([g, cs]) => (
          <div key={g} className="mb-5">
            <h2 className="mb-2 text-xs font-semibold tracking-wide text-zinc-500 uppercase">{g}</h2>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-2">
              {hostsOf(g, cs).map((h) => (
                <HostCard key={h.id} h={h} entry={entries[h.id]} hours={hours} running={running} onOpen={() => navigate({ type: "host", connId: h.id })} onMenu={setMenu} />
              ))}
              {cs.map((c) => {
                const e = entries[c.id];
                const d = e?.check;
                const isWatched = watched.has(c.id);
                const l: Shown = (isWatched && shownLevel(e)) || "pending";
                const notes = d?.notes ?? [];
                const muted = (settings?.snooze[c.id] ?? 0) > now ? settings!.snooze[c.id] : null;
                const config = d?.errorKind === "config";
                return (
                  <div
                    key={c.id}
                    role="button"
                    tabIndex={0}
                    className={`cursor-pointer rounded-lg border border-l-4 border-zinc-200 bg-white p-3 text-left transition-shadow hover:shadow dark:border-zinc-800 dark:bg-zinc-900 ${BORDER[l]} ${isWatched ? "" : "self-start opacity-70"}`}
                    onClick={() => onOpen(c.id)}
                    onKeyDown={(ev) => ev.key === "Enter" && onOpen(c.id)}
                  >
                    <div className="flex items-center gap-2">
                      <span className="flex-1 truncate font-semibold">{connLabel(c)}</span>
                      {c.production && <span className="rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
                      <span className="text-[10px] text-zinc-500">{c.kind}</span>
                      {isWatched && c.serverId && <InvestigateButton serverId={c.serverId} name={connLabel(c)} entry={e} />}
                      {isWatched && (
                        <button
                          className={`rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${muted ? "text-amber-600" : "text-zinc-400"}`}
                          title={muted ? `Notifiche silenziate fino a ${untilLabel(muted)}` : "Silenzia le notifiche…"}
                          onClick={(ev) => {
                            ev.stopPropagation();
                            setMenu({
                              x: ev.clientX,
                              y: ev.clientY,
                              items: muted
                                ? [{ label: "Riattiva le notifiche", onClick: () => void snooze(c.id, 0) }]
                                : [
                                    { header: "Silenzia le notifiche" },
                                    { label: "per 1 ora", onClick: () => void snooze(c.id, 1) },
                                    { label: "per 4 ore", onClick: () => void snooze(c.id, 4) },
                                    { label: "fino a domani mattina", onClick: () => void snooze(c.id, hoursUntilTomorrowMorning()) },
                                  ],
                            });
                          }}
                        >
                          {muted ? <BellOff className="size-3.5" /> : <Bell className="size-3.5" />}
                        </button>
                      )}
                      <button
                        className={`rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${isWatched ? "text-sky-600" : "text-zinc-300 dark:text-zinc-600"}`}
                        title={isWatched ? "Monitorata: controlli in background e notifiche. Clic per smettere" : "Monitora: controlli in background e notifiche"}
                        onClick={(ev) => {
                          ev.stopPropagation();
                          setWatched(c.id, !isWatched).catch((err) => setError(errMsg(err)));
                        }}
                      >
                        {isWatched ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />}
                      </button>
                    </div>
                    {!isWatched && <p className="mt-1 text-xs text-zinc-500">non monitorata · clic sull'occhio per controllarla</p>}
                    {isWatched && (
                      <>
                    <div className="mt-1 flex flex-wrap gap-x-3 text-xs text-zinc-500">
                      {d?.ok && <span>{d.latencyMs} ms</span>}
                      {d?.jobsPending != null && <span>{d.jobsPending} in coda</span>}
                      {d?.failedTotal != null && <span className={d.failedTotal ? "text-red-600" : ""}>{d.failedTotal} falliti</span>}
                      {d?.host && <DiskLink id={c.id} pct={d.host.diskMaxPercent} />}
                      {d?.host?.cert && <span title={`Certificato HTTPS di ${d.host.cert.domain}`}>HTTPS {d.host.cert.daysLeft} gg</span>}
                      {d?.redis && <span>{fmtSize(d.redis.usedMemory)}{d.redis.maxmemory ? ` / ${fmtSize(d.redis.maxmemory)}` : ""}</span>}
                      {d?.redis && <span>{d.redis.connectedClients} client</span>}
                      {d?.redis?.queuePending != null && <span>{d.redis.queuePending} in coda</span>}
                      {!d && <span>{running ? "in attesa…" : "non controllato"}</span>}
                      {e && <span title="Ora del controllo">{new Date(e.at * 1000).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>}
                    {maintenanceOf(mon, c.serverId) && <span className="text-sky-600">server in manutenzione</span>}
                    </div>
                    {e?.confirmed && e.confirmed !== d?.level && (
                      <p className="mt-1 text-[11px] text-zinc-500">
                        ultimo controllo: {d?.level === "ok" ? "ok" : d?.level === "warn" ? "attenzione" : "problemi"}, in attesa di conferma
                      </p>
                    )}
                    {config && <p className="mt-1 text-[11px] text-zinc-500">Da sistemare aprendo la connessione: non genera notifiche.</p>}
                    {notes.length > 0 && (
                      <ul className="mt-1.5 space-y-0.5 text-xs">
                        {notes.map((n, i) => (
                          <li key={i} className={`line-clamp-2 ${d?.level === "bad" ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
                            {n}
                          </li>
                        ))}
                      </ul>
                    )}
                    {e?.diskFullDays != null && e.diskFullDays < 30 && (
                      <p className={`mt-1 text-xs ${e.diskFullDays < 7 ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
                        disco pieno fra circa {Math.max(1, Math.ceil(e.diskFullDays))} giorni, al ritmo degli ultimi 7 giorni
                      </p>
                    )}
                    <HealthHistory id={c.id} hours={hours} version={e?.at ?? null} />
                      </>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        ))}
        {apiList.length > 0 && (
          <div className="mb-5">
            <h2 className="mb-2 flex items-center gap-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
              <Activity className="size-3.5" /> API
            </h2>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-2">
              {apiList.map((a) => {
                const e = entries[a.id];
                const d = e?.check;
                const l: Shown = shownLevel(e) || "pending";
                const muted = (settings?.snooze[a.id] ?? 0) > now ? settings!.snooze[a.id] : null;
                return (
                  <div
                    key={a.id}
                    role="button"
                    tabIndex={0}
                    className={`cursor-pointer rounded-lg border border-l-4 border-zinc-200 bg-white p-3 text-left transition-shadow hover:shadow dark:border-zinc-800 dark:bg-zinc-900 ${BORDER[l]}`}
                    onClick={() => navigate({ type: "api", connId: a.serverId, requestId: a.id })}
                    onKeyDown={(ev) => ev.key === "Enter" && navigate({ type: "api", connId: a.serverId, requestId: a.id })}
                    title={`${a.method} ${a.url}`}
                  >
                    <div className="flex items-center gap-2">
                      <span className="flex-1 truncate font-semibold">
                        <span className="font-normal text-zinc-500">{a.serverName} / </span>
                        {a.name}
                      </span>
                      {a.production && <span className="rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
                      <button
                        className={`rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${muted ? "text-amber-600" : "text-zinc-400"}`}
                        title={muted ? `Notifiche silenziate fino a ${untilLabel(muted)}` : "Silenzia le notifiche…"}
                        onClick={(ev) => {
                          ev.stopPropagation();
                          setMenu({
                            x: ev.clientX,
                            y: ev.clientY,
                            items: muted
                              ? [{ label: "Riattiva le notifiche", onClick: () => void snooze(a.id, 0) }]
                              : [
                                  { header: "Silenzia le notifiche" },
                                  { label: "per 1 ora", onClick: () => void snooze(a.id, 1) },
                                  { label: "per 4 ore", onClick: () => void snooze(a.id, 4) },
                                  { label: "fino a domani mattina", onClick: () => void snooze(a.id, hoursUntilTomorrowMorning()) },
                                ],
                          });
                        }}
                      >
                        {muted ? <BellOff className="size-3.5" /> : <Bell className="size-3.5" />}
                      </button>
                      <button
                        className="rounded p-0.5 text-sky-600 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                        title="Controllata: clic per smettere (si riattiva nelle Opzioni della richiesta)"
                        onClick={(ev) => {
                          ev.stopPropagation();
                          stopApiCheck(a).catch((err) => setError(errMsg(err)));
                        }}
                      >
                        <Eye className="size-3.5" />
                      </button>
                    </div>
                    <div className="mt-1 truncate font-mono text-[11px] text-zinc-500">
                      {a.method} {a.url}
                    </div>
                    <div className="mt-1 flex flex-wrap gap-x-3 text-xs text-zinc-500">
                      {d?.ok && <span>{d.version}</span>}
                      {d?.ok && <span>{d.latencyMs} ms</span>}
                      {!d && <span>{running ? "in attesa…" : "non controllata"}</span>}
                      {e && <span title="Ora del controllo">{new Date(e.at * 1000).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>}
                    </div>
                    {e?.confirmed && e.confirmed !== d?.level && (
                      <p className="mt-1 text-[11px] text-zinc-500">ultimo controllo: {d?.level === "ok" ? "ok" : d?.level === "warn" ? "attenzione" : "problemi"}, in attesa di conferma</p>
                    )}
                    {(d?.notes.length ?? 0) > 0 && (
                      <ul className="mt-1.5 space-y-0.5 text-xs">
                        {d!.notes.map((n, i) => (
                          <li key={i} className={`line-clamp-2 ${d?.level === "bad" ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
                            {n}
                          </li>
                        ))}
                      </ul>
                    )}
                    <HealthHistory id={a.id} hours={hours} version={e?.at ?? null} latency />
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** The NetBird client of this Mac, when it is the reason customers don't answer (read at every round). */
function NetbirdLocalBanner({ round }: { round: number | null }) {
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    monitorApi
      .netbirdLocal(false)
      .then((l) => live && setProblem(l.problem))
      .catch(() => live && setProblem(null));
    // Back to the window (after logging in to NetBird, say): read it again.
    const onFocus = () =>
      void monitorApi
        .netbirdLocal()
        .then((l) => live && setProblem(l.problem))
        .catch(() => {});
    window.addEventListener("focus", onFocus);
    return () => {
      live = false;
      window.removeEventListener("focus", onFocus);
    };
  }, [round]);
  if (!problem) return null;
  return (
    <div className="anim-slide-down flex items-center gap-2 border-b border-red-300 bg-red-50 px-4 py-1.5 text-xs text-red-700 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">
      <WifiOff className="size-4" /> {problem[0].toUpperCase() + problem.slice(1)}: i server dei clienti non sono raggiungibili.
      <HelpButton topic="multi-cliente#netbird" />
    </div>
  );
}
