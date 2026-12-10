/**
 * The cells of the dashboard tables («Servizi MCP», src/features/mcp/DataTable.tsx): what kind a
 * column is (from its name and values), how a value is shown, the colour of a status or priority,
 * the order of a column. Pure (tested by scripts/tests/cellFormat.test.ts).
 */

export type ColumnKind = "number" | "date" | "bool" | "status" | "url" | "text";

const NUM = /^-?\d+([.,]\d+)?$/;
const DATE = /^\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/;
const BOOL = /^(true|false|sì|si|no)$/i;
const URL_RE = /^https?:\/\/\S+$/;
const STATUS_COL = /^(status|stato|state|priority|priorit[àa]|prio|severity|gravit[àa])$/i;

/** The kind of a column: by its name for statuses and priorities, else by most of its values. */
export function columnKind(name: string, values: string[]): ColumnKind {
  const v = values.map((x) => x.trim()).filter(Boolean);
  if (STATUS_COL.test(name.trim())) return "status";
  if (!v.length) return "text";
  const share = (re: RegExp) => v.filter((x) => re.test(x)).length / v.length;
  if (share(BOOL) === 1) return "bool";
  if (share(NUM) >= 0.8) return "number";
  if (share(DATE) >= 0.8) return "date";
  if (share(URL_RE) >= 0.8) return "url";
  return "text";
}

const pad = (n: number) => String(n).padStart(2, "0");

