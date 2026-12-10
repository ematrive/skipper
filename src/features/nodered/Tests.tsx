/**
 * «Test» of a Node-RED resource: the test suites of its flows, saved in Skipper (written by the
 * agents with `nodered_test_save`, or imported), with their last result. «Esegui» runs one on a
 * temporary copy of the flow (see `src-tauri/src/nodered_test.rs`); never in production.
 */
import { useCallback, useEffect, useState } from "react";
import { CheckCircle2, ChevronDown, ChevronRight, ClipboardCopy, FlaskConical, Import, Loader2, Play, RefreshCw, Trash2, X, XCircle } from "lucide-react";
import { noderedApi, toAppError, type ConnectionConfig, type NodeRedRunResult, type NodeRedSuite } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";

const when = (at: string) => new Date(at).toLocaleString("it", { dateStyle: "short", timeStyle: "short" });

export function Tests({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [list, setList] = useState<NodeRedSuite[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [paste, setPaste] = useState<string | null>(null);
  const load = useCallback(() => {
    setError(null);
    noderedApi.tests(conn.id).then(setList, (e) => setError(toAppError(e).message));
  }, [conn.id]);
  useEffect(load, [load]);
  const sandbox = !!conn.nodered?.sandbox && !conn.production;

  const run = async (s: NodeRedSuite) => {
    if (!sandbox) {
      const ok = await confirmDialog({
        title: `Eseguire «${s.name}»?`,
        body: `Skipper copia il flusso in un tab temporaneo «[test] ${s.name}» di questo Node-RED, manda i messaggi dei ${s.cases.length} casi e poi toglie il tab. Il flusso vero non cambia e gli altri flussi non ripartono. I nodi che scrivono fuori (mqtt out, http request, e-mail…) diventano stub; subflow e nodi che Skipper non conosce girano come sono.`,
        confirmLabel: "Esegui",
        danger: false,
      });
      if (!ok) return;
    }
    setBusy(s.id);
    try {
      const r = await noderedApi.testRun(conn.id, s.id);
      notify(r.error ? `Test non eseguito: ${r.error}` : r.failed ? `«${s.name}»: ${r.failed} casi falliti su ${r.cases.length}` : `«${s.name}»: tutti i ${r.passed} casi superati`, r.error || r.failed ? "err" : "info");
      setOpen(s.id);
      load();
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  const remove = async (s: NodeRedSuite) => {
    if (!(await confirmDialog({ title: `Eliminare «${s.name}»?`, body: "Si toglie solo la suite di test, salvata in Skipper: i flussi non cambiano.", confirmLabel: "Elimina" }))) return;
    try {
      await noderedApi.testDelete(conn.id, s.id);
      load();
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  const exportSuite = async (s: NodeRedSuite) => {
    const { last: _last, updated: _u, by: _b, ...rest } = s;
    await navigator.clipboard.writeText(JSON.stringify(rest, null, 2));
    notify(`«${s.name}» copiata negli appunti come JSON`, "info");
  };

  const importSuite = async () => {
    if (!paste?.trim()) return;
    try {
      const s = await noderedApi.testImport(conn.id, paste);
      notify(`«${s.name}» importata`, "info");
      setPaste(null);
      load();
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <FlaskConical className="size-4 text-zinc-500" />
        <span className="flex-1 text-sm font-medium">Test dei flussi</span>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setPaste((v) => (v === null ? "" : null))} title="Importa una suite (JSON)">
          <Import className="size-4" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={load} title="Rileggi">
          <RefreshCw className="size-4" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      {paste !== null && (
        <div className="flex shrink-0 flex-col gap-2 border-b border-zinc-200 p-2 dark:border-zinc-800">
          <textarea className="field h-28 font-mono text-[11px]" value={paste} onChange={(e) => setPaste(e.target.value)} placeholder="Incolla qui il JSON di una suite (Esporta la copia negli appunti)" />
          <div className="flex justify-end gap-2">
            <button className="btn px-2 py-0.5 text-xs" onClick={() => setPaste(null)}>
              Annulla
            </button>
            <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={!paste.trim()} onClick={() => void importSuite()}>
              Importa
            </button>
          </div>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto p-2 text-sm">
        {error && <p className="rounded-md bg-red-50 p-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!list && !error && <Loader2 className="m-3 size-4 animate-spin text-zinc-500" />}
        {list && list.length === 0 && (
          <p className="p-2 text-xs text-zinc-500">
            Nessun test. Chiedi all'Assistente o a Claude Code di scriverne uno, per esempio «scrivi i test del flusso Ricette con i casi tipici e quelli limite»: li salva qui con <span className="font-mono">nodered_test_save</span>.
          </p>
        )}
        {list?.map((s) => (
          <div key={s.id} className="mb-1.5 rounded-md border border-zinc-200 dark:border-zinc-800">
            <div className="flex items-center gap-1.5 p-2">
              <button className="text-zinc-500" onClick={() => setOpen((v) => (v === s.id ? null : s.id))}>
                {open === s.id ? <ChevronDown className="size-4" /> : <ChevronRight className="size-4" />}
              </button>
              <div className="min-w-0 flex-1">
                <div className="truncate text-xs font-medium" title={s.description || s.name}>
                  {s.name}
                </div>
                <div className="truncate text-[11px] text-zinc-500">
                  {s.cases.length} casi
                  {s.last ? (
                    <>
                      {" · "}
                      {s.last.error ? <span className="text-red-600">non eseguito</span> : s.last.failed ? <span className="text-red-600">{s.last.failed} falliti</span> : <span className="text-emerald-600">tutti superati</span>} il {when(s.last.at)}
                    </>
                  ) : (
                    " · mai eseguito"
                  )}
                </div>
              </div>
              <button className="btn px-1.5 py-0.5 text-xs" disabled={!!busy || conn.production || !!conn.readOnly} onClick={() => void run(s)} title={conn.production ? "Non in produzione: copia il flusso su un Node-RED di prova" : "Esegui su una copia temporanea del flusso"}>
                {busy === s.id ? <Loader2 className="size-3.5 animate-spin" /> : <Play className="size-3.5" />} Esegui
              </button>
              <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => void exportSuite(s)} title="Esporta: copia il JSON negli appunti">
                <ClipboardCopy className="size-3.5" />
              </button>
              <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => void remove(s)} title="Elimina la suite">
                <Trash2 className="size-3.5" />
              </button>
            </div>
            {open === s.id && <SuiteDetail s={s} />}
          </div>
        ))}
      </div>
    </div>
  );
}

function SuiteDetail({ s }: { s: NodeRedSuite }) {
  const r: NodeRedRunResult | undefined = s.last;
  return (
    <div className="border-t border-zinc-200 p-2 text-xs dark:border-zinc-800">
      {s.description && <p className="mb-1 text-zinc-500">{s.description}</p>}
      <p className="mb-1 text-[11px] text-zinc-500">
        Scritta da {s.by || "?"}
        {s.updated ? ` il ${when(s.updated)}` : ""}
        {r ? ` · ultima esecuzione di ${r.by}, ${r.ms} ms` : ""}
      </p>
      {r?.error && <p className="mb-1 rounded bg-red-50 p-1.5 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{r.error}</p>}
      {s.cases.map((c, i) => {
        const res = r?.cases.find((x) => x.name === c.name) ?? r?.cases[i];
        return (
          <div key={i} className="mb-1">
            <div className="flex items-center gap-1">
              {res ? res.ok ? <CheckCircle2 className="size-3.5 shrink-0 text-emerald-600" /> : <XCircle className="size-3.5 shrink-0 text-red-600" /> : <span className="size-3.5 shrink-0" />}
              <span className="font-medium">{c.name}</span>
            </div>
            {res && !res.ok && (
              <div className="ml-5 select-text">
                {res.problems.map((p, j) => (
                  <p key={j} className="text-red-700 dark:text-red-400">
                    {p}
                  </p>
                ))}
                {res.errors.map((e, j) => (
                  <p key={j} className="text-amber-700 dark:text-amber-400">
                    {e}
                  </p>
                ))}
                {res.received
                  .filter((x) => x.msgs.length > 0)
                  .map((x, j) => (
                    <details key={j} className="mt-0.5">
                      <summary className="cursor-pointer text-zinc-500">
                        {x.what}: {x.count} {x.count === 1 ? "messaggio" : "messaggi"}
                      </summary>
                      <pre className="max-h-40 overflow-auto rounded bg-zinc-50 p-1 font-mono text-[11px] whitespace-pre-wrap dark:bg-zinc-900">{JSON.stringify(x.msgs, null, 1)}</pre>
                    </details>
                  ))}
              </div>
            )}
          </div>
        );
      })}
      {r && r.notes.length > 0 && (
        <ul className="mt-1 list-disc pl-4 text-[11px] text-zinc-500">
          {r.notes.map((n, i) => (
            <li key={i}>{n}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
