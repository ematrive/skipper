/** «Timeline» of a server: production log, brave mode, agents, monitor state, investigations, maintenance and commits in one list. */
import { Activity, Bot, Flame, GitCommit, Loader2, Pencil, RefreshCw, Search, SearchCheck, Wrench } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errMsg, type ServerConfig } from "../../lib/api";
import { HelpButton } from "../help/HelpButton";
import { useActive } from "../../lib/active";

export interface TimelineEvent {
  at: string;
  kind: "change" | "brave" | "agent" | "maintenance" | "health" | "investigation" | "deploy";
  title: string;
  detail: string;
  level: "ok" | "warn" | "bad" | null;
  resource: string | null;
}

interface Timeline {
  events: TimelineEvent[];
  notes: string[];
}

const KINDS: { kind: TimelineEvent["kind"]; label: string; icon: typeof Activity; color: string }[] = [
  { kind: "health", label: "Monitoraggio", icon: Activity, color: "text-emerald-600" },
  { kind: "change", label: "Modifiche", icon: Pencil, color: "text-sky-600" },
  { kind: "deploy", label: "Commit", icon: GitCommit, color: "text-violet-600" },
  { kind: "agent", label: "Agenti e Assistente", icon: Bot, color: "text-violet-500" },
  { kind: "brave", label: "Brave", icon: Flame, color: "text-red-600" },
  { kind: "investigation", label: "Indagini", icon: SearchCheck, color: "text-amber-600" },
  { kind: "maintenance", label: "Manutenzione", icon: Wrench, color: "text-sky-500" },
];

const RANGES: [number, string][] = [
  [6, "ultime 6 ore"],
  [24, "ultime 24 ore"],
  [72, "ultimi 3 giorni"],
  [168, "ultimi 7 giorni"],
  [720, "ultimi 30 giorni"],
];

const LEVEL_DOT: Record<string, string> = { ok: "bg-emerald-500", warn: "bg-amber-500", bad: "bg-red-600" };

