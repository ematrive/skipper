/**
 * «CPU e memoria»: who uses the CPU and the memory of a server (or of this Mac), every 3 seconds
 * while the panel is open and visible. On the left how the CPU and the memory are split and the
 * advisories; on the right the processes grouped by owner (systemd service, Docker container,
 * user session, app on the Mac). Nothing is stopped or restarted here: commands are typed into a
 * terminal (the user presses Enter) or the situation is handed to an agent.
 */
import { Bot, ChevronDown, ChevronRight, Cpu, Pause, Play, X } from "lucide-react";
import { Advice } from "./Advice";
import { Fragment, useEffect, useRef, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type ProcFrame, type ProcGroup, type ProcInfo } from "../../lib/api";
import { useActive } from "../../lib/active";
import { usePaneSize, useTableColumns } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { fmtSize } from "../../lib/jobs";
import { navigate } from "../../lib/nav";
import { notify } from "../../lib/notify";
import { HelpButton } from "../help/HelpButton";
import { openInvestigation } from "../agents/InvestigationDialog";

const LOCAL_ID = "local";
const HEADS: [string, boolean][] = [
  ["Nome", false],
  ["CPU", true],
  ["Memoria", true],
  ["Swap", true],
  ["PID", true],
  ["Attivo da", true],
  ["Utente", false],
];

const SEG_COLORS: Record<string, string> = {
  apps: "bg-sky-600",
  shared: "bg-violet-500",
  kernel: "bg-amber-500",
  wired: "bg-amber-500",
  compressed: "bg-orange-500",
  cache: "bg-emerald-400 dark:bg-emerald-600",
  free: "bg-zinc-200 dark:bg-zinc-700",
};

const cpuFmt = (v: number) => `${v < 10 ? v.toFixed(1).replace(".", ",") : Math.round(v)}%`;
function age(s: number) {
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  return d ? `${d} g ${h} h` : h ? `${h} h ${m} m` : m ? `${m} m` : `${s} s`;
}
const short = (c: string) => {
  const first = c.split(/\s+/)[0] ?? c;
  return first.replace(/:$/, "").split("/").pop() || c;
};

/** A stacked bar with its legend. */
function Stack({ parts, total }: { parts: { key: string; label: string; v: number; color: string; text: string }[]; total: number }) {
  return (
    <>
      <div className="flex h-3 overflow-hidden rounded bg-zinc-100 dark:bg-zinc-800">
        {parts.map((p) => (
          <div key={p.key} className={p.color} style={{ width: `${total > 0 ? (p.v / total) * 100 : 0}%` }} title={`${p.label}: ${p.text}`} />
        ))}
      </div>
      <div className="mt-1 flex flex-wrap gap-x-3 gap-y-0.5 text-[11px] text-zinc-500">
        {parts.map((p) => (
          <span key={p.key} className="flex items-center gap-1">
            <span className={`inline-block size-2 rounded-sm ${p.color}`} /> {p.label} <span className="font-mono text-zinc-700 dark:text-zinc-300">{p.text}</span>
          </span>
        ))}
      </div>
    </>
  );
}

