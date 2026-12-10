/**
 * Quick copy between connections: what drag & drop and the context menus open.
 * Tables or selected rows, columns mapped by name, existing rows updated / skipped,
 * missing tables created (same DB kind). The full CopyDialog stays one click away.
 */
import { AlertTriangle, ArrowDown, ArrowRight, BookmarkPlus, Check, Loader2, Plus, Save, Settings2, X } from "lucide-react";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { serverPrefix, api, errMsg, sqlApi, withHostKeyPrompt, type Cell, type ConnectionConfig, type DbObject } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { profilesApi, type MappedProfileRequest } from "../../lib/profiles";
import { startJob, whenJobEnds } from "../../lib/jobs";
import { Modal } from "../../lib/Modal";
import type { MenuItem } from "../../lib/ContextMenu";
import { CopyDialog } from "./ExportCopy";
import { supports } from "../../lib/capabilities";

export interface QuickCopySpec {
  source: { connId?: string; schema?: string; tables?: string[]; table?: string; keys?: Record<string, Cell>[] };
  target: { connId?: string; schema?: string; table?: string };
  /** The end the user still has to choose: "target" (copy to…) or "source" (import from…). */
  pick: "target" | "source";
  /** Initial options (editing a profile). */
  options?: { onConflict: OnConflict; create: boolean; truncate: boolean; noFk: boolean };
  /** Editing this copy profile: "Aggiorna profilo" saves over it. */
  profile?: { id: string; name: string };
}

/** The full copy dialog (column mapping, anonymisation), also opened to edit a profile. */
export interface AdvancedSpec {
  conn: ConnectionConfig;
  schema: string;
  table: string;
  target: { connId: string; schema: string; table: string };
  initialRequest?: MappedProfileRequest;
  profile?: { id: string; name: string };
}

type OnConflict = "update" | "skip" | "error";

let current: QuickCopySpec | null = null;
const listeners = new Set<() => void>();
const set = (s: QuickCopySpec | null) => {
  current = s;
  listeners.forEach((l) => l());
};

export const openQuickCopy = (s: QuickCopySpec) => set(s);

let advancedSpec: AdvancedSpec | null = null;
const setAdvancedSpec = (a: AdvancedSpec | null) => {
  advancedSpec = a;
  listeners.forEach((l) => l());
};
export const openAdvancedCopy = (a: AdvancedSpec) => setAdvancedSpec(a);

/** Tells mounted workspaces that a schema's object list changed. */
export const OBJECTS_CHANGED = "connector:objects-changed";
/** Tells the shell that connections were opened (sidebar dots). */
export const CONNECTIONS_CHANGED = "connector:connections-changed";

export function QuickCopyHost() {
  const spec = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
  const advanced = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => advancedSpec,
  );
  return (
    <>
      {spec && <QuickCopy key={JSON.stringify(spec)} spec={spec} onClose={() => set(null)} onAdvanced={(a) => (set(null), setAdvancedSpec(a))} />}
      {advanced && (
        <CopyDialog
          key={JSON.stringify(advanced)}
          conn={advanced.conn}
          schema={advanced.schema}
          table={advanced.table}
          filter={advanced.initialRequest?.filter ?? ""}
          initialTarget={advanced.target}
          initialRequest={advanced.initialRequest}
          profile={advanced.profile}
          onClose={() => setAdvancedSpec(null)}
        />
      )}
    </>
  );
}

/** Schemas and tables of a connection (opening it if needed). */
export function useSide(connId: string, wantSchema: string | undefined, fallbackSchema?: string) {
  const [schemas, setSchemas] = useState<string[]>([]);
  const [schema, setSchema] = useState("");
  const [objects, setObjects] = useState<DbObject[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setSchemas([]);
    setSchema("");
    setObjects(null);
    setError(null);
    if (!connId) return;
    setLoading(true);
    withHostKeyPrompt(() => sqlApi.listSchemas(connId))
      .then((s) => {
        setSchemas(s.schemas);
        const pick = [wantSchema, fallbackSchema, s.current ?? undefined].find((x) => x && s.schemas.includes(x));
        setSchema(pick ?? s.schemas[0] ?? "");
        window.dispatchEvent(new Event(CONNECTIONS_CHANGED));
      }, (e) => setError(errMsg(e)))
      .finally(() => setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connId]);
  useEffect(() => {
    if (!connId || !schema) return;
    setObjects(null);
    sqlApi.listObjects(connId, schema).then(setObjects, (e) => setError(errMsg(e)));
  }, [connId, schema]);
  const tables = useMemo(() => (objects ?? []).filter((o) => o.kind === "table"), [objects]);
  return { schemas, schema, setSchema, objects, tables, loading, error };
}

