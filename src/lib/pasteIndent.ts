/**
 * Editors (Testi, Note, files on the servers): the indentation of the file, and code pasted
 * moved to the cursor's level, keeping its own inner indentation (like PhpStorm). The paste is
 * two steps in the history: the first ⌘Z gives back the text as it was pasted.
 * Pure part tested in scripts/tests/textTools.test.ts.
 */
import { indentUnit } from "@codemirror/language";
import { isolateHistory } from "@codemirror/commands";
import { Prec, type EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/** `indentUnit` as the file is indented (detectIndent): tabs, or N spaces. Above the basicSetup's (always spaces). */
export const fileIndent = (indent: { tabs: boolean; width: number }): Extension => Prec.high(indentUnit.of(indent.tabs ? "\t" : " ".repeat(indent.width)));

/** Columns of leading whitespace, tabs counted to the next tab stop. */
function columns(ws: string, tabSize: number): number {
  let c = 0;
  for (const ch of ws) c = ch === "\t" ? c + tabSize - (c % tabSize) : c + 1;
  return c;
}

/** Whitespace for `cols` columns: tabs (then spaces for the rest) when the unit is a tab. */
function spaces(cols: number, tabs: boolean, tabSize: number): string {
  return tabs ? "\t".repeat(Math.floor(cols / tabSize)) + " ".repeat(cols % tabSize) : " ".repeat(cols);
}

export interface PasteCtx {
  /** Only whitespace before the cursor on its line. */
  blankBefore: boolean;
  /** Target indentation in columns: before the cursor when blankBefore, else the line's. */
  base: number;
  tabSize: number;
  /** The editor indents with tabs. */
  tabs: boolean;
  /** Columns of the first line where it was copied, when copied in a Skipper editor (copied from
   *  mid-line, the text doesn't say). Else the first line's own indentation counts. */
  firstIndent?: number;
}

/**
 * The pasted text with its indentation moved to `base`: the smallest indentation of its lines
 * is taken off, then every line after the first gets `base` plus what it had more. The first
 * line goes at the cursor (on a blank line, with what it had more). Blank lines stay empty.
 * Null when there is nothing to do (one line).
 */
export function reindentPasted(text: string, ctx: PasteCtx): string | null {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length < 2) return null;
  const lead = lines.map((l) => /^[ \t]*/.exec(l)![0]);
  const cols = lines.map((_, i) => (i === 0 && ctx.firstIndent !== undefined ? Math.max(ctx.firstIndent, columns(lead[0], ctx.tabSize)) : columns(lead[i], ctx.tabSize)));
  let min = Infinity;
  lines.forEach((l, i) => l.trim() && (min = Math.min(min, cols[i])));
  if (min === Infinity) return null;
  const out = lines.map((l, i) => {
    if (!l.trim()) return i === 0 ? l : "";
    const rest = l.slice(lead[i].length);
    if (i === 0) return ctx.blankBefore ? spaces(cols[0] - min, ctx.tabs, ctx.tabSize) + rest : rest;
    return spaces(ctx.base + cols[i] - min, ctx.tabs, ctx.tabSize) + rest;
  });
  return out.join("\n");
}

/** The context of a paste at `pos` in `state`. */
export function pasteCtx(state: EditorState, pos: number): PasteCtx {
  const line = state.doc.lineAt(pos);
  const before = line.text.slice(0, pos - line.from);
  const blankBefore = !before.trim();
  const ws = blankBefore ? before : /^[ \t]*/.exec(line.text)![0];
  return { blankBefore, base: columns(ws, state.tabSize), tabSize: state.tabSize, tabs: state.facet(indentUnit) === "\t" };
}

/** Over this, a paste stays as it is (the work isn't worth it). */
const MAX = 200_000;

/** The last copy or cut in a Skipper editor: the text and the indentation of its first line. */
let lastCopy: { text: string; indent: number } | null = null;
function remember(view: EditorView) {
  const st = view.state;
  const r = st.selection.main;
  if (st.selection.ranges.length > 1 || r.empty) return void (lastCopy = null);
  const line = st.doc.lineAt(r.from);
  lastCopy = { text: st.sliceDoc(r.from, r.to), indent: columns(/^[ \t]*/.exec(line.text)![0], st.tabSize) };
}

/** The paste handler. `skip()`: true where leading whitespace is content (diff, log). */
export function pasteIndent(skip: () => boolean = () => false): Extension {
  return EditorView.domEventHandlers({
    copy: (_e, view) => (remember(view), false),
    cut: (_e, view) => (remember(view), false),
    paste: (e, view) => {
      const text = e.clipboardData?.getData("text/plain") ?? "";
      const st = view.state;
      if (!text.includes("\n") || text.length > MAX || st.selection.ranges.length > 1 || skip()) return false;
      const from = st.selection.main.from;
      const raw = text.replace(/\r\n?/g, "\n");
      const firstIndent = lastCopy && lastCopy.text === raw ? lastCopy.indent : undefined;
      const fixed = reindentPasted(text, { ...pasteCtx(st, from), firstIndent });
      if (fixed === null) return false;
      e.preventDefault();
      view.dispatch(st.replaceSelection(raw), { userEvent: "input.paste", scrollIntoView: true });
      if (fixed !== raw) {
        view.dispatch({ changes: { from, to: from + raw.length, insert: fixed }, selection: { anchor: from + fixed.length }, annotations: isolateHistory.of("before"), userEvent: "input.paste", scrollIntoView: true });
      }
      return true;
    },
  });
}
