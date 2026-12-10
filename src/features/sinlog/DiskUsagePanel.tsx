/**
 * «Spazio su disco»: what fills a disk of a server (or of this Mac) and what can be freed.
 * The folders of a path, largest first, one level at a time (`du` on its filesystem, at low
 * priority); the large files; the well-known reclaimable space with its command. Nothing is
 * deleted here: the command is typed into a terminal (the user presses Enter) or the situation
 * is handed to an agent (Nuova indagine on the server, Claude Code on this Mac).
 */
import { AlertTriangle, Bot, ChevronRight, Copy, FolderOpen, HardDrive, Loader2, RefreshCw, ShieldAlert, SquareTerminal, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type DirEntry, type DirScan, type Disk, type DiskCandidate } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { fmtSize } from "../../lib/jobs";
import { navigate } from "../../lib/nav";
import { HelpButton } from "../help/HelpButton";
import { openInvestigation } from "../agents/InvestigationDialog";
import { withSudo } from "./services";
import { notify } from "../../lib/notify";
import { LIMITS, above } from "../../lib/thresholds";

const LOCAL_ID = "local";

const parentOf = (p: string) => (p === "/" ? "/" : p.replace(/\/[^/]+\/?$/, "") || "/");
const join = (a: string, b: string) => (a === "/" ? `/${b}` : `${a}/${b}`);

