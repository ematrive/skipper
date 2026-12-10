import { invoke } from "@tauri-apps/api/core";
import { CircleCheck, CircleX, Clock, ListChecks, Loader2, Play, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { errMsg, type ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { fillParams, params } from "../../lib/cmdParams";
import { HelpButton } from "../help/HelpButton";
import { QUICK_EXAMPLES, termApi, type QuickCommand } from "../terminal/termApi";
import { openProcedure, procApi } from "../procedures/procApi";
import { MULTICMD_EVENT, takeMultiCommand } from "./multiCmdNav";
import { formDialog } from "../../lib/dialog";
import { ConnectionPicker } from "./ConnectionPicker";

interface ExecResult {
  id: string;
  name: string;
  command: string;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
  elapsedMs: number;
  error: string | null;
}

const ok = (r: ExecResult) => !r.error && r.exitCode === 0;

/** The same shell command on the servers of many customers, read the outputs side by side. */
export function MultiCommandView({ connections }: { connections: ConnectionConfig[] }) {
  const sshConns = connections.filter((c) => c.ssh && c.kind !== "s3");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [cmd, setCmd] = useState("df -h /");
  const [values, setValues] = useState<Record<string, string>>({});
  const [timeout, setTimeoutSecs] = useState(60);
  const [quick, setQuick] = useState<QuickCommand[]>([]);
  const [running, setRunning] = useState(false);
  const [results, setResults] = useState<ExecResult[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<Set<string>>(new Set());
  // A command sent from Comandi rapidi («Esegui su più server…»).
  useEffect(() => {
    const take = () => {
      const c = takeMultiCommand();
      if (c) setCmd(c);
    };
    take();
    window.addEventListener(MULTICMD_EVENT, take);
    return () => window.removeEventListener(MULTICMD_EVENT, take);
  }, []);
  /** «Salva come procedura»: a one-step draft (each {{nome}} becomes a field of the form), opened in Procedure. */
  const saveAsProcedure = async () => {
    const v = await formDialog({
      title: "Salva come procedura",
      body: "Diventa una bozza di procedura di un passo, solo su questo Mac finché non la condividi. Ogni {{nome}} diventa un campo del modulo.",
      fields: [{ name: "title", label: "Titolo" }],
      confirmLabel: "Crea la bozza",
    });
    const title = v?.title?.trim();
    if (!title) return;
    try {
      const id = await procApi.draftFromCommand(title, cmd, timeout);
      openProcedure({ source: "draft", id });
    } catch (e) {
      setError(errMsg(e));
    }
  };
  useEffect(() => {
    termApi.quickList(null).then((q) => setQuick(q.filter((c) => !c.connId)), () => {});
  }, []);
  const names = useMemo(() => params(cmd), [cmd]);
  const final = fillParams(cmd, values);

  const run = async () => {
    const ids = [...picked];
    if (!ids.length || !cmd.trim()) return;
    const missing = names.filter((n) => !(values[n] ?? "").trim());
    if (missing.length) return setError(`Manca il valore di: ${missing.join(", ")}`);
    const prod = sshConns.filter((c) => picked.has(c.id) && c.production);
    const body = `${final}\n\nsu: ${sshConns
      .filter((c) => picked.has(c.id))
      .map((c) => c.name + (c.production ? " (PROD)" : ""))
      .join(", ")}\n\n{app} diventa il percorso Laravel di ogni connessione.`;
    const confirmed = prod.length
      ? await confirmProd({ action: `Eseguire su ${ids.length} server`, target: prod.map((c) => c.name).join(", "), detail: body, button: "Esegui" })
      : await confirmDialog({ title: `Eseguire su ${ids.length} server?`, body, confirmLabel: "Esegui" });
    if (!confirmed) return;
    setRunning(true);
    setError(null);
    setResults(null);
    try {
      const r = await invoke<ExecResult[]>("multi_exec", { ids, command: final, timeoutSecs: timeout });
      setResults(r);
      // Failures open by default; successes collapsed when there are many.
      setOpen(new Set(r.filter((x) => !ok(x) || r.length <= 3).map((x) => x.id)));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setRunning(false);
    }
  };

  const failed = results?.filter((r) => !ok(r)).length ?? 0;
  return (
    <div className="flex h-full min-h-0">
      <aside className="flex w-72 shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800">
        <div className="border-b border-zinc-200 px-3 py-2 text-xs font-semibold text-zinc-500 uppercase dark:border-zinc-800">Server ({picked.size})</div>
        <div className="min-h-0 flex-1 overflow-auto p-2">
          {sshConns.length ? <ConnectionPicker connections={sshConns} value={picked} onChange={setPicked} /> : <p className="text-sm text-zinc-500">Nessuna connessione con SSH.</p>}
        </div>
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center gap-3 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
          <h1 className="font-semibold">Comandi su più server</h1>
          <span className="text-xs text-zinc-500">stesso comando via SSH su ogni server scelto, 4 alla volta; si vede l'output di ciascuno</span>
          <div className="flex-1" />
          <HelpButton topic="terminale#comandi-su-piu-server" />
        </header>
        <div className="space-y-2 border-b border-zinc-200 p-3 dark:border-zinc-800">
          <div className="flex items-center gap-2">
            <select
              className="field w-auto py-1 text-xs"
              value=""
              onChange={(e) => {
                const v = e.target.value;
                if (v) setCmd(v);
              }}
            >
              <option value="">Comandi rapidi…</option>
              {quick.length > 0 && (
                <optgroup label="Salvati">
                  {quick.map((q) => (
                    <option key={q.id} value={q.command}>
                      {q.name}
                    </option>
                  ))}
                </optgroup>
              )}
              <optgroup label="Esempi">
                {QUICK_EXAMPLES.filter((q) => !q.command.includes("-f ")).map((q) => (
                  <option key={q.name} value={q.command}>
                    {q.name}
                  </option>
                ))}
              </optgroup>
            </select>
            <label className="flex items-center gap-1 text-xs text-zinc-500">
              tempo massimo
              <select className="field w-auto py-1 text-xs" value={timeout} onChange={(e) => setTimeoutSecs(Number(e.target.value))}>
                {[15, 60, 300, 600].map((s) => (
                  <option key={s} value={s}>
                    {s < 60 ? `${s} s` : `${s / 60} min`}
                  </option>
                ))}
              </select>
            </label>
            <div className="flex-1" />
            <button className="btn" disabled={!cmd.trim()} onClick={() => void saveAsProcedure()} title="Una bozza di procedura di un passo, con un campo per ogni {{nome}}">
              <ListChecks className="size-4" /> Salva come procedura
            </button>
            <button className="btn btn-primary" disabled={running || !picked.size || !cmd.trim()} onClick={run}>
              {running ? <Loader2 className="size-4 animate-spin" /> : <Play className="size-4" />} Esegui su {picked.size}
            </button>
          </div>
          <textarea
            className="field h-20 font-mono text-[13px]"
            value={cmd}
            spellCheck={false}
            onChange={(e) => setCmd(e.target.value)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                run();
              }
            }}
            placeholder="es. php {app}/artisan queue:failed | tail -5"
          />
          {names.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 text-xs">
              {names.map((n) => (
                <label key={n} className="flex items-center gap-1">
                  <code className="text-zinc-500">{`{{${n}}}`}</code>
                  <input className="field w-48 py-1" value={values[n] ?? ""} onChange={(e) => setValues((v) => ({ ...v, [n]: e.target.value }))} />
                </label>
              ))}
              <span className="text-zinc-500">i valori sono passati tra apici, come una sola parola</span>
            </div>
          )}
          {(names.length > 0 || cmd.includes("{app}")) && (
            <p className="truncate font-mono text-[11px] text-zinc-500" title={final}>
              → {final}
            </p>
          )}
        </div>
        {error && <div className="bg-red-50 px-4 py-2 text-sm text-red-800 dark:bg-red-950 dark:text-red-300">{error}</div>}
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {running && <p className="flex items-center gap-2 text-sm text-zinc-500"><Loader2 className="size-4 animate-spin" /> in esecuzione su {picked.size} server…</p>}
          {results && (
            <p className="mb-2 text-sm">
              <span className="text-emerald-700 dark:text-emerald-400">{results.length - failed} riusciti</span>
              {failed > 0 && <span className="text-red-700 dark:text-red-400"> · {failed} con errori</span>}
            </p>
          )}
          {results?.map((r) => {
            const isOpen = open.has(r.id);
            const toggle = () => setOpen((s) => (s.has(r.id) ? new Set([...s].filter((x) => x !== r.id)) : new Set([...s, r.id])));
            return (
              <div key={r.id} className="mb-2 rounded-md border border-zinc-200 dark:border-zinc-800">
                <button className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-sm hover:bg-zinc-50 dark:hover:bg-zinc-900" onClick={toggle}>
                  {r.error ? (
                    <TriangleAlert className="size-4 text-red-600" />
                  ) : r.exitCode === 0 ? (
                    <CircleCheck className="size-4 text-emerald-600" />
                  ) : (
                    <CircleX className="size-4 text-red-600" />
                  )}
                  <span className="font-medium">{r.name}</span>
                  <span className="text-xs text-zinc-500">{r.error ? "non eseguito" : `uscita ${r.exitCode ?? "?"}`}</span>
                  <span className="flex items-center gap-1 text-xs text-zinc-500">
                    <Clock className="size-3" /> {(r.elapsedMs / 1000).toFixed(1)} s
                  </span>
                  {!isOpen && r.stdout && <span className="min-w-0 flex-1 truncate font-mono text-xs text-zinc-500">{r.stdout.trim().split("\n").pop()}</span>}
                </button>
                {isOpen && (
                  <div className="border-t border-zinc-200 bg-zinc-50 p-2 font-mono text-xs select-text dark:border-zinc-800 dark:bg-zinc-950">
                    {r.error && <div className="text-red-700 dark:text-red-400">{r.error}</div>}
                    {r.truncated && <div className="text-amber-700 dark:text-amber-400">(output lungo: mostrata solo la fine)</div>}
                    {r.stdout && <pre className="whitespace-pre-wrap">{r.stdout}</pre>}
                    {r.stderr && <pre className="whitespace-pre-wrap text-red-700 dark:text-red-400">{r.stderr}</pre>}
                    {!r.error && !r.stdout && !r.stderr && <span className="text-zinc-500">(nessun output)</span>}
                  </div>
                )}
              </div>
            );
          })}
          {!results && !running && (
            <div className="max-w-2xl space-y-1 text-sm text-zinc-500">
              <p>Scegli i server a sinistra, scrivi un comando ed eseguilo: per ogni server vedi esito, tempo e output.</p>
              <p>
                <code>{"{app}"}</code> diventa il percorso dell'app Laravel di ogni connessione. <code>{"{{nome}}"}</code> crea un campo da compilare prima di eseguire, per
                esempio <code>{"grep {{testo}} {app}/storage/logs/laravel.log | tail -20"}</code>.
              </p>
              <p>I comandi che non finiscono da soli (come <code>tail -f</code>) vengono interrotti dopo il tempo massimo: per quelli usa il terminale.</p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
