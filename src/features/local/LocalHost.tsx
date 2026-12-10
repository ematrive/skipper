/**
 * «Host» of Questo Mac, like a server's: uptime, load, memory, swap and disks, the Docker summary,
 * the live charts and the Homebrew services (start, stop, restart); the tiles open «CPU e memoria»
 * and «Spazio su disco» in the bottom pane.
 */
import { Box, ChevronRight, Loader2, Play, RefreshCw, RotateCcw, Square } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { errMsg, sinlogApi, type Disk, type ServerOverview, type Service } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { DiskUsagePanel } from "../sinlog/DiskUsagePanel";
import { ProcsPanel } from "../views";
import { useActive } from "../../lib/active";
import { fmtSize } from "../../lib/jobs";
import { notify } from "../../lib/notify";
import { refreshDocker } from "../../lib/docker";
import { HostLive } from "../sinlog/HostLive";
import { STATE_COLORS, Stat, uptime } from "../sinlog/ServerView";
import { LIMITS, above, below, memFreePct } from "../../lib/thresholds";
import { LOCAL_CONN } from "./LocalWorkspace";

const BREW_LABEL: Record<string, string> = { started: "avviato", stopped: "fermo", none: "non avviato", error: "errore", scheduled: "programmato", unknown: "sconosciuto" };

