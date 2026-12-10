/**
 * CSV / TSV: separator, fields with their offsets (quotes, "" and line breaks inside quotes),
 * checks and the column under the cursor. Pure functions, shared by the editors' colouring,
 * the table view and the tests.
 */
import type { Problem } from "./checks";

export type Sep = "," | ";" | "\t" | "|";
const SEPS: Sep[] = [";", ",", "\t", "|"];

export interface Field {
  from: number;
  to: number;
}
export interface Row {
  fields: Field[];
  /** Offset of the row's first character. */
  from: number;
}
export interface Parsed {
  rows: Row[];
  /** Offset of a quote never closed, if any. */
  unclosed: number | null;
}

/** Separator of a CSV: the candidate found the same number of times on most of the first lines. */
export function detectSeparator(text: string): Sep {
  const lines: string[] = [];
  let cur = "";
  let q = false;
  for (let i = 0; i < text.length && lines.length < 20; i++) {
    const c = text[i];
    if (c === '"') q = !q;
    if (c === "\n" && !q) {
      if (cur.trim()) lines.push(cur);
      cur = "";
    } else if (!q && c !== '"') cur += c; // what is inside quotes does not count
  }
  if (cur.trim() && lines.length < 20) lines.push(cur);
  let best: Sep = ",";
  let bestScore = -1;
  for (const s of SEPS) {
    const counts = lines.map((l) => l.split(s).length - 1);
    const n = counts[0] ?? 0;
    if (!n) continue;
    // Lines with as many separators as the first one, then how many columns.
    const score = counts.filter((c) => c === n).length * 1000 + Math.min(n, 999);
    if (score > bestScore) (best = s), (bestScore = score);
  }
  return best;
}

/** Fields of the whole text (or of `limit` rows), with offsets. Empty last line ignored. */
export function parseCsv(text: string, sep: string, limit = Infinity): Parsed {
  const rows: Row[] = [];
  let fields: Field[] = [];
  let rowFrom = 0;
  let start = 0;
  let i = 0;
  let unclosed: number | null = null;
  const n = text.length;
  while (i <= n && rows.length < limit) {
    if (i < n && text[i] === '"' && i === start) {
      // Quoted field: up to the closing quote ("" is an escaped quote).
      const open = i;
      i++;
      for (;;) {
        if (i >= n) {
          unclosed = open;
          break;
        }
        if (text[i] === '"') {
          if (text[i + 1] === '"') i += 2;
          else {
            i++;
            break;
          }
        } else i++;
      }
      // Anything after the closing quote, up to the separator, belongs to the same field.
      while (i < n && text[i] !== sep && text[i] !== "\n") i++;
    }
    if (i >= n || text[i] === sep || text[i] === "\n") {
      const end = i > start && text[i - 1] === "\r" && (i >= n || text[i] === "\n") ? i - 1 : i;
      fields.push({ from: start, to: end });
      if (i >= n || text[i] === "\n") {
        const empty = fields.length === 1 && fields[0].from === fields[0].to;
        if (!(empty && i >= n)) rows.push({ fields, from: rowFrom });
        fields = [];
        rowFrom = i + 1;
      }
      start = i + 1;
      i++;
      if (unclosed !== null) break;
    } else i++;
  }
  return { rows, unclosed };
}

/** A field's text without its quotes. */
export function fieldText(text: string, f: Field): string {
  const s = text.slice(f.from, f.to);
  return s.length >= 2 && s[0] === '"' && s.endsWith('"') ? s.slice(1, -1).replace(/""/g, '"') : s;
}

/**
 * Column (1-based) under `pos` and its header name. Only the cursor's line and the first one
 * are read (fast at every cursor move; a line inside a multi-line quoted field may be off).
 */
export function csvFieldAt(text: string, pos: number, sep: string = detectSeparator(text)): { col: number; name: string } | null {
  const from = text.lastIndexOf("\n", pos - 1) + 1;
  const nl = text.indexOf("\n", pos);
  const line = text.slice(from, nl < 0 ? text.length : nl);
  const fields = parseCsv(line, sep, 1).rows[0]?.fields;
  if (!fields?.length) return null;
  const at = fields.findIndex((f) => pos - from <= f.to);
  const i = at < 0 ? fields.length - 1 : at;
  const first = text.slice(0, Math.max(0, text.indexOf("\n")) || text.length);
  const header = parseCsv(first, sep, 1).rows[0]?.fields[i];
  return { col: i + 1, name: header ? fieldText(first, header).trim() : "" };
}

const MAX_PROBLEMS = 100;

/** Rows with a different number of columns than the header; quotes never closed. */
export function checkCsv(text: string): Problem[] {
  if (!text.trim()) return [];
  const { rows, unclosed } = parseCsv(text, detectSeparator(text));
  const out: Problem[] = [];
  const cols = rows[0]?.fields.length ?? 0;
  let more = 0;
  rows.forEach((r, i) => {
    if (i === 0 || r.fields.length === cols) return;
    // A blank line is not a short row.
    if (r.fields.length === 1 && !text.slice(r.fields[0].from, r.fields[0].to).trim()) return;
    if (out.length >= MAX_PROBLEMS) return void more++;
    const end = r.fields[r.fields.length - 1].to;
    out.push({ from: r.from, to: Math.max(end, r.from + 1), severity: "warning", message: `${r.fields.length} colonne invece di ${cols} (come l'intestazione)` });
  });
  if (more) out.push({ from: 0, to: 1, severity: "warning", message: `e altre ${more} righe con un numero di colonne diverso` });
  if (unclosed !== null) out.push({ from: unclosed, to: unclosed + 1, severity: "error", message: "virgolette non chiuse: il resto del file finisce in questo campo" });
  return out;
}

/** Name shown for a separator. */
export const sepName = (s: string) => (s === "\t" ? "tab" : s);
