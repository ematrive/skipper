import { Box, ChevronRight, Loader2, RefreshCw, RotateCcw } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type LogSource, type ServerOverview, type Service } from "../../lib/api";
import { ContextMenu } from "../../lib/ContextMenu";
import { serviceMenu, useServiceActions } from "./services";
import { lazyView } from "../../lib/lazy";
import { fmtSize } from "../../lib/jobs";
import { LogPanel } from "./LogPanel";
import { LaravelStatusLine } from "../laravel/LaravelPanel";
import { navigate } from "../../lib/nav";
import { HostLive } from "./HostLive";
import { usePaneSize, useTableColumns } from "../../lib/colwidths";
import { DiskUsagePanel } from "./DiskUsagePanel";
import { ProcsPanel, ServicesPanel, SystemPanel } from "../views";
import { AnalysisPrompt, analysisSkipped, type AnalysisKind } from "./AnalysisPrompt";
import { useActive } from "../../lib/active";
import { refreshDocker } from "../../lib/docker";
import { notify } from "../../lib/notify";
import { LIMITS, above, below, memFreePct } from "../../lib/thresholds";
import { HostMonitor } from "../servers/ServerMonitor";

// The unit editor (CodeMirror) loads when opened, not with the app.
const UnitEditor = lazyView(() => import("./UnitEditor").then((m) => m.UnitEditor));

const SVC_HEADS: [string, boolean][] = [
  ["Servizio", false],
  ["Stato", false],
  ["Riavvii", true],
  ["Attivo da", false],
  ["Memoria", true],
  ["PID", true],
  ["Descrizione", false],
];

export function Stat({ label, value, sub, level, onClick, title, card }: { label: string; value: string; sub?: string; level?: "warn" | "bad"; onClick?: (el: HTMLElement) => void; title?: string; card?: AnalysisKind }) {
  const body = (
    <>
      <div className="flex items-center text-[11px] text-zinc-500">
        {label}
        {onClick && <ChevronRight className="ml-auto size-3.5 text-zinc-400" />}
      </div>
      <div className={`font-mono text-base font-semibold ${level === "bad" ? "text-red-600" : level === "warn" ? "text-amber-600" : ""}`}>{value}</div>
      {sub && <div className="truncate text-[11px] text-zinc-500">{sub}</div>}
    </>
  );
  const cls = "rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-800 dark:bg-zinc-900";
  return onClick ? (
    <button className={`${cls} text-left hover:border-sky-400 dark:hover:border-sky-700`} onClick={(e) => onClick(e.currentTarget)} title={title} data-card={card}>
      {body}
    </button>
  ) : (
    <div className={cls}>{body}</div>
  );
}

export const STATE_COLORS: Record<string, string> = {
  active: "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300",
  failed: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300",
  activating: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
  inactive: "bg-zinc-200 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300",
};

export function uptime(s: number) {
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  return d ? `${d} g ${h} h` : `${h} h ${Math.floor((s % 3600) / 60)} m`;
}

