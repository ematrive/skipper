/**
 * Comparison of the editor buffer with another text (the original, the server's current
 * version, a local history version, another file), git style: unified view in the editor
 * itself with «Annulla modifica» on every changed block, or side by side.
 */
import { MergeView, getChunks, goToNextChunk, goToPreviousChunk, unifiedMergeView } from "@codemirror/merge";
import { EditorSelection, EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { getDefaultExtensions, type BasicSetupOptions } from "@uiw/react-codemirror";
import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";

export interface CompareTarget {
  kind: "original" | "server" | "history" | "other";
  label: string;
  text: string;
  /** Extra line under the bar (e.g. .env keys missing on either side). */
  summary?: string;
}

const COLLAPSE = { margin: 3, minSize: 4 };

/** Unified view: only the «reject» button, labelled as an undo of that change (none when read-only). */
export function unifiedCompare(original: string, collapse: boolean, controls = true): Extension {
  return unifiedMergeView({
    original,
    highlightChanges: true,
    gutter: true,
    syntaxHighlightDeletions: true,
    collapseUnchanged: collapse ? COLLAPSE : undefined,
    mergeControls: !controls ? false : (type, action) => {
      const b = document.createElement("button");
      if (type === "accept") {
        // Accepting would change the comparison text, not the file: not offered.
        b.style.display = "none";
        return b;
      }
      b.textContent = "↶ Annulla modifica";
      b.title = "Riporta questo blocco com'era nel testo di confronto";
      b.className = "cm-connector-revert";
      b.onmousedown = action;
      return b;
    },
  });
}

/** Number of changed blocks in a unified view. */
export const chunkCount = (state: EditorState) => getChunks(state)?.chunks.length ?? 0;

export const nextChunk = (v: EditorView) => goToNextChunk({ state: v.state, dispatch: v.dispatch });
export const prevChunk = (v: EditorView) => goToPreviousChunk({ state: v.state, dispatch: v.dispatch });

/**
 * One step to the next/previous change, without going round: false (and nothing moves) when the
 * step would wrap past the last/first change. Same choice as @codemirror/merge's moveByChunk.
 */
export function stepChunk(v: EditorView, dir: 1 | -1): boolean {
  const info = getChunks(v.state);
  const chunks = info?.chunks ?? [];
  if (!chunks.length) return false;
  const head = v.state.selection.main.head;
  let pos = 0;
  for (let i = chunks.length - 1; i >= 0; i--) {
    const c = chunks[i];
    const [from, to] = info?.side === "a" ? [c.fromA, c.toA] : [c.fromB, c.toB];
    if (to < head) {
      pos = i + 1;
      break;
    }
    if (from <= head) {
      if (chunks.length === 1) return false;
      pos = i + (dir < 0 ? 0 : 1);
      break;
    }
  }
  if ((dir > 0 && pos === chunks.length) || (dir < 0 && pos === 0)) return false;
  return (dir > 0 ? nextChunk : prevChunk)(v);
}

/** Cursor on the first or last change (a file reached with the arrows). */
export function goToChunk(v: EditorView, which: "first" | "last") {
  const info = getChunks(v.state);
  const c = info?.chunks[which === "first" ? 0 : info.chunks.length - 1];
  if (!c) return;
  const [from, to] = info?.side === "a" ? [c.fromA, c.toA] : [c.fromB, c.toB];
  v.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(EditorSelection.range(Math.min(to, v.state.doc.length), from), { y: "center" }) });
}

/** Styles of the comparison (both themes), and its texts in Italian. */
export const compareTheme: Extension = [
  EditorState.phrases.of({ "$ unchanged lines": "$ righe uguali", "Accept": "Accetta", "Reject": "Annulla" }),
  EditorView.baseTheme({
    ".cm-connector-revert": {
      font: "inherit",
      fontSize: "11px",
      padding: "0 6px",
      margin: "1px 4px",
      borderRadius: "4px",
      border: "1px solid #a1a1aa80",
      background: "transparent",
      color: "inherit",
      cursor: "pointer",
    },
    ".cm-connector-revert:hover": { background: "#0284c733" },
    ".cm-deletedChunk": { paddingBottom: "1px" },
    ".cm-collapsedLines": { fontSize: "11px" },
  }),
];