export function TimelineView({ server }: { server: ServerConfig }) {
  const [hours, setHours] = useState(24);
  const [git, setGit] = useState(!!server.ssh);
  const [data, setData] = useState<Timeline | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<Set<number>>(new Set());
  const active = useActive();

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    const to = new Date();
    const from = new Date(to.getTime() - hours * 3_600_000);
    try {
      setData(await invoke<Timeline>("server_timeline", { serverId: server.id, from: from.toISOString(), to: to.toISOString(), git: git && !!server.ssh }));
      setOpen(new Set());
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [server.id, server.ssh, hours, git]);

  useEffect(() => {
    if (active) void load();
  }, [load, active]);

  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const e of data?.events ?? []) c[e.kind] = (c[e.kind] ?? 0) + 1;
    return c;
  }, [data]);
  const needle = q.trim().toLowerCase();
  const shown = (data?.events ?? []).filter((e) => !hidden.has(e.kind) && (!needle || [e.title, e.detail, e.resource ?? ""].some((x) => x.toLowerCase().includes(needle))));
  const days = new Map<string, { e: TimelineEvent; i: number }[]>();
  shown.forEach((e, i) => {
    const d = new Date(e.at).toLocaleDateString("it", { weekday: "long", day: "numeric", month: "long" });
    days.set(d, [...(days.get(d) ?? []), { e, i }]);
  });
  const toggle = (k: string) => setHidden((h) => (h.has(k) ? new Set([...h].filter((x) => x !== k)) : new Set([...h, k])));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Timeline</span>
        <select className="field w-auto py-1 text-xs" value={hours} onChange={(e) => setHours(Number(e.target.value))}>
          {RANGES.map(([h, l]) => (
            <option key={h} value={h}>
              {l}
            </option>
          ))}
        </select>
        {server.ssh && (
          <label className="flex items-center gap-1 text-xs text-zinc-500" title="Legge i commit dell'app via SSH (git log nella cartella dell'app del server e delle risorse)">
            <input type="checkbox" checked={git} onChange={(e) => setGit(e.target.checked)} /> commit git
          </label>
        )}
        <label className="relative flex items-center">
          <Search className="pointer-events-none absolute left-2 size-3.5 text-zinc-400" />
          <input className="field w-56 py-1 pl-7 text-xs" placeholder="Filtra" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
        <div className="flex-1" />
        <button className="btn px-2 py-1" onClick={() => void load()} title="Aggiorna">
          <RefreshCw className={`size-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
        <HelpButton topic="server-e-code#timeline" />
      </div>
      <div className="flex flex-wrap gap-1.5 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        {KINDS.map(({ kind, label, icon: Icon, color }) => (
          <button
            key={kind}
            className={`flex items-center gap-1 rounded-full border px-2 py-0.5 text-xs ${hidden.has(kind) ? "border-zinc-200 text-zinc-400 line-through dark:border-zinc-800" : "border-zinc-300 dark:border-zinc-700"}`}
            onClick={() => toggle(kind)}
            title={hidden.has(kind) ? "Mostra" : "Nascondi"}
          >
            <Icon className={`size-3.5 ${hidden.has(kind) ? "" : color}`} /> {label} <span className="text-zinc-500">{counts[kind] ?? 0}</span>
          </button>
        ))}
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {data?.notes.map((n, i) => (
        <div key={i} className="bg-amber-50 px-3 py-1 text-xs text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
          {n}
        </div>
      ))}
      <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
        {!data && loading && (
          <p className="flex items-center gap-2 text-zinc-500">
            <Loader2 className="size-4 animate-spin" /> Raccolgo gli eventi…
          </p>
        )}
        {data && !shown.length && <p className="text-zinc-500">Nessun evento in questo periodo{needle || hidden.size ? " con questi filtri" : ""}.</p>}
        {[...days.entries()].map(([day, list]) => (
          <section key={day} className="mb-4">
            <h3 className="sticky top-0 z-10 mb-1 bg-zinc-50/95 py-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase backdrop-blur dark:bg-zinc-950/95">{day}</h3>
            <ol className="relative ml-2 border-l border-zinc-200 dark:border-zinc-800">
              {list.map(({ e, i }) => {
                const k = KINDS.find((x) => x.kind === e.kind) ?? KINDS[1];
                const Icon = k.icon;
                const expanded = open.has(i);
                return (
                  <li key={i} className="relative mb-1 pl-5">
                    <span className="absolute top-1.5 -left-[9px] flex size-[17px] items-center justify-center rounded-full border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
                      <Icon className={`size-3 ${k.color}`} />
                    </span>
                    <button
                      className="flex w-full items-baseline gap-2 rounded px-1 py-0.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800/60"
                      onClick={() => setOpen((o) => (o.has(i) ? new Set([...o].filter((x) => x !== i)) : new Set([...o, i])))}
                      disabled={!e.detail}
                    >
                      <span className="w-12 shrink-0 font-mono text-xs text-zinc-500">{new Date(e.at).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}</span>
                      {e.level && <span className={`size-2 shrink-0 self-center rounded-full ${LEVEL_DOT[e.level]}`} />}
                      <span className="min-w-0 flex-1 truncate">{e.title}</span>
                      {e.resource && <span className="shrink-0 rounded bg-zinc-100 px-1 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">{e.resource}</span>}
                    </button>
                    {e.detail && !expanded && <div className="ml-[3.75rem] truncate text-xs text-zinc-500">{e.detail.split("\n")[0]}</div>}
                    {e.detail && expanded && <pre className="mt-1 ml-[3.75rem] overflow-x-auto rounded bg-zinc-100 p-2 text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{e.detail}</pre>}
                  </li>
                );
              })}
            </ol>
          </section>
        ))}
      </div>
    </div>
  );
}
