import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, Upload } from "lucide-react";
import { useMemo, useState } from "react";
import type { ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmTyped } from "../../lib/prodConfirm";
import { defaultFileName, startJob } from "../../lib/jobs";
import { Modal } from "../../lib/Modal";

type DumpFormat = "sqlGz" | "sql" | "csvZip" | "jsonZip" | "db";
const FORMATS: Record<DumpFormat, { label: string; ext: string; filter: string }> = {
  sqlGz: { label: "SQL compresso (.sql.gz) — consigliato", ext: "sql.gz", filter: "SQL gzip" },
  sql: { label: "SQL (.sql)", ext: "sql", filter: "SQL" },
  csvZip: { label: "CSV, un file per tabella (.zip)", ext: "zip", filter: "ZIP" },
  jsonZip: { label: "JSON, un file per tabella (.zip)", ext: "zip", filter: "ZIP" },
  db: { label: "Copia del database (.db)", ext: "db", filter: "SQLite" },
};

const CONTAINER_KEY = (id: string) => `connector.container.${id}`;

/** Docker container the tools run in (remembered per connection). */
function useContainer(conn: ConnectionConfig) {
  const initial = (() => {
    try {
      const v = localStorage.getItem(CONTAINER_KEY(conn.id));
      if (v != null) return v;
    } catch {
      /* storage unavailable */
    }
    // SinLog servers run MySQL directly on the host: no container by default.
    return "";
  })();
  const [container, setContainer] = useState(initial);
  const remember = () => {
    try {
      localStorage.setItem(CONTAINER_KEY(conn.id), container);
    } catch {
      /* ignore */
    }
  };
  return { container, setContainer, remember };
}

function ContainerField({ conn, value, onChange }: { conn: ConnectionConfig; value: string; onChange: (v: string) => void }) {
  const tool = conn.kind === "postgres" ? "pg_dump/psql" : "mysqldump/mysql";
  return (
    <label className="mb-3 block">
      <span className="label">Container Docker (avanzato, di solito vuoto)</span>
      <input className="field font-mono" value={value} onChange={(e) => onChange(e.target.value)} placeholder="vuoto = strumenti installati sul server (consigliato)" />
      <span className="mt-1 block text-xs text-zinc-500">
        {value.trim()
          ? `Esegue docker exec ${value.trim()} ${tool} ${conn.ssh ? "sul server SSH" : "su questo Mac"}.`
          : `Usa ${tool} ${conn.ssh ? "installati sul server SSH" : "installati su questo Mac"}, verso ${conn.host || "127.0.0.1"}.`}
      </span>
    </label>
  );
}

