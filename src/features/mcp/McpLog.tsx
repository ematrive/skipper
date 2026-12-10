/**
 * «Registro» of a «Servizi MCP» page: the calls to that server made from Skipper (boxes, Strumenti,
 * row actions, the chats), newest first, with arguments, result and time. Not the ones of the
 * Claude Code in the terminal, which talks to the server directly.
 */
import { Check, Loader2, RefreshCw, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { mcpServersApi, toAppError, type McpCall } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { prettyText } from "../../lib/mcpForm";

const when = (at: string) => {
  const d = new Date(at);
  const today = new Date().toDateString() === d.toDateString();
  return d.toLocaleString("it-IT", today ? { hour: "2-digit", minute: "2-digit", second: "2-digit" } : { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
};

export function McpLog({ server }: { server: string }) {
  const [rows, setRows] = useState<McpCall[] | null>(null);
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<number | null>(null);
  const [more, setMore] = useState(false);
  const load = useCallback(
    async (before?: number) => {
      try {
        const v = await mcpServersApi.calls(server, q, before);
        setRows((r) => (before && r ? [...r, ...v] : v));
        setMore(v.length === 200);
      } catch (e) {
        notify(toAppError(e).message, "err");
      }
    },
    [server, q],
  );
  useEffect(() => {
    const t = window.setTimeout(() => void load(), 200);
    return () => window.clearTimeout(t);
  }, [load]);
  const clear = async () => {
    if (!(await confirmDialog({ title: "Svuotare il registro?", body: "Le chiamate registrate per questo server vengono cancellate da Skipper.", confirmLabel: "Svuota", danger: true }))) return;
    await mcpServersApi.clearCalls(server);
    void load();
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col text-xs">
      <div className="flex items-center gap-1 border-b border-zinc-200 p-2 dark:border-zinc-800">
        <input className="field min-w-0 flex-1 py-0.5 text-xs" placeholder="Cerca strumento, origine, parametri, errore…" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Aggiorna" onClick={() => void load()}>
          <RefreshCw className="size-3.5" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Svuota il registro di questo server" onClick={() => void clear()}>
          <Trash2 className="size-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {!rows ? (
          <p className="flex items-center gap-2 p-3 text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> Caricamento…
          </p>
        ) : !rows.length ? (
          <p className="p-3 text-zinc-500">Nessuna chiamata registrata{q ? ` con «${q}»` : ""}. Qui finiscono quelle dei box, degli Strumenti, delle azioni e delle chat (non del Claude Code del terminale), per 90 giorni.</p>
        ) : (
          <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
            {rows.map((r) => (
              <li key={r.id}>
                <button className="flex w-full items-center gap-2 px-2 py-1 text-left hover:bg-zinc-50 dark:hover:bg-zinc-800/50" onClick={() => setOpen(open === r.id ? null : r.id)}>
                  {r.ok ? <Check className="size-3.5 shrink-0 text-emerald-600" /> : <X className="size-3.5 shrink-0 text-red-600" />}
                  <span className="min-w-0 flex-1 truncate font-medium">{r.tool}</span>
                  <span className="shrink-0 rounded bg-zinc-100 px-1 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300">{r.origin}</span>
                  <span className="w-24 shrink-0 text-right text-[10px] text-zinc-500 tabular-nums">{when(r.at)}</span>
                </button>
                {open === r.id && (
                  <div className="space-y-1 bg-zinc-50 px-3 py-2 select-text dark:bg-zinc-900/60">
                    <div className="text-[10px] text-zinc-500">{r.ms != null ? `${r.ms} ms` : ""}</div>
                    <pre className="overflow-auto rounded bg-white p-1.5 font-mono text-[11px] whitespace-pre-wrap dark:bg-zinc-950">{prettyText(r.args).text}</pre>
                    {r.error && <p className="whitespace-pre-wrap text-red-600">{r.error}</p>}
                    {r.preview && <pre className="max-h-40 overflow-auto rounded bg-white p-1.5 font-mono text-[11px] whitespace-pre-wrap text-zinc-600 dark:bg-zinc-950 dark:text-zinc-400">{r.preview}</pre>}
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}
        {more && rows && (
          <button className="w-full py-2 text-center text-sky-600 hover:underline" onClick={() => void load(rows[rows.length - 1].id)}>
            Carica altri
          </button>
        )}
      </div>
    </div>
  );
}