/** Breadcrumb parts of `path` from `root` (the mount): [label, path]. */
function crumbs(root: string, path: string): [string, string][] {
  const out: [string, string][] = [[root, root]];
  const rest = path.startsWith(root) ? path.slice(root.length).replace(/^\//, "") : path.replace(/^\//, "");
  let cur = root;
  for (const part of rest.split("/").filter(Boolean)) {
    cur = join(cur, part);
    out.push([part, cur]);
  }
  return out;
}

/** The mount `path` is on: the longest mount point that contains it. */
function mountOf(disks: Disk[], path: string): Disk | undefined {
  // macOS: the user's files (/Users…) are on the «Data» volume, "/" is the sealed system.
  const data = disks.find((d) => d.mount === "/System/Volumes/Data");
  if (data && !path.startsWith("/Volumes/")) return data;
  return [...disks].sort((a, b) => b.mount.length - a.mount.length).find((d) => d.mount === "/" || path === d.mount || path.startsWith(`${d.mount}/`));
}

export function DiskUsagePanel({ conn, disks, start, apps = [], onClose, initialSudo = false }: { conn: ConnectionConfig; disks: Disk[]; start: string; apps?: ConnectionConfig[]; onClose: () => void; initialSudo?: boolean }) {
  const local = conn.id === LOCAL_ID;
  const [tab, setTab] = useState<"dirs" | "free">("dirs");
  const [path, setPath] = useState(start);
  const [sudo, setSudo] = useState(initialSudo);
  const [scan, setScan] = useState<DirScan | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [cands, setCands] = useState<DiskCandidate[] | null>(null);
  const [candBusy, setCandBusy] = useState(false);
  const [candError, setCandError] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number; e: DirEntry } | null>(null);
  const cache = useRef(new Map<string, DirScan>());
  const seq = useRef(0);

  useEffect(() => setPath(start), [start]);

  const load = useCallback(
    async (p: string, withSudo_: boolean, force = false) => {
      const key = `${withSudo_ ? "sudo:" : ""}${p}`;
      const hit = cache.current.get(key);
      if (hit && !force) {
        setScan(hit);
        setError("");
        return;
      }
      const n = ++seq.current;
      setBusy(true);
      setError("");
      try {
        const r = withSudo_ ? await withSudo(conn, (pw, rem) => sinlogApi.diskScan(conn.id, p, true, pw, rem)) : await sinlogApi.diskScan(conn.id, p, false);
        if (n !== seq.current) return; // another folder was asked meanwhile
        if (!r) {
          setSudo(false);
          return;
        }
        cache.current.set(key, r);
        setScan(r);
      } catch (e) {
        if (n === seq.current) setError(errMsg(e));
      } finally {
        if (n === seq.current) setBusy(false);
      }
    },
    [conn],
  );

  useEffect(() => {
    void load(path, sudo);
  }, [path, sudo, load]);

  const mount = mountOf(disks, path);
  const root = mount?.mount ?? "/";
  /** «Cosa si può liberare» looks in the open folder; at the root of the disk, everywhere. */
  const scope = path === root ? null : path;

  /** Candidates of each folder ("" = the whole disk), while the panel is open. */
  const candCache = useRef(new Map<string, DiskCandidate[]>());
  const candSeq = useRef(0);
  /** App folders (their Laravel logs), as a stable value: `apps` is a new array at each render. */
  const appPaths = apps.map((a) => a.appPath ?? "").filter(Boolean).join("\n");
  const loadCands = useCallback(
    async (where: string | null, force = false) => {
      const key = where ?? "";
      const hit = candCache.current.get(key);
      const n = ++candSeq.current; // a slower answer for another folder is ignored
      if (hit && !force) {
        setCands(hit);
        setCandError("");
        setCandBusy(false);
        return;
      }
      setCands(null);
      setCandBusy(true);
      setCandError("");
      try {
        const r = await sinlogApi.diskCandidates(conn.id, appPaths ? appPaths.split("\n") : [], where);
        candCache.current.set(key, r);
        if (n === candSeq.current) setCands(r);
      } catch (e) {
        if (n === candSeq.current) setCandError(errMsg(e));
      } finally {
        if (n === candSeq.current) setCandBusy(false);
      }
    },
    [conn.id, appPaths],
  );

  useEffect(() => {
    if (tab === "free") void loadCands(scope);
  }, [tab, scope, loadCands]);
  const shown = scan?.path === path ? scan : null;
  const max = Math.max(1, ...(shown?.entries.map((e) => e.bytes) ?? [1]));

  const typeCommand = (command: string) => {
    navigate({ type: "terminal", connId: conn.id, command, typeOnly: true });
    notify("Comando scritto nel terminale: controllalo e premi Invio per eseguirlo.", "info");
  };
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify("Copiato negli appunti."));

  /** The situation as a brief for an agent: mount, largest folders seen, candidates. */
  const brief = () => {
    const lines: string[] = [];
    if (mount) lines.push(`Disco ${mount.mount} (${mount.filesystem}) pieno al ${mount.percent}%: ${fmtSize(mount.used)} usati su ${fmtSize(mount.size)}, ${fmtSize(mount.available)} liberi.`);
    const seen = [...cache.current.values()].sort((a, b) => b.total - a.total).slice(0, 6);
    for (const s of seen) {
      lines.push(`\nCartelle più grandi in ${s.path} (${fmtSize(s.total)}${s.partial ? ", parziale" : ""}${s.denied.length ? `, ${s.denied.length} non leggibili` : ""}):`);
      for (const e of s.entries.slice(0, 10)) lines.push(`- ${e.path}: ${fmtSize(e.bytes)}`);
      for (const f of s.files.slice(0, 5)) lines.push(`- file ${f.path}: ${fmtSize(f.bytes)}`);
    }
    if (cands?.length) {
      lines.push("\nSpazio recuperabile trovato da Skipper:");
      for (const c of cands) lines.push(`- ${c.label}: ~${fmtSize(c.bytes)} (${c.risk}) → ${c.command}`);
    }
    return lines.join("\n");
  };
  const GOAL =
    "Obiettivo: recuperare spazio su questo disco. Analizza cosa lo occupa (anche oltre quanto riportato), poi proponi i comandi di pulizia uno per uno con lo spazio che liberano e il rischio. Non cancellare né modificare niente senza la mia conferma esplicita; non toccare dati applicativi, database, upload, volumi Docker con dati o backup senza chiedere.";

  const askAgent = (folder?: string) => {
    const goal = folder ? `${GOAL} Concentrati sulla cartella ${folder}: cosa contiene, cosa si può togliere o spostare e con quale rischio.` : GOAL;
    if (local) {
      // Claude Code on this Mac, with the situation as first prompt (typed: the user sends it).
      const one = `${goal} ${brief().replace(/\s*\n\s*/g, " · ")}`;
      navigate({ type: "terminal", connId: LOCAL_ID, command: `claude ${shq(one)}`, typeOnly: true });
      notify("Claude Code è pronto nel terminale di questo Mac: premi Invio per avviarlo.", "info");
      return;
    }
    openInvestigation({ serverId: conn.serverId || conn.id, title: `Spazio su disco ${folder ?? mount?.mount ?? path} su ${conn.name}`, text: `${goal}\n\n${brief()}` });
  };

  const entryMenu = (e: DirEntry): MenuItem[] => [
    { label: "Analizza questa cartella", onClick: () => setPath(e.path) },
    { label: "Apri nei File", onClick: () => navigate({ type: "files", connId: conn.id, path: e.path }) },
    { label: "Apri il terminale qui", onClick: () => navigate({ type: "terminal", connId: conn.id, cwd: e.path }) },
    { label: "Copia il percorso", onClick: () => copy(e.path) },
    "sep",
    { label: local ? "Apri Claude Code su questa cartella" : "Indaga con un agente (questa cartella)", onClick: () => askAgent(e.path) },
  ];

  /** Where we are: the same breadcrumb in both tabs (also «Cosa si può liberare» goes up and down). */
  const crumbBar = crumbs(root, path).map(([label, p], i, arr) => (
    <span key={p} className="flex items-center gap-0.5">
      {i > 0 && <ChevronRight className="size-3 text-zinc-400" />}
      <button className={`rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800 ${i === arr.length - 1 ? "font-semibold" : "text-sky-700 dark:text-sky-400"}`} onClick={() => setPath(p)}>
        {label}
      </button>
    </span>
  ));

  const Bar = ({ v }: { v: number }) => (
    <div className="h-2 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
      <div className="h-full bg-sky-600" style={{ width: `${Math.max(1, (v / max) * 100)}%` }} />
    </div>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        <HardDrive className="size-4 text-sky-600" />
        <span className="font-semibold whitespace-nowrap">Spazio su disco</span>
        {mount && (
          <span className={`font-mono whitespace-nowrap ${{ bad: "text-red-600", warn: "text-amber-600", none: "text-zinc-500" }[above(mount.percent, LIMITS.diskPct) ?? "none"]}`}>
            {mount.mount} {mount.percent}% · {fmtSize(mount.available)} liberi
          </span>
        )}
        <div className="ml-2 flex gap-1">
          {(["dirs", "free"] as const).map((t) => (
            <button key={t} className={`rounded px-2 py-0.5 whitespace-nowrap ${tab === t ? "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"}`} onClick={() => setTab(t)}>
              {t === "dirs" ? "Cartelle" : "Cosa si può liberare"}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        {!local && (
          <label className="flex items-center gap-1 text-zinc-500" title="Legge anche le cartelle che l'utente SSH non può aprire (/root, /var/lib/docker…)">
            <input type="checkbox" checked={sudo} onChange={(e) => setSudo(e.target.checked)} /> con sudo
          </label>
        )}
        <button className="btn px-2 py-0.5 text-xs" onClick={() => askAgent()} title={local ? "Claude Code del Mac nel terminale, con la situazione del disco (premi Invio per avviarlo)" : "Nuova indagine con la situazione del disco: l'agente analizza e propone, tu confermi"}>
          <Bot className="size-3.5" /> {local ? "Apri Claude Code qui" : "Indaga con un agente"}
        </button>
        <button className="btn px-2 py-0.5" onClick={() => (tab === "dirs" ? void load(path, sudo, true) : void loadCands(scope, true))} title="Analizza di nuovo">
          <RefreshCw className={`size-3.5 ${busy || candBusy ? "animate-spin" : ""}`} />
        </button>
        <HelpButton topic="spazio-disco" />
        <button className="btn px-1.5 py-0.5" onClick={onClose} title="Chiudi">
          <X className="size-3.5" />
        </button>
      </div>

      {tab === "dirs" ? (
        <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
          <div className="mb-2 flex flex-wrap items-center gap-0.5 font-mono">
            {crumbBar}
            {shown && <span className="ml-2 font-sans text-zinc-500">{fmtSize(shown.total)} · analizzata in {(shown.elapsedMs / 1000).toFixed(1)} s{shown.sudo ? " con sudo" : ""}</span>}
          </div>
          {busy && (
            <p className="mb-2 flex items-center gap-1.5 text-zinc-500">
              <Loader2 className="size-3.5 animate-spin" /> Analisi di {path} in corso (a bassa priorità, al massimo 2 minuti)…
              <button
                className="btn ml-1 px-2 py-0.5 text-xs"
                onClick={() => {
                  seq.current++; // the result, when it comes, is ignored
                  setBusy(false);
                  if (scan && scan.path !== path) setPath(scan.path);
                }}
                title="Smetti di aspettare: l'analisi sul server si ferma comunque entro 2 minuti"
              >
                Annulla
              </button>
            </p>
          )}
          {error && <p className="mb-2 bg-red-50 px-2 py-1 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
          {shown?.partial && (
            <p className="mb-2 flex items-center gap-1.5 text-amber-700 dark:text-amber-400">
              <AlertTriangle className="size-3.5" /> Analisi fermata dopo 2 minuti: le dimensioni sono più basse del vero. Scendi in una sottocartella per i dettagli.
            </p>
          )}
          {shown && shown.denied.length > 0 && (
            <p className="mb-2 flex items-center gap-1.5 text-amber-700 dark:text-amber-400" title={shown.denied.slice(0, 30).join("\n")}>
              <ShieldAlert className="size-3.5" /> {shown.denied.length} {shown.denied.length === 1 ? "cartella non leggibile" : "cartelle non leggibili"} ({shown.denied.slice(0, 3).join(", ")}
              {shown.denied.length > 3 ? "…" : ""}): il loro spazio manca.
              {!local && !sudo && (
                <button className="btn ml-1 px-2 py-0.5 text-xs" onClick={() => setSudo(true)}>
                  Riprova con sudo
                </button>
              )}
            </p>
          )}
          {shown && (
            <table className="w-full text-left">
              <tbody>
                {path !== root && (
                  <tr className="cursor-pointer border-b border-zinc-100 hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900" onClick={() => setPath(parentOf(path))}>
                    <td className="py-1 pr-2 font-mono text-zinc-500" colSpan={4}>
                      ..
                    </td>
                  </tr>
                )}
                {shown.entries.map((e) => (
                  <tr
                    key={e.path}
                    className="cursor-pointer border-b border-zinc-100 hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900"
                    onClick={() => setPath(e.path)}
                    onContextMenu={(ev) => {
                      ev.preventDefault();
                      setMenu({ x: ev.clientX, y: ev.clientY, e });
                    }}
                    title={`${e.path}\nClic: analizza · tasto destro: altre azioni`}
                  >
                    <td className="w-64 max-w-64 truncate py-1 pr-2 font-mono">
                      <FolderOpen className="mr-1 inline size-3.5 text-zinc-400" />
                      {e.name}
                    </td>
                    <td className="py-1 pr-2">
                      <Bar v={e.bytes} />
                    </td>
                    <td className="w-24 py-1 text-right font-mono whitespace-nowrap">{fmtSize(e.bytes)}</td>
                    <td className="w-14 py-1 text-right font-mono text-zinc-500">{shown.total ? Math.round((e.bytes / shown.total) * 100) : 0}%</td>
                  </tr>
                ))}
                {shown.here > 0 && (
                  <tr className="border-b border-zinc-100 text-zinc-500 dark:border-zinc-800">
                    <td className="py-1 pr-2 italic">file in questa cartella</td>
                    <td className="py-1 pr-2">
                      <Bar v={shown.here} />
                    </td>
                    <td className="py-1 text-right font-mono">{fmtSize(shown.here)}</td>
                    <td />
                  </tr>
                )}
                {shown.more > 0 && (
                  <tr>
                    <td className="py-1 text-zinc-500" colSpan={4}>
                      … e altre {shown.more} cartelle più piccole
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          )}
          {shown && shown.files.length > 0 && (
            <>
              <h4 className="mt-3 mb-1 font-semibold">File grandi in questa cartella</h4>
              <table className="w-full text-left">
                <tbody>
                  {shown.files.map((f) => (
                    <tr key={f.path} className="border-b border-zinc-100 dark:border-zinc-800">
                      <td className="truncate py-1 pr-2 font-mono" title={f.path}>
                        {f.name}
                      </td>
                      <td className="w-24 py-1 text-right font-mono">{fmtSize(f.bytes)}</td>
                      <td className="w-8 py-1 text-right">
                        <button className="text-zinc-400 hover:text-sky-600" onClick={() => copy(f.path)} title="Copia il percorso">
                          <Copy className="size-3.5" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
          <div className="mb-1 flex flex-wrap items-center gap-0.5 font-mono">{crumbBar}</div>
          <p className="mb-2 text-zinc-500">
            {scope ? (
              <>
                Spazio recuperabile in <span className="font-mono">{scope}</span>: quello che sta in questa cartella o la contiene. Alla radice del disco ({root}) si vede tutto.{" "}
              </>
            ) : (
              <>Spazio recuperabile in tutto il disco: scegli una cartella sopra o in «Cartelle» per guardare solo lì. </>
            )}
            Skipper non cancella niente da solo: «Scrivi nel terminale» prepara il comando e lo esegui tu con Invio, dopo averlo controllato.
            {!local && " Senza sudo alcune stime (journal, log) possono essere più basse del vero."}
          </p>
          {candBusy && (
            <p className="flex items-center gap-1.5 text-zinc-500">
              <Loader2 className="size-3.5 animate-spin" /> Ricerca dello spazio recuperabile{scope ? ` in ${scope}` : ""}…
            </p>
          )}
          {candError && <p className="bg-red-50 px-2 py-1 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{candError}</p>}
          {cands && cands.length === 0 && !candBusy && <p className="text-zinc-500">Niente di noto da liberare oltre 50 MB{scope ? ` in ${scope}` : ""}. Guarda le cartelle più grandi o {local ? "apri Claude Code qui" : "indaga con un agente"}.</p>}
          {cands && cands.length > 0 && (
            <p className="mb-2 font-semibold">
              Circa {fmtSize(cands.reduce((s, c) => s + c.bytes, 0))} in tutto, di cui {fmtSize(cands.filter((c) => c.risk === "sicuro").reduce((s, c) => s + c.bytes, 0))} senza rischi.
            </p>
          )}
          <div className="flex flex-col gap-2">
            {cands?.map((c) => (
              <div key={c.id} className="rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-800 dark:bg-zinc-900">
                <div className="flex items-center gap-2">
                  <span className="font-semibold">{c.label}</span>
                  <span className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${c.risk === "sicuro" ? "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300" : "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300"}`}>{c.risk}</span>
                  <span className="ml-auto font-mono font-semibold">~{fmtSize(c.bytes)}</span>
                </div>
                <p className="mt-0.5 text-zinc-500">{c.note}</p>
                <div className="mt-1 flex items-center gap-2">
                  <code className="min-w-0 flex-1 truncate rounded bg-zinc-100 px-1.5 py-0.5 font-mono dark:bg-zinc-800" title={c.command}>
                    {c.command}
                  </code>
                  <button className="btn px-2 py-0.5 text-xs" onClick={() => typeCommand(c.command)} title="Apre il terminale con il comando scritto ma non eseguito">
                    <SquareTerminal className="size-3.5" /> Scrivi nel terminale
                  </button>
                  <button className="btn px-1.5 py-0.5" onClick={() => copy(c.command)} title="Copia il comando">
                    <Copy className="size-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} onClose={() => setMenu(null)} items={entryMenu(menu.e)} />}
    </div>
  );
}

/** Single-quotes `s` for a POSIX shell / zsh. */
function shq(s: string) {
  return `'${s.replace(/'/g, `'\\''`)}'`;
}
