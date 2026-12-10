import { StreamLanguage } from "@codemirror/language";
import { Prec } from "@codemirror/state";
import { keymap } from "@codemirror/view";
import { javascript } from "@codemirror/legacy-modes/mode/javascript";
import CodeMirror from "@uiw/react-codemirror";
import { BarChart3, Check, ChevronDown, Database, Loader2, Maximize2, Minimize2, Play, RefreshCw, RotateCcw, Search, Square, Table2, X } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { errMsg, influxApi, type ConnectionConfig, type InfluxBucket, type InfluxResult } from "../../lib/api";
import { useActive } from "../../lib/active";
import { usePaneSize } from "../../lib/colwidths";
import { useTheme } from "../../lib/theme";
import { HelpButton } from "../help/HelpButton";
import { ResultGrid } from "../sql/ResultGrid";
import { InfluxChart } from "./InfluxChart";
import { asTable, buildFlux, emptyBuilder, EVERY, FNS, msToLocal, pivotFields, RANGES, type AggFn, type Builder } from "./flux";

const MAX_ROWS = 50_000;
/** Flux has no CodeMirror language: JavaScript highlighting fits its syntax well enough. */
const fluxLang = StreamLanguage.define(javascript);

interface Saved {
  builder: Builder;
  flux: string;
  manual: boolean;
  tab: "table" | "chart";
  pivot: boolean;
}

const storeKey = (id: string) => `influx:${id}`;
function load(id: string): Saved | null {
  try {
    const v = localStorage.getItem(storeKey(id));
    return v ? (JSON.parse(v) as Saved) : null;
  } catch {
    return null;
  }
}
function save(id: string, s: Saved) {
  try {
    localStorage.setItem(storeKey(id), JSON.stringify(s));
  } catch {
    /* storage unavailable */
  }
}