/** A value as shown in its cell (the whole value stays in the tooltip). */
export function formatCell(kind: ColumnKind, v: string, now = new Date()): string {
  const t = v.trim();
  if (!t) return "";
  switch (kind) {
    case "number": {
      if (!NUM.test(t)) return v;
      const n = Number(t.replace(",", "."));
      return n.toLocaleString("it-IT", { maximumFractionDigits: 2 });
    }
    case "date": {
      if (!DATE.test(t)) return v;
      const onlyDay = t.length === 10;
      const d = onlyDay ? new Date(Number(t.slice(0, 4)), Number(t.slice(5, 7)) - 1, Number(t.slice(8, 10))) : new Date(t.replace(" ", "T"));
      if (Number.isNaN(d.getTime())) return v;
      const day = `${pad(d.getDate())}/${pad(d.getMonth() + 1)}${d.getFullYear() !== now.getFullYear() ? `/${d.getFullYear()}` : ""}`;
      return onlyDay ? day : `${day} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
    }
    case "bool":
      return /^(true|sì|si)$/i.test(t) ? "✓" : "—";
    default:
      return v;
  }
}

export type Tone = "red" | "amber" | "green" | "blue" | "gray" | "none";

/** The colour of a status or priority. */
export function statusTone(v: string): Tone {
  const t = v.trim().toLowerCase().replace(/[\s-]+/g, "_");
  if (/^(alta|high|urgent[ei]?|urgente|critical|critica|critico|blocker|bloccante|p0|p1|failed|errore|error|ko|down|offline|unhealthy|giù)$/.test(t)) return "red";
  if (/^(media|medium|normal[ei]?|normale|p2|warning|attenzione|in_attesa|waiting|on_hold|sospes[oa]|review|in_revisione)$/.test(t)) return "amber";
  if (/^(bassa|low|p3|p4|done|fatt[oa]|completed|completat[oa]|chius[oa]|closed|resolved|risolt[oa]|ok|success|ready|pronto|up|online|healthy)$/.test(t)) return "green";
  if (/^(in_progress|in_corso|doing|started|avviat[oa]|in_lavorazione|running|active|attiv[oa])$/.test(t)) return "blue";
  if (/^(open|aperto|aperta|todo|to_do|da_fare|nuov[oa]|new|backlog|draft|bozza)$/.test(t)) return "gray";
  return "none";
}

/** Compares two cells of a column of `kind`; empty cells always last. */
export function compareCells(kind: ColumnKind, a: string, b: string, dir: 1 | -1): number {
  const ea = !a.trim();
  const eb = !b.trim();
  if (ea || eb) return ea === eb ? 0 : ea ? 1 : -1;
  let c: number;
  if (kind === "number") c = Number(a.replace(",", ".")) - Number(b.replace(",", "."));
  else if (kind === "date") c = a.localeCompare(b);
  else if (kind === "status") c = rank(a) - rank(b) || a.localeCompare(b, "it", { numeric: true, sensitivity: "base" });
  else c = a.localeCompare(b, "it", { numeric: true, sensitivity: "base" });
  return (Number.isNaN(c) ? 0 : c) * dir;
}

/** Statuses and priorities in a meaningful order: urgent first, done last. */
function rank(v: string): number {
  return { red: 0, amber: 1, blue: 2, gray: 3, none: 4, green: 5 }[statusTone(v)];
}

export type ValueFormat = "number" | "hours" | "minutes" | "percent" | "euro";

/** A number as shown in numbers, charts and bars: hours (decimal) or minutes as «7:30», «45%», «1.234,50 €». */
export function formatValue(v: number, format: ValueFormat | string = "number"): string {
  if (!Number.isFinite(v)) return "—";
  const hm = (min: number) => {
    const m = Math.round(Math.abs(min));
    return `${min < 0 ? "-" : ""}${Math.floor(m / 60)}:${pad(m % 60)}`;
  };
  switch (format) {
    case "hours":
      return hm(v * 60);
    case "minutes":
      return hm(v);
    case "percent":
      return `${v.toLocaleString("it-IT", { maximumFractionDigits: 1 })}%`;
    case "euro":
      return v.toLocaleString("it-IT", { style: "currency", currency: "EUR" });
    default:
      return v.toLocaleString("it-IT", { maximumFractionDigits: 2 });
  }
}

/** A colour rule of a table column (set by the chat in `table.colors`): the first that holds wins. */
export interface ColorRule {
  op: "<" | "<=" | ">" | ">=" | "=" | "!=" | "contains";
  value: number | string;
  tone: Tone;
}

/** The number in a cell, also with a unit around it: «99,34%», «178 ms», «7 gg», «1.234,5». */
export function cellNumber(v: string): number | undefined {
  const m = v.trim().match(/-?\d+(?:[.,]\d+)*/);
  if (!m) return undefined;
  let t = m[0];
  // «1.234,5» (Italian) or «1,234.5»: the last separator is the decimal one.
  const lastDot = t.lastIndexOf(".");
  const lastComma = t.lastIndexOf(",");
  if (lastDot >= 0 && lastComma >= 0) t = lastComma > lastDot ? t.replace(/\./g, "").replace(",", ".") : t.replace(/,/g, "");
  else if (lastComma >= 0) t = t.replace(",", ".");
  const n = Number(t);
  return Number.isFinite(n) ? n : undefined;
}

/** The tone of a cell by its column's rules, or undefined when none holds (or the cell is empty). */
export function ruleTone(rules: ColorRule[] | undefined, v: string): Tone | undefined {
  const t = v.trim();
  if (!rules?.length || !t) return undefined;
  for (const r of rules) {
    if (r.op === "contains") {
      if (t.toLowerCase().includes(String(r.value).toLowerCase())) return r.tone;
      continue;
    }
    const want = typeof r.value === "number" ? r.value : cellNumber(String(r.value));
    const n = cellNumber(t);
    if (typeof r.value === "string" && (r.op === "=" || r.op === "!=") && (want === undefined || n === undefined)) {
      const eq = t.toLowerCase() === r.value.trim().toLowerCase();
      if (eq === (r.op === "=")) return r.tone;
      continue;
    }
    if (want === undefined || n === undefined) continue;
    const ok = { "<": n < want, "<=": n <= want, ">": n > want, ">=": n >= want, "=": n === want, "!=": n !== want }[r.op];
    if (ok) return r.tone;
  }
  return undefined;
}

/** Row filters of a table or list: the values chosen per column (AND between columns, OR within one). */
export type RowFilters = Record<string, string[]>;

/**
 * The columns with filter chips: the ones given (that exist), else up to 3 columns of statuses or
 * text with 2-12 distinct values (the first 200 rows).
 */
export function filterColumns(columns: string[], rows: string[][], kinds: ColumnKind[], given?: string[]): string[] {
  if (given?.length) return given.filter((c) => columns.includes(c));
  const out: string[] = [];
  for (const [j, c] of columns.entries()) {
    if (kinds[j] !== "status" && kinds[j] !== "text") continue;
    const vals = new Set(rows.slice(0, 200).map((r) => (r[j] ?? "").trim()).filter(Boolean));
    if (vals.size >= 2 && vals.size <= 12 && vals.size < Math.max(2, rows.length)) out.push(c);
    if (out.length === 3) break;
  }
  return out;
}

/** The distinct values of a column with how many rows have each, in order of first appearance. */
export function valueCounts(rows: string[][], j: number): [string, number][] {
  const m = new Map<string, number>();
  for (const r of rows) {
    const v = (r[j] ?? "").trim();
    if (v) m.set(v, (m.get(v) ?? 0) + 1);
  }
  return [...m];
}

/** The rows that pass the filters and the search (free text in any column, case-insensitive). */
export function applyFilters(rows: string[][], columns: string[], filters: RowFilters | undefined, search = ""): string[][] {
  const active = Object.entries(filters ?? {})
    .map(([c, vals]) => [columns.indexOf(c), new Set(vals)] as const)
    .filter(([j, vals]) => j >= 0 && vals.size > 0);
  const q = search.trim().toLowerCase();
  if (!active.length && !q) return rows;
  return rows.filter((r) => active.every(([j, vals]) => vals.has((r[j] ?? "").trim())) && (!q || r.some((x) => x.toLowerCase().includes(q))));
}
