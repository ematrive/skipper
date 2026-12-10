/** «Log» of a server: Laravel errors grouped, search over rotated logs, web server (Caddy, nginx) statistics. Read-only over SSH. */
import { AiButton } from "../ai/AiButton";
import { analyzeLogs } from "../sinlog/LogPanel";
import { Copy, Loader2, Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errMsg, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { HelpButton } from "../help/HelpButton";
import { AppPicker } from "../laravel/AppPicker";
import { ALL_APPS, laravelApps, type LaravelApp } from "../laravel/apps";

/** Header of each app's lines in a search on «Tutte le app». */
const APP_HEADER = "── ";

interface ErrorGroup {
  level: string;
  class: string | null;
  message: string;
  count: number;
  first: string;
  last: string;
  sample: string;
  at: string | null;
  /** With «Tutte le app»: the app it comes from. */
  app?: string;
}

interface LogFile {
  name: string;
  size: number;
}

interface LaravelErrors {
  dir: string | null;
  files: LogFile[];
  groups: ErrorGroup[];
  truncated: boolean;
}

interface PathStat {
  path: string;
  count: number;
  errors: number;
  avgMs: number | null;
  maxMs: number | null;
}

interface AccessStats {
  source: string | null;
  dir: string | null;
  files: LogFile[];
  hosts: [string, number][];
  lines: number;
  from: string | null;
  to: string | null;
  status: [number, number, number, number];
  errors: PathStat[];
  top: PathStat[];
  slow: PathStat[];
  hasTimes: boolean;
}

type Kind = { type: "laravel" } | { type: "caddy" } | { type: "nginxAccess" } | { type: "nginxError" } | { type: "journal"; unit: string };
type Tab = "errors" | "search" | "web";

const LEVEL: Record<string, string> = {
  EMERGENCY: "bg-red-700 text-white",
  ALERT: "bg-red-700 text-white",
  CRITICAL: "bg-red-600 text-white",
  ERROR: "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300",
  WARNING: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
};

const shortClass = (c: string | null) => (c ? c.split("\\").pop() : null);
const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b >= 1e6 ? `${(b / 1e6).toFixed(1)} MB` : b >= 1e3 ? `${Math.round(b / 1e3)} KB` : `${b} B`);

/** Folder and files read, in one line (the full list in the tooltip). */
function FilesRead({ dir, files, app }: { dir: string | null; files: LogFile[]; app?: string }) {
  if (!dir && !files.length) return null;
  const total = files.reduce((a, f) => a + f.size, 0);
  return (
    <span className="truncate text-zinc-500" title={files.map((f) => `${f.name} · ${size(f.size)}`).join("\n")}>
      {app && <span className="font-medium">{app}: </span>}letti {files.length === 1 ? files[0].name : `${files.length} file`} ({size(total)}) in <span className="font-mono">{dir}</span>
    </span>
  );
}

/** Seconds since `on` became true, while it stays true. */
function useElapsed(on: boolean) {
  const [s, setS] = useState(0);
  useEffect(() => {
    setS(0);
    if (!on) return;
    const t = setInterval(() => setS((x) => x + 1), 1000);
    return () => clearInterval(t);
  }, [on]);
  return s;
}

function Waiting({ on }: { on: boolean }) {
  const s = useElapsed(on);
  if (!on) return null;
  return (
    <span className="flex items-center gap-1 text-zinc-500">
      <Loader2 className="size-3.5 animate-spin text-zinc-400" />
      {s >= 3 && `lettura dei log sul server… ${s} s${s >= 15 ? " (file grandi: si ferma da sola dopo 50 s)" : ""}`}
    </span>
  );
}

const ms = (v: number | null) => (v == null ? "—" : v >= 1000 ? `${(v / 1000).toFixed(1)} s` : `${Math.round(v)} ms`);

