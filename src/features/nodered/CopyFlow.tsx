/**
 * «Copia su prova» of a Node-RED resource: a flow (tab) of this Node-RED copied to a «Node-RED
 * di prova» (with its subflows and config nodes, without credentials), to change and test it
 * there without touching this one (see `src-tauri/src/nodered_copy.rs`).
 */
import { useCallback, useEffect, useState } from "react";
import { Copy, Loader2, RefreshCw, X } from "lucide-react";
import { noderedApi, toAppError, type ConnectionConfig, type NodeRedCopyOptions } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";

export function CopyFlow({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [opts, setOpts] = useState<NodeRedCopyOptions | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [flow, setFlow] = useState("");
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const load = useCallback(() => {
    setError(null);
    noderedApi.copyOptions(conn.id).then(
      (o) => {
        setOpts(o);
        setFlow((f) => (o.flows.some((x) => x.id === f) ? f : (o.flows[0]?.id ?? "")));
        setTarget((t) => (o.targets.some((x) => x.id === t) ? t : (o.targets[0]?.id ?? "")));
      },
      (e) => setError(toAppError(e).message),
    );
  }, [conn.id]);
  useEffect(load, [load]);

  const copy = async () => {
    const f = opts?.flows.find((x) => x.id === flow);
    const t = opts?.targets.find((x) => x.id === target);
    if (!f || !t) return;
    const ok = await confirmDialog({
      title: `Copiare «${f.label}» su «${t.name}»?`,
      body: `Il flusso, con i subflow e i nodi di configurazione che usa, viene pubblicato su «${t.name}»${t.server ? ` (${t.server})` : ""}. Se c'è già (copiato prima) viene aggiornato. I nodi di configurazione che «${t.name}» ha già con lo stesso nome (un broker MQTT, un database…) si riusano; gli altri si copiano senza password e token, da inserire nel suo editor. Prima si salva una copia dei flussi di «${t.name}». Questo Node-RED non cambia.`,
      confirmLabel: "Copia",
      danger: false,
    });
    if (!ok) return;
    setBusy(true);
    setDone(null);
    try {
      const text = await noderedApi.copyFlow(conn.id, f.id, t.id);
      setDone(text);
      notify(`Flusso «${f.label}» copiato su «${t.name}»`, "info");
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <Copy className="size-4 text-zinc-500" />
        <span className="flex-1 text-sm font-medium">Copia su Node-RED di prova</span>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={load} title="Aggiorna">
          <RefreshCw className="size-4" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3 text-sm">
        {error ? (
          <p className="rounded-md bg-red-50 p-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>
        ) : opts === null ? (
          <Loader2 className="size-4 animate-spin text-zinc-500" />
        ) : opts.targets.length === 0 ? (
          <p className="text-xs text-zinc-500">Nessun Node-RED di prova: attiva «Node-RED di prova» nelle impostazioni di una risorsa Node-RED fuori dalla produzione (per esempio un Node-RED in Docker sul tuo computer o su un server di test).</p>
        ) : (
          <div className="flex flex-col gap-3">
            <p className="text-xs text-zinc-500">Per modificare e provare un flusso (anche con l'assistente e i Test) senza toccare questo Node-RED.</p>
            <label className="flex flex-col gap-1 text-xs">
              Flusso
              <select className="field w-full text-xs" value={flow} onChange={(e) => setFlow(e.target.value)}>
                {opts.flows.map((f) => (
                  <option key={f.id} value={f.id}>
                    {f.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-xs">
              Su
              <select className="field w-full text-xs" value={target} onChange={(e) => setTarget(e.target.value)}>
                {opts.targets.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.server ? `${t.name} · ${t.server}` : t.name}
                  </option>
                ))}
              </select>
            </label>
            <button className="btn btn-primary self-start" disabled={busy || !flow || !target} onClick={() => void copy()}>
              {busy ? <Loader2 className="size-4 animate-spin" /> : <Copy className="size-4" />} Copia
            </button>
            {done && <p className="rounded-md bg-zinc-100 p-2 text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{done}</p>}
          </div>
        )}
      </div>
    </div>
  );
}
