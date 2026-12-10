/** Builds WHERE clauses from structured filters, with per-dialect quoting. */

export type Dialect = "mysql" | "postgres" | "sqlite" | "mssql" | "oracle";

export type Op =
  | "eq"
  | "ne"
  | "lt"
  | "le"
  | "gt"
  | "ge"
  | "contains"
  | "ncontains"
  | "starts"
  | "ends"
  | "in"
  | "between"
  | "null"
  | "notnull"
  | "empty";

export interface Cond {
  col: string;
  op: Op;
  value: string;
  value2?: string;
  /** Disabled conditions are kept but ignored. */
  off?: boolean;
}

export interface FilterState {
  conds: Cond[];
  join: "AND" | "OR";
  /** Free SQL, ANDed with the conditions. */
  raw: string;
}

export const emptyFilter = (): FilterState => ({ conds: [], join: "AND", raw: "" });

export const OPS: { op: Op; label: string; values: 0 | 1 | 2 }[] = [
  { op: "eq", label: "=", values: 1 },
  { op: "ne", label: "≠", values: 1 },
  { op: "contains", label: "contiene", values: 1 },
  { op: "ncontains", label: "non contiene", values: 1 },
  { op: "starts", label: "inizia con", values: 1 },
  { op: "ends", label: "finisce con", values: 1 },
  { op: "lt", label: "<", values: 1 },
  { op: "le", label: "≤", values: 1 },
  { op: "gt", label: ">", values: 1 },
  { op: "ge", label: "≥", values: 1 },
  { op: "in", label: "in lista", values: 1 },
  { op: "between", label: "tra", values: 2 },
  { op: "null", label: "è NULL", values: 0 },
  { op: "notnull", label: "non è NULL", values: 0 },
  { op: "empty", label: "vuoto", values: 0 },
];

export function quoteIdent(d: Dialect, s: string): string {
  if (d === "mysql") return `\`${s.replace(/`/g, "``")}\``;
  if (d === "mssql") return `[${s.replace(/]/g, "]]")}]`;
  return `"${s.replace(/"/g, '""')}"`;
}

export function quoteLit(d: Dialect, s: string): string {
  const v = d === "mysql" ? s.replace(/\\/g, "\\\\") : s;
  // N'' keeps characters outside the SQL Server code page.
  return `${d === "mssql" ? "N" : ""}'${v.replace(/'/g, "''")}'`;
}

export const isNumericType = (t: string) => /int|decimal|numeric|number|float|double|real|serial|bit|year|money/i.test(t) && !/interval|point/i.test(t);
const isTextType = (t: string) => !t || /char|text|clob|string|enum|set|json|uuid|citext/i.test(t);
const isPlainNumber = (s: string) => /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(s.trim());

/** The grid's text for SQL Server datetime / smalldatetime (yyyy-mm-dd[ hh:mi[:ss[.mmm]]]). */
const MSSQL_DATETIME = /^(small)?datetime$/i;
const ISO_DATETIME = /^\d{4}-\d{2}-\d{2}( \d{2}:\d{2}(:\d{2}(\.\d{1,3})?)?)?$/;

function value(d: Dialect, v: string, type: string): string {
  if (isNumericType(type) && isPlainNumber(v)) return v.trim();
  // A plain literal follows the login's DATEFORMAT (Italian: 2024-03-05 = 3 May): style 121
  // reads the grid's format the same everywhere. Other spellings keep the server's rules.
  if (d === "mssql" && MSSQL_DATETIME.test(type) && ISO_DATETIME.test(v.trim())) return `CONVERT(${type.toLowerCase()}, ${quoteLit(d, v.trim())}, 121)`;
  return quoteLit(d, v);
}

/** LIKE pattern with `!` as escape character (same syntax in every dialect). */
function like(d: Dialect, col: string, type: string, pattern: string, negate: boolean): string {
  if (d === "oracle") {
    // Oracle compares case-sensitively; TO_CHAR covers numbers and dates.
    const t = isTextType(type) ? col : `TO_CHAR(${col})`;
    return `UPPER(${t}) ${negate ? "NOT " : ""}LIKE UPPER(${quoteLit(d, pattern)}) ESCAPE '!'`;
  }
  const target = isTextType(type) ? col : d === "mysql" ? `CAST(${col} AS CHAR)` : d === "mssql" ? `CAST(${col} AS nvarchar(max))` : `CAST(${col} AS TEXT)`;
  const op = d === "postgres" ? "ILIKE" : "LIKE";
  return `${target} ${negate ? "NOT " : ""}${op} ${quoteLit(d, pattern)} ESCAPE '!'`;
}

const esc = (s: string) => s.replace(/[!%_]/g, (c) => `!${c}`);