/** Read-only overview of the SSH host of a connection: load, memory, disks, systemd services, logs. */
export function ServerView({
  conn,
  apps = [],
  onDocker,
  diskRequest = 0,
  procsRequest = 0,
}: {
  conn: ConnectionConfig;
  /** Resources with their own Laravel app path (several apps on one host). */
  apps?: ConnectionConfig[];
  /** Opens the «Docker» tool of the server. */
  onDocker?: () => void;
  /** Changes when «Spazio su disco» of the fullest disk should open (Dashboard). */
  diskRequest?: number;
  /** Changes when «CPU e memoria» should open (Dashboard). */
  procsRequest?: number;
}) {
  const [o, setO] = useState<ServerOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const [auto, setAuto] = useState(true);
  const active = useActive();
  const [log, setLogState] = useState<{ source: LogSource; title: string; from: ConnectionConfig } | null>(null);
  // The analyses (disk, CPU and memory, system, services) share the bottom pane with the log (one at a time).
  type Panel = { kind: "disk"; path: string; sudo: boolean } | { kind: "procs"; sort: "cpu" | "rss" } | { kind: "system" } | { kind: "services" };
  const [panel, setPanelState] = useState<Panel | null>(null);
  const setLog = (l: typeof log) => {
    setLogState(l);
    if (l) setPanelState(null);
  };
  const setPanel = (p: Panel | null) => {
    if (p) setLogState(null);
    setPanelState(p);
  };
  // Before an analysis starts: the box with what it runs on the server (unless «Non chiedere più»).
  const rootRef = useRef<HTMLDivElement>(null);
  const [prompt, setPrompt] = useState<{ kind: AnalysisKind; rect: DOMRect; start: (sudo: boolean) => void } | null>(null);
  const [promptSudo, setPromptSudo] = useState(false);
  const ask = (kind: AnalysisKind, el: Element | null | undefined, start: (sudo: boolean) => void) => {
    const target = el ?? rootRef.current?.querySelector(`[data-card="${kind}"]`);
    if (analysisSkipped(kind)) return start(false);
    setPromptSudo(false);
    setPrompt({ kind, rect: target?.getBoundingClientRect() ?? new DOMRect(window.innerWidth / 2 - 200, 120, 0, 0), start });
  };
  // Already open: another disk (or order) without asking again.
  const openDisk = (mount: string, el?: Element | null) => (panel?.kind === "disk" ? setPanel({ ...panel, path: mount }) : ask("disk", el, (sudo) => setPanel({ kind: "disk", path: mount, sudo })));
  const openProcs = (sort: "cpu" | "rss", el?: Element | null) => (panel?.kind === "procs" ? setPanel({ kind: "procs", sort }) : ask("procs", el, () => setPanel({ kind: "procs", sort })));
  const diskPath = panel?.kind === "disk" ? panel.path : null;
  const [svcReload, setSvcReload] = useState(0);
  const bottom = usePaneSize("serverBottom", { axis: "y", def: 360, min: 140, max: 1400, edge: "start", reserve: 140 });
  const [loading, setLoading] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number; s: Service } | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const svc = useTableColumns(
    SVC_HEADS.map(([h]) => h),
    [220, 150, 70, 190, 90, 80, 360],
    "services",
  );

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setO(await sinlogApi.serverOverview(conn.id));
      setError(null);
      void refreshDocker();
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [conn.id]);

  useEffect(() => {
    refresh();
  }, [refresh]);
  useEffect(() => {
    if (!auto || !active) return;
    const t = setInterval(refresh, 30_000);
    return () => clearInterval(t);
  }, [auto, active, refresh]);

  const actions = useServiceActions(conn, (_unit, m) => {
    notify(m.text, m.ok ? "ok" : "err");
    void refresh();
    setSvcReload((n) => n + 1);
  });
  const services = (o?.services ?? []).filter((s) => all || s.relevant || s.active === "failed");
  const needReload = (o?.services ?? []).some((s) => s.needReload);
  const logService = log?.source.type === "unit" ? o?.services.find((s) => log.source.type === "unit" && s.unit === log.source.unit) : undefined;
  const memPct = o && o.memTotal ? Math.round((1 - o.memAvailable / o.memTotal) * 100) : 0;
  const loadRatio = o ? o.load[0] / Math.max(1, o.cpus) : 0;
  const maxDisk = Math.max(0, ...(o?.disks.map((d) => d.percent) ?? [0]));
  const fullest = o?.disks.find((d) => d.percent === maxDisk);
  const diskAsked = useRef(0);
  useEffect(() => {
    if (!diskRequest || diskRequest === diskAsked.current || !fullest) return;
    diskAsked.current = diskRequest;
    openDisk(fullest.mount);
  }, [diskRequest, fullest]); // eslint-disable-line react-hooks/exhaustive-deps
  const procsAsked = useRef(0);
  useEffect(() => {
    if (!procsRequest || procsRequest === procsAsked.current || !o) return;
    procsAsked.current = procsRequest;
    openProcs("cpu");
  }, [procsRequest, o]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div ref={rootRef} className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Server {o ? `${o.hostname} · ${o.os}` : conn.ssh?.host}</span>
        <span className="text-xs text-zinc-500">letture senza sudo; le azioni sui servizi con sudo</span>
        <div className="flex-1" />
        <label className="flex items-center gap-1 text-xs text-zinc-500">
          <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> aggiorna ogni 30 s
        </label>
        <button className="btn px-2 py-1" onClick={refresh} title="Aggiorna">
          <RefreshCw className={`size-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto p-3">
        <HostMonitor conn={conn} resources={apps} />
        {o && (
          <>
            <div className="mb-4 grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] gap-2">
              <Stat label="Uptime" value={uptime(o.uptimeSecs)} sub="riavvii, aggiornamenti, kernel" card="system" onClick={(el) => ask("system", el, () => setPanel({ kind: "system" }))} title="Riavvii, riavvio necessario, aggiornamenti in attesa, orologio" />
              <Stat
                label={`Carico (${o.cpus} CPU)`}
                value={o.load.map((l) => l.toFixed(2)).join(" ")}
                sub="1 · 5 · 15 min"
                level={above(loadRatio, LIMITS.loadPerCpu)}
                card="procs"
                onClick={(el) => openProcs("cpu", el)}
                title="Chi usa la CPU e la memoria"
              />
              <Stat
                label="Memoria usata"
                value={`${memPct}%`}
                sub={`${fmtSize(o.memAvailable)} libera su ${fmtSize(o.memTotal)}`}
                level={below(memFreePct(o.memAvailable, o.memTotal), LIMITS.memFreePct)}
                onClick={(el) => openProcs("rss", el)}
                title="Chi usa la CPU e la memoria"
              />
              <Stat label="Swap usato" value={o.swapTotal ? fmtSize(o.swapTotal - o.swapFree) : "—"} sub={o.swapTotal ? `su ${fmtSize(o.swapTotal)}` : "nessuno swap"} onClick={(el) => openProcs("rss", el)} title="Chi usa la CPU e la memoria" />
              <Stat
                label="Disco più pieno"
                value={`${maxDisk}%`}
                sub={fullest ? `${fullest.mount} · ${fmtSize(fullest.available)} liberi` : undefined}
                level={above(maxDisk, LIMITS.diskPct)}
                card="disk"
                onClick={fullest ? (el) => openDisk(fullest.mount, el) : undefined}
                title="Cosa occupa il disco e cosa si può liberare"
              />
              <Stat
                label="Servizi in errore"
                value={String(o.services.filter((s) => s.active === "failed").length)}
                sub="perché si sono fermati, log, memoria"
                level={o.services.some((s) => s.active === "failed") ? "bad" : undefined}
                card="services"
                onClick={(el) => ask("services", el, () => setPanel({ kind: "services" }))}
                title="Unità in errore o che si riavviano: perché, ultime righe del log, processi uccisi per memoria esaurita"
              />
            </div>

            {o.docker && (
              <button
                className="mb-4 flex w-full items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3 py-2 text-left text-xs hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-900 dark:hover:border-sky-700"
                onClick={onDocker}
                disabled={!onDocker}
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
                    {o.docker.problems.length > 0 && <span className="ml-1 text-red-600">· {o.docker.problems.join(", ")}</span>}
                  </span>
                )}
                {onDocker && <ChevronRight className="ml-auto size-4 text-zinc-400" />}
              </button>
            )}

            <HostLive conn={conn} />

            <LaravelStatusLine server={conn} apps={apps} onOpen={() => navigate({ type: "laravel", connId: conn.id })} />

            <h3 className="mb-1 font-semibold">
              Dischi <span className="text-xs font-normal text-zinc-500">· clic su un disco per vedere cosa lo occupa</span>
            </h3>
            <table className="mb-4 w-full text-left text-xs">
              <tbody>
                {o.disks.map((d) => (
                  <tr
                    key={d.filesystem + d.mount}
                    className={`cursor-pointer border-b border-zinc-100 hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900 ${diskPath && d.mount === diskPath ? "bg-sky-50 dark:bg-sky-950" : ""}`}
                    onClick={(e) => openDisk(d.mount, e.currentTarget)}
                    title="Clic: cosa occupa questo disco e cosa si può liberare"
                  >
                    <td className="w-48 py-1 pr-2 font-mono">{d.mount}</td>
                    <td className="py-1 pr-2">
                      <div className="h-2 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
                        <div className={`h-full ${{ bad: "bg-red-600", warn: "bg-amber-500", none: "bg-sky-600" }[above(d.percent, LIMITS.diskPct) ?? "none"]}`} style={{ width: `${d.percent}%` }} />
                      </div>
                    </td>
                    <td className="w-56 py-1 text-right font-mono whitespace-nowrap">
                      {d.percent}% · {fmtSize(d.used)} / {fmtSize(d.size)}
                    </td>
                    <td className="w-48 truncate py-1 pl-3 text-zinc-500">{d.filesystem}</td>
                  </tr>
                ))}
              </tbody>
            </table>

            {o.certs.length > 0 && (
              <>
                <h3 className="mb-1 font-semibold">Certificati HTTPS</h3>
                <table className="mb-4 w-full text-left text-xs">
                  <tbody>
                    {o.certs.map((c) => (
                      <tr key={c.domain} className="border-b border-zinc-100 dark:border-zinc-800">
                        <td className="w-72 py-1 pr-2 font-mono">{c.domain}</td>
                        <td className="py-1 pr-2 text-zinc-500">scade il {new Date(c.notAfter).toLocaleDateString("it", { day: "numeric", month: "long", year: "numeric" })}</td>
                        <td
                          className={`w-40 py-1 text-right font-medium ${{ bad: "text-red-600", warn: "text-amber-600", none: "text-zinc-600 dark:text-zinc-400" }[below(c.daysLeft, LIMITS.certDays) ?? "none"]}`}
                        >
                          {c.daysLeft < 0 ? "⚠ scaduto" : `${below(c.daysLeft, LIMITS.certDays) ? "⚠ " : ""}fra ${c.daysLeft} giorni`}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </>
            )}

            <div className="mb-1 flex items-center gap-3">
              <h3 className="font-semibold">Servizi</h3>
              {!o.systemd && <span className="text-xs text-amber-600">systemctl non disponibile su questo server</span>}
              <label className="flex items-center gap-1 text-xs text-zinc-500">
                <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> mostra tutti ({o.services.length})
              </label>
              <span className="text-xs text-zinc-500">clic per il log in tempo reale, tasto destro per le azioni</span>
              <div className="flex-1" />
              {o.systemd && (
                <button
                  className={`btn px-2 py-0.5 text-xs ${needReload ? "border-amber-500 bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-300" : ""}`}
                  onClick={() => void actions.reload()}
                  disabled={!!actions.busy}
                  title="systemctl daemon-reload: systemd rilegge i file delle unità (con sudo)"
                >
                  {actions.busy === "daemon-reload" ? <Loader2 className="size-3.5 animate-spin" /> : <RotateCcw className="size-3.5" />}
                  {needReload ? "File cambiati: ricarica systemd" : "Ricarica systemd"}
                </button>
              )}
            </div>
            <div className="overflow-x-auto">
            <table ref={svc.tableRef} style={svc.tableStyle} className="rtable text-left text-xs">
              <colgroup>{svc.cols}</colgroup>
              <thead className="bg-zinc-100 dark:bg-zinc-900">
                <tr>
                  {SVC_HEADS.map(([h, right], i) => (
                    <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""}`}>
                      {h}
                      {svc.handle(i)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {services.map((s) => (
                  <tr
                    key={s.unit}
                    className={`cursor-pointer border-b border-zinc-100 hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950 ${log?.title === s.unit ? "bg-sky-50 dark:bg-sky-950" : ""}`}
                    onClick={() => setLog({ source: { type: "unit", unit: s.unit }, title: s.unit, from: conn })}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setMenu({ x: e.clientX, y: e.clientY, s });
                    }}
                  >
                    <td className="px-2 py-1 font-mono">
                      {s.unit.replace(/\.service$/, "")}
                      {actions.busy?.startsWith(`${s.unit}:`) && <Loader2 className="ml-1 inline size-3 animate-spin" />}
                      {s.needReload && <span className="ml-1.5 rounded bg-amber-100 px-1 text-[10px] font-sans text-amber-800 dark:bg-amber-950 dark:text-amber-300" title="Il file è cambiato: serve «Ricarica systemd»">da ricaricare</span>}
                      {s.enabled === "disabled" && <span className="ml-1.5 text-[10px] font-sans text-zinc-500" title="Non parte all'avvio del server">disabilitato</span>}
                    </td>
                    <td className="px-2 py-1">
                      <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${STATE_COLORS[s.active] ?? STATE_COLORS.inactive}`}>
                        {s.active} · {s.sub}
                      </span>
                    </td>
                    <td className={`px-2 py-1 text-right font-mono ${(s.restarts ?? 0) > 0 ? "text-amber-600" : ""}`}>{s.restarts ?? ""}</td>
                    <td className="px-2 py-1 whitespace-nowrap">{s.since ?? ""}</td>
                    <td className="px-2 py-1 text-right font-mono">{s.memory != null ? fmtSize(s.memory) : ""}</td>
                    <td className="px-2 py-1 text-right font-mono">{s.pid ?? ""}</td>
                    <td className="truncate px-2 py-1 text-zinc-500">{s.description}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            </div>
          </>
        )}
        {!o && !error && <p className="text-zinc-500">Caricamento…</p>}
      </div>
      {panel && o && (
        <div className="relative min-h-0 shrink-0 border-t border-zinc-200 dark:border-zinc-800" style={{ height: bottom.size }}>
          {bottom.handle}
          {panel.kind === "disk" && <DiskUsagePanel conn={conn} disks={o.disks} start={panel.path} apps={apps} initialSudo={panel.sudo} onClose={() => setPanel(null)} />}
          {panel.kind === "procs" && <ProcsPanel conn={conn} initialSort={panel.sort} onClose={() => setPanel(null)} onServiceLog={(unit) => setLog({ source: { type: "unit", unit }, title: unit, from: conn })} onDocker={onDocker} />}
          {panel.kind === "system" && <SystemPanel conn={conn} onClose={() => setPanel(null)} />}
          {panel.kind === "services" && (
            <ServicesPanel
              conn={conn}
              reloadKey={svcReload}
              busy={actions.busy}
              onClose={() => setPanel(null)}
              onLog={(unit) => setLog({ source: { type: "unit", unit }, title: unit, from: conn })}
              onProcs={() => setPanel({ kind: "procs", sort: "rss" })}
              onAction={(u, action) =>
                void actions.run(
                  o.services.find((s) => s.unit === u.unit) ?? { unit: u.unit, description: u.description, active: u.active, sub: u.sub, relevant: false, restarts: u.restarts, since: u.since, pid: null, memory: null, enabled: u.enabled, canReload: false, needReload: false },
                  action,
                )
              }
            />
          )}
        </div>
      )}
      {prompt && (
        <AnalysisPrompt
          kind={prompt.kind}
          anchor={prompt.rect}
          production={conn.production}
          extra={
            prompt.kind === "disk" ? (
              <label className="flex items-center gap-1.5 text-zinc-600 dark:text-zinc-400" title="Legge anche /root, /var/lib/docker… La password sudo si chiede come per le azioni sui servizi">
                <input type="checkbox" checked={promptSudo} onChange={(e) => setPromptSudo(e.target.checked)} /> con sudo
              </label>
            ) : undefined
          }
          onCancel={() => setPrompt(null)}
          onStart={() => {
            const p = prompt;
            setPrompt(null);
            p.start(promptSudo);
          }}
        />
      )}
      {log && (
        <div className="relative min-h-0 shrink-0 border-t border-zinc-200 dark:border-zinc-800" style={{ height: bottom.size }}>
          {bottom.handle}
          <LogPanel
            key={`${log.from.id}:${log.title}`}
            conn={log.from}
            source={log.source}
            title={log.title}
            onClose={() => setLog(null)}
            service={logService && { s: logService, busy: actions.busy, run: (a) => void actions.run(logService, a), onEdit: () => setEditing(logService.unit) }}
          />
        </div>
      )}
      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={serviceMenu(menu.s, (a) => void actions.run(menu.s, a), {
            onEdit: () => setEditing(menu.s.unit),
            onLog: () => setLog({ source: { type: "unit", unit: menu.s.unit }, title: menu.s.unit, from: conn }),
          })}
        />
      )}
      {editing && (
        <UnitEditor
          conn={conn}
          unit={editing}
          onClose={() => setEditing(null)}
          onSaved={(text) => {
            notify(text);
            void refresh();
          }}
        />
      )}
    </div>
  );
}
