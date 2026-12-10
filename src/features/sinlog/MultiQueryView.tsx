import { MySQL, PostgreSQL, sql } from "@codemirror/lang-sql";
import CodeMirror from "@uiw/react-codemirror";
import { Loader2, Play } from "lucide-react";
import { useEffect, useState } from "react";
import { errMsg, sinlogApi, toolsApi, type ConnectionConfig, type PerConnection, type ResultSet, type SavedQuery } from "../../lib/api";
import { formDialog } from "../../lib/dialog";
import { useTheme } from "../../lib/theme";
import { ResultGrid } from "../sql/ResultGrid";
import { ConnectionPicker } from "./ConnectionPicker";
import { HelpButton } from "../help/HelpButton";

/** Same read-only query on many customers, results merged with a "cliente" column. */
export function MultiQueryView({ connections }: { connections: ConnectionConfig[] }) {
  const colorTheme = useTheme().resolved;
  const sqlConns = connections.filter((c) => c.kind === "mysql" || c.kind === "postgres" || c.kind === "sqlite");
  const [picked, setPicked] = useState<Set<string>>(() => new Set(sqlConns.filter((c) => c.tags.includes("sinlog")).map((c) => c.id)));
  const [text, setText] = useState("SELECT COUNT(*) AS falliti, MAX(failed_at) AS ultimo FROM failed_jobs");
  const [limit, setLimit] = useState(1000);
  const [running, setRunning] = useState(false);
  const [res, setRes] = useState<{ result: ResultSet; perConnection: PerConnection[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedQuery[]>([]);
  const loadSaved = () => toolsApi.savedList(null).then((s) => setSaved(s.filter((q) => !q.connId)), () => {});
  useEffect(() => {
    loadSaved();
  }, []);
  const save = async () => {
    const f = await formDialog({ title: "Salva query (tutte le connessioni)", body: text.slice(0, 300), fields: [{ name: "name", label: "Nome" }], confirmLabel: "Salva" });
    if (!f?.name.trim()) return;
    await toolsApi.savedUpsert({ id: "", connId: null, name: f.name.trim(), sql: text });
    loadSaved();
  };
  const pgOnly = [...picked].every((id) => sqlConns.find((c) => c.id === id)?.kind === "postgres");

  const run = async () => {
    setRunning(true);
    setError(null);
    try {
      setRes(await sinlogApi.multiQuery([...picked], text, limit));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setRunning(false);
    }
  };

  const failed = res?.perConnection.filter((p) => p.error) ?? [];

  return (
    <div className="flex h-full min-h-0">
      <div className="w-72 shrink-0 border-r border-zinc-200 dark:border-zinc-800">
        <ConnectionPicker connections={sqlConns} value={picked} onChange={setPicked} />
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
          <button className="btn btn-primary shrink-0 px-2 py-1 text-xs whitespace-nowrap" disabled={running || !picked.size || !text.trim()} onClick={run}>
            {running ? <Loader2 className="size-3.5 animate-spin" /> : <Play className="size-3.5" />} Esegui su {picked.size}
          </button>
          <select
            className="field w-48 py-1 text-xs"
            value=""
            onChange={(e) => {
              const q = saved.find((s) => s.id === e.target.value);
              if (q) setText(q.sql);
            }}
            title="Query salvate per tutte le connessioni"
          >
            <option value="">Query salvate ({saved.length})…</option>
            {saved.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
          <button className="btn px-2 py-1 text-xs" onClick={save} disabled={!text.trim()}>
            Salva
          </button>
          <select className="field w-auto py-1 text-xs" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
            {[100, 1000, 10000].map((n) => (
              <option key={n} value={n}>
                max {n.toLocaleString("it")} per cliente
              </option>
            ))}
          </select>
          <span className="min-w-0 truncate text-xs text-zinc-500" title="Solo letture: ogni query gira in una transazione READ ONLY, sul database predefinito di ciascuna connessione (4 alla volta).">
            Solo letture: ogni query gira in una transazione READ ONLY, sul database predefinito di ciascuna connessione (4 alla volta).
          </span>
          <HelpButton className="ml-auto" topic="multi-cliente#query-multi-server" />
        </div>
        <div className="h-40 shrink-0 overflow-hidden border-b border-zinc-200 dark:border-zinc-800">
          <CodeMirror
            value={text}
            height="160px"
            theme={colorTheme}
            extensions={[sql({ dialect: pgOnly ? PostgreSQL : MySQL })]}
            onChange={setText}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                run();
              }
            }}
          />
        </div>
        {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
        {res && (
          <div className="flex flex-wrap gap-x-3 gap-y-1 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
            <span className="text-zinc-500">
              {res.perConnection.length - failed.length}/{res.perConnection.length} ok
            </span>
            {res.perConnection.map((p) => (
              <span key={p.id} className={p.error ? "text-red-600" : "text-zinc-500"} title={p.error ?? `${p.rows} righe in ${p.elapsedMs} ms`}>
                {p.name}: {p.error ? "errore" : `${p.rows}${p.truncated ? "+" : ""}`}
              </span>
            ))}
          </div>
        )}
        {failed.length > 0 && (
          <div className="max-h-28 overflow-auto bg-red-50 px-3 py-1.5 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">
            {failed.map((p) => (
              <div key={p.id}>
                <b>{p.name}</b>: {p.error}
              </div>
            ))}
          </div>
        )}
        <div className="min-h-0 flex-1">{res && <ResultGrid result={res.result} toolbar />}</div>
      </div>
    </div>
  );
}
