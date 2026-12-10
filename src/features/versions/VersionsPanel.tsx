/**
 * «Versioni» of a note or a text (src/lib/versions.ts): a side pane with the versions kept, the
 * chosen one compared with the text there now (git style: in green what restoring brings back,
 * in red what it removes), «Ripristina» and «Copia». Texts saved to a file add the versions of
 * the file's Cronologia (`extra`).
 */
import { Copy, History, RotateCcw, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { fmtSize } from "../../lib/jobs";
import { whenLabel } from "../../lib/noteText";
import { notify, notifyError } from "../../lib/notify";
import { REASON_LABEL, versionsApi, type Version, type VersionKind } from "../../lib/versions";
import { FileDiff } from "../terminal/FileDiff";

/** A version shown in the list: one of ours, or one from elsewhere (a file's Cronologia). */
export interface VersionEntry {
  key: string;
  ts: number;
  label: string;
  size: number;
  read: () => Promise<string>;
  /** Ours (restored through the backend for a note). */
  version?: Version;
}

export const entryOf = (v: Version): VersionEntry => ({ key: `v${v.id}`, ts: v.ts, label: REASON_LABEL[v.reason] ?? v.reason, size: v.size, read: () => versionsApi.read(v.id).then((r) => r.body), version: v });

export function VersionsPanel({
  kind,
  itemId,
  name,
  current,
  stamp,
  extra,
  onRestore,
  onClose,
  overlay = false,
}: {
  kind: VersionKind;
  itemId: string;
  /** For the highlighting («nota.md», the file's name). */
  name: string;
  current: string;
  /** Changes when the item is saved: the list is read again. */
  stamp?: string | number;
  extra?: () => Promise<VersionEntry[]>;
  onRestore: (e: VersionEntry, body: string) => Promise<void> | void;
  onClose: () => void;
  /** Little room (a narrow pane): over the text, on the right, instead of beside it. */
  overlay?: boolean;
}) {
  const pane = usePaneSize("versions", { def: 420, min: 260, max: 1000, edge: "start", reserve: 320 });
  const split = usePaneSize("versionsList", { axis: "y", def: 200, min: 80, max: 600, reserve: 160 });
  const [list, setList] = useState<VersionEntry[] | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [body, setBody] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(0);

  useEffect(() => {
    let alive = true;
    void Promise.all([versionsApi.list(kind, itemId).then((l) => l.map(entryOf)), extra ? extra().catch(() => []) : Promise.resolve([])]).then(
      ([ours, more]) => alive && setList([...ours, ...more].sort((a, b) => b.ts - a.ts)),
      (e) => (notifyError(e, "Versioni non lette"), alive && setList([])),
    );
    return () => {
      alive = false;
    };
  }, [kind, itemId, stamp, reload]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => setSel(null), [itemId]);
  const chosen = list?.find((e) => e.key === sel) ?? null;
  useEffect(() => {
    setBody(null);
    if (!chosen) return;
    let alive = true;
    chosen.read().then((b) => alive && setBody(b), (e) => notifyError(e, "Versione non letta"));
    return () => {
      alive = false;
    };
  }, [chosen?.key]); // eslint-disable-line react-hooks/exhaustive-deps

  const restore = async () => {
    if (!chosen || body === null) return;
    setBusy(true);
    try {
      await onRestore(chosen, body);
      notify(`Ripristinata la versione di ${whenLabel(new Date(chosen.ts).toISOString())}: quella di prima è tra le Versioni`);
      setSel(null);
    } catch (e) {
      notifyError(e, "Versione non ripristinata");
    } finally {
      setBusy(false);
    }
  };

  /** For good (a password pasted by mistake): one version, or all those of this note or text. */
  const remove = async (one: VersionEntry | null) => {
    const ours = list?.filter((e) => e.version) ?? [];
    if (one ? !one.version : !ours.length) return;
    const ok = await confirmDialog(
      one
        ? { title: "Eliminare questa versione?", body: "Viene cancellata da questo Mac e non si può più ripristinare.", confirmLabel: "Elimina", danger: true }
        : { title: `Eliminare tutte le versioni (${ours.length})?`, body: "Vengono cancellate da questo Mac; il testo di adesso resta com'è.", confirmLabel: "Elimina tutte", danger: true },
    );
    if (!ok) return;
    try {
      await versionsApi.remove(kind, one ? { id: one.version!.id } : { item: itemId });
      setSel(null);
      setReload((n) => n + 1);
    } catch (e) {
      notifyError(e, "Versioni non eliminate");
    }
  };

  return (
    <aside data-versions className={`flex shrink-0 flex-col border-l border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-950 ${overlay ? "absolute inset-y-0 right-0 z-20 shadow-xl" : "relative"}`} style={{ width: overlay ? `min(${pane.size}px, calc(100% - 40px))` : pane.size, maxWidth: overlay ? undefined : "70%" }}>
      {pane.handle}
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-sm dark:border-zinc-800">
        <History className="size-4 text-sky-600" />
        <span className="font-medium">Versioni</span>
        <span className="text-xs text-zinc-500">{list ? (list.length === 1 ? "1 salvata" : `${list.length} salvate`) : "…"}</span>
        <div className="flex-1" />
        {!!list?.some((e) => e.version) && (
          <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-red-600 dark:hover:bg-zinc-800" title="Elimina tutte le versioni (per esempio dopo aver incollato una password)" onClick={() => void remove(null)}>
            <Trash2 className="size-3.5" />
          </button>
        )}
        <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi le Versioni" onClick={onClose}>
          <X className="size-4" />
        </button>
      </div>
      <div className="relative shrink-0 overflow-y-auto border-b border-zinc-200 p-1 dark:border-zinc-800" style={{ height: split.size }}>
        {split.handle}
        {list && !list.length && (
          <p className="p-2 text-xs text-zinc-500">
            Nessuna versione ancora. Skipper tiene il testo precedente quando lo cambi (al massimo una volta ogni 10 minuti), sempre quando si svuota o si accorcia di molto, e prima delle modifiche dell'Assistente.
          </p>
        )}
        {list?.map((e) => (
          <button key={e.key} className={`flex w-full items-baseline gap-2 rounded px-2 py-1 text-left text-xs ${sel === e.key ? "bg-sky-100 dark:bg-sky-950/50" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setSel(e.key)}>
            <span className="shrink-0 font-medium">{whenLabel(new Date(e.ts).toISOString())}</span>
            <span className="min-w-0 flex-1 truncate text-zinc-500">{e.label}</span>
            <span className="shrink-0 text-zinc-400">{fmtSize(e.size)}</span>
          </button>
        ))}
      </div>
      {chosen ? (
        <>
          <div className="flex flex-wrap items-center gap-1 px-3 py-1.5 text-xs">
            <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={busy || body === null || body === current} onClick={() => void restore()} title="Il testo di adesso viene sostituito da questa versione (e resta tra le Versioni)">
              <RotateCcw className="size-3.5" /> Ripristina
            </button>
            <button className="btn px-2 py-0.5 text-xs" disabled={body === null} onClick={() => body !== null && void navigator.clipboard.writeText(body).then(() => notify("Versione copiata"))}>
              <Copy className="size-3.5" /> Copia
            </button>
            {chosen.version && (
              <button className="btn px-2 py-0.5 text-xs" title="Cancella questa versione da questo Mac" onClick={() => void remove(chosen)}>
                <Trash2 className="size-3.5" /> Elimina
              </button>
            )}
            <span className="text-zinc-500">{body === current ? "Uguale al testo di adesso" : "In verde quello che riporta, in rosso quello che toglie"}</span>
          </div>
          <div className="min-h-0 flex-1 overflow-hidden">{body !== null && <FileDiff name={name} before={current} value={body} editable={false} height="100%" />}</div>
        </>
      ) : (
        <p className="p-3 text-xs text-zinc-500">Scegli una versione per vederla e confrontarla con il testo di adesso.</p>
      )}
    </aside>
  );
}
