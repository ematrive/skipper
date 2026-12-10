/** «Gestisci i comandi»: quick commands of a connection (or of every connection). */
import { Layers, Pencil, Plus, Trash2 } from "lucide-react";
import { openMultiCommand } from "../sinlog/multiCmdNav";
import { useEffect, useState } from "react";
import { toAppError, type ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { Modal } from "../../lib/Modal";
import { expandCommand, QUICK_EXAMPLES, termApi, type QuickCommand } from "./termApi";

const empty = (connId: string | null): QuickCommand => ({ id: "", connId, name: "", command: "" });

export function QuickCommandsDialog({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [list, setList] = useState<QuickCommand[]>([]);
  const [edit, setEdit] = useState<QuickCommand | null>(null);
  const [error, setError] = useState<string | null>(null);
  const reload = () => termApi.quickList(conn.id).then(setList, (e) => setError(toAppError(e).message));
  useEffect(() => {
    reload();
  }, [conn.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const saveEdit = async () => {
    if (!edit || !edit.name.trim() || !edit.command.trim()) return setError("servono un nome e un comando");
    try {
      await termApi.quickUpsert({ ...edit, name: edit.name.trim(), command: edit.command.trim() });
      setEdit(null);
      setError(null);
      reload();
    } catch (e) {
      setError(toAppError(e).message);
    }
  };

  const remove = async (q: QuickCommand) => {
    if (!(await confirmDialog({ title: `Eliminare «${q.name}»?`, body: q.command, confirmLabel: "Elimina", danger: true }))) return;
    await termApi.quickDelete(q.id).catch((e) => setError(toAppError(e).message));
    reload();
  };

  const missing = QUICK_EXAMPLES.filter((x) => !list.some((q) => q.command === x.command));

  return (
    <Modal
      title="Comandi rapidi"
      onClose={onClose}
      wide
      help="terminale#comandi-rapidi"
      footer={
        <button className="btn" onClick={onClose}>
          Chiudi
        </button>
      }
    >
      <p className="mb-3 text-xs text-zinc-500">
        Comandi da lanciare con un clic nel terminale (o da ⌘K). <code>{"{app}"}</code> diventa il percorso dell'app Laravel della connessione
        {conn.appPath ? ` (${conn.appPath})` : " (non impostato: diventa «.»)"}; <code>{"{{nome}}"}</code> è un valore che Skipper chiede quando lanci il comando (per esempio <code>{"grep {{testo}} {app}/storage/logs/laravel.log"}</code>), come nei comandi su più server e nelle Procedure.
      </p>
      {error && <p className="mb-2 rounded bg-red-50 px-2 py-1 text-xs text-red-800 dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div className="divide-y divide-zinc-200 rounded border border-zinc-200 dark:divide-zinc-800 dark:border-zinc-800">
        {!list.length && <p className="p-3 text-xs text-zinc-500">Nessun comando: aggiungine uno o parti dagli esempi qui sotto.</p>}
        {list.map((q) => (
          <div key={q.id} className="flex items-center gap-2 px-3 py-1.5 text-xs">
            <div className="min-w-0 flex-1">
              <div className="font-medium">
                {q.name} <span className="font-normal text-zinc-400">{q.connId ? "· questa connessione" : "· tutte le connessioni"}</span>
              </div>
              <div className="truncate font-mono text-[11px] text-zinc-500" title={expandCommand(q.command, conn.appPath)}>
                {q.command}
              </div>
            </div>
            <button
              className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800"
              onClick={() => {
                openMultiCommand(q.command);
                onClose();
              }}
              title="Esegui su più server…"
            >
              <Layers className="size-3.5" />
            </button>
            <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setEdit(q)} title="Modifica">
              <Pencil className="size-3.5" />
            </button>
            <button className="rounded p-1 text-red-600 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => remove(q)} title="Elimina">
              <Trash2 className="size-3.5" />
            </button>
          </div>
        ))}
      </div>
      {edit ? (
        <div className="mt-3 grid grid-cols-6 gap-2 rounded border border-sky-300 p-3 dark:border-sky-800">
          <label className="col-span-2">
            <span className="label">Nome</span>
            <input className="field" autoFocus value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} />
          </label>
          <label className="col-span-4">
            <span className="label">Comando</span>
            <input className="field font-mono" value={edit.command} onChange={(e) => setEdit({ ...edit, command: e.target.value })} onKeyDown={(e) => e.key === "Enter" && saveEdit()} />
          </label>
          <label className="col-span-4 flex items-center gap-2 text-xs">
            <input type="checkbox" checked={edit.connId === null} onChange={(e) => setEdit({ ...edit, connId: e.target.checked ? null : conn.id })} />
            Per tutte le connessioni (altrimenti solo per «{conn.name}»)
          </label>
          <div className="col-span-2 flex justify-end gap-2">
            <button className="btn" onClick={() => setEdit(null)}>
              Annulla
            </button>
            <button className="btn btn-primary" onClick={saveEdit}>
              Salva
            </button>
          </div>
        </div>
      ) : (
        <button className="btn mt-3" onClick={() => setEdit(empty(conn.id))}>
          <Plus className="size-4" /> Nuovo comando
        </button>
      )}
      {missing.length > 0 && (
        <div className="mt-4">
          <div className="label">Esempi (clic per aggiungerli, valgono per tutte le connessioni)</div>
          <div className="flex flex-wrap gap-1.5">
            {missing.map((x) => (
              <button
                key={x.command}
                className="rounded border border-zinc-300 px-2 py-0.5 text-xs hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-800"
                title={x.command}
                onClick={async () => {
                  await termApi.quickUpsert({ id: "", connId: null, name: x.name, command: x.command }).catch((e) => setError(toAppError(e).message));
                  reload();
                }}
              >
                + {x.name}
              </button>
            ))}
          </div>
        </div>
      )}
    </Modal>
  );
}