export function LocalHost({ onDocker, diskRequest = 0, procsRequest = 0 }: { onDocker: () => void; diskRequest?: number; procsRequest?: number }) {
  const [o, setO] = useState<ServerOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const active = useActive();
  // Bottom pane, like a server's Host: one analysis at a time.
  const [panel, setPanel] = useState<{ kind: "disk"; path: string | null } | { kind: "procs"; sort: "cpu" | "rss" } | null>(null);
  const bottom = usePaneSize("serverBottom", { axis: "y", def: 360, min: 140, max: 1400, edge: "start", reserve: 140 });
  const onProcs = (sort: "cpu" | "rss") => setPanel({ kind: "procs", sort });
  const onDisk = (path: string | null = null) => setPanel({ kind: "disk", path });
  // ⌘K / Dashboard: «Spazio su disco» or «CPU e memoria» of the Mac.
  const asked = useRef({ disk: 0, procs: 0 });
  useEffect(() => {
    if (diskRequest && diskRequest !== asked.current.disk) {
      asked.current.disk = diskRequest;
      setPanel({ kind: "disk", path: null });
    }
    if (procsRequest && procsRequest !== asked.current.procs) {
      asked.current.procs = procsRequest;
      setPanel({ kind: "procs", sort: "cpu" });
    }
  }, [diskRequest, procsRequest]);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setO(await sinlogApi.serverOverview(LOCAL_CONN.id));
      setError(null);
      void refreshDocker();
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, []);
  // Every 30 s while in front.
  useEffect(() => {
    if (!active) return;
    void refresh();
    const t = setInterval(() => void refresh(), 30_000);
    return () => clearInterval(t);
  }, [active, refresh]);

  const act = async (s: Service, action: "start" | "stop" | "restart") => {
    setBusy(`${s.unit}:${action}`);
    try {
      await sinlogApi.localServiceAction(s.unit, action);
      notify(`${s.unit}: ${action === "start" ? "avviato" : action === "stop" ? "fermato" : "riavviato"}`, "info");
    } catch (e) {
      notify(`${s.unit}: ${errMsg(e)}`, "err");
    } finally {
      setBusy(null);
      void refresh();
    }
  };

  const memPct = o && o.memTotal ? Math.round(((o.memTotal - o.memAvailable) / o.memTotal) * 100) : 0;
  const loadRatio = o ? o.load[0] / Math.max(1, o.cpus) : 0;
  const fullest = o?.disks.reduce<(typeof o.disks)[number] | null>((a, d) => (!a || d.percent > a.percent ? d : a), null) ?? null;
  // On Linux (development) the services are systemd's: shown, without actions.
  const brew = !!o && !o.systemd;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        {o && (
          <span className="min-w-0 truncate text-zinc-500">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">{o.hostname}</span> · {o.os}
          </span>
        )}
        <div className="flex-1" />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => void refresh()} disabled={loading} title="Aggiorna (ogni 30 secondi da solo)">
          {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} Aggiorna
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {error && <div className="mb-3 rounded bg-red-50 px-3 py-2 whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
        {!o && !error && <p className="text-zinc-500">Caricamento…</p>}
        {o && (
          <>
            <div className="mb-4 grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] gap-2">
              <Stat label="Acceso da" value={uptime(o.uptimeSecs)} sub="dall'ultimo riavvio" />
              <Stat
                label={`Carico (${o.cpus} CPU)`}
                value={o.load.map((l) => l.toFixed(2)).join(" ")}
                sub="1 · 5 · 15 min"
                level={above(loadRatio, LIMITS.loadPerCpu)}
                onClick={() => onProcs("cpu")}
                title="Chi usa la CPU e la memoria"
              />
              <Stat
                label="Memoria usata"
                value={`${memPct}%`}
                sub={`${fmtSize(o.memAvailable)} libera su ${fmtSize(o.memTotal)}`}
                level={below(memFreePct(o.memAvailable, o.memTotal), LIMITS.memFreePct)}
                onClick={() => onProcs("rss")}
                title="Chi usa la CPU e la memoria"
              />
              <Stat label="Swap usato" value={o.swapTotal ? fmtSize(o.swapTotal - o.swapFree) : "—"} sub={o.swapTotal ? `su ${fmtSize(o.swapTotal)}` : "nessuno swap"} onClick={() => onProcs("rss")} title="Chi usa la CPU e la memoria" />
              <Stat
                label="Disco più pieno"
                value={fullest ? `${fullest.percent}%` : "—"}
                sub={fullest ? `${fullest.mount === "/System/Volumes/Data" ? "Macintosh HD" : fullest.mount} · ${fmtSize(fullest.available)} liberi` : undefined}
                level={fullest ? above(fullest.percent, LIMITS.diskPct) : undefined}
                onClick={() => onDisk()}
                title="Cosa occupa il disco e cosa si può liberare"
              />
            </div>

            {o.docker && (
              <button
                className="mb-4 flex w-full items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3 py-2 text-left text-xs hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-900 dark:hover:border-sky-700"
                onClick={onDocker}
              >
                <Box className="size-4 text-sky-600" />
                <span className="font-semibold">Docker</span>
                {o.docker.error ? (
                  <span className="text-red-600">{o.docker.error}</span>
                ) : (
                  <span className="text-zinc-500">
                    {o.docker.running} container attivi su {o.docker.total}
                    {o.docker.unhealthy > 0 && <span className="ml-1 font-medium text-red-600">· {o.docker.unhealthy} unhealthy</span>}
                    {o.docker.restarting > 0 && <span className="ml-1 font-medium text-amber-600">· {o.docker.restarting} si riavviano</span>}
                  </span>
                )}
                <ChevronRight className="ml-auto size-4 text-zinc-400" />
              </button>
            )}

            <HostLive conn={LOCAL_CONN} />

            <div className="mt-4 mb-1 flex items-center gap-3">
              <h3 className="font-semibold">{brew ? "Servizi di Homebrew" : "Servizi"}</h3>
              <span className="text-xs text-zinc-500">{brew ? "brew services: database, Redis, nginx… installati con Homebrew" : "systemd (sola lettura)"}</span>
            </div>
            {o.services.length === 0 ? (
              <p className="text-xs text-zinc-500">{brew ? "Nessun servizio di Homebrew (o Homebrew non è installato)." : "Nessun servizio."}</p>
            ) : (
              <table className="w-full text-left text-xs">
                <thead className="bg-zinc-100 dark:bg-zinc-900">
                  <tr>
                    <th className="px-2 py-1">Servizio</th>
                    <th className="px-2 py-1">Stato</th>
                    <th className="px-2 py-1">{brew ? "File" : "Descrizione"}</th>
                    {brew && <th className="px-2 py-1" />}
                  </tr>
                </thead>
                <tbody>
                  {o.services.map((s) => (
                    <tr key={s.unit} className="border-b border-zinc-100 dark:border-zinc-800">
                      <td className="px-2 py-1 font-mono">{s.unit}</td>
                      <td className="px-2 py-1">
                        <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${STATE_COLORS[s.active] ?? STATE_COLORS.inactive}`}>{brew ? (BREW_LABEL[s.sub] ?? s.sub) : s.sub}</span>
                      </td>
                      <td className="max-w-0 truncate px-2 py-1 text-zinc-500" title={s.description}>
                        {s.description}
                      </td>
                      {brew && (
                        <td className="w-1 px-2 py-1 whitespace-nowrap">
                          {s.active === "active" ? (
                            <>
                              <SvcButton busy={busy === `${s.unit}:restart`} disabled={!!busy} onClick={() => void act(s, "restart")} title="brew services restart">
                                <RotateCcw className="size-3.5" /> Riavvia
                              </SvcButton>
                              <SvcButton busy={busy === `${s.unit}:stop`} disabled={!!busy} onClick={() => void act(s, "stop")} title="brew services stop (non ripartirà al login)">
                                <Square className="size-3.5" /> Ferma
                              </SvcButton>
                            </>
                          ) : (
                            <SvcButton busy={busy === `${s.unit}:start`} disabled={!!busy} onClick={() => void act(s, "start")} title="brew services start (ripartirà anche al login)">
                              <Play className="size-3.5" /> Avvia
                            </SvcButton>
                          )}
                        </td>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </>
        )}
      </div>
      {panel && (
        <div className="relative min-h-0 shrink-0 border-t border-zinc-200 dark:border-zinc-800" style={{ height: bottom.size }}>
          {bottom.handle}
          {panel.kind === "disk" && <LocalDisk disks={o?.disks ?? []} start={panel.path} onClose={() => setPanel(null)} />}
          {panel.kind === "procs" && <ProcsPanel conn={LOCAL_CONN} initialSort={panel.sort} onClose={() => setPanel(null)} onDocker={onDocker} />}
        </div>
      )}
    </div>
  );
}

/** «Spazio su disco» of the Mac: from the home folder, or a disk chosen above. */
function LocalDisk({ disks, start, onClose }: { disks: Disk[]; start: string | null; onClose: () => void }) {
  const [home, setHome] = useState<string | null>(null);
  const [path, setPath] = useState<string | null>(start);
  const [error, setError] = useState("");
  useEffect(() => {
    sinlogApi
      .localDisks()
      .then((r) => setHome(r.home))
      .catch((e) => setError(errMsg(e)));
  }, []);
  useEffect(() => setPath(start), [start]);
  const cur = path ?? home;
  if (error) return <p className="p-3 text-red-700 select-text">{error}</p>;
  if (!cur || !home) return <p className="p-3 text-zinc-500">Caricamento…</p>;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        {[{ mount: home, label: "Cartella utente" }, ...disks.map((d) => ({ mount: d.mount, label: `${d.mount === "/System/Volumes/Data" ? "Macintosh HD" : d.mount} · ${d.percent}% · ${fmtSize(d.available)} liberi` }))]
          .filter((x, i, a) => a.findIndex((y) => y.mount === x.mount) === i)
          .map((x) => (
            <button key={x.mount} className={`rounded px-2 py-0.5 font-mono ${cur === x.mount ? "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={() => setPath(x.mount)}>
              {x.label}
            </button>
          ))}
      </div>
      <div className="min-h-0 flex-1">
        <DiskUsagePanel conn={LOCAL_CONN} disks={disks} start={cur} onClose={onClose} />
      </div>
    </div>
  );
}

function SvcButton({ busy, disabled, onClick, title, children }: { busy: boolean; disabled: boolean; onClick: () => void; title: string; children: React.ReactNode }) {
  return (
    <button className="btn ml-1 px-2 py-0.5 text-xs" onClick={onClick} disabled={disabled} title={title}>
      {busy ? <Loader2 className="size-3.5 animate-spin" /> : null}
      {children}
    </button>
  );
}
