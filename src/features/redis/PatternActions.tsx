import { open, save } from "@tauri-apps/plugin-dialog";
import { Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { serverPrefix, api, errMsg, redisToolsApi, type ConnectionConfig, type RBytes, type WriteMode } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmTyped, prodNote } from "../../lib/prodConfirm";
import { defaultFileName, startJob } from "../../lib/jobs";
import { Modal } from "../../lib/Modal";

type Action = "delete" | "expire" | "persist" | "export" | "copy";

const ACTIONS: { id: Action; label: string; write: boolean }[] = [
  { id: "export", label: "Esporta su file (.jsonl)", write: false },
  { id: "copy", label: "Copia in un'altra istanza o DB", write: false },
  { id: "expire", label: "Imposta scadenza (TTL)", write: true },
  { id: "persist", label: "Rimuovi scadenza", write: true },
  { id: "delete", label: "Elimina (UNLINK)", write: true },
];

const allKeysPattern = (p: string) => !p.trim() || /^\*+$/.test(p.trim());

/** Bulk operations on every key matching the current pattern. */
export function PatternActions({ conn, db, pattern, kind, onClose }: { conn: ConnectionConfig; db: number; pattern: string; kind: string; onClose: () => void }) {
  const [allKeys, setAllKeys] = useState(false);
  const [preview, setPreview] = useState<{ count: number; sample: RBytes[]; complete: boolean } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [action, setAction] = useState<Action>("export");
  const [seconds, setSeconds] = useState("3600");
  const [targets, setTargets] = useState<ConnectionConfig[]>([]);
  const [targetId, setTargetId] = useState(conn.id);
  const [targetDb, setTargetDb] = useState(String(db === 0 ? 1 : 0));
  const [mode, setMode] = useState<WriteMode>("skip");
  const needsAll = allKeysPattern(pattern);

  useEffect(() => {
    api.listConnections().then((cs) => setTargets(cs.filter((c) => c.kind === "redis")));
  }, []);

  useEffect(() => {
    if (needsAll && !allKeys) return setPreview(null);
    setLoading(true);
    setError(null);
    redisToolsApi
      .bulkPreview(conn.id, db, pattern, kind || null, allKeys)
      .then(setPreview, (e) => setError(errMsg(e)))
      .finally(() => setLoading(false));
  }, [conn.id, db, pattern, kind, allKeys, needsAll]);

  const target = targets.find((t) => t.id === targetId);
  const what = `${preview ? `${preview.count.toLocaleString("it")}${preview.complete ? "" : "+"} chiavi` : "le chiavi"} «${pattern || "*"}»${kind ? ` (${kind})` : ""} del DB ${db}`;

  const start = async () => {
    const a = ACTIONS.find((x) => x.id === action)!;
    const base = { id: conn.id, db, pattern, kind: kind || null };
    if (action === "export") {
      const path = await save({ defaultPath: defaultFileName([conn.name, `db${db}`], "jsonl"), filters: [{ name: "JSON Lines", extensions: ["jsonl"] }] });
      if (!path) return;
      startJob("redis_export_start", `Export Redis ${conn.name} db${db} «${pattern}»`, "rows", { ...base, path });
      return onClose();
    }
    if (action === "copy") {
      if (!target) return;
      const tdb = Number(targetDb);
      if (target.id === conn.id && tdb === db) return setError("Sorgente e destinazione coincidono");
      const ok = await confirmDialog({
        title: `${target.production ? "PRODUZIONE — " : ""}Copiare le chiavi?`,
        body: `${what}\n→ ${target.name}, DB ${tdb}\nChiavi già presenti: ${mode === "skip" ? "lasciate com'erano" : "SOVRASCRITTE"}${target.production ? `\n\n${prodNote(target.name)}` : ""}`,
        confirmLabel: "Copia",
        danger: target.production || mode === "overwrite",
      });
      if (!ok) return;
      startJob("redis_copy_start", `Copia Redis «${pattern}» → ${target.name} db${tdb}`, "rows", { ...base, allKeys, targetId: target.id, targetDb: tdb, mode });
      return onClose();
    }
    const secs = Number(seconds);
    if (action === "expire" && !(secs > 0)) return setError("TTL non valido");
    const verb = action === "delete" ? "ELIMINARE" : action === "expire" ? `impostare un TTL di ${secs} s su` : "rimuovere la scadenza da";
    const ok =
      conn.production || (action === "delete" && needsAll)
        ? await confirmTyped({
            action: action === "delete" ? "Eliminare le chiavi" : action === "expire" ? "Impostare la scadenza" : "Rimuovere la scadenza",
            target: conn.name,
            detail: `Stai per ${verb} ${what}.${!conn.production ? "\n\nSono tutte le chiavi del DB." : ""}`,
            name: conn.name,
            what: "il nome della connessione",
            button: "Procedi",
            production: conn.production,
          })
        : await confirmDialog({ title: `${a.label}?`, body: `Stai per ${verb} ${what}.`, confirmLabel: "Procedi", danger: true });
    if (!ok) return;
    const act = action === "delete" ? { type: "delete" } : action === "expire" ? { type: "expire", seconds: secs } : { type: "persist" };
    startJob("redis_bulk_start", `${a.label}: «${pattern}» db${db}`, "rows", { ...base, allKeys, action: act });
    onClose();
  };

  const blocked = (needsAll && !allKeys) || !preview || preview.count === 0;

  return (
    <Modal
      title={`Azioni su «${pattern || "*"}» — DB ${db}`}
      help="redis#azioni-sul-pattern"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className={`btn ${ACTIONS.find((a) => a.id === action)!.write ? "btn-danger" : "btn-primary"}`} disabled={blocked} onClick={start}>
            Avvia
          </button>
        </>
      }
    >
      {needsAll && (
        <label className="mb-3 flex items-center gap-2 rounded bg-amber-50 p-2 text-amber-800 dark:bg-amber-950 dark:text-amber-300">
          <input type="checkbox" checked={allKeys} onChange={(e) => setAllKeys(e.target.checked)} /> Il pattern seleziona tutte le chiavi del DB: confermo
        </label>
      )}
      {loading && (
        <p className="mb-2 flex items-center gap-2 text-zinc-500">
          <Loader2 className="size-4 animate-spin" /> conteggio con SCAN…
        </p>
      )}
      {error && <p className="mb-2 rounded bg-red-50 p-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {preview && (
        <div className="mb-3">
          <p className="mb-1 font-semibold">
            {preview.count.toLocaleString("it")}
            {preview.complete ? "" : "+"} chiavi
          </p>
          <div className="max-h-28 overflow-auto rounded bg-zinc-100 p-2 font-mono text-[11px] dark:bg-zinc-800">
            {preview.sample.map((k) => (
              <div key={k.text + (k.hex ?? "")} className="truncate">
                {k.text}
              </div>
            ))}
            {preview.count > preview.sample.length && <div className="text-zinc-500">…</div>}
          </div>
        </div>
      )}
      <div className="mb-3 space-y-1">
        {ACTIONS.map((a) => (
          <label key={a.id} className="flex items-center gap-2">
            <input type="radio" checked={action === a.id} onChange={() => setAction(a.id)} />
            <span className={a.write ? "text-red-700 dark:text-red-400" : ""}>{a.label}</span>
          </label>
        ))}
      </div>
      {action === "expire" && (
        <label className="block">
          <span className="label">TTL in secondi</span>
          <input className="field w-40 font-mono" value={seconds} onChange={(e) => setSeconds(e.target.value)} />
        </label>
      )}
      {action === "copy" && (
        <div className="grid grid-cols-3 gap-2">
          <label>
            <span className="label">Connessione</span>
            <select className="field" value={targetId} onChange={(e) => setTargetId(e.target.value)}>
              {targets.map((t) => (
                <option key={t.id} value={t.id}>
                  {serverPrefix(t)}
                  {t.name}
                  {t.production ? " (PROD)" : ""}
                </option>
              ))}
            </select>
          </label>
          <label>
            <span className="label">DB</span>
            <input className="field font-mono" value={targetDb} onChange={(e) => setTargetDb(e.target.value.replace(/\D/g, ""))} />
          </label>
          <label>
            <span className="label">Chiavi già presenti</span>
            <select className="field" value={mode} onChange={(e) => setMode(e.target.value as WriteMode)}>
              <option value="skip">lasciale</option>
              <option value="overwrite">sovrascrivi</option>
            </select>
          </label>
        </div>
      )}
      <p className="mt-3 text-xs text-zinc-500">Le chiavi vengono lette con SCAN a blocchi di 500 con brevi pause; l'operazione si può annullare dal pannello in basso a destra.</p>
    </Modal>
  );
}

/** Imports a .jsonl export into `db`. */
export async function importKeys(conn: ConnectionConfig, db: number) {
  const path = await open({ multiple: false, filters: [{ name: "JSON Lines", extensions: ["jsonl", "json"] }] });
  if (typeof path !== "string") return;
  const f = await formDialog({
    title: conn.production ? `PRODUZIONE — Importare le chiavi in ${conn.name}, DB ${db}?` : `Importa chiavi in ${conn.name}, DB ${db}`,
    body: path.split(/[\\/]/).pop(),
    fields: [{ name: "mode", label: "Chiavi già presenti", options: [{ value: "skip", label: "lasciale com'erano" }, { value: "overwrite", label: "sovrascrivile" }] }],
    confirmLabel: "Importa",
    danger: conn.production,
  });
  if (!f) return;
  if (conn.production) {
    const ok = await confirmTyped({ action: `Importare le chiavi nel DB ${db}`, target: conn.name, name: conn.name, what: "il nome della connessione", button: "Importa" });
    if (!ok) return;
  }
  startJob("redis_import_start", `Import chiavi → ${conn.name} db${db}`, "bytes", { id: conn.id, db, path, mode: f.mode });
}
