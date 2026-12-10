/**
 * «Moduli» of a Node-RED resource: the modules of the palette with the latest version on npm,
 * update and install (Node-RED runs npm on the server). An update is used after a restart.
 */
import { useCallback, useEffect, useState } from "react";
import { ArrowUpCircle, Loader2, Package, RefreshCw, RotateCw, X } from "lucide-react";
import { noderedApi, toAppError, type ConnectionConfig, type NodeRedModules } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { confirmProd } from "../../lib/prodConfirm";

export function Modules({ conn, onClose, onRestart }: { conn: ConnectionConfig; onClose: () => void; onRestart: (() => void) | null }) {
  const [data, setData] = useState<NodeRedModules | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [name, setName] = useState("");
  /** Modules updated since the last restart. */
  const [pending, setPending] = useState<string[]>([]);
  const [filter, setFilter] = useState("");
  const load = useCallback(() => {
    setError(null);
    noderedApi.modules(conn.id).then(setData, (e) => setError(toAppError(e).message));
  }, [conn.id]);
  useEffect(load, [load]);

  const install = async (module: string, version: string | null, update: boolean) => {
    const what = `${update ? "Aggiornare" : "Installare"} ${module}${version ? ` ${version}` : ""}`;
    const detail = `Node-RED scarica il modulo da npm e lo installa sul server${update ? "; la nuova versione si usa dopo il riavvio di Node-RED" : ""}.`;
    const ok = conn.production
      ? await confirmProd({ action: what, target: conn.name, detail, button: update ? "Aggiorna" : "Installa" })
      : await confirmDialog({ title: `${what}?`, body: detail, confirmLabel: update ? "Aggiorna" : "Installa", danger: false });
    if (!ok) return;
    setBusy(module);
    try {
      const r = await noderedApi.install(conn.id, module, version);
      if (r.restart) setPending((p) => (p.includes(module) ? p : [...p, module]));
      notify(r.restart ? `${module} aggiornato: riavvia Node-RED per usarlo` : `${module} ${r.version} installato`, "info");
      if (!update) setName("");
      load();
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  const typed = name.trim();
  const at = typed.lastIndexOf("@");
  const [newName, newVersion] = at > 0 ? [typed.slice(0, at), typed.slice(at + 1)] : [typed, null];
  const f = filter.trim().toLowerCase();
  const shown = (data?.modules ?? []).filter((m) => !f || m.module.toLowerCase().includes(f) || m.types.some((t) => t.toLowerCase().includes(f)));

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <Package className="size-4 text-zinc-500" />
        <span className="flex-1 text-sm font-medium">Moduli</span>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={load} title="Rileggi (e controlla gli aggiornamenti)">
          <RefreshCw className="size-4" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      {pending.length > 0 && (
        <div className="flex items-center gap-2 border-b border-zinc-200 bg-amber-50 px-3 py-1.5 text-xs dark:border-zinc-800 dark:bg-amber-950/40">
          <span className="flex-1">Riavvia Node-RED per usare {pending.join(", ")}.</span>
          {onRestart && (
            <button className="btn px-2 py-0.5 text-xs" onClick={() => (onRestart(), setPending([]))}>
              <RotateCw className="size-3.5" /> Riavvia
            </button>
          )}
        </div>
      )}
      <div className="flex shrink-0 gap-2 border-b border-zinc-200 p-2 dark:border-zinc-800">
        <input className="field flex-1 font-mono text-xs" value={name} onChange={(e) => setName(e.target.value)} placeholder="node-red-contrib-…[@versione]" title="Nome del pacchetto npm, con @versione se non vuoi l'ultima" />
        <button className="btn px-2 py-0.5 text-xs" disabled={!newName || !!busy || !!conn.readOnly} onClick={() => void install(newName, newVersion || null, !!data?.modules.some((m) => m.module === newName))}>
          {busy === newName ? <Loader2 className="size-3.5 animate-spin" /> : null} Installa
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-2 text-sm">
        {error && <p className="rounded-md bg-red-50 p-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!data && !error && <Loader2 className="m-3 size-4 animate-spin text-zinc-500" />}
        {data && (
          <>
            <p className="mb-2 text-xs text-zinc-500">
              Node-RED {data.version}
              {data.outdated && data.latest ? ` · disponibile ${data.latest} (si aggiorna sul server, non da qui)` : ""}
            </p>
            <input className="field mb-2 w-full text-xs" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filtra per modulo o tipo di nodo" />
            {shown.map((m) => (
              <div key={m.module} className="mb-1.5 rounded-md border border-zinc-200 p-2 dark:border-zinc-800">
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate font-mono text-xs font-medium" title={m.module}>
                    {m.module}
                  </span>
                  <span className="text-xs text-zinc-500 tabular-nums">{m.version}</span>
                  {m.outdated && !m.core && (
                    <button className="btn px-1.5 py-0.5 text-xs text-sky-700 dark:text-sky-400" disabled={!!busy || !!conn.readOnly} onClick={() => void install(m.module, m.latest, true)} title={`Aggiorna alla ${m.latest}`}>
                      {busy === m.module ? <Loader2 className="size-3.5 animate-spin" /> : <ArrowUpCircle className="size-3.5" />} {m.latest}
                    </button>
                  )}
                </div>
                <p className="mt-0.5 truncate text-[11px] text-zinc-500" title={m.types.join(", ")}>
                  {m.core ? "nodi di base · " : ""}
                  {m.types.join(", ")}
                </p>
              </div>
            ))}
          </>
        )}
      </div>
    </div>
  );
}
