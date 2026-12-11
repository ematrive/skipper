/**
 * «Note»: writing Markdown in the editor. ⌘B / ⌘I bold and italic, ⌘⏎ task box on the line,
 * Tab / ⇧Tab on list items, a URL pasted on selected text becomes a link, and the `[[nota]]`
 * links (suggested titles while typing, coloured in the text). Pure functions on the state
 * (tested in scripts/tests/notes.test.ts), then the extension for the view.
 */
import { autocompletion, type Completion, type CompletionContext, type CompletionResult, type CompletionSource } from "@codemirror/autocomplete";
import { indentLess, indentMore } from "@codemirror/commands";
import { EditorSelection, Prec, type EditorState, type Extension, type TransactionSpec } from "@codemirror/state";
import { Decoration, EditorView, keymap, MatchDecorator, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";

// ---------- bold / italic ----------

/** `text` already wrapped in `mark` (for `*`, not a bold `**…**`, but `***…***` counts). */
function wrapped(text: string, mark: string): boolean {
  if (text.length < mark.length * 2 || !text.startsWith(mark) || !text.endsWith(mark)) return false;
  if (mark !== "*") return true;
  const bold = (s: string) => s.startsWith("**") && !s.startsWith("***");
  return !bold(text) && !bold([...text].reverse().join(""));
}

/** ⌘B (`**`) / ⌘I (`*`): every selection wrapped, or unwrapped when it already is (marks inside or
 *  just around it). With no selection, the marks with the cursor between them (twice: they go). */
export function toggleMark(state: EditorState, mark: string): TransactionSpec {
  const m = mark.length;
  return {
    ...state.changeByRange((r) => {
      const text = state.sliceDoc(r.from, r.to);
      const before = state.sliceDoc(r.from - m, r.from);
      const after = state.sliceDoc(r.to, r.to + m);
      if (r.empty && before === mark && after === mark) {
        return { changes: { from: r.from - m, to: r.to + m }, range: EditorSelection.cursor(r.from - m) };
      }
      if (r.empty) return { changes: { from: r.from, insert: mark + mark }, range: EditorSelection.cursor(r.from + m) };
      if (wrapped(text, mark)) {
        return { changes: { from: r.from, to: r.to, insert: text.slice(m, -m) }, range: EditorSelection.range(r.from, r.to - 2 * m) };
      }
      if (before === mark && after === mark && wrapped(before + text + after, mark)) {
        return { changes: [{ from: r.from - m, to: r.from }, { from: r.to, to: r.to + m }], range: EditorSelection.range(r.from - m, r.to - m) };
      }
      return { changes: [{ from: r.from, insert: mark }, { from: r.to, insert: mark }], range: EditorSelection.range(r.from + m, r.to + m) };
    }),
    userEvent: "input",
  };
}

// ---------- tasks and lists ----------

/** A list item: indent, quotes, `-` / `*` / `+` / `1.`, space. */
const LIST = /^(\s*(?:>\s?)*(?:[-*+]|\d+[.)])\s+)/;
const TASK = /^(\s*(?:>\s?)*(?:[-*+]|\d+[.)])\s+)\[([ xX])\]/;

/** Lines touched by the selections, each once. */
function selectedLines(state: EditorState) {
  const seen = new Set<number>();
  const out = [];
  for (const r of state.selection.ranges) {
    for (let n = state.doc.lineAt(r.from).number; n <= state.doc.lineAt(r.to).number; n++) {
      if (seen.has(n)) continue;
      seen.add(n);
      out.push(state.doc.line(n));
    }
  }
  return out;
}

/** ⌘⏎: on the lines of the selections, `[ ]` ↔ `[x]`; a list item gets a box, a plain line
 *  becomes `- [ ] line` (indent kept). */
export function toggleTaskLines(state: EditorState): TransactionSpec {
  const changes = selectedLines(state).map((l) => {
    const t = TASK.exec(l.text);
    if (t) return { from: l.from + t[1].length + 1, to: l.from + t[1].length + 2, insert: t[2] === " " ? "x" : " " };
    const li = LIST.exec(l.text);
    if (li) return { from: l.from + li[1].length, insert: "[ ] " };
    return { from: l.from + /^\s*/.exec(l.text)![0].length, insert: "- [ ] " };
  });
  const cs = state.changes(changes);
  return { changes: cs, selection: state.selection.map(cs, 1), userEvent: "input" };
}