export function DumpDialog({ conn, schema, tables, onClose }: { conn: ConnectionConfig; schema: string; tables: string[]; onClose: () => void }) {
  const { container, setContainer, remember } = useContainer(conn);
  const [all, setAll] = useState(true);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [q, setQ] = useState("");
  const [mode, setMode] = useState<"full" | "schemaOnly" | "dataOnly">("full");
  const [routines, setRoutines] = useState(true);
  const sqlite = conn.kind === "sqlite";
  const formats: DumpFormat[] = sqlite ? ["db", "csvZip", "jsonZip"] : ["sqlGz", "sql", "csvZip", "jsonZip"];
  const [format, setFormat] = useState<DumpFormat>(formats[0]);
  const [sep, setSep] = useState(";");
  const isZip = format === "csvZip" || format === "jsonZip";
  const usesTool = !isZip && !sqlite;
  const shown = useMemo(() => tables.filter((t) => t.toLowerCase().includes(q.toLowerCase())), [tables, q]);

  const start = async () => {
    const f = FORMATS[format];
    const ext = f.ext.split(".").pop()!;
    const path = await save({
      defaultPath: defaultFileName([conn.name, sqlite ? "" : schema, format === "csvZip" ? "csv" : format === "jsonZip" ? "json" : ""], f.ext),
      filters: [format === "db" ? { name: "SQLite", extensions: ["db", "sqlite"] } : { name: f.filter, extensions: [ext] }],
    });
    if (!path) return;
    remember();
    const list = all ? [] : [...picked];
    const what = (format === "db" ? "copia" : all ? schema : `${list.length} tabelle di ${schema}`) + (format === "sqlGz" || format === "db" ? "" : ` (${FORMATS[format].ext})`);
    startJob("dump_start", `Dump ${conn.name} — ${what}`, "bytes", {
      id: conn.id,
      request: {
        schema,
        tables: list,
        mode,
        container: container.trim() || null,
        routines,
        path,
        format: format === "db" ? "sqlGz" : format,
        separator: format === "csvZip" ? sep : null,
      },
    });
    onClose();
  };

  return (
    <Modal
      title={sqlite ? `Copia del database — ${conn.name}` : `Dump di ${schema} — ${conn.name}`}
      help="backup-e-trasferimenti#dump-del-database"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!all && picked.size === 0} onClick={start}>
            <Download className="size-4" /> Scegli file e avvia
          </button>
        </>
      }
    >
      <div className="mb-3 flex gap-3">
        <label className="flex-1">
          <span className="label">Formato</span>
          <select className="field" value={format} onChange={(e) => setFormat(e.target.value as DumpFormat)}>
            {formats.map((f) => (
              <option key={f} value={f}>
                {FORMATS[f].label}
              </option>
            ))}
          </select>
        </label>
        {format === "csvZip" && (
          <label className="w-44">
            <span className="label">Separatore</span>
            <select className="field" value={sep} onChange={(e) => setSep(e.target.value)}>
              <option value=";">punto e virgola</option>
              <option value=",">virgola</option>
              <option value={"\t"}>tabulazione</option>
            </select>
          </label>
        )}
      </div>
      <p className="mb-3 text-zinc-600 dark:text-zinc-300">
        {format === "db"
          ? "Crea una copia coerente del file (VACUUM INTO), anche mentre è in uso."
          : isZip
            ? `Solo i dati: ogni tabella diventa un file ${format === "csvZip" ? "CSV (UTF-8, con intestazione; il punto e virgola è quello che Excel in italiano apre direttamente)" : "JSON (array di oggetti)"} dentro l'archivio. Le righe vengono lette con una SELECT dalla connessione già aperta; la struttura, le viste e le procedure non sono incluse.`
            : `Il dump viene generato ${conn.ssh ? "sul server" : "localmente"} con ${conn.kind === "postgres" ? "pg_dump" : "mysqldump"} e trasferito compresso con gzip${format === "sql" ? ", poi decompresso mentre viene salvato" : ""} (${conn.kind === "mysql" ? "--single-transaction: nessun lock sulle tabelle InnoDB" : "snapshot coerente"}).`}
      </p>
      {format !== "db" && (
        <>
          <div className="mb-3 flex gap-4">
            <label className="flex items-center gap-1.5">
              <input type="radio" checked={all} onChange={() => setAll(true)} /> Tutto {conn.kind === "postgres" ? "lo schema" : "il database"}
            </label>
            <label className="flex items-center gap-1.5">
              <input type="radio" checked={!all} onChange={() => setAll(false)} /> Solo alcune tabelle
            </label>
          </div>
          {!all && (
            <div className="mb-3 rounded-md border border-zinc-200 dark:border-zinc-800">
              <div className="flex items-center gap-2 border-b border-zinc-200 p-1.5 dark:border-zinc-800">
                <input className="field py-1" placeholder="filtra" value={q} onChange={(e) => setQ(e.target.value)} />
                <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => setPicked(new Set([...picked, ...shown]))}>
                  tutte
                </button>
                <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => setPicked(new Set())}>
                  nessuna
                </button>
              </div>
              <div className="max-h-48 overflow-auto p-1.5">
                {shown.map((t) => (
                  <label key={t} className="flex items-center gap-1.5 px-1 font-mono text-xs">
                    <input
                      type="checkbox"
                      checked={picked.has(t)}
                      onChange={(e) => {
                        const n = new Set(picked);
                        if (e.target.checked) n.add(t);
                        else n.delete(t);
                        setPicked(n);
                      }}
                    />
                    {t}
                  </label>
                ))}
              </div>
              <div className="border-t border-zinc-200 px-2 py-1 text-xs text-zinc-500 dark:border-zinc-800">{picked.size} selezionate</div>
            </div>
          )}
          {usesTool && (
            <div className="mb-3 flex gap-3">
              <label className="flex flex-1 flex-col">
                <span className="label">Contenuto</span>
                <select className="field" value={mode} onChange={(e) => setMode(e.target.value as typeof mode)}>
                  <option value="full">Struttura e dati</option>
                  <option value="schemaOnly">Solo struttura</option>
                  <option value="dataOnly">Solo dati</option>
                </select>
              </label>
              {conn.kind === "mysql" && (
                // Empty label like «Contenuto»; the box below stretches to the select's exact height
                // and centers the checkbox in it, whatever height the native select has.
                <div className="flex flex-col">
                  <span className="label" aria-hidden>
                    &nbsp;
                  </span>
                  <label className="flex flex-1 items-center gap-1.5 whitespace-nowrap">
                    <input type="checkbox" className="m-0" checked={routines} onChange={(e) => setRoutines(e.target.checked)} />
                    <span className="leading-none">procedure e funzioni</span>
                  </label>
                </div>
              )}
            </div>
          )}
          {usesTool && <ContainerField conn={conn} value={container} onChange={setContainer} />}
        </>
      )}
    </Modal>
  );
}