/** InfluxDB 2.x: bucket and measurement on the left, query builder + Flux, then table or chart. Read only. */
/** `secondary`: the same resource also on the other side of «Affianca»: that one's query is the one remembered. */
export function InfluxWorkspace({ conn, secondary = false }: { conn: ConnectionConfig; secondary?: boolean }) {
  const saved = useMemo(() => load(conn.id), [conn.id]);
  const [buckets, setBuckets] = useState<InfluxBucket[] | null>(null);
  const [b, setB] = useState<Builder>(saved?.builder ?? emptyBuilder());
  const [manual, setManual] = useState(saved?.manual ?? false);
  const [text, setText] = useState(saved?.flux ?? "");
  const [editorKey, setEditorKey] = useState(0);
  const [tab, setTab] = useState<"table" | "chart">(saved?.tab ?? "chart");
  const [pivot, setPivot] = useState(saved?.pivot ?? false);
  // Schema lookups: how far back to search measurements, fields and tags.
  const [look, setLook] = useState("-30d");
  const [measurements, setMeasurements] = useState<string[] | null>(null);
  const [measFilter, setMeasFilter] = useState("");
  const [fields, setFields] = useState<string[]>([]);
  const [tags, setTags] = useState<string[]>([]);
  const [schemaErr, setSchemaErr] = useState<string | null>(null);
  const [result, setResult] = useState<InfluxResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState<string | null>(null);
  const [refresh, setRefresh] = useState(0);
  // Results (chart or table) over the whole window.
  const [full, setFull] = useState(false);
  const [bodyRef, bodyH] = useHeight<HTMLDivElement>();
  const { resolved } = useTheme();
  const side = usePaneSize("influxSide", { def: 260, min: 180, max: 600 });
  const editorPane = usePaneSize("influxFlux", { axis: "y", def: 150, min: 70, max: 700, reserve: 300 });

  const flux = manual ? text : (buildFlux(b) ?? "");
  useEffect(() => void (!secondary && save(conn.id, { builder: b, flux: text, manual, tab, pivot })), [conn.id, b, text, manual, tab, pivot, secondary]);

  // Buckets (the first user bucket by default).
  useEffect(() => {
    influxApi.buckets(conn.id).then(
      (list) => {
        setBuckets(list);
        setB((cur) => (cur.bucket && list.some((x) => x.name === cur.bucket) ? cur : emptyBuilder(list.find((x) => !x.system)?.name ?? list[0]?.name ?? "")));
      },
      (e) => setSchemaErr(errMsg(e)),
    );
  }, [conn.id]);

  useEffect(() => {
    if (!b.bucket) return;
    setMeasurements(null);
    setSchemaErr(null);
    influxApi.schema(conn.id, { what: "measurements", bucket: b.bucket, start: look }).then(setMeasurements, (e) => {
      setMeasurements([]);
      setSchemaErr(errMsg(e));
    });
  }, [conn.id, b.bucket, look]);

  useEffect(() => {
    setFields([]);
    setTags([]);
    if (!b.bucket || !b.measurement) return;
    const req = { bucket: b.bucket, measurement: b.measurement, start: look };
    Promise.all([influxApi.schema(conn.id, { ...req, what: "fields" }), influxApi.schema(conn.id, { ...req, what: "tags" })]).then(
      ([f, t]) => {
        setFields(f);
        setTags(t);
      },
      (e) => setSchemaErr(errMsg(e)),
    );
  }, [conn.id, b.bucket, b.measurement, look]);

  const runningRef = useRef<string | null>(null);
  const run = useCallback(
    async (q: string) => {
      if (!q.trim() || runningRef.current) return;
      const job = crypto.randomUUID();
      runningRef.current = job;
      setRunning(job);
      setError(null);
      try {
        setResult(await influxApi.query(conn.id, q, job, MAX_ROWS));
      } catch (e) {
        setError(errMsg(e));
      } finally {
        runningRef.current = null;
        setRunning(null);
      }
    },
    [conn.id],
  );
  const stop = () => running && void influxApi.cancel(running);
  // ⌘↵ inside the editor runs the query (CodeMirror would insert a blank line).
  const runRef = useRef(() => {});
  runRef.current = () => void run(flux);
  const extensions = useMemo(() => [fluxLang, Prec.highest(keymap.of([{ key: "Mod-Enter", run: () => (runRef.current(), true) }]))], []);

  // Optional automatic refresh, while in sight.
  const active = useActive();
  const fluxRef = useRef(flux);
  fluxRef.current = flux;
  useEffect(() => {
    if (!refresh || !active) return;
    const t = setInterval(() => void run(fluxRef.current), refresh * 1000);
    return () => clearInterval(t);
  }, [refresh, run, active]);

  // Esc leaves the full screen (menus and fields keep their own Esc).
  useEffect(() => {
    if (!full) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t?.closest("input, textarea, select, [role=menu]") || document.querySelector("[role=menu]")) return;
      setFull(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full]);

  const patch = (p: Partial<Builder>) => setB((cur) => ({ ...cur, ...p }));
  const pickMeasurement = (m: string) => setB((cur) => ({ ...cur, measurement: m, fields: [], filters: {} }));
  const zoom = (from: number, to: number) => {
    const nb = { ...b, range: "custom", from: msToLocal(from), to: msToLocal(to) };
    setB(nb);
    void run(buildFlux(nb) ?? "");
  };
  const toBuilder = () => {
    setManual(false);
    setText("");
    setEditorKey((k) => k + 1);
  };

  const table = useMemo(() => (result ? (pivot ? pivotFields(asTable(result)) : asTable(result)) : null), [result, pivot]);
  const shownMeas = (measurements ?? []).filter((m) => m.toLowerCase().includes(measFilter.trim().toLowerCase()));

  return (
    <div
      className="flex h-full min-h-0"
      onKeyDown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          void run(flux);
        } else if (e.ctrlKey && e.metaKey && e.key.toLowerCase() === "f") {
          e.preventDefault();
          setFull((f) => !f);
        }
      }}
    >
      {/* Bucket and measurements */}
      <aside className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: side.size }}>
        {side.handle}
        <div className="flex items-center gap-1 border-b border-zinc-200 p-2 dark:border-zinc-800">
          <Database className="size-4 shrink-0 text-zinc-500" />
          <select className="field min-w-0 flex-1 py-1 text-sm" value={b.bucket} onChange={(e) => setB((cur) => ({ ...emptyBuilder(e.target.value), range: cur.range, from: cur.from, to: cur.to, every: cur.every, fn: cur.fn }))} title="Bucket">
            {!buckets && <option value="">caricamento…</option>}
            {buckets?.map((x) => (
              <option key={x.name} value={x.name}>
                {x.name}
                {x.system ? " (sistema)" : ""}
              </option>
            ))}
          </select>
          <HelpButton topic="influxdb" />
        </div>
        <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
          <Search className="size-3.5 shrink-0 text-zinc-400" />
          <input className="min-w-0 flex-1 bg-transparent py-1 text-sm outline-none" placeholder="Cerca measurement" value={measFilter} onChange={(e) => setMeasFilter(e.target.value)} />
          <select className="rounded bg-transparent text-xs text-zinc-500" value={look} onChange={(e) => setLook(e.target.value)} title="Cerca measurement, campi e tag con dati in questo periodo">
            <option value="-1d">1 g</option>
            <option value="-7d">7 g</option>
            <option value="-30d">30 g</option>
            <option value="-365d">1 anno</option>
          </select>
        </div>
        <div className="min-h-0 flex-1 overflow-auto py-1 text-sm">
          {measurements === null && b.bucket && <Loader2 className="m-3 size-4 animate-spin text-zinc-400" />}
          {measurements?.length === 0 && !schemaErr && <p className="p-3 text-xs text-zinc-500">Nessuna measurement con dati nel periodo scelto in alto.</p>}
          {shownMeas.map((m) => (
            <button
              key={m}
              className={`block w-full truncate px-3 py-1 text-left ${m === b.measurement ? "bg-sky-100 font-medium text-sky-900 dark:bg-sky-950 dark:text-sky-200" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
              onClick={() => pickMeasurement(m)}
              title={m}
            >
              {m}
            </button>
          ))}
        </div>
        {schemaErr && <p className="border-t border-zinc-200 p-2 text-xs text-red-700 select-text dark:border-zinc-800 dark:text-red-400">{schemaErr}</p>}
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        {/* Builder */}
        <div className="flex flex-col gap-2 border-b border-zinc-200 p-2 text-xs dark:border-zinc-800">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-zinc-500">Campi</span>
            {!b.measurement && <span className="text-zinc-400">scegli una measurement a sinistra</span>}
            {fields.map((f) => {
              const on = b.fields.includes(f);
              return (
                <button
                  key={f}
                  className={`rounded-full border px-2 py-0.5 ${on ? "border-sky-500 bg-sky-50 text-sky-900 dark:bg-sky-950 dark:text-sky-200" : "border-zinc-300 hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-900"}`}
                  onClick={() => patch({ fields: on ? b.fields.filter((x) => x !== f) : [...b.fields, f] })}
                >
                  {f}
                </button>
              );
            })}
            {b.measurement && fields.length > 0 && !b.fields.length && <span className="text-zinc-400">(tutti)</span>}
          </div>
          {tags.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-zinc-500">Filtri</span>
              {tags.map((t) => (
                <TagFilter key={`${b.measurement}/${t}`} connId={conn.id} b={b} tag={t} look={look} onChange={(vals) => patch({ filters: { ...b.filters, [t]: vals } })} />
              ))}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <select className="field w-auto py-0.5 text-xs" value={b.range} onChange={(e) => patch({ range: e.target.value, ...(e.target.value === "custom" && !b.from ? { from: msToLocal(Date.now() - 86400000), to: "" } : {}) })}>
              {RANGES.map(([v, l]) => (
                <option key={v} value={v}>
                  {l}
                </option>
              ))}
            </select>
            {b.range === "custom" && (
              <>
                <input type="datetime-local" step={1} className="field w-auto py-0.5 text-xs" value={b.from} onChange={(e) => patch({ from: e.target.value })} title="Dal" />
                <span className="text-zinc-500">→</span>
                <input type="datetime-local" step={1} className="field w-auto py-0.5 text-xs" value={b.to} onChange={(e) => patch({ to: e.target.value })} title="Al (vuoto = adesso)" />
              </>
            )}
            <span className="ml-2 text-zinc-500">Aggregazione</span>
            <select className="field w-auto py-0.5 text-xs" value={b.every} onChange={(e) => patch({ every: e.target.value })} title="Un punto per finestra di tempo («automatica»: circa 600 punti nell'intervallo)">
              {EVERY.map(([v, l]) => (
                <option key={v} value={v}>
                  {l}
                </option>
              ))}
            </select>
            {b.every !== "none" && (
              <select className="field w-auto py-0.5 text-xs" value={b.fn} onChange={(e) => patch({ fn: e.target.value as AggFn })}>
                {FNS.map(([v, l]) => (
                  <option key={v} value={v}>
                    {l}
                  </option>
                ))}
              </select>
            )}
            <div className="flex-1" />
            <select className="field w-auto py-0.5 text-xs" value={refresh} onChange={(e) => setRefresh(Number(e.target.value))} title="Riesegue la query da sola">
              <option value={0}>Aggiorna: mai</option>
              <option value={10}>ogni 10 s</option>
              <option value={30}>ogni 30 s</option>
              <option value={60}>ogni minuto</option>
            </select>
            {running ? (
              <button className="btn py-0.5 text-xs" onClick={stop}>
                <Square className="size-3.5" /> Annulla
              </button>
            ) : (
              <button className="btn btn-primary py-0.5 text-xs" onClick={() => void run(flux)} disabled={!flux.trim()} title="Esegui (⌘↵)">
                <Play className="size-3.5" /> Esegui
              </button>
            )}
          </div>
        </div>

        {/* Flux */}
        <div className="relative flex shrink-0 flex-col border-b border-zinc-200 dark:border-zinc-800" style={{ height: editorPane.size }}>
          {editorPane.handle}
          <div className="flex items-center gap-2 px-2 pt-1 text-[11px] text-zinc-500">
            <span>Flux</span>
            {manual ? (
              <>
                <span className="rounded bg-amber-100 px-1 text-amber-800 dark:bg-amber-950 dark:text-amber-300">modificata a mano</span>
                <button className="flex items-center gap-1 underline hover:text-zinc-700 dark:hover:text-zinc-300" onClick={toBuilder} title="Torna alla query del costruttore (le modifiche a mano si perdono)">
                  <RotateCcw className="size-3" /> Ripristina dal costruttore
                </button>
              </>
            ) : (
              <span>generata dal costruttore: modificala pure, è in sola lettura comunque</span>
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-auto text-xs">
            <CodeMirror
              key={editorKey}
              value={flux}
              theme={resolved}
              height="100%"
              className="h-full"
              basicSetup={{ lineNumbers: false, foldGutter: false }}
              extensions={extensions}
              onChange={(v) => {
                if (v === flux) return;
                setText(v);
                setManual(true);
              }}
            />
          </div>
        </div>

        {/* Results (over the whole window in full screen) */}
        <div className={full ? "fixed inset-0 z-40 flex flex-col bg-white dark:bg-zinc-950" : "flex min-h-0 flex-1 flex-col"}>
        <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
          {full && (
            <span className="truncate font-medium" title={flux}>
              {manual ? "Flux modificata a mano" : `${b.measurement || "—"} · ${b.range === "custom" ? `${b.from.replace("T", " ")} → ${b.to ? b.to.replace("T", " ") : "adesso"}` : (RANGES.find(([v]) => v === b.range)?.[1] ?? b.range)}`}
            </span>
          )}
          <div className="flex overflow-hidden rounded border border-zinc-200 dark:border-zinc-700">
            <button className={`flex items-center gap-1 px-2 py-0.5 ${tab === "chart" ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setTab("chart")}>
              <BarChart3 className="size-3.5" /> Grafico
            </button>
            <button className={`flex items-center gap-1 px-2 py-0.5 ${tab === "table" ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setTab("table")}>
              <Table2 className="size-3.5" /> Tabella
            </button>
          </div>
          {tab === "table" && (
            <label className="flex cursor-pointer items-center gap-1" title="Una riga per istante e combinazione di tag, una colonna per campo">
              <input type="checkbox" checked={pivot} onChange={(e) => setPivot(e.target.checked)} /> Campi in colonne
            </label>
          )}
          {tab === "chart" && !manual && result && <span className="text-zinc-400">trascina sul grafico per ingrandire un intervallo</span>}
          <div className="flex-1" />
          {running && <Loader2 className="size-3.5 animate-spin text-zinc-400" />}
          {refresh > 0 && <RefreshCw className="size-3.5 text-zinc-400" />}
          {result && (
            <span className="text-zinc-500">
              {result.rows.length.toLocaleString("it")} righe · {result.series.length} serie · {result.elapsedMs} ms
            </span>
          )}
          {full &&
            (running ? (
              <button className="btn py-0.5 text-xs" onClick={stop}>
                <Square className="size-3.5" /> Annulla
              </button>
            ) : (
              <button className="btn py-0.5 text-xs" onClick={() => void run(flux)} disabled={!flux.trim()} title="Esegui di nuovo (⌘↵)">
                <Play className="size-3.5" /> Esegui
              </button>
            ))}
          <button className="rounded p-0.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setFull(!full)} title={full ? "Riduci (Esc)" : "Schermo intero (⌃⌘F)"}>
            {full ? <Minimize2 className="size-4" /> : <Maximize2 className="size-4" />}
          </button>
        </div>
        {result?.truncated && (
          <p className="bg-amber-50 px-3 py-1 text-xs text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
            Risultato troncato a {MAX_ROWS.toLocaleString("it")} righe: restringi l'intervallo, aggiungi filtri o usa un'aggregazione.
          </p>
        )}
        {error && (
          <div className="flex items-start gap-2 bg-red-50 px-3 py-2 font-mono text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">
            <span className="flex-1">{error}</span>
            <button onClick={() => setError(null)} title="Chiudi">
              <X className="size-3.5" />
            </button>
          </div>
        )}
        <div ref={bodyRef} className="min-h-0 flex-1 overflow-auto">
          {!result && !error && <p className="p-4 text-sm text-zinc-500">{flux.trim() ? "Premi Esegui (⌘↵) per vedere i dati." : "Scegli bucket e measurement, poi Esegui."}</p>}
          {result && tab === "chart" && <InfluxChart result={result} onZoom={manual ? undefined : zoom} fillHeight={full ? bodyH : undefined} />}
          {table && tab === "table" && (
            <div className="h-full p-2">
              <ResultGrid result={table} toolbar widthKey={`influx:${conn.id}`} />
            </div>
          )}
        </div>
        </div>
      </div>
    </div>
  );
}

/** A tag filter: the chosen values, picked from the ones present (narrowed by the other filters). */
function TagFilter({ connId, b, tag, look, onChange }: { connId: string; b: Builder; tag: string; look: string; onChange: (vals: string[]) => void }) {
  const [open, setOpen] = useState(false);
  const [values, setValues] = useState<string[] | null>(null);
  const [q, setQ] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const chosen = b.filters[tag] ?? [];
  const others = JSON.stringify(Object.entries(b.filters).filter(([k, v]) => k !== tag && v.length));

  useEffect(() => {
    if (!open) return;
    setValues(null);
    setErr(null);
    influxApi.schema(connId, { what: "tagValues", bucket: b.bucket, measurement: b.measurement, tag, start: look, filters: JSON.parse(others) }).then(setValues, (e) => setErr(errMsg(e)));
  }, [open, connId, b.bucket, b.measurement, tag, look, others]);

  useEffect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("pointerdown", close);
    return () => window.removeEventListener("pointerdown", close);
  }, [open]);

  const shown = (values ?? []).filter((v) => v.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <div ref={box} className="relative">
      <button
        className={`flex items-center gap-1 rounded border px-2 py-0.5 ${chosen.length ? "border-sky-500 bg-sky-50 text-sky-900 dark:bg-sky-950 dark:text-sky-200" : "border-zinc-300 hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-900"}`}
        onClick={() => setOpen((o) => !o)}
        title={chosen.length ? chosen.join(", ") : "Tutti i valori"}
      >
        {tag}
        {chosen.length > 0 && <span className="font-medium">= {chosen.length === 1 ? chosen[0] : `${chosen.length} valori`}</span>}
        <ChevronDown className="size-3" />
      </button>
      {open && (
        <div className="absolute top-full left-0 z-30 mt-1 flex max-h-80 w-64 flex-col rounded-md border border-zinc-200 bg-white shadow-lg dark:border-zinc-700 dark:bg-zinc-900">
          <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 dark:border-zinc-700">
            <Search className="size-3.5 text-zinc-400" />
            <input autoFocus className="min-w-0 flex-1 bg-transparent py-0.5 outline-none" placeholder={`Cerca ${tag}`} value={q} onChange={(e) => setQ(e.target.value)} />
            {chosen.length > 0 && (
              <button className="text-zinc-500 underline" onClick={() => onChange([])}>
                tutti
              </button>
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-auto py-1">
            {!values && !err && <Loader2 className="m-2 size-4 animate-spin text-zinc-400" />}
            {err && <p className="p-2 text-red-700 select-text dark:text-red-400">{err}</p>}
            {values?.length === 0 && <p className="p-2 text-zinc-500">Nessun valore con questi filtri.</p>}
            {shown.map((v) => {
              const on = chosen.includes(v);
              return (
                <button key={v} className="flex w-full items-center gap-2 px-2 py-0.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => onChange(on ? chosen.filter((x) => x !== v) : [...chosen, v])}>
                  <span className={`flex size-3.5 shrink-0 items-center justify-center rounded-sm border ${on ? "border-sky-600 bg-sky-600 text-white" : "border-zinc-400"}`}>{on && <Check className="size-3" />}</span>
                  <span className="truncate">{v || "(vuoto)"}</span>
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

/** Height of an element, kept up to date. */
function useHeight<T extends HTMLElement>(): [React.RefObject<T | null>, number] {
  const ref = useRef<T>(null);
  const [h, setH] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setH(el.clientHeight));
    ro.observe(el);
    setH(el.clientHeight);
    return () => ro.disconnect();
  }, []);
  return [ref, h];
}
