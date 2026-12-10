/**
 * Editor of a service's unit file (Host): the file itself, or an override for the units installed by
 * a package. Saved with sudo (backup of the previous version), then daemon-reload and, if asked, a restart.
 */
import type { Extension } from "@codemirror/state";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import CodeMirror from "@uiw/react-codemirror";
import { AlertTriangle, FileCog, GitCompare, Loader2, RotateCw, Save, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { sinlogApi, toAppError, type ConnectionConfig, type UnitFile, type UnitState } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { useTheme } from "../../lib/theme";
import { FileDiff } from "../terminal/FileDiff";
import { fileType } from "../files/fileTypes";
import { withSudo } from "./services";

type Target = "override" | "original";

export function UnitEditor({ conn, unit, onClose, onSaved }: { conn: ConnectionConfig; unit: string; onClose: () => void; onSaved: (msg: string, state: UnitState) => void }) {
  const { resolved } = useTheme();
  const [f, setF] = useState<UnitFile | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [target, setTarget] = useState<Target>("original");
  const [text, setText] = useState("");
  const [diff, setDiff] = useState(false);
  const [busy, setBusy] = useState<"save" | "restart" | null>(null);
  const [lang, setLang] = useState<Extension>([]);
  const pane = usePaneSize("unitEditor", { axis: "y", def: 420, min: 180, max: 1000, reserve: 260 });

  useEffect(() => {
    void fileType("ini").load().then(setLang, () => {});
    sinlogApi
      .unitFile(conn.id, unit)
      .then((u) => {
        setF(u);
        setTarget(u.packaged ? "override" : "original");
      })
      .catch((e) => setError(toAppError(e).message));
  }, [conn.id, unit]);

  const existingOverride = f?.dropins.find((d) => d.path === f.overridePath)?.content;
  const path = f ? (target === "override" ? f.overridePath : f.path) : "";
  const before = f ? (target === "override" ? (existingOverride ?? "") : f.content) : "";
  useEffect(() => {
    if (f) setText(target === "override" ? (existingOverride ?? "[Service]\n") : f.content);
    setDiff(false);
  }, [f, target]); // eslint-disable-line react-hooks/exhaustive-deps
  const dirty = !!f && text !== before;
  const others = f?.dropins.filter((d) => d.path !== path) ?? [];

  const readOnly = useMemo(() => [lang, EditorView.lineWrapping, EditorState.readOnly.of(true), EditorView.editable.of(false)], [lang]);
  const editable = useMemo(() => [lang, EditorView.lineWrapping], [lang]);

  const close = async () => {
    if (dirty && !(await confirmDialog({ title: "Uscire senza salvare?", body: "Le modifiche al file andranno perse.", confirmLabel: "Esci senza salvare", danger: true }))) return;
    onClose();
  };

  const save = async (restart: boolean) => {
    if (!f) return;
    if (
      conn.production &&
      !(await confirmProd({
        action: `Salvare ${path}`,
        target: conn.name,
        detail: `Skipper tiene una copia della versione attuale accanto al file (.bak), poi esegue systemctl daemon-reload${restart ? ` e riavvia ${unit}` : ""}. Le differenze si vedono con «Differenze».`,
        button: restart ? "Salva e riavvia" : "Salva",
      }))
    )
      return;
    setBusy(restart ? "restart" : "save");
    setError(null);
    try {
      const r = await withSudo(conn, (pw, rem) => sinlogApi.unitSave(conn.id, unit, path, text.endsWith("\n") ? text : `${text}\n`, restart, pw, rem));
      if (!r) return;
      const parts = [`${path} salvato`, "daemon-reload", restart ? `${unit.replace(/\.service$/, "")} riavviato (${r.state.active})` : null, r.backup ? `copia in ${r.backup}` : null].filter(Boolean);
      if (r.warnings) setError(`Salvato, ma systemd-analyze segnala:\n${r.warnings}`);
      onSaved(parts.join(" · "), r.state);
      if (!r.warnings) onClose();
      else setF({ ...f, content: target === "original" ? text : f.content, dropins: target === "override" ? [...others, { path, content: text }] : f.dropins });
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const height = pane.size;
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div
        role="dialog"
        aria-label="File dell'unità"
        className={`anim-pop flex max-h-[96vh] w-[1100px] max-w-[calc(100vw-32px)] flex-col rounded-lg border bg-white shadow-xl dark:bg-zinc-900 ${conn.production ? "border-red-500" : "border-zinc-200 dark:border-zinc-800"}`}
      >
        <header className="flex items-center gap-2 border-b border-zinc-200 px-4 py-2.5 dark:border-zinc-800">
          <FileCog className="size-5 text-zinc-500" />
          <div className="min-w-0 flex-1">
            <div className="font-semibold">{unit}</div>
            <div className="truncate font-mono text-xs text-zinc-500 select-text">{path || "…"}</div>
          </div>
          {conn.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => void close()} title="Chiudi">
            <X className="size-4" />
          </button>
        </header>

        {!f && !error && (
          <p className="flex items-center gap-2 p-4 text-sm text-zinc-500">
            <Loader2 className="size-4 animate-spin" /> Lettura del file…
          </p>
        )}

        {f && (
          <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3 text-sm">
            {f.packaged && (
              <div className="mb-3 rounded-md border border-amber-300 bg-amber-50 p-2.5 text-xs dark:border-amber-900 dark:bg-amber-950/40">
                <div className="mb-1.5 flex items-center gap-1.5 font-semibold text-amber-800 dark:text-amber-300">
                  <AlertTriangle className="size-4" /> File installato da un pacchetto: un aggiornamento lo sovrascrive
                </div>
                <div className="flex flex-wrap gap-4">
                  <label className="flex cursor-pointer items-center gap-1.5">
                    <input type="radio" checked={target === "override"} onChange={() => setTarget("override")} />
                    <span>
                      <b>Override</b> in <code>{f.overridePath}</code> (consigliato: vale solo quello che scrivi, sopra l'originale)
                    </span>
                  </label>
                  <label className="flex cursor-pointer items-center gap-1.5">
                    <input type="radio" checked={target === "original"} onChange={() => setTarget("original")} />
                    <span>Modifica l'originale</span>
                  </label>
                </div>
              </div>
            )}

            <div className="mb-1 flex items-center gap-2 text-xs text-zinc-500">
              <span>{target === "override" ? (existingOverride === undefined ? "Nuovo override: scrivi solo le righe da cambiare, sotto la loro sezione ([Service], [Unit]…)." : "Override esistente.") : "Il file che systemd usa per questo servizio."}</span>
              <div className="flex-1" />
              {dirty && <span className="text-amber-600">modificato</span>}
              <button className={`btn px-2 py-0.5 text-xs ${diff ? "border-sky-500" : ""}`} disabled={!dirty && !diff} onClick={() => setDiff(!diff)}>
                <GitCompare className="size-3.5" /> Differenze
              </button>
            </div>

            <div className="relative" style={{ height }}>
              {target === "override" ? (
                <div className="grid h-full grid-cols-2 gap-2">
                  <div className="flex min-h-0 flex-col">
                    <div className="mb-0.5 truncate font-mono text-[11px] text-zinc-500">{f.path} (sola lettura)</div>
                    <CodeMirror value={f.content} theme={resolved} height={`${height - 18}px`} className="rounded border border-zinc-200 text-xs dark:border-zinc-800" extensions={readOnly} basicSetup={{ foldGutter: false, highlightActiveLine: false }} />
                  </div>
                  <div className="flex min-h-0 flex-col">
                    <div className="mb-0.5 truncate font-mono text-[11px] text-zinc-500">{f.overridePath}</div>
                    {diff ? (
                      <FileDiff name="override.conf" before={before} value={text} onChange={setText} editable height={height - 18} />
                    ) : (
                      <CodeMirror value={text} onChange={setText} theme={resolved} height={`${height - 18}px`} className="rounded border border-zinc-200 text-xs dark:border-zinc-800" extensions={editable} basicSetup={{ foldGutter: false }} autoFocus />
                    )}
                  </div>
                </div>
              ) : diff ? (
                <FileDiff name="unit.conf" before={before} value={text} onChange={setText} editable height={height} />
              ) : (
                <CodeMirror value={text} onChange={setText} theme={resolved} height={`${height}px`} className="rounded border border-zinc-200 text-xs dark:border-zinc-800" extensions={editable} basicSetup={{ foldGutter: false }} autoFocus />
              )}
              {pane.handle}
            </div>

            {others.length > 0 && (
              <details className="mt-3 text-xs">
                <summary className="cursor-pointer text-zinc-500">Altri override attivi ({others.length}): valgono anche loro</summary>
                {others.map((d) => (
                  <div key={d.path} className="mt-2">
                    <div className="font-mono text-zinc-500 select-text">{d.path}</div>
                    <pre className="mt-0.5 max-h-40 overflow-auto rounded bg-zinc-100 p-2 font-mono text-[11px] select-text dark:bg-zinc-950">{d.content}</pre>
                  </div>
                ))}
              </details>
            )}
          </div>
        )}

        {error && <p className="mx-4 mb-2 rounded bg-red-50 p-2 text-sm whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}

        <footer className="flex items-center gap-2 border-t border-zinc-200 px-4 py-2.5 text-xs text-zinc-500 dark:border-zinc-800">
          <span className="min-w-0 flex-1">Si salva con sudo, tenendo una copia .bak della versione attuale; poi systemctl daemon-reload.</span>
          <button className="btn" onClick={() => void close()} disabled={!!busy}>
            Annulla
          </button>
          <button className="btn" onClick={() => void save(false)} disabled={!dirty || !!busy}>
            {busy === "save" ? <Loader2 className="size-4 animate-spin" /> : <Save className="size-4" />} Salva e ricarica
          </button>
          <button className={`btn btn-primary ${conn.production ? "bg-red-600" : ""}`} onClick={() => void save(true)} disabled={!dirty || !!busy}>
            {busy === "restart" ? <Loader2 className="size-4 animate-spin" /> : <RotateCw className="size-4" />} Salva, ricarica e riavvia
          </button>
        </footer>
      </div>
    </div>
  );
}
