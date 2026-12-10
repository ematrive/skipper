import { Copy, GitCompare, Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { serverPrefix, errMsg, sinlogApi, sqlApi, withHostKeyPrompt, type ConnectionConfig, type SchemaDiff } from "../../lib/api";
import { HelpButton } from "../help/HelpButton";

function Side({ label, connections, id, setId, schema, setSchema }: {
  label: string;
  connections: ConnectionConfig[];
  id: string;
  setId: (v: string) => void;
  schema: string;
  setSchema: (v: string) => void;
}) {
  const [schemas, setSchemas] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!id) return;
    setError(null);
    withHostKeyPrompt(() => sqlApi.listSchemas(id)).then(
      (s) => {
        setSchemas(s.schemas);
        const c = connections.find((x) => x.id === id);
        const pref = c?.kind === "mysql" ? c.database : s.current;
        setSchema(pref && s.schemas.includes(pref) ? pref : (s.schemas[0] ?? ""));
      },
      (e) => setError(errMsg(e)),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  return (
    <div className="flex items-end gap-2">
      <label>
        <span className="label">{label}</span>
        <select className="field w-64" value={id} onChange={(e) => setId(e.target.value)}>
          <option value="">—</option>
          {connections.map((c) => (
            <option key={c.id} value={c.id}>
              {serverPrefix(c)}
              {c.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        <span className="label">Schema</span>
        <select className="field w-48" value={schema} onChange={(e) => setSchema(e.target.value)} disabled={!schemas.length}>
          {schemas.map((s) => (
            <option key={s}>{s}</option>
          ))}
        </select>
      </label>
      {error && <span className="max-w-xs truncate text-xs text-red-600" title={error}>{error}</span>}
    </div>
  );
}

const CHANGE: Record<string, string> = { missing: "manca in B", extra: "solo in B", changed: "diversa" };

export function SchemaDiffView({ connections }: { connections: ConnectionConfig[] }) {
  const conns = connections.filter((c) => c.kind === "mysql" || c.kind === "postgres");
  const [a, setA] = useState("");
  const [b, setB] = useState("");
  const [sa, setSa] = useState("");
  const [sb, setSb] = useState("");
  const [diff, setDiff] = useState<SchemaDiff | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const run = async () => {
    setRunning(true);
    setError(null);
    try {
      setDiff(await sinlogApi.schemaDiff(a, sa, b, sb));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setRunning(false);
    }
  };
  const col = (c: { dataType: string; nullable: boolean; default: string | null } | null) =>
    c ? `${c.dataType}${c.nullable ? "" : " NOT NULL"}${c.default != null ? ` DEFAULT ${c.default}` : ""}` : "—";

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-end gap-4 border-b border-zinc-200 p-3 dark:border-zinc-800">
        <Side label="A (riferimento)" connections={conns} id={a} setId={setA} schema={sa} setSchema={setSa} />
        <Side label="B (da confrontare)" connections={conns} id={b} setId={setB} schema={sb} setSchema={setSb} />
        <button className="btn btn-primary" disabled={!a || !b || !sa || !sb || running} onClick={run}>
          {running ? <Loader2 className="size-4 animate-spin" /> : <GitCompare className="size-4" />} Confronta
        </button>
        <HelpButton topic="multi-cliente#confronto-schemi" />
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {diff && (
        <div className="grid min-h-0 flex-1 grid-cols-[1fr_420px]">
          <div className="overflow-auto p-3">
            <p className="mb-3 text-zinc-600 dark:text-zinc-300">
              {diff.identical} tabelle identiche · {diff.changed.length} diverse · {diff.onlyInA.length} solo in A · {diff.onlyInB.length} solo in B
            </p>
            {diff.onlyInA.length > 0 && (
              <p className="mb-2">
                <b>Solo in A:</b> <span className="font-mono text-red-600">{diff.onlyInA.join(", ")}</span>
              </p>
            )}
            {diff.onlyInB.length > 0 && (
              <p className="mb-3">
                <b>Solo in B:</b> <span className="font-mono text-amber-600">{diff.onlyInB.join(", ")}</span>
              </p>
            )}
            {diff.changed.map((t) => (
              <div key={t.table} className="mb-4">
                <h3 className="mb-1 font-mono font-semibold">{t.table}</h3>
                <table className="w-full text-left text-xs">
                  <tbody>
                    {t.columns.map((c) => (
                      <tr key={c.column} className="border-b border-zinc-100 dark:border-zinc-800">
                        <td className="w-48 py-0.5 font-mono">{c.column}</td>
                        <td className={`w-24 ${c.change === "missing" ? "text-red-600" : c.change === "extra" ? "text-amber-600" : "text-sky-600"}`}>{CHANGE[c.change]}</td>
                        <td className="font-mono">A: {col(c.a)}</td>
                        <td className="font-mono">B: {col(c.b)}</td>
                      </tr>
                    ))}
                    {t.indexes.map((i) => (
                      <tr key={i.index} className="border-b border-zinc-100 text-zinc-500 dark:border-zinc-800">
                        <td className="py-0.5 font-mono">indice {i.index}</td>
                        <td>{CHANGE[i.change]}</td>
                        <td className="font-mono">A: {i.a ?? "—"}</td>
                        <td className="font-mono">B: {i.b ?? "—"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
            {!diff.changed.length && !diff.onlyInA.length && !diff.onlyInB.length && <p className="text-emerald-600">Gli schemi coincidono.</p>}
          </div>
          <div className="flex min-h-0 flex-col border-l border-zinc-200 dark:border-zinc-800">
            <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
              <span className="font-semibold">Script suggerito per B</span>
              <button className="btn ml-auto px-2 py-1 text-xs" onClick={() => navigator.clipboard.writeText(diff.script)}>
                <Copy className="size-3.5" /> Copia
              </button>
            </div>
            <p className="px-3 py-1 text-xs text-zinc-500">Solo testo, non viene eseguito: rivedilo e lancialo dall'editor SQL di B.</p>
            <pre className="min-h-0 flex-1 overflow-auto p-3 font-mono text-[11px] whitespace-pre-wrap select-text">{diff.script || "-- nessuna modifica"}</pre>
          </div>
        </div>
      )}
    </div>
  );
}
