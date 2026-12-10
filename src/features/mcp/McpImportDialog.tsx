/**
 * «Importa da Claude Code»: the MCP servers of `~/.claude.json` (user scope and per project),
 * without the header values; the ones ticked go into Skipper (same name: updated).
 */
import { AlertTriangle, Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { mcpServersApi, toAppError, type McpImportCandidate, type McpServer } from "../../lib/api";
import { Modal } from "../../lib/Modal";
import { notify } from "../../lib/notify";

export function McpImportDialog({ onClose, onDone }: { onClose: () => void; onDone: (all: McpServer[]) => void }) {
  const [items, setItems] = useState<McpImportCandidate[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    mcpServersApi.importScan().then(
      (v) => {
        setItems(v);
        // The user-scope servers not already there, ticked.
        setPicked(new Set(v.filter((c) => !c.error && !c.project && !c.exists).map((c) => c.key)));
      },
      (e) => setError(toAppError(e).message),
    );
  }, []);
  const toggle = (k: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (!n.delete(k)) n.add(k);
      return n;
    });
  const apply = async () => {
    setBusy(true);
    try {
      const all = await mcpServersApi.importApply([...picked]);
      notify(`${picked.size === 1 ? "Server importato" : `${picked.size} server importati`}`);
      onDone(all);
      onClose();
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal
      title="Importa da Claude Code"
      wide
      help="assistente#server-mcp"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={busy || !picked.size} onClick={() => void apply()}>
            {busy && <Loader2 className="size-3.5 animate-spin" />} Importa {picked.size || ""}
          </button>
        </>
      }
    >
      {error ? (
        <p className="text-sm text-red-600">{error}</p>
      ) : !items ? (
        <p className="flex items-center gap-2 text-sm text-zinc-500">
          <Loader2 className="size-4 animate-spin" /> Lettura di ~/.claude.json…
        </p>
      ) : !items.length ? (
        <p className="text-sm text-zinc-500">In ~/.claude.json non ci sono server MCP (oltre a Skipper stesso).</p>
      ) : (
        <div className="space-y-1 text-sm">
          <p className="mb-2 text-xs text-zinc-500">I server configurati in Claude Code su questo Mac, con i loro token. Quelli con lo stesso nome di un server già in Skipper vengono aggiornati.</p>
          {items.map((c) => (
            <label key={c.key} className={`flex items-start gap-2 rounded px-2 py-1.5 ${c.error ? "opacity-60" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/60"}`}>
              <input type="checkbox" className="mt-0.5" disabled={!!c.error} checked={picked.has(c.key)} onChange={() => toggle(c.key)} />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="font-medium">{c.name}</span>
                  {c.kind && <span className="rounded bg-zinc-100 px-1 text-[10px] text-zinc-600 uppercase dark:bg-zinc-800 dark:text-zinc-300">{c.kind}</span>}
                  {c.exists && <span className="text-[11px] text-amber-600">già presente: verrà aggiornato</span>}
                  {c.kind !== "stdio" && !c.error && !c.auth && <span className="text-[11px] text-zinc-500">senza token</span>}
                </div>
                <div className="truncate font-mono text-[11px] text-zinc-500">{c.target || c.error}</div>
                {c.project && <div className="truncate text-[11px] text-zinc-500">Solo nel progetto {c.project}</div>}
                {c.envVars && (
                  <div className="flex items-center gap-1 text-[11px] text-amber-600">
                    <AlertTriangle className="size-3" /> Contiene variabili {"${…}"}: dopo l'importazione sostituiscile con i valori (Modifica → JSON)
                  </div>
                )}
              </div>
            </label>
          ))}
        </div>
      )}
    </Modal>
  );
}