const fmtRows = (n: string | null | undefined) => (n == null ? "" : `~${Number(n).toLocaleString("it")}`);

function QuickCopy({
  spec,
  onClose,
  onAdvanced,
}: {
  spec: QuickCopySpec;
  onClose: () => void;
  onAdvanced: (a: AdvancedSpec) => void;
}) {
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  useEffect(() => {
    api.listConnections().then((cs) => setConns(cs.filter((c) => supports(c.kind, "copy"))));
  }, []);
  const [srcId, setSrcId] = useState(spec.source.connId ?? "");
  const [dstId, setDstId] = useState(spec.target.connId ?? "");
  const srcConn = conns.find((c) => c.id === srcId);
  const dstConn = conns.find((c) => c.id === dstId);
  const src = useSide(srcId, spec.source.schema, spec.target.schema);
  const dst = useSide(dstId, spec.target.schema, spec.source.schema);

  const rowsMode = !!spec.source.keys;
  // Tables to copy (source names). Preselected ones, or all unchecked to choose from.
  const initial = spec.source.keys ? [spec.source.table!] : (spec.source.tables ?? (spec.target.table ? [spec.target.table] : []));
  const chooser = !rowsMode && initial.length === 0;
  const [checked, setChecked] = useState<Set<string>>(new Set(initial));
  const [rowFilter, setRowFilter] = useState("");
  const [onConflict, setOnConflict] = useState<OnConflict>(spec.options?.onConflict ?? "update");
  const [create, setCreate] = useState(spec.options?.create ?? true);
  const [truncate, setTruncate] = useState(spec.options?.truncate ?? false);
  const [noFk, setNoFk] = useState(spec.options?.noFk ?? (initial.length > 1 || chooser));
  const [busy, setBusy] = useState(false);

  const sameKind = !!srcConn && !!dstConn && srcConn.kind === dstConn.kind;
  const single = !rowsMode && checked.size === 1 && !chooser;
  // Target name: the dropped-on table for a single table, otherwise the same name.
  const targetName = (t: string) => (checked.size === 1 && spec.target.table ? spec.target.table : t);
  const items = [...checked].sort().map((t) => ({ source: t, target: targetName(t) }));
  const srcNames = new Set(src.tables.map((t) => t.name));
  const dstNames = new Set((dst.objects ?? []).filter((o) => o.kind === "table" || o.kind === "view").map((o) => o.name));
  const status = (s: string, t: string): { ok: boolean; text: string } => {
    if (src.objects && !srcNames.has(s)) return { ok: false, text: "manca nella sorgente" };
    if (!dst.objects) return { ok: true, text: "" };
    if (dstNames.has(t)) return { ok: true, text: "esiste" };
    if (!sameKind) return { ok: false, text: "manca: con database di tipo diverso va creata prima" };
    return create ? { ok: true, text: "verrà creata" } : { ok: false, text: "manca (attiva «crea»)" };
  };
  const sameEnd = srcId === dstId && src.schema === dst.schema && items.some((i) => i.source === i.target);
  const blocked = !srcId || !dstId || !src.schema || !dst.schema || !items.length || sameEnd || items.some((i) => !status(i.source, i.target).ok);

  const shown = chooser ? src.tables.filter((t) => t.name.toLowerCase().includes(rowFilter.toLowerCase())) : [];

  const request = () => ({
    sourceSchema: src.schema,
    targetSchema: dst.schema,
    items: items.map((i) => ({ sourceTable: i.source, targetTable: i.target, keys: spec.source.keys ?? null })),
    onConflict,
    createIfMissing: create && sameKind,
    truncate: !rowsMode && truncate,
    disableFk: noFk && dstConn?.kind !== "postgres",
  });

  /** Saves this copy (tables and options, never selected rows) as a profile. */
  const saveProfile = async (update: boolean) => {
    let name = spec.profile?.name ?? "";
    if (!update) {
      const v = await formDialog({
        title: "Salva come profilo di copia",
        body: "Lo ritrovi in «Profili di copia» nella barra laterale e in ⌘K, per rilanciarlo con un clic.",
        fields: [{ name: "name", label: "Nome", value: name || `${items.map((i) => i.source).join(", ").slice(0, 40)} → ${dstConn?.name ?? ""}`, placeholder: "es. anagrafiche PROD → staging" }],
        confirmLabel: "Salva",
      });
      if (!v?.name.trim()) return;
      name = v.name.trim();
    }
    const r = request();
    await profilesApi.upsert({
      id: update ? spec.profile!.id : undefined,
      name,
      data: { kind: "quick", sourceId: srcId, targetId: dstId, request: { ...r, items: r.items.map((i) => ({ ...i, keys: null })) } },
    });
    onClose();
  };

  const start = async () => {
    if (!srcConn || !dstConn) return;
    const what = rowsMode ? `${spec.source.keys!.length} righe di ${spec.source.table}` : items.length === 1 ? items[0].source : `${items.length} tabelle`;
    const conflictText = { update: "le righe già presenti verranno AGGIORNATE", skip: "le righe già presenti verranno lasciate com'erano", error: "si ferma alla prima riga già presente" }[onConflict];
    if (dstConn.production || truncate) {
      const body =
        `Da ${srcConn.name} · ${src.schema}\na ${dstConn.name} · ${dst.schema}\n\n` +
        items.map((i) => `${i.source}${i.target !== i.source ? ` → ${i.target}` : ""}`).join("\n") +
        `\n\nDuplicati: ${conflictText}.` +
        (truncate ? "\nLe tabelle di destinazione verranno SVUOTATE prima." : "");
      const ok = dstConn.production
        ? await confirmProd({ action: `Copiare ${what}`, target: dstConn.name, detail: body, button: "Copia" })
        : await confirmDialog({ title: `Copiare ${what}?`, body, confirmLabel: "Copia", danger: true });
      if (!ok) return;
    }
    setBusy(true);
    const title = `Copia ${what} → ${dstConn.name}`;
    const targetSchema = dst.schema;
    const id = await startJob("quick_copy_start", title, "rows", { id: srcId, targetId: dstId, request: request() });
    whenJobEnds(id).then((j) => j?.status === "done" && window.dispatchEvent(new CustomEvent(OBJECTS_CHANGED, { detail: { connId: dstId, schema: targetSchema } })));
    onClose();
  };

  const connSelect = (value: string, onChange: (v: string) => void, locked: boolean, exclude?: string) => (
    <select className="field" value={value} disabled={locked} onChange={(e) => onChange(e.target.value)}>
      <option value="">— scegli —</option>
      {conns
        .filter((c) => c.id !== exclude || c.id === value)
        .map((c) => (
          <option key={c.id} value={c.id}>
            {serverPrefix(c)}
            {c.name}
            {c.production ? " (PROD)" : ""}
          </option>
        ))}
    </select>
  );
  const schemaSelect = (side: ReturnType<typeof useSide>) => (
    <select className="field font-mono" value={side.schema} onChange={(e) => side.setSchema(e.target.value)} disabled={!side.schemas.length}>
      {side.schemas.map((s) => (
        <option key={s}>{s}</option>
      ))}
    </select>
  );
  const prod = dstConn?.production;

  return (
    <Modal
      title={rowsMode ? `Copia ${spec.source.keys!.length} righe di ${spec.source.table}` : spec.pick === "source" ? "Importa da un'altra connessione" : "Copia in un'altra connessione"}
      help="backup-e-trasferimenti#copia-rapida"
      onClose={onClose}
      footer={
        <>
          {single && srcConn && spec.pick === "target" && (
            <button
              className="btn mr-auto"
              disabled={!dstId || !dst.schema}
              title="Mappatura delle colonne, anonimizzazione, filtro WHERE"
              onClick={() => onAdvanced({ conn: srcConn, schema: src.schema, table: items[0].source, target: { connId: dstId, schema: dst.schema, table: items[0].target } })}
            >
              <Settings2 className="size-4" /> Opzioni avanzate…
            </button>
          )}
          {!rowsMode && (
            <button
              className={`btn ${single && srcConn && spec.pick === "target" ? "" : "mr-auto"}`}
              disabled={blocked}
              title="Salva tabelle e opzioni per rilanciare questa copia con un clic"
              onClick={() => saveProfile(false)}
            >
              <BookmarkPlus className="size-4" /> {spec.profile ? "Salva come nuovo…" : "Salva come profilo…"}
            </button>
          )}
          {spec.profile && (
            <button className="btn" disabled={blocked} onClick={() => saveProfile(true)}>
              <Save className="size-4" /> Aggiorna «{spec.profile.name}»
            </button>
          )}
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className={`btn ${prod ? "bg-red-600 text-white hover:bg-red-700" : "btn-primary"}`} disabled={blocked || busy} onClick={start}>
            {busy ? <Loader2 className="size-4 animate-spin" /> : <ArrowRight className="size-4" />} Copia
          </button>
        </>
      }
    >
      <div className="grid grid-cols-[5.5rem_1fr_11rem] items-center gap-2">
        <span className="label mb-0">Da</span>
        {connSelect(srcId, setSrcId, spec.pick !== "source", dstId)}
        {schemaSelect(src)}
        <span />
        <ArrowDown className="size-4 text-zinc-400" />
        <span />
        <span className="label mb-0">A</span>
        {connSelect(dstId, setDstId, spec.pick !== "target", srcId)}
        {schemaSelect(dst)}
      </div>
      {(src.loading || dst.loading) && <Loader2 className="mt-2 size-4 animate-spin" />}
      {[src.error, dst.error].filter(Boolean).map((e) => (
        <p key={e} className="mt-2 rounded bg-red-50 p-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">
          {e}
        </p>
      ))}
      {prod && (
        <p className="mt-3 flex items-center gap-2 rounded border border-red-300 bg-red-50 p-2 text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-300">
          <AlertTriangle className="size-4 shrink-0" /> Destinazione di PRODUZIONE: verrà chiesta una conferma.
        </p>
      )}

      {chooser ? (
        <div className="mt-3">
          <div className="mb-1 flex items-center gap-2">
            <input className="field py-1" placeholder="Filtra tabelle…" value={rowFilter} onChange={(e) => setRowFilter(e.target.value)} />
            <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => setChecked(new Set([...checked, ...shown.map((t) => t.name)]))}>
              Tutte
            </button>
            <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => setChecked(new Set())}>
              Nessuna
            </button>
          </div>
          <div className="max-h-64 overflow-y-auto rounded border border-zinc-200 dark:border-zinc-800">
            {shown.map((t) => {
              const st = checked.has(t.name) ? status(t.name, t.name) : null;
              return (
                <label key={t.name} className="flex items-center gap-2 border-b border-zinc-100 px-2 py-1 last:border-0 dark:border-zinc-800">
                  <input
                    type="checkbox"
                    checked={checked.has(t.name)}
                    onChange={(e) => {
                      const n = new Set(checked);
                      if (e.target.checked) n.add(t.name);
                      else n.delete(t.name);
                      setChecked(n);
                    }}
                  />
                  <span className="flex-1 truncate font-mono">{t.name}</span>
                  {st && <span className={`text-xs ${st.ok ? "text-zinc-500" : "text-red-600"}`}>{st.text}</span>}
                  <span className="w-20 text-right text-xs text-zinc-400 tabular-nums">{fmtRows(t.rowEstimate)}</span>
                </label>
              );
            })}
            {src.objects && !shown.length && <p className="p-3 text-center text-zinc-500">Nessuna tabella</p>}
          </div>
        </div>
      ) : (
        <ul className="mt-3 max-h-56 overflow-y-auto rounded border border-zinc-200 dark:border-zinc-800">
          {items.map((i) => {
            const st = status(i.source, i.target);
            const est = src.tables.find((t) => t.name === i.source)?.rowEstimate;
            return (
              <li key={i.source} className="flex items-center gap-2 border-b border-zinc-100 px-2 py-1.5 last:border-0 dark:border-zinc-800">
                {st.ok ? (st.text === "verrà creata" ? <Plus className="size-3.5 text-emerald-600" /> : <Check className="size-3.5 text-emerald-600" />) : <X className="size-3.5 text-red-600" />}
                <span className="font-mono">{i.source}</span>
                {i.target !== i.source && (
                  <>
                    <ArrowRight className="size-3 text-zinc-400" />
                    <span className="font-mono">{i.target}</span>
                  </>
                )}
                <span className={`ml-auto text-xs ${st.ok ? "text-zinc-500" : "text-red-600"}`}>{st.text}</span>
                <span className="w-20 text-right text-xs text-zinc-400 tabular-nums">{rowsMode ? `${spec.source.keys!.length} righe` : fmtRows(est)}</span>
              </li>
            );
          })}
        </ul>
      )}
      {sameEnd && <p className="mt-2 text-amber-600">Sorgente e destinazione coincidono.</p>}

      <fieldset className="mt-3">
        <legend className="label">Se la riga esiste già (stessa chiave)</legend>
        <div className="flex flex-wrap gap-4">
          {(
            [
              ["update", "aggiornala"],
              ["skip", "lasciala com'è"],
              ["error", "fermati con un errore"],
            ] as const
          ).map(([v, l]) => (
            <label key={v} className="flex items-center gap-1.5">
              <input type="radio" name="onConflict" checked={onConflict === v} onChange={() => setOnConflict(v)} /> {l}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="mt-3 flex flex-wrap gap-4">
        <label className={`flex items-center gap-1.5 ${sameKind ? "" : "opacity-50"}`} title={sameKind ? "" : "Solo fra database dello stesso tipo"}>
          <input type="checkbox" checked={create && sameKind} disabled={!sameKind} onChange={(e) => setCreate(e.target.checked)} /> crea le tabelle mancanti
        </label>
        {!rowsMode && (
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={truncate} onChange={(e) => setTruncate(e.target.checked)} /> svuota la destinazione prima
          </label>
        )}
        {dstConn && dstConn.kind !== "postgres" && (
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={noFk} onChange={(e) => setNoFk(e.target.checked)} /> disattiva controlli chiavi esterne
          </label>
        )}
      </div>
      <p className="mt-3 text-xs text-zinc-500">
        Le colonne vengono abbinate per nome; quelle che mancano nella destinazione sono ignorate e segnalate alla fine. Per mappature diverse o
        anonimizzazione usa «Opzioni avanzate».
      </p>
    </Modal>
  );
}

/** SQL connections (and which are open), refreshed when connections change. */
export function useSqlConnections() {
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [open, setOpen] = useState<Set<string>>(new Set());
  useEffect(() => {
    const load = () => {
      api.listConnections().then((cs) => setConns(cs.filter((c) => supports(c.kind, "copy"))), () => {});
      api.listOpen().then((ids) => setOpen(new Set(ids)), () => {});
    };
    load();
    window.addEventListener(CONNECTIONS_CHANGED, load);
    window.addEventListener("focus", load);
    return () => {
      window.removeEventListener(CONNECTIONS_CHANGED, load);
      window.removeEventListener("focus", load);
    };
  }, []);
  return { conns, open };
}

/** Submenu entries "connection" for "Copia in ▸": open ones first, then the same customer. */
export function connectionItems(conns: ConnectionConfig[], open: Set<string>, from: string, pick: (c: ConnectionConfig) => void): MenuItem[] {
  const group = conns.find((c) => c.id === from)?.group;
  const rank = (c: ConnectionConfig) => (open.has(c.id) ? 0 : c.group && c.group === group ? 1 : 2);
  return conns
    .filter((c) => c.id !== from)
    .sort((a, b) => rank(a) - rank(b) || a.group.localeCompare(b.group) || a.name.localeCompare(b.name))
    .map((c) => ({
      key: c.id,
      label: (
        <span className="flex items-center gap-1.5">
          <span className={`size-1.5 shrink-0 rounded-full ${open.has(c.id) ? "bg-emerald-500" : "bg-zinc-300 dark:bg-zinc-600"}`} />
          <span className="truncate">
            {serverPrefix(c) ? <span className="text-zinc-400">{serverPrefix(c)}</span> : null}
            {c.name}
          </span>
          {c.production && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
        </span>
      ),
      onClick: () => pick(c),
    }));
}
