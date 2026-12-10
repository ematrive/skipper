/**
 * «Info» tab of a table: size, dates, auto-increment headroom, indexes and their use,
 * activity since the server started, most recent rows (with rows per day).
 */
import { AlertTriangle, Hash, Loader2, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { errMsg, formatWhen, sqlApi, type ConnectionConfig, type RecentValue, type TableStats } from "../../lib/api";
import { fmtSize } from "../../lib/jobs";
import { useAutoCountMB } from "../../lib/prefs";

const num = (n: number | null | undefined) => (n == null ? "—" : n.toLocaleString("it"));
const size = (n: number | null | undefined) => (n == null ? "—" : fmtSize(n));

/** "3 giorni fa", "2 ore fa"… */
export function ago(when: string | null | undefined): string {
  if (!when) return "";
  const t = new Date(when.replace(" ", "T")).getTime();
  if (Number.isNaN(t)) return "";
  const s = Math.round((Date.now() - t) / 1000);
  if (s < 0) return "nel futuro";
  if (s < 90) return "adesso";
  const m = Math.round(s / 60);
  if (m < 90) return `${m} minuti fa`;
  const h = Math.round(m / 60);
  if (h < 36) return `${h} ore fa`;
  const d = Math.round(h / 24);
  if (d < 60) return `${d} giorni fa`;
  const mo = Math.round(d / 30);
  return mo < 24 ? `${mo} mesi fa` : `${Math.round(d / 365)} anni fa`;
}

const when = (v: string | null | undefined) =>
  v ? (
    <>
      {formatWhen(v.replace(" ", "T"))} <span className="text-zinc-400">· {ago(v)}</span>
    </>
  ) : (
    <span className="text-zinc-400">—</span>
  );

function Card({ title, children, className = "" }: { title: string; children: ReactNode; className?: string }) {
  return (
    <section className={`rounded-lg border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900 ${className}`}>
      <h3 className="mb-2 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">{title}</h3>
      {children}
    </section>
  );
}

function Row({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <div className="flex gap-3 py-0.5" title={hint}>
      <span className="w-36 shrink-0 text-zinc-500">{label}</span>
      <span className="min-w-0 flex-1 select-text">{children}</span>
    </div>
  );
}

/** Rows per day, last 30 days: simple bars (inline SVG). */
function DailyChart({ data }: { data: [string, number][] }) {
  const days: { d: string; n: number }[] = [];
  const map = new Map(data.map(([d, n]) => [d.slice(0, 10), n]));
  for (let i = 29; i >= 0; i--) {
    const d = new Date(Date.now() - i * 86400_000);
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    days.push({ d: key, n: map.get(key) ?? 0 });
  }
  const max = Math.max(1, ...days.map((x) => x.n));
  const total = days.reduce((a, x) => a + x.n, 0);
  return (
    <div>
      <svg viewBox="0 0 300 64" className="h-16 w-full" preserveAspectRatio="none" role="img" aria-label="Righe create al giorno, ultimi 30 giorni">
        {days.map((x, i) => (
          <rect key={x.d} x={i * 10 + 1} width={8} y={64 - Math.max(x.n ? 2 : 0, (x.n / max) * 62)} height={Math.max(x.n ? 2 : 0, (x.n / max) * 62)} className="fill-sky-500">
            <title>{`${x.d}: ${x.n.toLocaleString("it")} righe`}</title>
          </rect>
        ))}
      </svg>
      <div className="flex justify-between text-[10px] text-zinc-400">
        <span>30 giorni fa</span>
        <span>
          {total.toLocaleString("it")} righe · max {max.toLocaleString("it")}/giorno
        </span>
        <span>oggi</span>
      </div>
    </div>
  );
}

export function TableInfoView({ conn, schema, table, count, onCount }: { conn: ConnectionConfig; schema: string; table: string; count: string | null; onCount: () => void }) {
  const [mb, setMb] = useAutoCountMB();
  const [info, setInfo] = useState<TableStats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [daily, setDaily] = useState<{ column: string; data: [string, number][] } | null>(null);
  const [dailyBusy, setDailyBusy] = useState(false);

  const load = useCallback(
    async (force = false) => {
      setLoading(true);
      setError(null);
      try {
        setInfo(await sqlApi.tableInfo(conn.id, schema, table, mb * 1024 * 1024, force));
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setLoading(false);
      }
    },
    [conn.id, schema, table, mb],
  );
  useEffect(() => {
    load();
  }, [load]);

  const small = conn.kind === "sqlite" || (info?.size?.total != null && info.size.total <= mb * 1024 * 1024);
  // Rows per day on the creation column, when it is cheap (indexed, or a small table).
  const createdCol: RecentValue | undefined = info?.recent?.dates.find((d) => /^(created_?at|data_creazione)$/i.test(d.column));
  const loadDaily = useCallback(
    async (column: string) => {
      setDailyBusy(true);
      try {
        setDaily({ column, data: await sqlApi.tableDailyCounts(conn.id, schema, table, column) });
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setDailyBusy(false);
      }
    },
    [conn.id, schema, table],
  );
  useEffect(() => {
    setDaily(null);
    if (createdCol && (createdCol.indexed || small)) loadDaily(createdCol.column);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [info]);

  if (!info) {
    return (
      <div className="flex h-full items-center justify-center text-zinc-500">
        {error ? <p className="max-w-lg rounded bg-red-50 p-3 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p> : <Loader2 className="size-5 animate-spin" />}
      </div>
    );
  }

  const g = info.general;
  const sz = info.size;
  const ai = info.autoIncrement;
  const act = info.activity;
  const started = info.uptimeSecs != null ? new Date(Date.now() - info.uptimeSecs * 1000).toISOString() : null;
  const tips: string[] = [];
  const frag = sz?.free != null && sz.total ? sz.free / (sz.total + sz.free) : 0;
  if (frag > 0.2 && (sz?.free ?? 0) > 10 * 1024 * 1024)
    tips.push(`${Math.round(frag * 100)}% dello spazio allocato è libero (${size(sz?.free)}): OPTIMIZE TABLE lo recupererebbe (blocca la tabella mentre gira).`);
  const deadPct = act?.deadRows != null && act.liveRows ? act.deadRows / (act.liveRows + act.deadRows) : 0;
  if (deadPct > 0.2 && (act?.deadRows ?? 0) > 10_000) tips.push(`${Math.round(deadPct * 100)}% di righe morte: un VACUUM (o l'autovacuum) libererebbe spazio.`);
  if (ai && ai.pct >= 50) tips.push(`L'auto-increment di ${ai.column} ha usato il ${ai.pct}% del massimo di ${ai.dataType}: valuta il passaggio a un tipo più grande.`);
  const unused = (info.indexes ?? []).filter((i) => !i.primary && !i.unique && i.uses === 0);
  if (unused.length) tips.push(`Indici mai usati dal riavvio del server: ${unused.map((i) => i.name).join(", ")}. Se il server gira da abbastanza tempo, forse non servono.`);
  const parts = [
    { label: "dati", v: sz?.data ?? 0, cls: "bg-sky-500" },
    { label: "indici", v: sz?.index ?? 0, cls: "bg-violet-500" },
    { label: "toast", v: sz?.toast ?? 0, cls: "bg-teal-500" },
    { label: "libero", v: sz?.free ?? 0, cls: "bg-zinc-300 dark:bg-zinc-600" },
  ].filter((p) => p.v > 0);
  const partsTotal = parts.reduce((a, p) => a + p.v, 0);

  return (
    <div className="h-full overflow-auto bg-zinc-50 p-3 dark:bg-zinc-950">
      <div className="mb-3 flex items-center gap-2">
        <h2 className="font-mono font-semibold">{table}</h2>
        {g?.comment && <span className="truncate text-zinc-500">— {g.comment}</span>}
        <div className="flex-1" />
        {loading && <Loader2 className="size-4 animate-spin" />}
        <button className="btn px-2 py-1 text-xs" onClick={() => load()} title="Ricarica">
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      {error && <p className="mb-3 rounded bg-red-50 p-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(360px,1fr))]">
        <Card title="Riepilogo">
          <Row label="Righe">
            {count !== null ? (
              <b>{Number(count).toLocaleString("it")}</b>
            ) : (
              <>
                ~{num(sz?.rowsEstimate)} <span className="text-zinc-400">(stima)</span>{" "}
                <button className="ml-1 text-xs text-sky-600 hover:underline" onClick={onCount}>
                  <Hash className="inline size-3" /> conta
                </button>
              </>
            )}
          </Row>
          <Row label="Peso totale">
            <b>{size(sz?.total)}</b>
            {sz?.avgRow ? <span className="text-zinc-400"> · ~{size(sz.avgRow)} a riga</span> : null}
          </Row>
          {partsTotal > 0 && (
            <div className="my-1.5">
              <div className="flex h-2 overflow-hidden rounded">
                {parts.map((p) => (
                  <div key={p.label} className={p.cls} style={{ width: `${(p.v / partsTotal) * 100}%` }} title={`${p.label}: ${size(p.v)}`} />
                ))}
              </div>
              <div className="mt-1 flex flex-wrap gap-x-3 text-[11px] text-zinc-500">
                {parts.map((p) => (
                  <span key={p.label} className="flex items-center gap-1">
                    <span className={`inline-block size-2 rounded-sm ${p.cls}`} /> {p.label} {size(p.v)}
                  </span>
                ))}
              </div>
            </div>
          )}
          {(conn.kind === "mysql" || conn.kind === "mssql" || conn.kind === "oracle") && <Row label="Creata">{when(g?.created)}</Row>}
          {conn.kind === "mysql" && (
            <Row label="Ultima modifica" hint="UPDATE_TIME: con InnoDB si azzera al riavvio del server e non tiene conto di tutte le scritture">
              {when(g?.updated)}
            </Row>
          )}
          {(conn.kind === "mssql" || conn.kind === "oracle") && (
            <Row label="Struttura modificata" hint="Ultimo ALTER / DDL sulla tabella (non le scritture sui dati)">
              {when(g?.updated)}
            </Row>
          )}
          {conn.kind !== "sqlite" && <Row label="Statistiche aggiornate">{when(g?.analyzed)}</Row>}
          {g?.engine && (
            <Row label={conn.kind === "mysql" ? "Motore" : "Archiviazione"}>
              {g.engine}
              {g.rowFormat ? ` · ${g.rowFormat}` : ""}
              {g.partitioned ? " · partizionata" : ""}
            </Row>
          )}
          {g?.collation && <Row label="Collation">{g.collation}</Row>}
          <Row label="Conteggio automatico" hint="Sotto questa dimensione il numero di righe viene contato da solo (anche con i filtri). 0 = mai.">
            sotto{" "}
            <input
              type="number"
              min={0}
              className="field inline w-16 py-0 text-xs"
              value={mb}
              onChange={(e) => setMb(Number(e.target.value))}
            />{" "}
            MB {small ? <span className="text-emerald-600">· attivo per questa tabella</span> : <span className="text-zinc-400">· non per questa tabella</span>}
          </Row>
        </Card>

        {ai && (
          <Card title="Auto-increment">
            <Row label="Colonna">
              <span className="font-mono">{ai.column}</span> <span className="text-zinc-400">{ai.dataType}</span>
            </Row>
            <Row label={conn.kind === "postgres" || conn.kind === "mssql" || conn.kind === "oracle" ? "Ultimo valore" : "Prossimo valore"}>{BigInt(ai.current).toLocaleString("it")}</Row>
            <Row label="Massimo del tipo">{BigInt(ai.max).toLocaleString("it")}</Row>
            <div className="mt-2 h-2 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
              <div className={`h-full ${ai.pct >= 80 ? "bg-red-500" : ai.pct >= 50 ? "bg-amber-500" : "bg-emerald-500"}`} style={{ width: `${Math.max(ai.pct, 0.5)}%` }} />
            </div>
            <p className={`mt-1 text-xs ${ai.pct >= 80 ? "text-red-600" : ai.pct >= 50 ? "text-amber-600" : "text-zinc-500"}`}>{ai.pct.toLocaleString("it")}% usato</p>
          </Card>
        )}

        <Card title="Dati recenti">
          {info.recent?.maxKey && (
            <Row label={`Ultimo ${info.recent.maxKey.column}`}>
              <span className="font-mono">{info.recent.maxKey.value ?? "—"}</span>
            </Row>
          )}
          {info.recent?.dates.map((d) => (
            <Row key={d.column} label={`Ultimo ${d.column}`} hint={d.epoch ? "Intero con timestamp Unix, mostrato come data" : undefined}>
              {when(d.value)}
            </Row>
          ))}
          {!!info.recent?.skipped.length && (
            <p className="mt-1 text-xs text-zinc-500">
              {info.recent.skipped.join(", ")}: non indicizzat{info.recent.skipped.length > 1 ? "e" : "a"} su una tabella grande, non letto per non rallentare il server.{" "}
              <button className="text-sky-600 hover:underline" onClick={() => load(true)}>
                calcola comunque
              </button>
            </p>
          )}
          {createdCol && (
            <div className="mt-2">
              <div className="mb-1 text-xs text-zinc-500">Righe create al giorno ({createdCol.column}), ultimi 30 giorni</div>
              {daily ? (
                <DailyChart data={daily.data} />
              ) : dailyBusy ? (
                <Loader2 className="size-4 animate-spin" />
              ) : (
                <button className="btn px-2 py-1 text-xs" onClick={() => loadDaily(createdCol.column)} title="La colonna non è indicizzata: su una tabella grande può essere lento">
                  Calcola
                </button>
              )}
            </div>
          )}
          {!info.recent?.maxKey && !info.recent?.dates.length && !info.recent?.skipped.length && <p className="text-zinc-400">Nessuna colonna id / created_at / updated_at.</p>}
        </Card>

        {act && (
          <Card title={`Attività${started ? ` dal riavvio (${formatWhen(started)})` : " dal riavvio del server"}`}>
            {act.reads != null && <Row label="Righe lette">{num(act.reads)}</Row>}
            {act.fullScanReads != null && (
              <Row label="… senza indice" hint="Righe lette con scansione completa della tabella: se sono tante, forse manca un indice">
                {num(act.fullScanReads)}
                {act.reads ? <span className="text-zinc-400"> ({Math.round(((act.fullScanReads ?? 0) / Math.max(1, act.reads)) * 100)}%)</span> : null}
              </Row>
            )}
            {act.seqScans != null && (
              <Row label="Scansioni" hint="Sequenziali (tutta la tabella) / con indice">
                {num(act.seqScans)} complete · {num(act.idxScans)} con indice
              </Row>
            )}
            <Row label="Inserimenti">{num(act.inserts)}</Row>
            <Row label="Modifiche">{num(act.updates)}</Row>
            <Row label="Cancellazioni">{num(act.deletes)}</Row>
            {act.deadRows != null && (
              <Row label="Righe morte" hint="Versioni vecchie non ancora ripulite dal VACUUM">
                {num(act.deadRows)} <span className="text-zinc-400">su {num(act.liveRows)} vive</span>
              </Row>
            )}
            {(act.lastVacuum || act.lastAutovacuum) && <Row label="Ultimo vacuum">{when(act.lastAutovacuum && (!act.lastVacuum || act.lastAutovacuum > act.lastVacuum) ? act.lastAutovacuum : act.lastVacuum)}</Row>}
          </Card>
        )}

        {info.indexes && (
          <Card title="Indici" className="[grid-column:1/-1]">
            <table className="w-full text-left text-xs">
              <thead className="text-zinc-500">
                <tr>
                  <th className="py-1 pr-3 font-medium">Nome</th>
                  <th className="pr-3 font-medium">Colonne</th>
                  <th className="pr-3 text-right font-medium">Dimensione</th>
                  {(conn.kind === "mysql" || conn.kind === "oracle") && <th className="pr-3 text-right font-medium" title="Valori distinti stimati">Cardinalità</th>}
                  {conn.kind !== "sqlite" && conn.kind !== "oracle" && <th className="text-right font-medium" title="Utilizzi dal riavvio del server">Utilizzi</th>}
                </tr>
              </thead>
              <tbody>
                {info.indexes.map((i) => (
                  <tr key={i.name} className="border-t border-zinc-100 dark:border-zinc-800">
                    <td className="py-1 pr-3 font-mono">
                      {i.name}
                      {i.primary ? <span className="ml-1 rounded bg-amber-100 px-1 text-[10px] text-amber-800 dark:bg-amber-900/50 dark:text-amber-300">primaria</span> : i.unique ? <span className="ml-1 rounded bg-zinc-100 px-1 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300">unica</span> : null}
                      {!i.primary && !i.unique && i.uses === 0 && <span className="ml-1 rounded bg-red-100 px-1 text-[10px] text-red-700 dark:bg-red-950 dark:text-red-300">mai usato</span>}
                    </td>
                    <td className="pr-3 font-mono">{i.columns.join(", ")}</td>
                    <td className="pr-3 text-right tabular-nums">{size(i.size)}</td>
                    {(conn.kind === "mysql" || conn.kind === "oracle") && <td className="pr-3 text-right tabular-nums">{num(i.cardinality)}</td>}
                    {conn.kind !== "sqlite" && conn.kind !== "oracle" && <td className="text-right tabular-nums">{num(i.uses)}</td>}
                  </tr>
                ))}
              </tbody>
            </table>
          </Card>
        )}

        {(tips.length > 0 || info.notes.length > 0) && (
          <Card title="Suggerimenti e note" className="[grid-column:1/-1]">
            {tips.map((t) => (
              <p key={t} className="mb-1 flex gap-2 text-amber-700 dark:text-amber-400">
                <AlertTriangle className="mt-0.5 size-3.5 shrink-0" /> {t}
              </p>
            ))}
            {info.notes.map((n) => (
              <p key={n} className="mb-1 text-xs text-zinc-500">
                · {n}
              </p>
            ))}
          </Card>
        )}
      </div>
    </div>
  );
}