export interface SideBySideApi {
  next(): void;
  prev(): void;
  /** A step without going round: false at the last/first change. */
  step(dir: 1 | -1): boolean;
  /** Replaces the right (editable) side, e.g. «annulla tutte». */
  setText(text: string): void;
}

/** Side by side: comparison on the left (read-only), the file on the right, arrows to revert blocks. */
export const SideBySide = forwardRef<
  SideBySideApi,
  {
    original: string;
    value: string;
    onChange: (text: string) => void;
    onChunks: (n: number) => void;
    extensions: Extension[];
    theme: "light" | "dark";
    basicSetup: BasicSetupOptions;
    collapse: boolean;
    editable: boolean;
    /** Read-only, but with the arrows that revert a block (Git panel: the file is saved). */
    revert?: boolean;
    /** Line of the cursor on the right side (1-based). */
    onCursor?: (line: number) => void;
    /** Cursor on the first or last change once created (a file reached with the arrows). */
    start?: () => "first" | "last" | undefined;
  }
>(function SideBySide(props, ref) {
  const host = useRef<HTMLDivElement>(null);
  const mv = useRef<MergeView | null>(null);
  const latest = useRef(props);
  latest.current = props;

  useImperativeHandle(ref, () => ({
    next: () => mv.current && nextChunk(mv.current.b),
    prev: () => mv.current && prevChunk(mv.current.b),
    step: (dir) => !!mv.current && stepChunk(mv.current.b, dir),
    setText: (text) => {
      const b = mv.current?.b;
      if (b) b.dispatch({ changes: { from: 0, to: b.state.doc.length, insert: text } });
    },
  }));

  useEffect(() => {
    const base = getDefaultExtensions({ theme: props.theme, basicSetup: props.basicSetup });
    const report = () => setTimeout(() => latest.current.onChunks(mv.current?.chunks.length ?? 0), 0);
    const view = new MergeView({
      a: { doc: props.original, extensions: [base, props.extensions, compareTheme, EditorState.readOnly.of(true), EditorView.editable.of(false)] },
      b: {
        doc: latest.current.value,
        extensions: [
          base,
          props.extensions,
          compareTheme,
          ...(props.editable ? [] : [EditorState.readOnly.of(true)]),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) {
              latest.current.onChange(u.state.doc.toString());
              report();
            }
            if (u.selectionSet || u.docChanged) latest.current.onCursor?.(u.state.doc.lineAt(u.state.selection.main.head).number);
          }),
        ],
      },
      parent: host.current!,
      revertControls: props.editable || props.revert ? "a-to-b" : undefined,
      renderRevertControl: () => {
        const b = document.createElement("button");
        b.textContent = "⇥";
        b.title = "Riporta questo blocco com'era a sinistra";
        b.className = "cm-connector-revert";
        return b;
      },
      highlightChanges: true,
      gutter: true,
      collapseUnchanged: props.collapse ? COLLAPSE : undefined,
    });
    mv.current = view;
    const at = latest.current.start?.();
    if (at) setTimeout(() => mv.current === view && goToChunk(view.b, at), 0);
    report();
    return () => {
      view.destroy();
      mv.current = null;
    };
    // The right side starts from the current buffer; it is not re-created on each keystroke.
  }, [props.original, props.collapse, props.theme, props.extensions, props.basicSetup, props.editable, props.revert]);

  return <div ref={host} className="min-h-0 min-w-0 flex-1 overflow-auto text-xs [&_.cm-mergeView]:min-h-full" />;
});

/** .env keys: which are missing on either side (for «.env vs .env.example»). */
export function envKeySummary(mine: string, other: string, otherLabel: string): string | undefined {
  const keys = (t: string) =>
    new Set(
      t
        .split("\n")
        .map((l) => /^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_.]*)\s*=/.exec(l)?.[1])
        .filter((k): k is string => !!k),
    );
  const a = keys(mine);
  const b = keys(other);
  const missing = [...b].filter((k) => !a.has(k));
  const extra = [...a].filter((k) => !b.has(k));
  if (!missing.length && !extra.length) return `Stesse variabili di ${otherLabel} (cambiano solo i valori)`;
  const parts: string[] = [];
  if (missing.length) parts.push(`Mancano qui (presenti in ${otherLabel}): ${missing.join(", ")}`);
  if (extra.length) parts.push(`Solo qui: ${extra.join(", ")}`);
  return parts.join(" · ");
}
