/**
 * «Docker» tool of a server: containers grouped by compose project (Portainer stacks too), their
 * live log and details, start/stop/restart… Everything through the docker CLI over SSH, as the SSH
 * user (a member of the docker group): no sudo.
 */
import { Box, ChevronDown, ChevronRight, Copy, Eye, EyeOff, Info, Loader2, Pause, Play, RefreshCw, RotateCw, ScrollText, Search, Skull, Square, SquareTerminal, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { dockerApi, errMsg, toAppError, type ConnectionConfig, type DockerAction, type DockerContainer, type DockerInfo, type DockerOverview, type DockerResources } from "../../lib/api";
import { CleanupView, ResourcesView } from "./DockerResources";
import { fmtSize } from "../../lib/jobs";
import { Sparkline } from "../../lib/Sparkline";
import { useActive } from "../../lib/active";
import { usePaneSize, useTableColumns } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { refreshDocker } from "../../lib/docker";
import { navigate } from "../../lib/nav";
import { LogPanel } from "../sinlog/LogPanel";
import { notify } from "../../lib/notify";

const HEADS: [string, boolean][] = [
  ["Container", false],
  ["Stato", false],
  ["Immagine", false],
  ["Porte", false],
  ["CPU", true],
  ["Memoria", true],
  ["Riavvii", true],
  ["Avviato", false],
];

const VERB: Record<DockerAction, [string, string, string]> = {
  start: ["Avvia", "avviato", "Avviare"],
  stop: ["Ferma", "fermato", "Fermare"],
  restart: ["Riavvia", "riavviato", "Riavviare"],
  pause: ["Metti in pausa", "in pausa", "Mettere in pausa"],
  unpause: ["Riprendi", "ripreso", "Riprendere"],
  kill: ["Termina (kill)", "terminato", "Terminare (kill)"],
  rm: ["Elimina", "eliminato", "Eliminare"],
};

const up = (c: DockerContainer) => c.state === "running" || c.state === "restarting";

/** A `docker stats` reading; network and disk are cumulative bytes. */
interface StatPoint {
  t: number;
  cpu: number;
  mem: number;
  memLimit: number;
  rx: number;
  tx: number;
  br: number;
  bw: number;
}
/** Points kept per container (~3 minutes at one every 2 s). */
const KEEP = 90;
const shortId = (c: DockerContainer) => c.id.slice(0, 12);

/** Colour and text of a container's state, health included. */
export function stateBadge(c: DockerContainer): { cls: string; text: string } {
  if (c.state === "running" && c.health === "unhealthy") return { cls: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300", text: "unhealthy" };
  if (c.state === "running" && c.health === "starting") return { cls: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300", text: "in avvio" };
  if (c.state === "running") return { cls: "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300", text: c.health === "healthy" ? "running · healthy" : "running" };
  if (c.state === "restarting") return { cls: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300", text: "si riavvia" };
  if (c.state === "paused") return { cls: "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300", text: "in pausa" };
  if (c.state === "exited" && (c.oomKilled || (c.exitCode ?? 0) !== 0)) return { cls: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300", text: c.oomKilled ? "fermo · OOM" : `fermo · codice ${c.exitCode}` };
  return { cls: "bg-zinc-200 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300", text: c.state === "exited" ? "fermo" : c.state };
}

/** «3 ore fa»-style age of an RFC 3339 instant. */
/** The backend's messages speak of a server: on Questo Mac, of Docker Desktop / OrbStack. */
function forMac(conn: ConnectionConfig, msg: string | null | undefined): string {
  if (!msg || conn.id !== "local") return msg ?? "";
  return msg
    .replace("(nessun comando docker per l'utente SSH)", "(installa Docker Desktop o OrbStack)")
    .replace("il demone Docker non risponde sul server (servizio docker fermo?)", "Docker non risponde: avvia Docker Desktop o OrbStack")
    .replace(/su questo server/g, "su questo Mac")
    .replace(/sul server/g, "sul Mac");
}

function age(iso: string | null) {
  if (!iso) return "";
  const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
  if (!isFinite(s)) return "";
  if (s < 90) return "ora";
  if (s < 3600) return `${Math.round(s / 60)} min fa`;
  if (s < 86400 * 2) return `${Math.round(s / 3600)} h fa`;
  return `${Math.round(s / 86400)} g fa`;
}

/** «0.0.0.0:8080->80/tcp, :::8080->80/tcp» → «8080→80», without the IPv6 duplicates. */
function shortPorts(p: string) {
  const out = new Set<string>();
  for (const part of p.split(",").map((x) => x.trim()).filter(Boolean)) {
    const m = part.match(/^(?:(.*):)?(\d+(?:-\d+)?)->(\d+(?:-\d+)?)\/(\w+)$/);
    if (!m) out.add(part.replace(/\/tcp$/, ""));
    else out.add(`${m[1] && !["0.0.0.0", "::", "[::]"].includes(m[1]) ? `${m[1]}:` : ""}${m[2]}→${m[3]}${m[4] === "tcp" ? "" : `/${m[4]}`}`);
  }
  return [...out].join(", ");
}

interface Target {
  ids: string[];
  names: string[];
  label: string;
}

/** Runs an action with confirmation; off production only the risky ones ask, in production every action asks, as «danger». */
function useDockerActions(conn: ConnectionConfig, onDone: (msg: { ok: boolean; text: string }) => void) {
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (t: Target, action: DockerAction) => {
    const risky = action === "stop" || action === "restart" || action === "kill" || action === "rm" || action === "pause";
    if (risky || conn.production) {
      const many = t.ids.length > 1 ? `\n\nContainer: ${t.names.join(", ")}.` : "";
      const why: Partial<Record<DockerAction, string>> = {
        stop: "\n\nResta fermo finché non lo avvii (anche con restart: unless-stopped; con always ripartirà al riavvio di Docker).",
        kill: "\n\nSIGKILL immediato: il processo non ha modo di chiudere in ordine.",
        rm: "\n\nIl container fermo viene eliminato. I volumi con nome restano; il contenuto non salvato in un volume si perde.",
        pause: "\n\nI processi del container vengono congelati finché non lo riprendi.",
      };
      const rest = `${why[action] ?? ""}${many}${t.ids.length > 1 ? "\n\nI container vengono trattati insieme, senza l'ordine di depends_on." : ""}`;
      const ok = conn.production
        ? await confirmProd({ action: `${VERB[action][2]} ${t.label}`, target: conn.name, detail: `docker ${action}.${rest}`, button: VERB[action][0] })
        : await confirmDialog({
            title: `${VERB[action][0]} ${t.label}?`,
            body: `docker ${action} su «${conn.name}».${rest}`,
            confirmLabel: VERB[action][0],
            danger: false,
          });
      if (!ok) return;
    }
    setBusy(`${t.label}:${action}`);
    try {
      await dockerApi.action(conn.id, t.ids, t.names, action);
      onDone({ ok: true, text: `${t.label} ${VERB[action][1]}` });
    } catch (e) {
      onDone({ ok: false, text: `${t.label}: ${toAppError(e).message}` });
    } finally {
      setBusy(null);
    }
  };
  return { busy, run };
}

const item = (icon: ReactNode, label: string) => (
  <span className="flex items-center gap-2">
    {icon}
    {label}
  </span>
);

function one(c: DockerContainer): Target {
  return { ids: [c.id], names: [c.name], label: c.name };
}

function containerMenu(c: DockerContainer, run: (a: DockerAction) => void, extra: { onLog: () => void; onDetails: () => void; onShell: () => void }): MenuItem[] {
  return [
    { header: c.name },
    ...(up(c)
      ? [
          { label: item(<RotateCw className="size-3.5" />, "Riavvia"), onClick: () => run("restart") },
          { label: item(<Square className="size-3.5" />, "Ferma"), onClick: () => run("stop") },
          { label: item(<Pause className="size-3.5" />, "Metti in pausa"), onClick: () => run("pause") },
          { label: item(<Skull className="size-3.5" />, "Termina (kill)"), onClick: () => run("kill") },
        ]
      : c.state === "paused"
        ? [{ label: item(<Play className="size-3.5" />, "Riprendi"), onClick: () => run("unpause") }]
        : [
            { label: item(<Play className="size-3.5" />, "Avvia"), onClick: () => run("start") },
            { label: item(<Trash2 className="size-3.5" />, "Elimina…"), onClick: () => run("rm") },
          ]),
    "sep",
    { label: item(<ScrollText className="size-3.5" />, "Log in tempo reale"), onClick: extra.onLog },
    { label: item(<Info className="size-3.5" />, "Dettagli"), onClick: extra.onDetails },
    { label: item(<SquareTerminal className="size-3.5" />, "Shell nel container"), onClick: extra.onShell, disabled: c.state !== "running", hint: "nel Terminale" },
    "sep",
    { label: item(<Copy className="size-3.5" />, "Copia il nome"), onClick: () => void navigator.clipboard.writeText(c.name) },
    { label: item(<Copy className="size-3.5" />, "Copia l'id"), onClick: () => void navigator.clipboard.writeText(c.id) },
  ];
}

function projectMenu(name: string, cs: DockerContainer[], run: (t: Target, a: DockerAction) => void): MenuItem[] {
  const t = (filter: (c: DockerContainer) => boolean): Target => {
    const sel = cs.filter(filter);
    return { ids: sel.map((c) => c.id), names: sel.map((c) => c.name), label: `progetto ${name}` };
  };
  const running = cs.filter(up);
  const stopped = cs.filter((c) => !up(c) && c.state !== "paused");
  return [
    { header: `Progetto ${name}` },
    { label: item(<RotateCw className="size-3.5" />, `Riavvia (${running.length})`), onClick: () => run(t(up), "restart"), disabled: !running.length },
    { label: item(<Square className="size-3.5" />, `Ferma (${running.length})`), onClick: () => run(t(up), "stop"), disabled: !running.length },
    { label: item(<Play className="size-3.5" />, `Avvia i fermi (${stopped.length})`), onClick: () => run(t((c) => !up(c) && c.state !== "paused"), "start"), disabled: !stopped.length },
    "sep",
    { label: item(<Copy className="size-3.5" />, "Copia il nome"), onClick: () => void navigator.clipboard.writeText(name) },
  ];
}

/** `docker exec` shell: bash when the image has it. */
const shellCommand = (name: string) => `docker exec -it ${name} sh -c 'command -v bash >/dev/null && exec bash || exec sh'`;

export function DockerView({ conn }: { conn: ConnectionConfig }) {
  const [info, setInfo] = useState<DockerInfo | null>(null);
  const [o, setO] = useState<DockerOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [auto, setAuto] = useState(true);
  const [filter, setFilter] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [sel, setSel] = useState<{ id: string; tab: "log" | "stats" | "details" } | null>(null);
  const [view, setView] = useState<"containers" | "images" | "volumes" | "networks" | "cleanup">("containers");
  const [res, setRes] = useState<DockerResources | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const active = useActive();
  const cols = useTableColumns(
    HEADS.map(([h]) => h),
    [260, 150, 240, 180, 70, 90, 70, 100],
    "docker",
  );
  const pane = usePaneSize("dockerDetail", { axis: "y", def: 320, min: 120, max: 1400, edge: "start", reserve: 220 });

  /** `full`: also `docker system df` (first load, «Aggiorna»); the 30 s refresh keeps the last one. */
  const refresh = useCallback(async (full = false) => {
    setLoading(true);
    try {
      if (view === "containers") {
        const next = await dockerApi.overview(conn.id, full);
        setO((prev) => (full ? next : { ...next, df: prev?.df ?? [] }));
      } else setRes(await dockerApi.resources(conn.id));
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [conn.id, view]);

  useEffect(() => {
    void dockerApi
      .probe(conn.id)
      .then((i) => {
        setInfo(i);
        void refreshDocker();
      })
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn.id]);
  useEffect(() => {
    void refresh(true);
  }, [refresh]);
  useEffect(() => {
    if (!auto || !active) return;
    const t = setInterval(() => void refresh(), 30_000);
    return () => clearInterval(t);
  }, [auto, active, refresh]);

  // Live stats while the tab is visible and something runs.
  const [stats, setStats] = useState<Record<string, StatPoint[]>>({});
  const anyRunning = !!o?.containers.some((c) => c.state === "running");
  // The stream stops after 30 minutes or when SSH drops: without frames for 15 s it starts again
  // (and the cells hide readings older than that, see StatCells).
  const [statsRun, setStatsRun] = useState(0);
  const lastFrame = useRef(0);
  useEffect(() => {
    if (!active || !anyRunning || view !== "containers") return;
    const t = setInterval(() => {
      if (Date.now() - lastFrame.current > 15_000) setStatsRun((n) => n + 1);
    }, 5_000);
    return () => clearInterval(t);
  }, [active, anyRunning, view]);
  useEffect(() => {
    if (!active || !anyRunning || view !== "containers") return;
    const id = crypto.randomUUID();
    let alive = true;
    lastFrame.current = Date.now();
    dockerApi
      .statsStart(conn.id, id, (f) => {
        if (!alive) return;
        lastFrame.current = Date.now();
        setStats((prev) => {
          const next = { ...prev };
          for (const r of f.rows) {
            const pts = (next[r.id] ?? []).concat({ t: f.at / 1000, cpu: r.cpu, mem: r.mem, memLimit: r.memLimit, rx: r.netRx, tx: r.netTx, br: r.blockRead, bw: r.blockWrite });
            next[r.id] = pts.length > KEEP ? pts.slice(pts.length - KEEP) : pts;
          }
          return next;
        });
      })
      .catch(() => {});
    return () => {
      alive = false;
      dockerApi.statsStop(id).catch(() => {});
    };
  }, [active, anyRunning, conn.id, view, statsRun]);

  const actions = useDockerActions(conn, (m) => {
    sayMsg(m);
    void refresh();
  });

  const containers = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return (o?.containers ?? []).filter((c) => !f || [c.name, c.image, c.project ?? "", c.service ?? "", c.ports, c.status].some((v) => v.toLowerCase().includes(f)));
  }, [o, filter]);
  const groups = useMemo(() => {
    const m = new Map<string, DockerContainer[]>();
    for (const c of containers) {
      const k = c.project ?? "";
      m.set(k, [...(m.get(k) ?? []), c]);
    }
    return [...m.entries()];
  }, [containers]);
  const selected = o?.containers.find((c) => c.id === sel?.id) ?? null;
  const all = o?.containers ?? [];
  const problems = all.filter((c) => (c.state === "running" && c.health === "unhealthy") || c.state === "restarting").length;

  const shell = (c: DockerContainer) => navigate({ type: "terminal", connId: conn.id, command: shellCommand(c.name) });
  const openMenu = (e: React.MouseEvent, items: MenuItem[]) => {
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY, items });
  };
  const cMenu = (c: DockerContainer) =>
    containerMenu(c, (a) => void actions.run(one(c), a), { onLog: () => setSel({ id: c.id, tab: "log" }), onDetails: () => setSel({ id: c.id, tab: "details" }), onShell: () => shell(c) });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <Box className="size-4 text-sky-600" />
        <span className="font-semibold">Docker{info?.version ? ` ${info.version}` : ""}</span>
        {info?.compose && <span className="text-xs text-zinc-500">compose {info.compose}</span>}
        {o && (
          <span className="text-xs text-zinc-500">
            {all.filter(up).length} attivi su {all.length}
            {problems > 0 && <span className="ml-1 font-medium text-red-600">· {problems} con problemi</span>}
          </span>
        )}
        <div className="flex-1" />
        <div className="relative w-48 xl:w-64">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field py-1 pl-7" placeholder={view === "cleanup" ? "" : "filtra"} disabled={view === "cleanup"} value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <label className="flex items-center gap-1 text-xs text-zinc-500">
          <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> aggiorna ogni 30 s
        </label>
        <button className="btn px-2 py-1" onClick={() => void refresh(true)} title="Aggiorna (anche lo spazio occupato)">
          <RefreshCw className={`size-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
      </div>
      <div className="flex items-center gap-1 border-b border-zinc-200 bg-zinc-50 px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900/60">
        {(
          [
            ["containers", `Container${o ? ` (${o.containers.length})` : ""}`],
            ["images", `Immagini${res ? ` (${res.images.length})` : ""}`],
            ["volumes", `Volumi${res ? ` (${res.volumes.length})` : ""}`],
            ["networks", `Reti${res ? ` (${res.networks.length})` : ""}`],
            ["cleanup", "Pulizia"],
          ] as const
        ).map(([k, label]) => (
          <button key={k} className={`rounded px-2 py-0.5 ${view === k ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={() => setView(k)}>
            {label}
          </button>
        ))}
      </div>
      {view !== "containers" && (
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {(error || res?.error) && <div className="mb-2 rounded bg-red-50 px-3 py-2 whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{forMac(conn, error || res?.error)}</div>}
          {!res && !error && <p className="text-zinc-500">Caricamento…</p>}
          {res && view === "cleanup" && <CleanupView conn={conn} data={res} version={info?.version ?? null} reload={() => void refresh()} onMsg={sayMsg} />}
          {res && view !== "cleanup" && <ResourcesView key={view} conn={conn} kind={view} data={res} filter={filter} reload={() => void refresh()} onMsg={sayMsg} />}
        </div>
      )}
      {view === "containers" && (error || info?.error || o?.error) && <div className="bg-red-50 px-3 py-2 whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{forMac(conn, error || o?.error || info?.error)}</div>}
      {view === "containers" && info && !info.installed && <div className="bg-amber-50 px-3 py-2 text-amber-800 dark:bg-amber-950 dark:text-amber-300">{conn.id === "local" ? "Docker non risulta installato su questo Mac: installa Docker Desktop o OrbStack." : "Docker non risulta installato su questo server (nessun comando docker per l'utente SSH)."}</div>}
      <div className={`min-h-0 flex-1 overflow-auto p-3 ${view === "containers" ? "" : "hidden"}`}>
        {o && (
          <>
            {o.df.length > 0 && (
              <div className="mb-3 flex flex-wrap gap-x-4 gap-y-1 text-xs text-zinc-500">
                {o.df.map((d) => (
                  <span key={d.kind} title={`${d.total} in totale, ${d.active} in uso; recuperabili ${d.reclaimable}`}>
                    <span className="font-medium text-zinc-700 dark:text-zinc-300">{DF_LABEL[d.kind] ?? d.kind}</span> {d.size} · {d.total}
                    {d.reclaimable && !d.reclaimable.startsWith("0B") && <span> · recuperabili {d.reclaimable}</span>}
                  </span>
                ))}
              </div>
            )}
            <p className="mb-1 text-xs text-zinc-500">clic per il log, tasto destro per le azioni; i progetti compose (anche gli stack di Portainer) si comandano dalla loro riga</p>
            <table ref={cols.tableRef} style={cols.tableStyle} className="rtable text-left text-xs">
              <colgroup>{cols.cols}</colgroup>
              <thead className="bg-zinc-100 dark:bg-zinc-900">
                <tr>
                  {HEADS.map(([h, right], i) => (
                    <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""}`}>
                      {h}
                      {cols.handle(i)}
                    </th>
                  ))}
                </tr>
              </thead>
              {groups.map(([project, cs]) => {
                const open = !collapsed.has(project);
                const running = cs.filter(up).length;
                const bad = cs.some((c) => (c.state === "running" && c.health === "unhealthy") || c.state === "restarting");
                return (
                  <tbody key={project || "~"}>
                    <tr
                      className="cursor-pointer border-b border-zinc-200 bg-zinc-50 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900/60 dark:hover:bg-zinc-800"
                      onClick={() => setCollapsed((s) => (s.has(project) ? new Set([...s].filter((x) => x !== project)) : new Set([...s, project])))}
                      onContextMenu={(e) => project && openMenu(e, projectMenu(project, cs, (t, a) => void actions.run(t, a)))}
                    >
                      <td colSpan={HEADS.length} className="px-2 py-1">
                        <span className="flex items-center gap-1.5">
                          {open ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
                          <span className="font-semibold">{project || "Senza progetto"}</span>
                          <span className={`text-[11px] ${bad ? "text-red-600" : running === cs.length ? "text-emerald-600" : "text-zinc-500"}`}>
                            {running}/{cs.length} attivi
                          </span>
                          {actions.busy?.startsWith(`progetto ${project}:`) && <Loader2 className="size-3 animate-spin" />}
                          {project && (
                            <span className="ml-auto flex gap-1" onClick={(e) => e.stopPropagation()}>
                              <button className="btn px-1.5 py-0 text-[11px]" disabled={!!actions.busy} onClick={(e) => openMenu(e, projectMenu(project, cs, (t, a) => void actions.run(t, a)))}>
                                Azioni <ChevronDown className="size-3" />
                              </button>
                            </span>
                          )}
                        </span>
                      </td>
                    </tr>
                    {open &&
                      cs.map((c) => {
                        const b = stateBadge(c);
                        return (
                          <tr
                            key={c.id}
                            className={`cursor-pointer border-b border-zinc-100 hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950 ${sel?.id === c.id ? "bg-sky-50 dark:bg-sky-950" : ""}`}
                            onClick={() => setSel((s) => ({ id: c.id, tab: s?.tab ?? "log" }))}
                            onContextMenu={(e) => openMenu(e, cMenu(c))}
                          >
                            <td className="truncate px-2 py-1 pl-6 font-mono" title={c.name}>
                              {c.service && c.project ? c.service : c.name}
                              {c.service && c.project && <span className="ml-1.5 font-sans text-[10px] text-zinc-500">{c.name}</span>}
                              {actions.busy?.startsWith(`${c.name}:`) && <Loader2 className="ml-1 inline size-3 animate-spin" />}
                            </td>
                            <td className="px-2 py-1" title={c.status}>
                              <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${b.cls}`}>{b.text}</span>
                            </td>
                            <td className="truncate px-2 py-1 font-mono text-zinc-600 dark:text-zinc-400" title={c.image}>
                              {c.image}
                            </td>
                            <td className="truncate px-2 py-1 font-mono" title={c.ports}>
                              {shortPorts(c.ports)}
                            </td>
                            <StatCells c={c} pts={stats[shortId(c)]} />
                            <td className={`px-2 py-1 text-right font-mono ${(c.restartCount ?? 0) > 0 ? "text-amber-600" : ""}`}>{c.restartCount ?? ""}</td>
                            <td className="px-2 py-1 whitespace-nowrap text-zinc-500" title={c.startedAt ?? ""}>
                              {up(c) ? age(c.startedAt) : ""}
                            </td>
                          </tr>
                        );
                      })}
                  </tbody>
                );
              })}
            </table>
            {all.length === 0 && !o.error && <p className="mt-3 text-zinc-500">Nessun container su {conn.id === "local" ? "questo Mac" : "questo server"}.</p>}
            {all.length > 0 && containers.length === 0 && <p className="mt-3 text-zinc-500">Nessun container corrisponde al filtro.</p>}
          </>
        )}
        {!o && !error && <p className="text-zinc-500">Caricamento…</p>}
      </div>
      {view === "containers" && selected && sel && (
        <div className="relative flex min-h-0 shrink-0 flex-col border-t border-zinc-200 dark:border-zinc-800" style={{ height: pane.size }}>
          {pane.handle}
          <div className="flex items-center gap-1 border-b border-zinc-200 bg-zinc-50 px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900/60">
            {(["log", "stats", "details"] as const).map((t) => (
              <button key={t} className={`rounded px-2 py-0.5 ${sel.tab === t ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={() => setSel({ id: selected.id, tab: t })}>
                {t === "log" ? "Log" : t === "stats" ? "Statistiche" : "Dettagli"}
              </button>
            ))}
            <span className="ml-2 font-mono text-zinc-500">{selected.name}</span>
            <button className="ml-auto rounded p-1 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setSel(null)} title="Chiudi">
              <X className="size-4" />
            </button>
          </div>
          <div className="min-h-0 flex-1">
            {sel.tab === "log" ? (
              <LogPanel
                key={`${conn.id}:${selected.id}`}
                conn={conn}
                source={{ type: "docker", container: selected.id }}
                title={selected.name}
                onClose={() => setSel(null)}
                extra={<ContainerButtons c={selected} busy={actions.busy} run={(a) => void actions.run(one(selected), a)} onMore={(e) => openMenu(e, cMenu(selected))} />}
              />
            ) : sel.tab === "stats" ? (
              <Stats c={selected} pts={stats[shortId(selected)] ?? []} />
            ) : (
              <Details key={selected.id} conn={conn} c={selected} />
            )}
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** Result of an action (from the cleanup and resource views too), in the app messages. */
const sayMsg = (m: { ok: boolean; text: string }) => notify(m.text, m.ok ? "ok" : "err");

function StatCells({ c, pts }: { c: DockerContainer; pts?: StatPoint[] }) {
  const tail = c.state === "running" ? pts?.[pts.length - 1] : undefined;
  // A reading older than 20 s means the stream stopped: better nothing than a frozen value.
  const last = tail && Date.now() / 1000 - tail.t < 20 ? tail : undefined;
  return (
    <>
      <td className={`px-2 py-1 text-right font-mono ${last && last.cpu > 80 ? "text-amber-600" : ""}`}>{last ? `${last.cpu.toFixed(1)}%` : ""}</td>
      <td className="px-2 py-1 text-right font-mono" title={last?.memLimit ? `limite ${fmtSize(last.memLimit)}` : ""}>
        {last ? fmtSize(last.mem) : ""}
      </td>
    </>
  );
}

/** Bytes per second between consecutive cumulative readings. */
function rates(pts: StatPoint[], pick: (p: StatPoint) => number): [number, number | null][] {
  return pts.slice(1).map((p, i) => {
    const prev = pts[i];
    const dt = p.t - prev.t;
    const d = pick(p) - pick(prev);
    return [p.t, dt > 0 && d >= 0 ? d / dt : null];
  });
}

const perSec = (v: number) => `${fmtSize(Math.round(v))}/s`;

/** Sparklines of the last minutes, from the live stats. */
function Stats({ c, pts }: { c: DockerContainer; pts: StatPoint[] }) {
  if (c.state !== "running") return <div className="p-3 text-zinc-500">Le statistiche ci sono solo per i container in esecuzione.</div>;
  if (pts.length < 2) return <div className="p-3 text-zinc-500">In attesa dei primi dati di docker stats…</div>;
  const last = pts[pts.length - 1];
  return (
    <div className="grid h-full content-start gap-3 overflow-auto p-3 text-xs sm:grid-cols-2">
      <Sparkline label="CPU" points={pts.map((p) => [p.t, p.cpu])} format={(v) => `${v.toFixed(1)}%`} height={40} />
      <Sparkline
        label="memoria"
        points={pts.map((p) => [p.t, p.mem])}
        format={(v) => fmtSize(Math.round(v))}
        height={40}
      />
      <Sparkline label="rete ricevuti" points={rates(pts, (p) => p.rx)} format={perSec} height={40} />
      <Sparkline label="rete inviati" points={rates(pts, (p) => p.tx)} format={perSec} height={40} />
      <Sparkline label="disco letti" points={rates(pts, (p) => p.br)} format={perSec} height={40} />
      <Sparkline label="disco scritti" points={rates(pts, (p) => p.bw)} format={perSec} height={40} />
      <p className="text-zinc-500 sm:col-span-2">
        Ultimi {Math.round(last.t - pts[0].t)} secondi, da docker stats{last.memLimit ? `; memoria disponibile per il container: ${fmtSize(last.memLimit)}` : ""}. Si aggiornano mentre la scheda Docker è visibile.
      </p>
    </div>
  );
}

const DF_LABEL: Record<string, string> = { Images: "Immagini", Containers: "Container", "Local Volumes": "Volumi", "Build Cache": "Cache di build" };

function ContainerButtons({ c, busy, run, onMore }: { c: DockerContainer; busy: string | null; run: (a: DockerAction) => void; onMore: (e: React.MouseEvent) => void }) {
  const b = stateBadge(c);
  const btn = (action: DockerAction, icon: ReactNode, label: string, tone = "") => (
    <button className={`btn px-2 py-1 text-xs ${tone}`} disabled={!!busy} onClick={() => run(action)} title={`docker ${action}`}>
      {busy === `${c.name}:${action}` ? <Loader2 className="size-3.5 animate-spin" /> : icon} {label}
    </button>
  );
  return (
    <>
      <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${b.cls}`} title={c.status}>
        {b.text}
      </span>
      {up(c) && btn("restart", <RotateCw className="size-3.5" />, "Riavvia")}
      {up(c) ? btn("stop", <Square className="size-3.5" />, "Ferma") : c.state === "paused" ? btn("unpause", <Play className="size-3.5" />, "Riprendi") : btn("start", <Play className="size-3.5" />, "Avvia", "border-emerald-500 text-emerald-700 dark:border-emerald-700 dark:text-emerald-400")}
      <button className="btn px-2 py-1 text-xs" disabled={!!busy} onClick={onMore}>
        Altro <ChevronDown className="size-3.5" />
      </button>
    </>
  );
}

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const str = (v: unknown) => (v == null ? "" : typeof v === "string" ? v : JSON.stringify(v));

/** What `docker inspect` says, readable: command, restart policy, mounts, networks, ports, labels, environment. */
function Details({ conn, c }: { conn: ConnectionConfig; c: DockerContainer }) {
  const [v, setV] = useState<Json | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showEnv, setShowEnv] = useState(false);
  useEffect(() => {
    dockerApi
      .inspect(conn.id, c.id)
      .then(setV)
      .catch((e) => setError(errMsg(e)));
  }, [conn.id, c.id]);
  if (error) return <div className="p-3 text-red-700 select-text dark:text-red-400">{forMac(conn, error)}</div>;
  if (!v) return <div className="p-3 text-zinc-500">Caricamento…</div>;
  const config = obj(v.Config);
  const host = obj(v.HostConfig);
  const state = obj(v.State);
  const cmd = [...arr(config.Entrypoint), ...arr(config.Cmd)].map(str).join(" ");
  const policy = obj(host.RestartPolicy);
  const env = arr(config.Env).map(str);
  const labels = Object.entries(obj(config.Labels));
  const nets = Object.entries(obj(obj(v.NetworkSettings).Networks));
  const ports = Object.entries(obj(obj(v.NetworkSettings).Ports));
  const row = (k: string, val: ReactNode) =>
    val ? (
      <tr className="border-b border-zinc-100 align-top dark:border-zinc-800">
        <td className="w-40 py-1 pr-3 text-zinc-500">{k}</td>
        <td className="py-1 font-mono break-all">{val}</td>
      </tr>
    ) : null;
  return (
    <div className="h-full overflow-auto p-3 text-xs select-text">
      <table className="mb-3 w-full">
        <tbody>
          {row("Id", str(v.Id))}
          {row("Immagine", `${str(config.Image)}`)}
          {row("Comando", cmd)}
          {row("Directory", str(config.WorkingDir))}
          {row("Utente", str(config.User))}
          {row("Riavvio", `${str(policy.Name) || "no"}${Number(policy.MaximumRetryCount) ? ` (max ${str(policy.MaximumRetryCount)})` : ""}`)}
          {row("Creato", str(v.Created))}
          {row("Avviato", str(state.StartedAt).startsWith("0001") ? "" : str(state.StartedAt))}
          {row("Fermato", up(c) || str(state.FinishedAt).startsWith("0001") ? "" : `${str(state.FinishedAt)} · codice ${str(state.ExitCode)}${state.OOMKilled ? " · ucciso per memoria esaurita (OOM)" : ""}`)}
          {row("Errore", str(state.Error))}
        </tbody>
      </table>
      <Section title="Volumi e cartelle">
        {arr(v.Mounts).map((m, i) => {
          const mm = obj(m);
          return (
            <div key={i} className="font-mono">
              {str(mm.Type) === "volume" ? <span className="text-sky-700 dark:text-sky-400">{str(mm.Name).slice(0, 40)}</span> : str(mm.Source)} → {str(mm.Destination)}
              {mm.RW === false && <span className="ml-1 text-zinc-500">(sola lettura)</span>}
            </div>
          );
        })}
      </Section>
      <Section title="Reti">
        {nets.map(([n, d]) => (
          <div key={n} className="font-mono">
            {n} {str(obj(d).IPAddress) && <span className="text-zinc-500">· {str(obj(d).IPAddress)}</span>}
          </div>
        ))}
      </Section>
      <Section title="Porte">
        {ports.map(([p, binds]) => (
          <div key={p} className="font-mono">
            {p}
            {arr(binds).length > 0 && ` ← ${arr(binds).map((b) => `${str(obj(b).HostIp) || "*"}:${str(obj(b).HostPort)}`).join(", ")}`}
          </div>
        ))}
      </Section>
      <Section
        title={`Variabili d'ambiente (${env.length})`}
        action={
          env.length > 0 && (
            <button className="btn px-1.5 py-0 text-[11px]" onClick={() => setShowEnv(!showEnv)}>
              {showEnv ? <EyeOff className="size-3" /> : <Eye className="size-3" />} {showEnv ? "nascondi i valori" : "mostra i valori"}
            </button>
          )
        }
      >
        {env.map((e, i) => {
          const at = e.indexOf("=");
          return (
            <div key={i} className="font-mono break-all">
              {at < 0 ? e : e.slice(0, at)}
              {at >= 0 && <span className="text-zinc-500">={showEnv ? e.slice(at + 1) : "••••••"}</span>}
            </div>
          );
        })}
      </Section>
      <Section title={`Label (${labels.length})`}>
        {labels.map(([k, val]) => (
          <div key={k} className="font-mono break-all">
            {k}
            <span className="text-zinc-500">={str(val)}</span>
          </div>
        ))}
      </Section>
    </div>
  );
}

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  const list = Array.isArray(children) ? children : [children];
  if (!list.length && !action) return null;
  return (
    <div className="mb-3">
      <div className="mb-1 flex items-center gap-2 font-semibold">
        {title}
        {action}
      </div>
      {list.length ? children : <span className="text-zinc-500">—</span>}
    </div>
  );
}