export function RestoreDialog({ conn, schema, schemas, onClose }: { conn: ConnectionConfig; schema: string; schemas: string[]; onClose: () => void }) {
  const { container, setContainer, remember } = useContainer(conn);
  const [target, setTarget] = useState(schema);
  const [file, setFile] = useState<string | null>(null);

  const pick = async () => {
    const f = await open({ multiple: false, filters: [{ name: "SQL", extensions: ["sql", "gz"] }] });
    if (typeof f === "string") setFile(f);
  };

  const start = async () => {
    if (!file) return;
    const name = file.split(/[\\/]/).pop();
    const detail = `${name} verrà eseguito su ${target}.\nLe tabelle presenti nel dump vengono ricreate (DROP TABLE + CREATE): i loro dati attuali andranno persi.`;
    const ok = conn.production
      ? await confirmTyped({ action: "Ripristinare il dump", target: conn.name, detail, name: conn.name, what: "il nome della connessione", button: "Ripristina in produzione" })
      : await confirmDialog({ title: `Ripristinare su ${conn.name}?`, body: detail, confirmLabel: "Ripristina", danger: true });
    if (!ok) return;
    remember();
    startJob("restore_start", `Ripristino ${name} → ${conn.name}/${target}`, "bytes", {
      id: conn.id,
      request: { schema: target, container: container.trim() || null, path: file },
    });
    onClose();
  };

  return (
    <Modal
      title={`Ripristina da file — ${conn.name}`}
      help="backup-e-trasferimenti#ripristinare-un-dump"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-danger" disabled={!file || !target} onClick={start}>
            <Upload className="size-4" /> Ripristina
          </button>
        </>
      }
    >
      <label className="mb-3 block">
        <span className="label">File .sql o .sql.gz</span>
        <div className="flex gap-2">
          <input className="field font-mono text-xs" readOnly value={file ?? ""} placeholder="nessun file" />
          <button className="btn shrink-0" onClick={pick}>
            Scegli…
          </button>
        </div>
      </label>
      <label className="mb-3 block">
        <span className="label">{conn.kind === "postgres" ? "Database (schema dal file)" : "Database di destinazione"}</span>
        <select className="field" value={target} onChange={(e) => setTarget(e.target.value)}>
          {schemas.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
      </label>
      <ContainerField conn={conn} value={container} onChange={setContainer} />
      <p className="text-xs text-zinc-500">Il file viene inviato compresso e decompresso sul server; in caso di errore si ferma alla prima istruzione fallita (quelle già eseguite restano applicate).</p>
    </Modal>
  );
}