export function LogExplorer({ server, resources }: { server: ServerConfig; resources: ConnectionConfig[] }) {
  const apps = useMemo(() => laravelApps(server, resources), [server, resources]);
  const [tab, setTab] = useState<Tab>(apps.length ? "errors" : "search");
  const [app, setApp] = useState(apps[0]?.path ?? "");

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Log</span>
        <div className="flex overflow-hidden rounded-md border border-zinc-300 text-xs dark:border-zinc-700">
          {(
            [
              ["errors", "Errori Laravel"],
              ["search", "Cerca"],
              ["web", "Web server"],
            ] as [Tab, string][]
          ).map(([t, l]) => (
            <button key={t} className={`px-2.5 py-1 ${tab === t ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setTab(t)}>
              {l}
            </button>
          ))}
        </div>
        {tab !== "web" && <AppPicker apps={apps} value={app} onChange={setApp} quiet all />}
        <span className="text-xs text-zinc-500">sola lettura</span>
        <div className="flex-1" />
        <HelpButton topic="server-e-code#log" />
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {tab === "errors" && <ErrorsTab server={server} app={app} apps={apps} hasApp={apps.length > 0} onSearch={() => setTab("search")} />}
        {tab === "search" && <SearchTab server={server} app={app} apps={apps} />}
        {tab === "web" && <WebTab server={server} />}
      </div>
    </div>
  );
}

/** Text to look for, handed from the errors tab to the search tab. */
let pendingSearch: string | null = null;

function ErrorsTab({ server, app, apps, hasApp, onSearch }: { server: ServerConfig; app: string; apps: LaravelApp[]; hasApp: boolean; onSearch: () => void }) {
  const [days, setDays] = useState(1);
  /** One result per app read (one only, without «Tutte le app»). */
  const [parts, setParts] = useState<{ name: string; res: LaravelErrors }[] | null>(null);
  const all = app === ALL_APPS;
  const groups = useMemo(() => {
    if (!parts) return null;
    if (parts.length === 1 && !all) return parts[0].res.groups;
    // Every app together: the most frequent first, each with its app.
    return parts.flatMap((p) => p.res.groups.map((g) => ({ ...g, app: p.name }))).sort((a, b) => b.count - a.count);
  }, [parts, all]);
  const res = parts && { truncated: parts.some((p) => p.res.truncated) };
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [onlyErrors, setOnlyErrors] = useState(false);
  const load = async () => {
    setLoading(true);
    setError(null);
    try {
      const which = all ? apps : [apps.find((a) => a.path === app) ?? { name: "", path: app }];
      const got = await Promise.allSettled(which.map((a) => invoke<LaravelErrors>("logs_errors", { serverId: server.id, days, app: a.path || null })));
      const ok = got.flatMap((r, i) => (r.status === "fulfilled" ? [{ name: which[i].name, res: r.value }] : []));
      const failed = got.flatMap((r, i) => (r.status === "rejected" ? [`${all ? `${which[i].name}: ` : ""}${errMsg(r.reason)}`] : []));
      setParts(ok.length || !failed.length ? ok : null);
      if (failed.length) setError(failed.join("\n"));
      setOpen(null);
    } catch (e) {
      setParts(null);
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    if (hasApp) void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [days, app, hasApp]);
  if (!hasApp) return <p className="p-4 text-zinc-500">Indica il percorso dell'app Laravel nel server (o in una risorsa) per vedere gli errori raggruppati.</p>;
  const list = (groups ?? []).filter((g) => !onlyErrors || g.level !== "WARNING");
  const total = list.reduce((a, g) => a + g.count, 0);
  return (
    <div className="p-3">
      <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
        <select className="field w-auto py-1 text-xs" value={days} onChange={(e) => setDays(Number(e.target.value))}>
          {[1, 3, 7, 14, 30].map((d) => (
            <option key={d} value={d}>
              {d === 1 ? "ultime 24 ore" : `ultimi ${d} giorni`}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1 text-zinc-500">
          <input type="checkbox" checked={onlyErrors} onChange={(e) => setOnlyErrors(e.target.checked)} /> senza WARNING
        </label>
        {groups && !loading && (
          <span className="text-zinc-500">
            {list.length} tipi di errore, {total} righe{res?.truncated ? " (solo le ultime 20.000: restringi il periodo)" : ""}
          </span>
        )}
        <Waiting on={loading} />
        {parts && !loading && parts.map((p) => <FilesRead key={p.name} app={all ? p.name : undefined} dir={p.res.dir} files={p.res.files} />)}
      </div>
      {error && <p className="mb-2 rounded bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {groups && !list.length && !error && <p className="text-zinc-500">Nessun errore nei file di log di questo periodo.</p>}
      {list.length > 0 && (
        <table className="w-full text-left text-xs">
          <thead className="text-zinc-500">
            <tr>
              <th className="w-14 py-1 text-right font-medium">volte</th>
              {all && <th className="w-20 py-1 pl-3 font-medium">app</th>}
              <th className="py-1 pl-3 font-medium">errore</th>
              <th className="w-28 py-1 font-medium">prima</th>
              <th className="w-28 py-1 font-medium">ultima</th>
            </tr>
          </thead>
          <tbody>
            {list.map((g, i) => (
              <tr key={i} className="cursor-pointer border-t border-zinc-100 align-top hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900" onClick={() => setOpen(open === i ? null : i)}>
                <td className="py-1.5 text-right font-mono font-semibold">{g.count}</td>
                {all && <td className="py-1.5 pl-3 font-medium text-zinc-600 dark:text-zinc-400">{g.app}</td>}
                <td className="py-1.5 pl-3">
                  <div className="flex items-center gap-1.5">
                    <span className={`rounded px-1 text-[10px] font-semibold ${LEVEL[g.level] ?? "bg-zinc-100 dark:bg-zinc-800"}`}>{g.level}</span>
                    {g.class && <span className="font-mono font-semibold" title={g.class}>{shortClass(g.class)}</span>}
                  </div>
                  <div className={`mt-0.5 ${open === i ? "" : "line-clamp-1"} text-zinc-700 dark:text-zinc-300`}>{g.message}</div>
                  {open === i && (
                    <div className="mt-1.5 space-y-1" onClick={(e) => e.stopPropagation()}>
                      {g.at && <div className="font-mono text-zinc-500 select-text">{g.at}</div>}
                      <pre className="rounded bg-zinc-100 p-2 whitespace-pre-wrap select-text dark:bg-zinc-900">{g.sample}</pre>
                      <div className="flex gap-2">
                        <button
                          className="btn px-2 py-0.5 text-xs"
                          onClick={() => {
                            pendingSearch = g.class ?? g.sample.slice(0, 60);
                            onSearch();
                          }}
                        >
                          <Search className="size-3.5" /> Cerca nei log
                        </button>
                        <button className="btn px-2 py-0.5 text-xs" onClick={() => void navigator.clipboard.writeText(`${g.level} ${g.class ?? ""}\n${g.sample}\n${g.at ?? ""}`)}>
                          <Copy className="size-3.5" /> Copia
                        </button>
                        <AiButton
                          title="Analizza questo errore con l'Assistente: causa probabile e cosa controllare"
                          onPanel={() => analyzeLogs(server, `${g.level} ${g.class ?? ""}`.trim(), [`${g.level} ${g.class ?? ""} — ${g.count} volte, dal ${g.first} al ${g.last}`, g.message, g.at ?? "", g.sample])}
                          className="btn px-2 py-0.5 text-xs text-violet-700 dark:text-violet-300"
                        >
                          Analizza
                        </AiButton>
                      </div>
                    </div>
                  )}
                </td>
                <td className="py-1.5 font-mono text-zinc-500">{g.first.slice(5, 16)}</td>
                <td className="py-1.5 font-mono text-zinc-500">{g.last.slice(5, 16)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function SearchTab({ server, app, apps }: { server: ServerConfig; app: string; apps: LaravelApp[] }) {
  const [source, setSource] = useState<Kind["type"]>("laravel");
  const [unit, setUnit] = useState("");
  const [pattern, setPattern] = useState(() => {
    const p = pendingSearch ?? "";
    pendingSearch = null;
    return p;
  });
  const [regex, setRegex] = useState(false);
  const [days, setDays] = useState(7);
  const [limit, setLimit] = useState(300);
  const [text, setText] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    setLoading(true);
    setError(null);
    try {
      const kind: Kind = source === "journal" ? { type: "journal", unit: unit.trim() } : ({ type: source } as Kind);
      const find = (a: string | null) => invoke<string>("logs_find", { serverId: server.id, kind, pattern, regex, days, limit, app: a });
      if (app === ALL_APPS && source === "laravel") {
        // Every app, one block each with its name.
        const got = await Promise.allSettled(apps.map((a) => find(a.path)));
        setText(got.map((r, i) => `${APP_HEADER}${apps[i].name} ──\n${r.status === "fulfilled" ? r.value.trim() : `[errore] ${errMsg(r.reason)}`}`).join("\n"));
      } else {
        setText(await find(app && app !== ALL_APPS ? app : null));
      }
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    if (pattern) void run();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const lines = text ? text.split("\n").filter((l) => l.length) : [];
  const found = lines.filter((l) => !l.startsWith(APP_HEADER)).length;
  const hl = useMemo(() => {
    if (!pattern.trim()) return null;
    try {
      return new RegExp(regex ? pattern : pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "ig");
    } catch {
      return null;
    }
  }, [pattern, regex]);
  const mark = (l: string) => {
    if (!hl) return l;
    const out: React.ReactNode[] = [];
    let last = 0;
    for (const m of l.matchAll(hl)) {
      if (m.index == null || !m[0]) continue;
      out.push(l.slice(last, m.index), <mark key={m.index} className="rounded bg-amber-200 px-0.5 text-inherit dark:bg-amber-700/60">{m[0]}</mark>);
      last = m.index + m[0].length;
    }
    out.push(l.slice(last));
    return out;
  };
  return (
    <div className="flex h-full flex-col">
      <form
        className="flex flex-wrap items-center gap-2 border-b border-zinc-200 p-2 text-xs dark:border-zinc-800"
        onSubmit={(e) => {
          e.preventDefault();
          void run();
        }}
      >
        <select className="field w-auto py-1 text-xs" value={source} onChange={(e) => setSource(e.target.value as Kind["type"])}>
          <option value="laravel">Laravel (storage/logs)</option>
          <option value="caddy">Caddy (/var/log/caddy)</option>
          <option value="nginxAccess">nginx access.log</option>
          <option value="nginxError">nginx error.log</option>
          <option value="journal">servizio (journalctl)</option>
        </select>
        {source === "journal" && <input className="field w-48 py-1 font-mono text-xs" placeholder="php8.3-fpm" value={unit} onChange={(e) => setUnit(e.target.value)} />}
        <input className="field min-w-48 flex-1 py-1 font-mono text-xs" placeholder="Testo da cercare (vuoto = ultime righe)" value={pattern} onChange={(e) => setPattern(e.target.value)} autoFocus />
        <label className="flex items-center gap-1 text-zinc-500">
          <input type="checkbox" checked={regex} onChange={(e) => setRegex(e.target.checked)} /> regex
        </label>
        <select className="field w-auto py-1 text-xs" value={days} onChange={(e) => setDays(Number(e.target.value))} disabled={!pattern.trim()}>
          {[1, 3, 7, 14, 30].map((d) => (
            <option key={d} value={d}>
              {d === 1 ? "ultimo giorno" : `ultimi ${d} giorni`}
            </option>
          ))}
        </select>
        <select className="field w-auto py-1 text-xs" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
          {[100, 300, 1000, 2000].map((n) => (
            <option key={n} value={n}>
              {n} righe
            </option>
          ))}
        </select>
        <button className="btn btn-primary px-2.5 py-1 text-xs" disabled={loading || (source === "journal" && !unit.trim())}>
          {loading ? <Loader2 className="size-3.5 animate-spin" /> : <Search className="size-3.5" />} {pattern.trim() ? "Cerca" : "Ultime righe"}
        </button>
        <Waiting on={loading} />
        {text && (
          <button type="button" className="btn px-2 py-1 text-xs" onClick={() => void navigator.clipboard.writeText(text)} title="Copia il risultato">
            <Copy className="size-3.5" />
          </button>
        )}
        {text && (
          <AiButton
            title="Analizza le righe trovate con l'Assistente: errori raggruppati, causa probabile, cosa controllare"
            onPanel={() => analyzeLogs(server, `${source}${pattern.trim() ? ` «${pattern.trim()}»` : ""}`, lines)}
            className="btn px-2 py-1 text-xs text-violet-700 dark:text-violet-300"
          >
            Analizza
          </AiButton>
        )}
      </form>
      {error && <p className="m-2 rounded bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {text != null && !error && (
        <div className="min-h-0 flex-1 overflow-auto p-2">
          <div className="mb-1 text-xs text-zinc-500">
            {found} righe{pattern.trim() ? ", dalla più recente" : ""}
          </div>
          {!found && <p className="text-zinc-500">Nessuna riga trovata.</p>}
          <pre className="font-mono text-[11px] leading-relaxed whitespace-pre-wrap select-text">
            {lines.map((l, i) => (
              <div key={i} className={`border-b border-zinc-100 py-0.5 dark:border-zinc-900 ${l.startsWith(APP_HEADER) ? "mt-2 font-sans font-semibold text-zinc-600 dark:text-zinc-300" : ""} ${/\.(ERROR|CRITICAL|ALERT|EMERGENCY):|\[error\]|\[crit\]| 5\d\d |^\S+: \S+ \S+ 5\d\d /.test(l) ? "text-red-700 dark:text-red-400" : ""}`}>
                {mark(l)}
              </div>
            ))}
          </pre>
        </div>
      )}
    </div>
  );
}

function WebTab({ server }: { server: ServerConfig }) {
  const [lines, setLines] = useState(5000);
  const [st, setSt] = useState<AccessStats | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError(null);
    invoke<AccessStats>("logs_web_stats", { serverId: server.id, lines })
      .then((s) => live && setSt(s))
      .catch((e) => live && setError(errMsg(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [server.id, lines]);
  const total = st ? st.status.reduce((a, b) => a + b, 0) : 0;
  const colors = ["bg-emerald-500", "bg-sky-500", "bg-amber-500", "bg-red-600"];
  const table = (title: string, rows: PathStat[], times: boolean) =>
    rows.length > 0 && (
      <section className="mb-4">
        <h3 className="mb-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">{title}</h3>
        <table className="w-full text-left text-xs">
          <thead className="text-zinc-500">
            <tr>
              <th className="py-1 font-medium">percorso</th>
              <th className="w-20 py-1 text-right font-medium">richieste</th>
              <th className="w-16 py-1 text-right font-medium">5xx</th>
              {times && <th className="w-20 py-1 text-right font-medium">media</th>}
              {times && <th className="w-20 py-1 text-right font-medium">massimo</th>}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.path} className="border-t border-zinc-100 dark:border-zinc-800">
                <td className="max-w-0 truncate py-1 font-mono select-text" title={r.path}>
                  {r.path}
                </td>
                <td className="py-1 text-right font-mono">{r.count}</td>
                <td className={`py-1 text-right font-mono ${r.errors ? "text-red-600" : "text-zinc-400"}`}>{r.errors}</td>
                {times && <td className="py-1 text-right font-mono">{ms(r.avgMs)}</td>}
                {times && <td className="py-1 text-right font-mono">{ms(r.maxMs)}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    );
  return (
    <div className="p-3">
      <div className="mb-3 flex flex-wrap items-center gap-2 text-xs">
        <select className="field w-auto py-1 text-xs" value={lines} onChange={(e) => setLines(Number(e.target.value))}>
          {[1000, 5000, 20000].map((n) => (
            <option key={n} value={n}>
              ultime {n.toLocaleString("it")} richieste
            </option>
          ))}
        </select>
        {st?.source && !loading && <span className="rounded bg-zinc-100 px-1.5 font-medium dark:bg-zinc-800">{st.source}</span>}
        {st?.from && !loading && (
          <span className="text-zinc-500">
            dal {st.from} al {st.to}
          </span>
        )}
        <Waiting on={loading} />
        {st && !loading && <FilesRead dir={st.dir} files={st.files} />}
      </div>
      {st && st.hosts.length > 1 && (
        <div className="mb-3 flex flex-wrap gap-1.5 text-xs">
          {st.hosts.map(([h, n]) => (
            <span key={h} className="rounded border border-zinc-200 px-1.5 py-0.5 font-mono dark:border-zinc-800">
              {h} <span className="text-zinc-500">{n.toLocaleString("it")}</span>
            </span>
          ))}
        </div>
      )}
      {error && <p className="mb-2 rounded bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {st && total > 0 && (
        <>
          <div className="mb-1 flex h-3 overflow-hidden rounded">
            {st.status.map((n, i) => n > 0 && <div key={i} className={colors[i]} style={{ width: `${(n / total) * 100}%` }} title={`${i + 2}xx: ${n}`} />)}
          </div>
          <div className="mb-4 flex flex-wrap gap-3 text-xs">
            {st.status.map((n, i) => (
              <span key={i} className="flex items-center gap-1">
                <span className={`size-2 rounded-full ${colors[i]}`} /> {i + 2}xx {n.toLocaleString("it")} ({((n / total) * 100).toFixed(1)}%)
              </span>
            ))}
          </div>
          {table("Percorsi con errori 5xx", st.errors, st.hasTimes)}
          {st.hasTimes ? table("Più lenti (media, almeno 3 richieste)", st.slow, true) : <p className="mb-4 text-xs text-zinc-500">Il formato del log di nginx non ha il tempo di risposta ($request_time in fondo alla riga): niente classifica dei più lenti.</p>}
          {table("Più richiesti", st.top, st.hasTimes)}
        </>
      )}
      {st && total === 0 && !error && <p className="text-zinc-500">Nessuna richiesta riconosciuta nel log.</p>}
    </div>
  );
}
