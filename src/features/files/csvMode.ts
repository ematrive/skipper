/**
 * CSV colouring for CodeMirror: each column has its colour (like Rainbow CSV). The text is
 * parsed again when it changes; over 2 MB only the visible lines, each one on its own.
 */
import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { detectSeparator, parseCsv, type Row } from "./csv";

const COLORS = 8;
const marks = Array.from({ length: COLORS }, (_, i) => Decoration.mark({ class: `cm-csv-c${i}` }));
const BIG = 2_000_000;

const LIGHT = ["#1d4ed8", "#b45309", "#15803d", "#be185d", "#0e7490", "#7c3aed", "#a16207", "#b91c1c"];
const DARK = ["#60a5fa", "#fbbf24", "#4ade80", "#f472b6", "#22d3ee", "#a78bfa", "#facc15", "#f87171"];

const theme = EditorView.baseTheme(
  Object.fromEntries(
    LIGHT.flatMap((c, i) => [
      [`&light .cm-csv-c${i}`, { color: c }],
      [`&dark .cm-csv-c${i}`, { color: DARK[i] }],
    ]),
  ),
);

class CsvColours {
  decorations: DecorationSet;
  rows: Row[] | null = null;
  sep = ",";
  constructor(view: EditorView) {
    this.parse(view);
    this.decorations = this.build(view);
  }
  parse(view: EditorView) {
    const doc = view.state.doc;
    this.sep = detectSeparator(doc.sliceString(0, Math.min(doc.length, 64_000)));
    this.rows = doc.length > BIG ? null : parseCsv(doc.toString(), this.sep).rows;
  }
  update(u: ViewUpdate) {
    if (u.docChanged) this.parse(u.view);
    if (u.docChanged || u.viewportChanged) this.decorations = this.build(u.view);
  }
  build(view: EditorView): DecorationSet {
    const b = new RangeSetBuilder<Decoration>();
    const doc = view.state.doc;
    for (const { from, to } of view.visibleRanges) {
      if (this.rows) {
        for (const r of this.rows) {
          const last = r.fields[r.fields.length - 1];
          if (last.to < from) continue;
          if (r.from > to) break;
          r.fields.forEach((f, i) => f.to > f.from && f.from >= from && b.add(f.from, f.to, marks[i % COLORS]));
        }
      } else {
        for (let pos = from; pos <= to; ) {
          const line = doc.lineAt(pos);
          const fields = parseCsv(line.text, this.sep, 1).rows[0]?.fields ?? [];
          fields.forEach((f, i) => f.to > f.from && b.add(line.from + f.from, line.from + f.to, marks[i % COLORS]));
          pos = line.to + 1;
        }
      }
    }
    return b.finish();
  }
}

export function csvColumns(): Extension {
  return [theme, ViewPlugin.fromClass(CsvColours, { decorations: (p) => p.decorations })];
}
