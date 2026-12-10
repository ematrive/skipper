import { open } from "@tauri-apps/plugin-dialog";
import { Upload } from "lucide-react";
import { useEffect, useState } from "react";
import { errMsg, toolsApi, type ColumnInfo, type ConnectionConfig, type CsvPreview } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd, confirmTyped } from "../../lib/prodConfirm";
import { fmtSize, startJob } from "../../lib/jobs";
import { Modal } from "../../lib/Modal";

const DELIMS = [
  { value: "auto", label: "automatico" },
  { value: ",", label: "virgola" },
  { value: ";", label: "punto e virgola" },
  { value: "\\t", label: "tabulazione" },
  { value: "|", label: "barra |" },
];

/** CSV/TSV → existing table, with column mapping and preview. */
export function ImportDialog({ conn, schema, table, columns, onClose }: { conn: ConnectionConfig; schema: string; table: string; columns: ColumnInfo[]; onClose: () => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [delim, setDelim] = useState("auto");
  const [header, setHeader] = useState(true);
  const [pv, setPv] = useState<CsvPreview | null>(null);
  const [map, setMap] = useState<string[]>([]);
  const [emptyNull, setEmptyNull] = useState(true);
  const [truncate, setTruncate] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!path) return;
    toolsApi.importPreview({ path, delimiter: delim === "auto" ? null : delim, header }).then(
      (p) => {
        setPv(p);
        setError(null);
        // Auto-map by name (case/space insensitive), skipping generated columns.
        const norm = (s: string) => s.toLowerCase().replace(/[\s_-]/g, "");
        setMap(p.headers.map((h) => columns.find((c) => !c.generated && norm(c.name) === norm(h))?.name ?? ""));
      },
      (e) => setError(errMsg(e)),
    );
  }, [path, delim, header, columns]);

  const pick = async () => {
    const f = await open({ multiple: false, filters: [{ name: "CSV / TSV", extensions: ["csv", "tsv", "txt"] }] });
    if (typeof f === "string") setPath(f);
  };

  const mapped = map.map((t, index) => ({ index, target: t })).filter((m) => m.target);
  const dupTargets = mapped.map((m) => m.target).filter((t, i, a) => a.indexOf(t) !== i);

  const start = async () => {
    if (!path || !pv) return;
    const name = path.split(/[\\/]/).pop();
    const body =
      `${name} (${fmtSize(pv.size)}) → ${schema}.${table}\n${mapped.length} colonne: ${mapped.map((m) => `${pv.headers[m.index]} → ${m.target}`).join(", ")}` +
      (truncate ? "\n\nLa tabella verrà SVUOTATA prima dell'import." : "");
    const ok = !conn.production
      ? await confirmDialog({ title: "Avviare l'import?", body, confirmLabel: "Importa", danger: truncate })
      : truncate
        ? await confirmTyped({ action: "Svuotare la tabella e avviare l'import", target: conn.name, detail: body, name: table, what: "il nome della tabella", button: "Svuota e importa" })
        : await confirmProd({ action: "Avviare l'import", target: conn.name, detail: body, button: "Importa" });
    if (!ok) return;
    startJob("import_start", `Import ${name} → ${table}`, "bytes", {
      id: conn.id,
      request: { schema, table, csv: { path, delimiter: delim === "auto" ? null : delim, header }, columns: mapped, emptyAsNull: emptyNull, truncate },
    });
    onClose();
  };

  return (
    <Modal
      wide
      title={`Importa CSV in ${table}`}
      help="backup-e-trasferimenti#importare-un-csv"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!pv || !mapped.length || dupTargets.length > 0} onClick={start}>
            <Upload className="size-4" /> Importa
          </button>
        </>
      }
    >
      <div className="mb-3 flex items-end gap-2">
        <label className="flex-1">
          <span className="label">File</span>
          <input className="field font-mono text-xs" readOnly value={path ?? ""} placeholder="nessun file" />
        </label>
        <button className="btn" onClick={pick}>
          Scegli…
        </button>
        <label>
          <span className="label">Separatore</span>
          <select className="field w-40" value={delim} onChange={(e) => setDelim(e.target.value)}>
            {DELIMS.map((d) => (
              <option key={d.value} value={d.value}>
                {d.label}
                {d.value === "auto" && pv ? ` (${pv.delimiter === "\\t" ? "tab" : pv.delimiter})` : ""}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-1.5 pb-2 text-xs">
          <input type="checkbox" checked={header} onChange={(e) => setHeader(e.target.checked)} /> prima riga = intestazioni
        </label>
      </div>
      {error && <p className="mb-3 rounded bg-red-50 p-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {pv && (
        <>
          <div className="mb-3 max-h-80 overflow-auto rounded border border-zinc-200 dark:border-zinc-800">
            <table className="text-left text-xs">
              <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
                <tr>
                  {pv.headers.map((h, i) => (
                    <th key={i} className="min-w-36 px-2 py-1 align-top">
                      <div className="mb-1 truncate font-mono">{h}</div>
                      <select
                        className={`field py-0.5 text-xs ${map[i] ? "" : "text-zinc-400"}`}
                        value={map[i] ?? ""}
                        onChange={(e) => setMap(map.map((m, j) => (j === i ? e.target.value : m)))}
                      >
                        <option value="">(ignora)</option>
                        {columns
                          .filter((c) => !c.generated)
                          .map((c) => (
                            <option key={c.name} value={c.name}>
                              → {c.name} ({c.dataType})
                            </option>
                          ))}
                      </select>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {pv.rows.map((r, i) => (
                  <tr key={i} className="border-t border-zinc-100 dark:border-zinc-800">
                    {pv.headers.map((_, j) => (
                      <td key={j} className={`max-w-48 truncate px-2 py-0.5 font-mono ${map[j] ? "" : "text-zinc-400"}`} title={r[j]}>
                        {r[j] ?? ""}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {dupTargets.length > 0 && <p className="mb-2 text-xs text-red-600">Colonne di destinazione usate più volte: {[...new Set(dupTargets)].join(", ")}</p>}
          <div className="flex flex-wrap gap-4 text-sm">
            <label className="flex items-center gap-1.5">
              <input type="checkbox" checked={emptyNull} onChange={(e) => setEmptyNull(e.target.checked)} /> campi vuoti = NULL
            </label>
            <label className="flex items-center gap-1.5">
              <input type="checkbox" checked={truncate} onChange={(e) => setTruncate(e.target.checked)} /> svuota la tabella prima
            </label>
            <span className="text-xs text-zinc-500">
              Prime {pv.rows.length} righe in anteprima · {fmtSize(pv.size)} · inserimento a blocchi, ognuno in una transazione
            </span>
          </div>
        </>
      )}
    </Modal>
  );
}