/** Some cursor on a list item: Tab / ⇧Tab indent it; elsewhere Tab stays as it is. */
export const onListItem = (state: EditorState) => selectedLines(state).some((l) => LIST.test(l.text));

// ---------- links ----------

/** A single http(s) URL (what pasted on a selection becomes a link). */
export const isUrl = (s: string) => /^https?:\/\/\S+$/.test(s.trim());

/** `[selezione](url)` for every non-empty selection; null when nothing is selected. */
export function linkSelection(state: EditorState, url: string): TransactionSpec | null {
  if (state.selection.ranges.every((r) => r.empty)) return null;
  url = url.trim();
  return {
    ...state.changeByRange((r) => {
      if (r.empty) return { changes: { from: r.from, insert: url }, range: EditorSelection.cursor(r.from + url.length) };
      const ins = `[${state.sliceDoc(r.from, r.to)}](${url})`;
      return { changes: { from: r.from, to: r.to, insert: ins }, range: EditorSelection.cursor(r.from + ins.length) };
    }),
    userEvent: "input.paste",
  };
}

// ---------- [[nota]] ----------

/** Titles suggested after `[[` (filtered by CodeMirror as you type). Choosing one closes the link. */
export function wikiSource(titles: () => string[]): CompletionSource {
  return (ctx: CompletionContext): CompletionResult | null => {
    const m = ctx.matchBefore(/\[\[[^\][\n]*/);
    if (!m) return null;
    const apply = (view: EditorView, c: Completion, from: number, to: number) => {
      const close = view.state.sliceDoc(to, to + 2) === "]]";
      view.dispatch({ changes: { from, to, insert: close ? c.label : c.label + "]]" }, selection: { anchor: from + c.label.length + 2 }, userEvent: "input.complete" });
    };
    const options = [...new Set(titles())].map((label) => ({ label, apply, type: "text" }));
    return options.length ? { from: m.from + 2, options, validFor: /^[^\][\n]*$/ } : null;
  };
}

const wikiMarks = new MatchDecorator({ regexp: /\[\[[^\][\n]+\]\]/g, decoration: Decoration.mark({ class: "cm-wikilink" }) });
const wikiHighlight = ViewPlugin.fromClass(
  class {
    marks: DecorationSet;
    constructor(view: EditorView) {
      this.marks = wikiMarks.createDeco(view);
    }
    update(u: ViewUpdate) {
      this.marks = wikiMarks.updateDeco(u, this.marks);
    }
  },
  { decorations: (v) => v.marks },
);

// ---------- the extension ----------

const run = (spec: (s: EditorState) => TransactionSpec) => (view: EditorView) => (view.dispatch(view.state.update(spec(view.state))), true);

/**
 * Everything above, for the editor of the Note. `titles`: the notes' titles (read when `[[` is typed).
 * `sources`: more completions (the `@` files of «Prompt»), in the same autocompletion (CodeMirror
 * refuses two `override` lists).
 */
export function markdownEditing(titles: () => string[], sources: CompletionSource[] = []): Extension {
  return [
    Prec.high(
      keymap.of([
        { key: "Mod-b", run: run((s) => toggleMark(s, "**")), preventDefault: true },
        { key: "Mod-i", run: run((s) => toggleMark(s, "*")), preventDefault: true },
        { key: "Mod-Enter", run: run(toggleTaskLines), preventDefault: true },
        { key: "Tab", run: (v) => onListItem(v.state) && indentMore(v) },
        { key: "Shift-Tab", run: (v) => onListItem(v.state) && indentLess(v) },
      ]),
    ),
    EditorView.domEventHandlers({
      paste: (e, view) => {
        const text = e.clipboardData?.getData("text/plain") ?? "";
        const spec = isUrl(text) ? linkSelection(view.state, text) : null;
        if (!spec) return false;
        e.preventDefault();
        view.dispatch(view.state.update(spec));
        return true;
      },
    }),
    autocompletion({ override: [wikiSource(titles), ...sources], icons: false }),
    wikiHighlight,
    EditorView.baseTheme({
      ".cm-wikilink": { color: "#0284c7", textDecoration: "underline", textDecorationColor: "#0284c766", textUnderlineOffset: "2px" },
      "&dark .cm-wikilink": { color: "#38bdf8" },
    }),
  ];
}
