/**
 * Editors (files on the servers, Testi on the Mac): text tools on the selection (or the whole
 * text) and the Sublime Text shortcuts that CodeMirror doesn't have by default.
 */
import { copyLineDown, moveLineDown, moveLineUp, selectLine } from "@codemirror/commands";
import { selectSelectionMatches } from "@codemirror/search";
import { EditorSelection, Prec, type EditorState, type Extension } from "@codemirror/state";
import { keymap, type EditorView } from "@codemirror/view";

// ---------- pure transformations (tested in scripts/textTools.test.mjs) ----------

const lines = (s: string) => s.split("\n");
const keepEnd = (src: string, out: string) => (src.endsWith("\n") && !out.endsWith("\n") ? out + "\n" : out);
const collator = new Intl.Collator("it", { numeric: true, sensitivity: "base" });

/** Base64 of UTF-8 text (btoa alone only takes Latin-1). */
function b64encode(s: string): string {
  const bytes = new TextEncoder().encode(s);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin);
}
function b64decode(s: string): string {
  const bin = atob(s.replace(/\s+/g, ""));
  return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(bin, (c) => c.charCodeAt(0)));
}

export const TOOLS = {
  sortAsc: { label: "Ordina righe A→Z", run: (s: string) => keepEnd(s, lines(s.replace(/\n$/, "")).sort(collator.compare).join("\n")) },
  sortDesc: { label: "Ordina righe Z→A", run: (s: string) => keepEnd(s, lines(s.replace(/\n$/, "")).sort((a, b) => collator.compare(b, a)).join("\n")) },
  reverse: { label: "Inverti l'ordine delle righe", run: (s: string) => keepEnd(s, lines(s.replace(/\n$/, "")).reverse().join("\n")) },
  unique: { label: "Togli le righe duplicate", run: (s: string) => keepEnd(s, [...new Set(lines(s.replace(/\n$/, "")))].join("\n")) },
  trimEnd: { label: "Togli gli spazi a fine riga", run: (s: string) => s.replace(/[ \t]+$/gm, "") },
  noEmpty: { label: "Togli le righe vuote", run: (s: string) => s.replace(/^[ \t]*\n/gm, "") },
  upper: { label: "MAIUSCOLE", run: (s: string) => s.toLocaleUpperCase("it") },
  lower: { label: "minuscole", run: (s: string) => s.toLocaleLowerCase("it") },
  title: { label: "Iniziali Maiuscole", run: (s: string) => s.toLocaleLowerCase("it").replace(/(^|[^\p{L}\p{N}'])(\p{L})/gu, (_, a: string, b: string) => a + b.toLocaleUpperCase("it")) },
  b64enc: { label: "Codifica Base64", run: b64encode },
  b64dec: { label: "Decodifica Base64", run: b64decode },
  urlEnc: { label: "Codifica URL", run: (s: string) => encodeURIComponent(s) },
  urlDec: { label: "Decodifica URL", run: (s: string) => decodeURIComponent(s.replace(/\+/g, " ")) },
  jsonPretty: { label: "JSON indentato", run: (s: string) => keepEnd(s, JSON.stringify(JSON.parse(s), null, 2)) },
  jsonMin: { label: "JSON su una riga", run: (s: string) => keepEnd(s, JSON.stringify(JSON.parse(s))) },
  tabsToSpaces: { label: "Tab → 4 spazi", run: (s: string) => s.replace(/\t/g, "    ") },
  spacesToTabs: { label: "4 spazi → tab (a inizio riga)", run: (s: string) => s.replace(/^(?: {4})+/gm, (m) => "\t".repeat(m.length / 4)) },
} satisfies Record<string, { label: string; run: (s: string) => string }>;
export type ToolId = keyof typeof TOOLS;

/** Groups for the «Strumenti testo» menu (null = separator). */
export const TOOL_MENU: (ToolId | null)[] = ["sortAsc", "sortDesc", "reverse", "unique", null, "trimEnd", "noEmpty", null, "upper", "lower", "title", null, "jsonPretty", "jsonMin", null, "b64enc", "b64dec", "urlEnc", "urlDec", null, "tabsToSpaces", "spacesToTabs"];

// ---------- applying them in an editor ----------

/**
 * Runs a tool on each non-empty selection, or on the whole text when nothing is selected.
 * Throws the tool's error (invalid JSON, invalid Base64…) without changing anything.
 */
export function applyTool(view: EditorView, id: ToolId): void {
  const run = TOOLS[id].run;
  const st = view.state;
  const ranges = st.selection.ranges.filter((r) => !r.empty);
  const targets = ranges.length ? ranges : [EditorSelection.range(0, st.doc.length)];
  const changes = targets.map((r) => ({ from: r.from, to: r.to, insert: run(st.sliceDoc(r.from, r.to)) }));
  view.dispatch({ changes, userEvent: "input.tool", scrollIntoView: true });
  view.focus();
}

/** «12 righe, 340 caratteri selezionati» for the status bar (null with nothing selected). */
export function selectionInfo(state: EditorState): string | null {
  let chars = 0;
  let nlines = 0;
  for (const r of state.selection.ranges) {
    if (r.empty) continue;
    chars += r.to - r.from;
    nlines += state.doc.lineAt(r.to).number - state.doc.lineAt(r.from).number + 1;
  }
  if (!chars) return null;
  const n = state.selection.ranges.filter((r) => !r.empty).length;
  return `${n > 1 ? `${n} selezioni, ` : ""}${nlines} ${nlines === 1 ? "riga" : "righe"}, ${chars} caratteri`;
}

// ---------- Sublime Text shortcuts ----------

/** ⇧⌘L: one cursor at the end of each line of the selection. */
function splitIntoLines(view: EditorView): boolean {
  const st = view.state;
  const out: ReturnType<typeof EditorSelection.range>[] = [];
  for (const r of st.selection.ranges) {
    if (r.empty) {
      out.push(r);
      continue;
    }
    const first = st.doc.lineAt(r.from).number;
    const last = st.doc.lineAt(r.to).number;
    for (let n = first; n <= last; n++) {
      const l = st.doc.line(n);
      const from = Math.max(l.from, r.from);
      const to = Math.min(l.to, r.to);
      if (n === last && to === l.from && n !== first) continue;
      out.push(EditorSelection.range(from, to));
    }
  }
  if (!out.length) return false;
  view.dispatch({ selection: EditorSelection.create(out, out.length - 1) });
  return true;
}

/** ⌃J (⌘J is the Assistente's chat): joins the next line (or the selected lines) with a single space. */
function joinLines(view: EditorView): boolean {
  const st = view.state;
  const changes: { from: number; to: number; insert: string }[] = [];
  for (const r of st.selection.ranges) {
    const a = st.doc.lineAt(r.from).number;
    const b = Math.max(a + 1, st.doc.lineAt(r.to).number);
    for (let n = a; n < b && n < st.doc.lines; n++) {
      const end = st.doc.line(n).to;
      const next = st.doc.line(n + 1);
      const lead = /^[ \t]*/.exec(next.text)![0].length;
      changes.push({ from: end, to: next.from + lead, insert: " " });
    }
  }
  if (!changes.length) return false;
  view.dispatch({ changes, userEvent: "input" });
  return true;
}

const tool = (id: ToolId) => (view: EditorView) => {
  try {
    applyTool(view, id);
  } catch {
    /* nothing to transform */
  }
  return true;
};

/**
 * Shortcuts of Sublime Text missing from CodeMirror. Already there by default: ⌘D next
 * occurrence, ⇧⌘K delete line, ⌘/ comment, ⌘click extra cursor, ⌥↑↓ move lines, ⌘F / ⌥⌘F.
 */
export const sublimeKeymap: Extension = Prec.high(
  keymap.of([
    { key: "Shift-Mod-l", run: splitIntoLines, preventDefault: true },
    { key: "Ctrl-Mod-g", run: selectSelectionMatches, preventDefault: true },
    { key: "Mod-l", run: selectLine, preventDefault: true },
    { key: "Ctrl-Mod-ArrowUp", run: moveLineUp, preventDefault: true },
    { key: "Ctrl-Mod-ArrowDown", run: moveLineDown, preventDefault: true },
    { key: "Shift-Mod-d", run: copyLineDown, preventDefault: true },
    { key: "Ctrl-j", run: joinLines, preventDefault: true },
    { key: "Mod-k Mod-u", run: tool("upper"), preventDefault: true },
    { key: "Mod-k Mod-l", run: tool("lower"), preventDefault: true },
  ]),
);
