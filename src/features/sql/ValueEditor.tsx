/**
 * Footer of the table view: the value of the active cell, in full. Editable columns get a
 * real editor (CodeMirror, JSON-aware) whose "Applica" puts the value among the pending
 * edits of the grid, exactly like inline editing.
 */
import { json, jsonParseLinter } from "@codemirror/lang-json";
import { linter } from "@codemirror/lint";
import { Prec } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import CodeMirror, { type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { Check, Copy, Maximize2, Minimize2, Undo2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Cell } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { formatJson, isJson } from "../../lib/json";
import { useTheme } from "../../lib/theme";

const H_KEY = "valueEditor:h";
const H_DEF = 140;

/** Values edited here rather than inline (also used by the grid to decide). */
export const isLongValue = (v: Cell | undefined) => !!v && (v.length > 80 || v.includes("\n") || isJson(v));

interface Props {
  value: Cell | undefined;
  /** Identity of the cell (row:col): a change with unapplied text asks what to do with it. */
  cellKey: string | null;
  column?: string;
  type?: string;
  editable: boolean;
  nullable: boolean;
  /** Puts the value among the pending edits of that cell. */
  onApply: (cellKey: string, value: Cell) => void;
  /** Incremented by the grid (Invio / F2 / doppio clic on a long value): focus the editor. */
  focusReq: number;
}

function useHeight() {
  const [h, setH] = useState(() => {
    try {
      return Number(localStorage.getItem(H_KEY)) || H_DEF;
    } catch {
      return H_DEF;
    }
  });
  const save = (v: number) => {
    setH(v);
    try {
      localStorage.setItem(H_KEY, String(v));
    } catch {
      /* not persisted */
    }
  };
  return [h, setH, save] as const;
}

export function ValueEditor({ value, cellKey, column, type, editable, nullable, onApply, focusReq }: Props) {
  const { resolved } = useTheme();
  const asJson = !!value && isJson(value);
  const jsonType = /json/i.test(type ?? "");
  const shown = value == null ? "" : asJson ? (formatJson(value) ?? value) : value;
  const [draft, setDraft] = useState(shown);
  const [isNull, setIsNull] = useState(value === null);
  const [keepIndent, setKeepIndent] = useState(false);
  const [h, setH, saveH] = useHeight();
  const [big, setBig] = useState(false);
  const cm = useRef<ReactCodeMirrorRef>(null);
  const dirty = editable && (isNull !== (value === null) || (!isNull && draft !== shown));

  /** The value that would be written: compact JSON again if it was compact. */
  const result = (text: string, nul: boolean): Cell => {
    if (nul) return null;
    const wasCompact = value != null && !value.includes("\n");
    if (!keepIndent && wasCompact && isJson(text)) return formatJson(text, "") ?? text;
    return text;
  };

  // A new cell (or the applied value coming back): reset; unapplied text of the previous
  // cell is not lost silently.
  const prev = useRef({ cellKey, draft, isNull, dirty, result });
  useEffect(() => {
    const p = prev.current;
    if (p.cellKey && p.cellKey !== cellKey && p.dirty) {
      const v = p.result(p.draft, p.isNull);
      confirmDialog({
        title: "Modifica non applicata",
        body: `Hai modificato ${column ? "un valore" : "il valore"} senza applicarlo:\n\n${(v ?? "NULL").slice(0, 300)}${(v ?? "").length > 300 ? "…" : ""}\n\nAggiungerlo alle modifiche in sospeso?`,
        confirmLabel: "Applica",
      }).then((ok) => ok && onApply(p.cellKey!, v));
    }
    setDraft(shown);
    setIsNull(value === null);
    // react-codemirror ignores outside value changes right after typing (⌘Invio pressed
    // straight away): replace the document ourselves.
    const v = cm.current?.view;
    if (v && v.state.doc.toString() !== shown) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: shown } });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cellKey, value]);
  // After the check above: what the next cell change compares with.
  useEffect(() => {
    prev.current = { cellKey, draft, isNull, dirty, result };
  });

  useEffect(() => {
    if (focusReq && editable) cm.current?.view?.focus();
  }, [focusReq, editable]);

  const apply = () => {
    if (!dirty || !cellKey) return;
    onApply(cellKey, result(draft, isNull));
  };
  const revert = () => {
    setDraft(shown);
    setIsNull(value === null);
    const v = cm.current?.view;
    if (v && v.state.doc.toString() !== shown) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: shown } });
  };
  const applyRef = useRef(apply);
  applyRef.current = apply;
  const revertRef = useRef(revert);
  revertRef.current = revert;

  const extensions = useMemo(
    () => [
      EditorView.lineWrapping,
      ...(asJson || jsonType ? [json(), linter(jsonParseLinter(), { delay: 300 })] : []),
      Prec.highest(
        keymap.of([
          { key: "Mod-Enter", run: () => (applyRef.current(), true) },
          { key: "Escape", run: () => (revertRef.current(), true) },
        ]),
      ),
    ],
    [asJson, jsonType],
  );

  if (value === undefined) return null;
  const validJson = !draft.trim() || isJson(draft);
  const height = big ? Math.round(window.innerHeight * 0.6) : h;

  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const y0 = e.clientY;
    const h0 = height;
    let last = h0;
    setBig(false);
    const move = (ev: PointerEvent) => {
      last = Math.round(Math.max(60, Math.min(window.innerHeight * 0.8, h0 - (ev.clientY - y0))));
      setH(last);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      saveH(last);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };

  const btn = "flex items-center gap-1 rounded px-1.5 py-0.5 text-xs hover:bg-zinc-200 disabled:opacity-40 disabled:hover:bg-transparent dark:hover:bg-zinc-800";
  return (
    <div className="relative flex shrink-0 flex-col border-t border-zinc-200 bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900" style={{ height }}>
      <div
        className="absolute -top-[3px] right-0 left-0 z-10 h-[6px] cursor-row-resize hover:bg-sky-500/60 active:bg-sky-500"
        title="Trascina per cambiare l'altezza · doppio clic: altezza normale"
        onPointerDown={startResize}
        onDoubleClick={() => (setBig(false), saveH(H_DEF))}
      />
      <div className="flex shrink-0 items-center gap-1 border-b border-zinc-200 px-2 py-0.5 dark:border-zinc-800">
        <span className="truncate text-xs font-semibold text-zinc-500">
          {column}
          {type ? ` (${type})` : ""}
        </span>
        {dirty && <span className="rounded bg-amber-100 px-1 text-[10px] text-amber-800 dark:bg-amber-900/50 dark:text-amber-300">modificato</span>}
        {editable && !isNull && (asJson || jsonType) && !validJson && <span className="text-[10px] text-red-600">JSON non valido</span>}
        <div className="flex-1" />
        {editable && !isNull && isJson(draft) && (
          <>
            <button className={btn} onClick={() => setDraft(formatJson(draft) ?? draft)} title="Indenta il JSON">
              Formatta
            </button>
            <button className={btn} onClick={() => setDraft(formatJson(draft, "") ?? draft)} title="JSON su una riga">
              Compatta
            </button>
            {value != null && !value.includes("\n") && (
              <label className="flex items-center gap-1 px-1 text-xs text-zinc-500" title="Di norma il JSON viene salvato compatto, come era nel database">
                <input type="checkbox" checked={keepIndent} onChange={(e) => setKeepIndent(e.target.checked)} /> salva indentato
              </label>
            )}
          </>
        )}
        {editable && nullable && (
          <label className="flex items-center gap-1 px-1 text-xs text-zinc-500">
            <input type="checkbox" checked={isNull} onChange={(e) => setIsNull(e.target.checked)} /> NULL
          </label>
        )}
        {value !== null && (
          <button className={btn} onClick={() => navigator.clipboard.writeText(value)} title="Copia il valore (com'è nel database)">
            <Copy className="size-3" /> copia
          </button>
        )}
        <button className={btn} onClick={() => setBig((b) => !b)} title={big ? "Riduci" : "Ingrandisci"}>
          {big ? <Minimize2 className="size-3" /> : <Maximize2 className="size-3" />}
        </button>
        {editable && (
          <>
            <button className={btn} disabled={!dirty} onClick={revert} title="Annulla le modifiche (Esc)">
              <Undo2 className="size-3" /> Annulla
            </button>
            <button
              className={`${btn} ${dirty ? "bg-sky-600 text-white hover:bg-sky-700 dark:hover:bg-sky-700" : ""}`}
              disabled={!dirty}
              onClick={apply}
              title="Aggiunge il valore alle modifiche da applicare (⌘Invio)"
            >
              <Check className="size-3" /> Applica
            </button>
          </>
        )}
      </div>
      {isNull ? (
        <div className="flex-1 px-3 py-2 font-mono text-xs text-zinc-400 italic">NULL</div>
      ) : (
        <CodeMirror
          ref={cm}
          value={draft}
          height="100%"
          className="min-h-0 flex-1 overflow-hidden text-xs"
          theme={resolved}
          editable={editable}
          readOnly={!editable}
          extensions={extensions}
          onChange={setDraft}
          basicSetup={{ foldGutter: asJson || jsonType, lineNumbers: false, highlightActiveLine: editable, autocompletion: false }}
        />
      )}
      {!editable && <span className="pointer-events-none absolute right-2 bottom-1 text-[10px] text-zinc-400">sola lettura</span>}
    </div>
  );
}
