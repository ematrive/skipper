/** "Profili di copia": saved copies, run again with one click. */
import { ArrowRight, BookmarkPlus, Copy, Pencil, Play, Trash2, TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, formatWhen, type ConnectionConfig } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { describeProfile, profilesApi, profileTables, PROFILES_CHANGED, runProfile, type CopyProfile } from "../../lib/profiles";
import { HelpButton } from "../help/HelpButton";
import { openAdvancedCopy, openQuickCopy } from "./QuickCopy";

/** Opens the copy dialog the profile came from, prefilled, with "Aggiorna profilo". */
export function editProfile(p: CopyProfile, conns: ConnectionConfig[]) {
  const d = p.data;
  const prof = { id: p.id, name: p.name };
  if (d.kind === "quick") {
    const r = d.request;
    const single = r.items.length === 1 && r.items[0].targetTable !== r.items[0].sourceTable;
    openQuickCopy({
      source: { connId: d.sourceId, schema: r.sourceSchema, tables: r.items.map((i) => i.sourceTable) },
      target: { connId: d.targetId, schema: r.targetSchema, table: single ? r.items[0].targetTable : undefined },
      pick: "target",
      options: { onConflict: r.onConflict, create: r.createIfMissing, truncate: r.truncate, noFk: r.disableFk },
      profile: prof,
    });
  } else {
    const src = conns.find((c) => c.id === d.sourceId);
    if (!src) return;
    const r = d.request;
    openAdvancedCopy({
      conn: src,
      schema: r.sourceSchema,
      table: r.sourceTable,
      target: { connId: d.targetId, schema: r.targetSchema, table: r.targetTable },
      initialRequest: r,
      profile: prof,
    });
  }
}

export function CopyProfilesView({ connections }: { connections: ConnectionConfig[] }) {
  const [list, setList] = useState<CopyProfile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => profilesApi.list().then(setList, (e) => setError(errMsg(e))), []);
  useEffect(() => {
    load();
    window.addEventListener(PROFILES_CHANGED, load);
    return () => window.removeEventListener(PROFILES_CHANGED, load);
  }, [load]);
  const byId = new Map(connections.map((c) => [c.id, c]));

  const rename = async (p: CopyProfile, copy: boolean) => {
    const v = await formDialog({
      title: copy ? "Duplica profilo" : "Rinomina profilo",
      fields: [{ name: "name", label: "Nome", value: copy ? `${p.name} (copia)` : p.name }],
      confirmLabel: copy ? "Duplica" : "Rinomina",
    });
    if (!v?.name.trim()) return;
    await profilesApi.upsert({ id: copy ? undefined : p.id, name: v.name.trim(), data: copy ? { ...p.data, lastRun: undefined } : p.data }).catch((e) => setError(errMsg(e)));
  };
  const remove = async (p: CopyProfile) => {
    if (await confirmDialog({ title: `Eliminare il profilo «${p.name}»?`, body: "Viene eliminato solo il profilo, non i dati.", confirmLabel: "Elimina", danger: true }))
      await profilesApi.remove(p.id).catch((e) => setError(errMsg(e)));
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-4 py-3 dark:border-zinc-800">
        <h1 className="font-semibold">Profili di copia</h1>
        <span className="text-zinc-500">copie ricorrenti, da rilanciare con un clic</span>
        <div className="flex-1" />
        <HelpButton topic="backup-e-trasferimenti#profili-di-copia" />
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto p-4">
        {list && list.length === 0 && (
          <div className="mx-auto mt-10 max-w-lg text-center text-zinc-500">
            <BookmarkPlus className="mx-auto mb-3 size-8 opacity-50" />
            Nessun profilo. Imposta una copia (trascinando una tabella su un'altra connessione, dal tasto destro → «Copia in», o con «Copia in…» nella tabella) e
            premi <b>Salva come profilo…</b>.
          </div>
        )}
        <div className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(420px,1fr))]">
          {list?.map((p) => {
            const d = p.data;
            const src = byId.get(d.sourceId);
            const dst = byId.get(d.targetId);
            const missing = !src || !dst;
            const tables = profileTables(d);
            return (
              <div key={p.id} className={`flex flex-col rounded-lg border bg-white p-3 dark:bg-zinc-900 ${dst?.production ? "border-red-300 dark:border-red-900" : "border-zinc-200 dark:border-zinc-800"}`}>
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-semibold" title={describeProfile(d, connections)}>
                      {p.name}
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-1 text-xs text-zinc-500">
                      <span>{src?.name ?? "?"}</span>
                      <span className="font-mono">· {d.request.sourceSchema}</span>
                      <ArrowRight className="size-3" />
                      <span>{dst?.name ?? "?"}</span>
                      <span className="font-mono">· {d.request.targetSchema}</span>
                      {dst?.production && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
                    </div>
                  </div>
                  <span className="rounded bg-zinc-100 px-1.5 py-0.5 text-[10px] text-zinc-500 dark:bg-zinc-800">{d.kind === "quick" ? "rapida" : "avanzata"}</span>
                </div>
                <div className="mt-2 line-clamp-2 font-mono text-xs text-zinc-600 dark:text-zinc-300" title={tables.map((t) => t.source).join(", ")}>
                  {tables.map((t) => (t.source === t.target ? t.source : `${t.source}→${t.target}`)).join(", ")}
                </div>
                <div className="mt-1 text-xs text-zinc-500">
                  {d.kind === "quick"
                    ? { update: "aggiorna le righe esistenti", skip: "lascia le righe esistenti", error: "errore sui doppioni" }[d.request.onConflict]
                    : `${d.request.columns.length} colonne${d.request.columns.some((c) => c.rule.type !== "none") ? " · anonimizzata" : ""}${d.request.filter ? " · con filtro" : ""}`}
                  {d.request.truncate && <span className="text-amber-600"> · svuota prima</span>}
                </div>
                {missing && (
                  <p className="mt-2 flex items-center gap-1 text-xs text-red-600">
                    <TriangleAlert className="size-3.5" /> Una delle connessioni non esiste più.
                  </p>
                )}
                <div className="mt-auto flex items-center gap-1 pt-3">
                  <span className={`mr-auto text-xs ${d.lastRun && !d.lastRun.ok ? "text-red-600" : "text-zinc-400"}`} title={d.lastRun?.message}>
                    {d.lastRun ? `${d.lastRun.ok ? "✓" : "✗"} ${formatWhen(d.lastRun.at)}${d.lastRun.ok ? ` · ${d.lastRun.rows.toLocaleString("it")} righe` : " · non riuscita"}` : "mai eseguito"}
                  </span>
                  <button className="btn px-2 py-1 text-xs" title="Modifica" disabled={missing} onClick={() => editProfile(p, connections)}>
                    <Pencil className="size-3.5" />
                  </button>
                  <button className="btn px-2 py-1 text-xs" title="Duplica" onClick={() => rename(p, true)}>
                    <Copy className="size-3.5" />
                  </button>
                  <button className="btn px-2 py-1 text-xs" title="Rinomina" onClick={() => rename(p, false)}>
                    Rinomina
                  </button>
                  <button className="btn px-2 py-1 text-xs" title="Elimina" onClick={() => remove(p)}>
                    <Trash2 className="size-3.5" />
                  </button>
                  <button
                    className={`btn px-2.5 py-1 text-xs ${dst?.production ? "bg-red-600 text-white hover:bg-red-700" : "btn-primary"}`}
                    disabled={missing}
                    onClick={() => runProfile(p).catch((e) => setError(errMsg(e)))}
                  >
                    <Play className="size-3.5" /> Esegui
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