export function ProcsPanel({ conn, onClose, onServiceLog, onDocker, initialSort = "cpu" }: { conn: ConnectionConfig; onClose?: () => void; onServiceLog?: (unit: string) => void; onDocker?: () => void; initialSort?: "cpu" | "rss" }) {
  const local = conn.id === LOCAL_ID;
  const active = useActive();
  const [paused, setPaused] = useState(false);
  const [frame, setFrame] = useState<ProcFrame | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<"groups" | "all">("groups");
  const [sort, setSort] = useState<"cpu" | "rss">(initialSort);
  useEffect(() => setSort(initialSort), [initialSort]);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [kernel, setKernel] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const side = usePaneSize("procsSummary", { axis: "x", def: 340, min: 240, max: 700 });
  const cols = useTableColumns(
    HEADS.map(([h]) => h),
    [360, 70, 90, 80, 80, 90, 110],
    "procs",
  );
  const pausedRef = useRef(paused);
  pausedRef.current = paused;

  useEffect(() => {
    if (!active || paused) return;
    const streamId = `procs-${conn.id}-${Math.random().toString(36).slice(2)}`;
    setError(null);
    sinlogApi
      .procsStart(conn.id, streamId, (e) => {
        if (e.kind === "error") setError(e.message);
        else if (!pausedRef.current) {
          const { kind: _, ...f } = e;
          setFrame(f);
          setError(null);
        }
      })
      .catch((e) => setError(errMsg(e)));
    return () => void sinlogApi.logsStop(streamId).catch(() => {});
  }, [active, paused, conn.id]);

  const typeCommand = (command: string) => {
    navigate({ type: "terminal", connId: conn.id, command, typeOnly: true });
    notify("Comando scritto nel terminale: controllalo e premi Invio per eseguirlo.", "info");
  };
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify("Copiato negli appunti."));

  const f = frame;
  const by = (a: { cpu: number; rss: number }, b: { cpu: number; rss: number }) => (sort === "cpu" ? b.cpu - a.cpu || b.rss - a.rss : b.rss - a.rss || b.cpu - a.cpu);
  const groups = (f?.groups ?? []).filter((g) => kernel || g.kind !== "kernel").sort(by);
  const procs = (f?.procs ?? []).filter((p) => kernel || p.group !== "kernel").sort(by);
  const procsOf = (key: string) => procs.filter((p) => p.group === key);
  const groupOf = (p: ProcInfo) => f?.groups.find((g) => g.key === p.group);

  /** The situation as a brief for an agent. */
  const brief = () => {
    if (!f) return "";
    const l: string[] = [];
    const mem = f.mem;
    l.push(`${f.cores} core, carico ${f.load.map((x) => x.toFixed(2)).join(" ")}. CPU: utente ${cpuFmt(f.cpu.user)}, sistema ${cpuFmt(f.cpu.system)}${f.mac ? "" : `, attesa disco ${cpuFmt(f.cpu.iowait)}, steal ${cpuFmt(f.cpu.steal)}`}, inattiva ${cpuFmt(f.cpu.idle)}.`);
    l.push(`Memoria: ${fmtSize(mem.available)} disponibili su ${fmtSize(mem.total)} (${mem.segments.map((s) => `${s.label} ${fmtSize(s.bytes)}`).join(", ")}); swap ${fmtSize(mem.swapUsed)} su ${fmtSize(mem.swapTotal)}${mem.pressure ? `; pressione ${mem.pressure}` : ""}.`);
    if (f.psi) l.push(`Pressione (PSI avg10): cpu ${f.psi.cpu ?? "-"}%, memoria ${f.psi.memory ?? "-"}%, io ${f.psi.io ?? "-"}%.`);
    l.push("\nGruppi che usano più CPU (100% = un core) e memoria:");
    for (const g of [...f.groups].filter((g) => g.kind !== "kernel").sort((a, b) => b.cpu - a.cpu || b.rss - a.rss).slice(0, 12)) l.push(`- ${g.label} (${g.count} processi): CPU ${cpuFmt(g.cpu)}, RAM ${fmtSize(g.rss)}${g.swap ? `, swap ${fmtSize(g.swap)}` : ""}`);
    l.push("\nProcessi più pesanti:");
    const top = [...f.procs].filter((p) => p.group !== "kernel");
    const seen = new Set<number>();
    for (const p of [...top.sort((a, b) => b.cpu - a.cpu).slice(0, 8), ...top.sort((a, b) => b.rss - a.rss).slice(0, 8)]) {
      if (seen.has(p.pid)) continue;
      seen.add(p.pid);
      l.push(`- PID ${p.pid} ${p.user}: CPU ${cpuFmt(p.cpu)}, RAM ${fmtSize(p.rss)}, attivo da ${age(p.ageSecs)} — ${p.command.slice(0, 160)}`);
    }
    if (f.advisories.length) {
      l.push("\nAvvisi di Skipper:");
      for (const a of f.advisories) l.push(`- ${a.label} (${a.risk}): ${a.detail}${a.command ? ` → ${a.command}` : ""}`);
    }
    return l.join("\n");
  };
  const GOAL =
    "Obiettivo: capire chi usa CPU e memoria su questa macchina e se è un problema. Analizza (anche oltre quanto riportato: configurazioni, log, andamento), poi proponi le modifiche una per una con l'effetto atteso e il rischio. Non riavviare, fermare o uccidere processi o servizi e non cambiare configurazioni senza la mia conferma esplicita.";
  const askAgent = (focus?: string) => {
    const goal = focus ? `${GOAL} Concentrati su ${focus}.` : GOAL;
    if (local) {
      const one = `${goal} ${brief().replace(/\s*\n\s*/g, " · ")}`;
      navigate({ type: "terminal", connId: LOCAL_ID, command: `claude ${shq(one)}`, typeOnly: true });
      notify("Claude Code è pronto nel terminale di questo Mac: premi Invio per avviarlo.", "info");
      return;
    }
    openInvestigation({ serverId: conn.serverId || conn.id, title: `CPU e memoria ${focus ? `(${focus}) ` : ""}su ${conn.name}`, text: `${goal}\n\n${brief()}` });
  };

  const groupMenu = (g: ProcGroup): MenuItem[] => [
    ...(g.kind === "service" && onServiceLog ? [{ label: "Log del servizio", onClick: () => onServiceLog(g.name) }] : []),
    ...(g.kind === "container" && onDocker ? [{ label: "Apri in Docker", onClick: onDocker }] : []),
    { label: "Copia il nome", onClick: () => copy(g.name || g.label) },
    "sep",
    { label: local ? "Apri Claude Code su questo gruppo" : "Indaga con un agente (questo gruppo)", onClick: () => askAgent(`${g.label} (${g.count} processi)`) },
  ];
  const procMenu = (p: ProcInfo): MenuItem[] => {
    const g = groupOf(p);
    return [
      { label: "Segui con top nel terminale", onClick: () => typeCommand(local ? `top -pid ${p.pid}` : `top -p ${p.pid}`) },
      ...(g?.kind === "service" && onServiceLog ? [{ label: "Log del servizio", onClick: () => onServiceLog(g.name) }] : []),
      ...(g?.kind === "container" && onDocker ? [{ label: "Apri in Docker", onClick: onDocker }] : []),
      { label: "Copia il PID", onClick: () => copy(String(p.pid)) },
      { label: "Copia il comando", onClick: () => copy(p.command) },
      "sep",
      { label: local ? "Apri Claude Code su questo processo" : "Indaga con un agente (questo processo)", onClick: () => askAgent(`il processo PID ${p.pid} (${short(p.command)})`) },
    ];
  };
  const ctx = (items: MenuItem[]) => (ev: React.MouseEvent) => {
    ev.preventDefault();
    setMenu({ x: ev.clientX, y: ev.clientY, items });
  };
  const toggle = (key: string) => setOpen((s) => (s.has(key) ? new Set([...s].filter((k) => k !== key)) : new Set([...s, key])));

  const sortHead = (i: number, h: string, right: boolean) => {
    const key = h === "CPU" ? "cpu" : h === "Memoria" ? "rss" : null;
    return (
      <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""} ${key ? "cursor-pointer select-none hover:text-sky-700" : ""}`} onClick={key ? () => setSort(key) : undefined} title={h === "CPU" ? "100% = un core intero (come in top). Clic: ordina" : key ? "Clic: ordina" : undefined}>
        {h}
        {key === sort && " ↓"}
        {cols.handle(i)}
      </th>
    );
  };

  const procRow = (p: ProcInfo, indent: boolean) => (
    <tr key={p.pid} className="border-b border-zinc-100 hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900" onContextMenu={ctx(procMenu(p))} title={`${p.command}\nTasto destro: altre azioni`}>
      <td className={`truncate py-0.5 pr-2 font-mono ${indent ? "pl-7" : "pl-2"}`}>
        {p.state === "Z" && <span className="mr-1 rounded bg-amber-100 px-1 text-[10px] font-sans text-amber-800 dark:bg-amber-950 dark:text-amber-300">zombie</span>}
        {p.state === "D" && <span className="mr-1 rounded bg-amber-100 px-1 text-[10px] font-sans text-amber-800 dark:bg-amber-950 dark:text-amber-300" title="In attesa del disco">D</span>}
        {p.command}
      </td>
      <td className={`px-2 py-0.5 text-right font-mono ${p.cpu >= 90 ? "text-red-600" : p.cpu >= 50 ? "text-amber-600" : ""}`}>{cpuFmt(p.cpu)}</td>
      <td className="px-2 py-0.5 text-right font-mono">{fmtSize(p.rss)}</td>
      <td className="px-2 py-0.5 text-right font-mono text-zinc-500">{p.swap ? fmtSize(p.swap) : ""}</td>
      <td className="px-2 py-0.5 text-right font-mono text-zinc-500">{p.pid}</td>
      <td className="px-2 py-0.5 text-right whitespace-nowrap text-zinc-500">{age(p.ageSecs)}</td>
      <td className="truncate px-2 py-0.5 text-zinc-500">{p.user}</td>
    </tr>
  );

  const mem = f?.mem;
  const memPct = mem && mem.total ? Math.round((1 - mem.available / mem.total) * 100) : 0;
  const busy = f ? 100 - f.cpu.idle : 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        <Cpu className={`size-4 ${paused ? "text-zinc-400" : "text-emerald-600"}`} />
        <span className="font-semibold">CPU e memoria</span>
        {f && (
          <span className="font-mono text-zinc-500">
            CPU {cpuFmt(busy)} · RAM {memPct}% · carico {f.load[0].toFixed(2)} su {f.cores} core
          </span>
        )}
        <span className="text-zinc-400">{paused ? "in pausa" : "ogni 3 secondi"}</span>
        <div className="flex-1" />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => setPaused((p) => !p)}>
          {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />} {paused ? "Riprendi" : "Pausa"}
        </button>
        <button className="btn px-2 py-0.5 text-xs" onClick={() => askAgent()} disabled={!f} title={local ? "Claude Code del Mac nel terminale, con la situazione di CPU e memoria (premi Invio per avviarlo)" : "Nuova indagine con la situazione di CPU e memoria: l'agente analizza e propone, tu confermi"}>
          <Bot className="size-3.5" /> {local ? "Apri Claude Code qui" : "Indaga con un agente"}
        </button>
        <HelpButton topic="cpu-memoria" />
        {onClose && (
          <button className="btn px-1.5 py-0.5" onClick={onClose} title="Chiudi">
            <X className="size-3.5" />
          </button>
        )}
      </div>
      {error && <p className="bg-red-50 px-3 py-1 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {!f && !error && <p className="p-3 text-xs text-zinc-500">Lettura dei processi…</p>}
      {f && mem && (
        <div className="flex min-h-0 flex-1 text-xs">
          <div className="relative min-h-0 shrink-0 overflow-auto border-r border-zinc-200 p-3 dark:border-zinc-800" style={{ width: side.size }}>
            {side.handle}
            <h4 className="mb-1 font-semibold">
              CPU <span className="font-normal text-zinc-500">· {cpuFmt(busy)} della macchina</span>
            </h4>
            {f.cpu.known ? (
              <Stack
                total={100}
                parts={[
                  { key: "user", label: "programmi", v: f.cpu.user, color: "bg-sky-600", text: cpuFmt(f.cpu.user) },
                  { key: "system", label: "sistema", v: f.cpu.system, color: "bg-violet-500", text: cpuFmt(f.cpu.system) },
                  ...(f.mac ? [] : [{ key: "iowait", label: "attesa disco", v: f.cpu.iowait, color: "bg-amber-500", text: cpuFmt(f.cpu.iowait) }]),
                  ...(f.mac ? [] : [{ key: "steal", label: "steal", v: f.cpu.steal, color: "bg-red-500", text: cpuFmt(f.cpu.steal) }]),
                ]}
              />
            ) : (
              <p className="text-zinc-500">Ripartizione non disponibile: somma dei processi {cpuFmt(busy)}.</p>
            )}
            <p className="mt-1 text-[11px] text-zinc-500">
              Carico {f.load.map((x) => x.toFixed(2)).join(" · ")} su {f.cores} core
              {f.load[0] > f.cores ? <span className="text-amber-600"> · più processi pronti che core</span> : ""}
            </p>

            <h4 className="mt-3 mb-1 font-semibold">
              Memoria <span className="font-normal text-zinc-500">· {fmtSize(mem.available)} disponibili su {fmtSize(mem.total)}</span>
            </h4>
            <Stack total={mem.total} parts={mem.segments.map((s) => ({ key: s.key, label: s.label, v: s.bytes, color: SEG_COLORS[s.key] ?? "bg-zinc-400", text: fmtSize(s.bytes) }))} />
            <p className="mt-1 text-[11px] text-zinc-500">
              {f.mac ? "Disponibile = cache e libera: macOS le usa e le restituisce quando servono." : "Disponibile = libera più la cache che il kernel restituisce quando serve: per questo «usata» non conta la cache."}
            </p>
            <p className="mt-1 text-[11px] text-zinc-500">
              Swap: {mem.swapTotal ? `${fmtSize(mem.swapUsed)} usati su ${fmtSize(mem.swapTotal)}` : "nessuno"}
              {mem.pressure && (
                <>
                  {" "}
                  · pressione <span className={mem.pressure === "critica" ? "text-red-600" : mem.pressure === "attenzione" ? "text-amber-600" : ""}>{mem.pressure}</span>
                </>
              )}
            </p>
            {f.psi && (
              <p className="mt-1 text-[11px] text-zinc-500" title="Pressure Stall Information: quota degli ultimi 10 secondi in cui qualche processo ha aspettato la risorsa">
                In attesa negli ultimi 10 s: CPU {f.psi.cpu ?? "–"}% · memoria {f.psi.memory ?? "–"}% · disco {f.psi.io ?? "–"}%
              </p>
            )}

            <h4 className="mt-3 mb-1 font-semibold">Avvisi</h4>
            {f.advisories.length === 0 && <p className="text-zinc-500">Niente di strano in questo momento.</p>}
            <div className="flex flex-col gap-2">
              {f.advisories.map((a) => (
                <Advice key={a.id} a={a} onType={typeCommand} onCopy={copy} />
              ))}
            </div>
          </div>

          <div className="min-h-0 min-w-0 flex-1 overflow-auto">
            <div className="flex items-center gap-1 px-2 py-1">
              {(["groups", "all"] as const).map((v) => (
                <button key={v} className={`rounded px-2 py-0.5 ${view === v ? "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"}`} onClick={() => setView(v)}>
                  {v === "groups" ? (local ? "Per app" : "Per servizio") : "Tutti i processi"}
                </button>
              ))}
              <span className="ml-2 text-zinc-500">{procs.length} processi</span>
              <div className="flex-1" />
              <label className="flex items-center gap-1 text-zinc-500" title={local ? "kernel_task" : "Thread del kernel (kworker, ksoftirqd…)"}>
                <input type="checkbox" checked={kernel} onChange={(e) => setKernel(e.target.checked)} /> kernel
              </label>
            </div>
            <table ref={cols.tableRef} style={cols.tableStyle} className="rtable text-left text-xs">
              <colgroup>{cols.cols}</colgroup>
              <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
                <tr>{HEADS.map(([h, right], i) => sortHead(i, h, right))}</tr>
              </thead>
              <tbody>
                {view === "all"
                  ? procs.map((p) => procRow(p, false))
                  : groups.map((g) => {
                      const isOpen = open.has(g.key);
                      return (
                        <Fragment key={g.key}>
                          <tr className="cursor-pointer border-b border-zinc-100 hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950" onClick={() => toggle(g.key)} onContextMenu={ctx(groupMenu(g))} title="Clic: mostra i processi · tasto destro: altre azioni">
                            <td className="truncate py-0.5 pr-2 pl-2 font-medium">
                              {isOpen ? <ChevronDown className="mr-1 inline size-3.5 text-zinc-400" /> : <ChevronRight className="mr-1 inline size-3.5 text-zinc-400" />}
                              {g.label}
                              <span className="ml-1.5 text-[10px] font-normal text-zinc-500">{KIND[g.kind] ?? ""}</span>
                            </td>
                            <td className={`px-2 py-0.5 text-right font-mono ${g.cpu >= 90 ? "text-red-600" : g.cpu >= 50 ? "text-amber-600" : ""}`}>{cpuFmt(g.cpu)}</td>
                            <td className="px-2 py-0.5 text-right font-mono">{fmtSize(g.rss)}</td>
                            <td className="px-2 py-0.5 text-right font-mono text-zinc-500">{g.swap ? fmtSize(g.swap) : ""}</td>
                            <td className="px-2 py-0.5 text-right text-zinc-500">{g.count === 1 ? (procsOf(g.key)[0]?.pid ?? "") : `${g.count} proc.`}</td>
                            <td />
                            <td />
                          </tr>
                          {isOpen && procsOf(g.key).map((p) => procRow(p, true))}
                        </Fragment>
                      );
                    })}
              </tbody>
            </table>
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} onClose={() => setMenu(null)} items={menu.items} />}
    </div>
  );
}

const KIND: Record<string, string> = { service: "servizio", container: "container", session: "", app: "app", kernel: "", other: "" };

/** Single-quotes `s` for a POSIX shell / zsh. */
export function shq(s: string) {
  return `'${s.replace(/'/g, `'\\''`)}'`;
}