export function condSql(d: Dialect, c: Cond, type: string): string | null {
  const col = quoteIdent(d, c.col);
  const v = c.value;
  switch (c.op) {
    case "eq":
      return `${col} = ${value(d, v, type)}`;
    case "ne":
      return `(${col} <> ${value(d, v, type)} OR ${col} IS NULL)`;
    case "lt":
      return `${col} < ${value(d, v, type)}`;
    case "le":
      return `${col} <= ${value(d, v, type)}`;
    case "gt":
      return `${col} > ${value(d, v, type)}`;
    case "ge":
      return `${col} >= ${value(d, v, type)}`;
    case "contains":
      return like(d, col, type, `%${esc(v)}%`, false);
    case "ncontains":
      return `(${like(d, col, type, `%${esc(v)}%`, true)} OR ${col} IS NULL)`;
    case "starts":
      return like(d, col, type, `${esc(v)}%`, false);
    case "ends":
      return like(d, col, type, `%${esc(v)}`, false);
    case "in": {
      const items = v
        .split(/[,\n]/)
        .map((x) => x.trim())
        .filter(Boolean);
      return items.length ? `${col} IN (${items.map((x) => value(d, x, type)).join(", ")})` : null;
    }
    case "between":
      return `${col} BETWEEN ${value(d, v, type)} AND ${value(d, c.value2 ?? "", type)}`;
    case "null":
      return `${col} IS NULL`;
    case "notnull":
      return `${col} IS NOT NULL`;
    case "empty":
      if (!isTextType(type)) return `${col} IS NULL`;
      // Oracle: '' is NULL.
      if (d === "oracle") return `${col} IS NULL`;
      // text/ntext do not support =.
      return d === "mssql" ? `(${col} IS NULL OR DATALENGTH(${col}) = 0)` : `(${col} IS NULL OR ${col} = '')`;
  }
}

/** WHERE body (without the keyword), "" when there is no filter. */
export function buildWhere(d: Dialect, f: FilterState, types: Record<string, string>): string {
  const parts = f.conds.filter((c) => !c.off && c.col).flatMap((c) => condSql(d, c, types[c.col] ?? "") ?? []);
  const conds = parts.length > 1 ? parts.map((p) => `(${p})`).join(` ${f.join} `) : (parts[0] ?? "");
  const raw = f.raw.trim();
  if (conds && raw) return `(${conds}) AND (${raw})`;
  return conds || raw;
}

export function activeCount(f: FilterState): number {
  return f.conds.filter((c) => !c.off && c.col).length + (f.raw.trim() ? 1 : 0);
}

// --- Statements for chosen rows (right-click menu, «Copia come») ---

type Val = string | null;

/** `schema.table`, just `table` in SQLite. */
export function tableRef(d: Dialect, schema: string, table: string): string {
  return d === "sqlite" ? quoteIdent(d, table) : `${quoteIdent(d, schema)}.${quoteIdent(d, table)}`;
}

/** Literal for a cell: NULL, a bare number for numeric columns, a quoted string otherwise. */
export function sqlValue(d: Dialect, v: Val, type: string): string {
  return v === null ? "NULL" : value(d, v, type);
}

const eqSql = (d: Dialect, col: string, v: Val, type: string) => (v === null ? `${quoteIdent(d, col)} IS NULL` : `${quoteIdent(d, col)} = ${value(d, v, type)}`);

/**
 * WHERE body matching the given primary keys: `id IN (…)` with one column (in blocks of
 * 1000, Oracle's limit), `(a = … AND b = …) OR …` with a composite key.
 */
export function keyWhere(d: Dialect, keys: Record<string, Val>[], types: Record<string, string>): string {
  if (!keys.length) return "1 = 0";
  const cols = Object.keys(keys[0]);
  if (cols.length === 1 && keys.every((k) => k[cols[0]] !== null)) {
    const c = cols[0];
    const vals = keys.map((k) => value(d, k[c]!, types[c] ?? ""));
    if (vals.length === 1) return `${quoteIdent(d, c)} = ${vals[0]}`;
    const parts: string[] = [];
    for (let i = 0; i < vals.length; i += 1000) parts.push(`${quoteIdent(d, c)} IN (${vals.slice(i, i + 1000).join(", ")})`);
    return parts.join(" OR ");
  }
  const one = (k: Record<string, Val>) => cols.map((c) => eqSql(d, c, k[c], types[c] ?? "")).join(" AND ");
  return keys.length === 1 ? one(keys[0]) : keys.map((k) => (cols.length > 1 ? `(${one(k)})` : one(k))).join(" OR ");
}

/** One INSERT per row. `types` is per column, in the same order as `cols`. */
export function insertSql(d: Dialect, ref: string, cols: string[], types: string[], rows: Val[][]): string {
  const list = cols.map((c) => quoteIdent(d, c)).join(", ");
  return rows.map((r) => `INSERT INTO ${ref} (${list}) VALUES (${r.map((v, i) => sqlValue(d, v, types[i] ?? "")).join(", ")});`).join("\n");
}

/** One UPDATE per row: the non-key columns set to the row's values, matched by its key. */
export function updateSql(d: Dialect, ref: string, cols: string[], types: string[], rows: Val[][], keys: Record<string, Val>[], keyTypes: Record<string, string>): string {
  const set = cols.flatMap((c, i) => (c in (keys[0] ?? {}) ? [] : [i]));
  if (!set.length) return "";
  return rows
    .map((r, ri) => `UPDATE ${ref} SET ${set.map((i) => `${quoteIdent(d, cols[i])} = ${sqlValue(d, r[i], types[i] ?? "")}`).join(", ")} WHERE ${keyWhere(d, [keys[ri]], keyTypes)};`)
    .join("\n");
}
