import type { DbKind, ResultSet } from "../../lib/api";

/** One step of an execution plan, the same shape for every database. */
export interface PlanNode {
  /** What the step does: "Seq Scan", "ALL (scansione completa)", "nested loop"… */
  op: string;
  table?: string;
  index?: string;
  /** Estimated rows (per scan for MySQL). */
  rows?: number;
  /** Rows actually produced (ANALYZE). */
  actualRows?: number;
  /** Milliseconds actually spent (ANALYZE, PostgreSQL). */
  timeMs?: number;
  cost?: number;
  details: string[];
  warnings: string[];
  children: PlanNode[];
}

export interface Plan {
  root: PlanNode;
  /** Plain text plan (MySQL EXPLAIN ANALYZE): shown as is. */
  text?: string;
  raw: string;
}

export const explainable = (kind: DbKind) => kind === "mysql" || kind === "postgres" || kind === "sqlite";

/** ANALYZE runs the statement: allowed only for plain reads. */
export function analyzable(kind: DbKind, sql: string): boolean {
  if (kind !== "mysql" && kind !== "postgres") return false;
  const s = stripComments(sql).trim();
  return /^(select|with)\b/i.test(s) && !/\b(insert|update|delete|merge|replace|truncate|drop|alter|create|grant|call|into)\b/i.test(s);
}

function stripComments(sql: string): string {
  return sql.replace(/\/\*[\s\S]*?\*\//g, " ").replace(/(--|#)[^\n]*/g, " ");
}

/** Single statement (the trailing ";" is dropped), or an error for several. */
export function singleStatement(sql: string): string {
  const s = sql.trim().replace(/;\s*$/, "");
  // A ";" outside quotes means two statements.
  let q: string | null = null;
  for (const ch of stripComments(s)) {
    if (q) {
      if (ch === q) q = null;
    } else if (ch === "'" || ch === '"' || ch === "`") q = ch;
    else if (ch === ";") throw new Error("Spiega funziona su una sola istruzione: seleziona quella che ti interessa.");
  }
  if (/^explain\b/i.test(s)) throw new Error("Scrivi la query senza EXPLAIN: lo aggiunge Skipper.");
  return s;
}

export function explainSql(kind: DbKind, sql: string, analyze: boolean): string {
  const s = singleStatement(sql);
  switch (kind) {
    case "mysql":
      return analyze ? `EXPLAIN ANALYZE ${s}` : `EXPLAIN FORMAT=JSON ${s}`;
    case "postgres":
      return `EXPLAIN (${analyze ? "ANALYZE, BUFFERS, " : ""}FORMAT JSON) ${s}`;
    case "sqlite":
      return `EXPLAIN QUERY PLAN ${s}`;
    default:
      throw new Error("Spiega è disponibile per MySQL, PostgreSQL e SQLite.");
  }
}

const num = (v: unknown): number | undefined => {
  const n = typeof v === "number" ? v : typeof v === "string" ? Number(v) : NaN;
  return Number.isFinite(n) ? n : undefined;
};
const BIG = 1000;

export function parsePlan(kind: DbKind, rs: ResultSet, analyze: boolean): Plan {
  const cells = rs.rows.map((r) => r.map((c) => c ?? ""));
  const raw = kind === "sqlite" ? cells.map((r) => r.join(" | ")).join("\n") : cells.map((r) => r[0]).join("\n");
  if (kind === "mysql" && analyze) return { root: { op: "EXPLAIN ANALYZE", details: [], warnings: [], children: [] }, text: raw, raw };
  if (kind === "sqlite") return { root: sqlitePlan(rs), raw };
  const json = JSON.parse(raw);
  if (kind === "postgres") return { root: pgNode((Array.isArray(json) ? json[0] : json).Plan), raw };
  return { root: json.query_block ? mysqlBlock(json.query_block) : mysqlV2(json), raw };
}

// ---------- PostgreSQL ----------

function pgNode(p: Record<string, unknown>): PlanNode {
  const op = String(p["Node Type"] ?? "?");
  const n: PlanNode = {
    op: [p["Join Type"] && op.includes("Join") ? `${p["Join Type"]} ` : "", p["Strategy"] && op === "Aggregate" ? `${p["Strategy"]} ` : "", op].join(""),
    table: p["Relation Name"] ? String(p["Relation Name"]) + (p["Alias"] && p["Alias"] !== p["Relation Name"] ? ` ${p["Alias"]}` : "") : undefined,
    index: p["Index Name"] ? String(p["Index Name"]) : undefined,
    rows: num(p["Plan Rows"]),
    actualRows: p["Actual Rows"] != null ? (num(p["Actual Rows"]) ?? 0) * (num(p["Actual Loops"]) ?? 1) : undefined,
    timeMs: p["Actual Total Time"] != null ? (num(p["Actual Total Time"]) ?? 0) * (num(p["Actual Loops"]) ?? 1) : undefined,
    cost: num(p["Total Cost"]),
    details: [],
    warnings: [],
    children: ((p["Plans"] as Record<string, unknown>[] | undefined) ?? []).map(pgNode),
  };
  for (const k of ["Index Cond", "Hash Cond", "Merge Cond", "Join Filter", "Filter", "Sort Key", "Group Key", "Sort Method"]) {
    const v = p[k];
    if (v != null) n.details.push(`${k}: ${Array.isArray(v) ? v.join(", ") : String(v)}`);
  }
  const est = n.rows ?? 0;
  if (op === "Seq Scan" && Math.max(est, n.actualRows ?? 0) >= BIG) n.warnings.push(`scansione completa di ${n.table ?? "una tabella"}: nessun indice usato`);
  const removed = num(p["Rows Removed by Filter"]);
  if (removed && removed >= BIG && removed > 10 * (n.actualRows ?? 0)) n.warnings.push(`${removed.toLocaleString("it")} righe lette e scartate dal filtro`);
  if (String(p["Sort Space Type"] ?? "") === "Disk" || String(p["Sort Method"] ?? "").includes("external")) n.warnings.push("ordinamento su disco: memoria (work_mem) insufficiente");
  if (n.actualRows != null && est > 0 && (n.actualRows / est > 10 || est / Math.max(1, n.actualRows) > 10) && Math.max(est, n.actualRows) >= BIG)
    n.warnings.push(`stima sbagliata: previste ${est.toLocaleString("it")} righe, trovate ${n.actualRows.toLocaleString("it")} (ANALYZE della tabella?)`);
  return n;
}

// ---------- MySQL, JSON format 1 (query_block) ----------

const ACCESS: Record<string, string> = {
  ALL: "scansione completa",
  index: "scansione completa dell'indice",
  range: "intervallo su indice",
  ref: "ricerca su indice",
  eq_ref: "una riga per chiave",
  const: "una riga (costante)",
  system: "una riga",
  fulltext: "indice fulltext",
  index_merge: "più indici combinati",
};

function mysqlTable(t: Record<string, unknown>): PlanNode {
  const access = String(t.access_type ?? "");
  const cost = t.cost_info as Record<string, unknown> | undefined;
  const n: PlanNode = {
    op: access ? `${access}${ACCESS[access] ? ` (${ACCESS[access]})` : ""}` : "tabella",
    table: t.table_name ? String(t.table_name) : undefined,
    index: t.key ? String(t.key) : undefined,
    rows: num(t.rows_examined_per_scan),
    cost: num(cost?.prefix_cost),
    details: [],
    warnings: [],
    children: [],
  };
  if (t.attached_condition) n.details.push(`condizione: ${t.attached_condition}`);
  if (t.used_key_parts) n.details.push(`parti della chiave: ${(t.used_key_parts as string[]).join(", ")}`);
  if (t.filtered != null && Number(t.filtered) < 100) n.details.push(`filtrate: ${t.filtered}%`);
  if (t.using_index) n.details.push("solo indice (covering)");
  const rows = n.rows ?? 0;
  if (access === "ALL" && rows >= BIG) n.warnings.push(`scansione completa di ${n.table}: ${rows.toLocaleString("it")} righe lette`);
  if (access === "index" && rows >= BIG) n.warnings.push(`lettura completa dell'indice ${n.index ?? ""}`.trim());
  if (!t.key && t.possible_keys) n.warnings.push(`indici possibili (${(t.possible_keys as string[]).join(", ")}) ma nessuno usato`);
  const sub = t.materialized_from_subquery as Record<string, unknown> | undefined;
  if (sub?.query_block) n.children.push(mysqlBlock(sub.query_block as Record<string, unknown>));
  return n;
}

function mysqlBlock(b: Record<string, unknown>, label?: string): PlanNode {
  const cost = b.cost_info as Record<string, unknown> | undefined;
  const n: PlanNode = { op: label ?? `query ${b.select_id ?? ""}`.trim(), cost: num(cost?.query_cost), details: [], warnings: [], children: [] };
  collectMysql(b, n);
  return n;
}

/** Walks the operations of a query_block (ordering → grouping → nested loop → tables…). */
function collectMysql(o: Record<string, unknown>, into: PlanNode) {
  if (o.table) into.children.push(mysqlTable(o.table as Record<string, unknown>));
  if (Array.isArray(o.nested_loop)) {
    const loop: PlanNode = { op: "nested loop (join)", details: [], warnings: [], children: [] };
    for (const step of o.nested_loop as Record<string, unknown>[]) collectMysql(step, loop);
    into.children.push(loop);
  }
  const ops: [string, string][] = [
    ["ordering_operation", "ordinamento"],
    ["grouping_operation", "raggruppamento"],
    ["duplicates_removal", "rimozione duplicati"],
    ["windowing", "funzioni finestra"],
  ];
  for (const [k, label] of ops) {
    const v = o[k] as Record<string, unknown> | undefined;
    if (!v) continue;
    const n: PlanNode = { op: label, details: [], warnings: [], children: [] };
    if (v.using_filesort) n.warnings.push("ordinamento senza indice (filesort)");
    if (v.using_temporary_table) n.warnings.push("tabella temporanea");
    collectMysql(v, n);
    into.children.push(n);
  }
  const union = o.union_result as Record<string, unknown> | undefined;
  if (union) {
    const n: PlanNode = { op: "UNION", details: [], warnings: [], children: [] };
    if (union.using_temporary_table) n.warnings.push("tabella temporanea");
    for (const q of (union.query_specifications as Record<string, unknown>[] | undefined) ?? []) if (q.query_block) n.children.push(mysqlBlock(q.query_block as Record<string, unknown>));
    into.children.push(n);
  }
  for (const k of ["attached_subqueries", "optimized_away_subqueries", "order_by_subqueries", "group_by_subqueries", "select_list_subqueries", "having_subqueries"]) {
    for (const q of (o[k] as Record<string, unknown>[] | undefined) ?? [])
      if (q.query_block) into.children.push(mysqlBlock(q.query_block as Record<string, unknown>, `sottoquery${q.dependent ? " dipendente" : ""}`));
  }
  if (o.message) into.details.push(String(o.message));
}

// ---------- MySQL, JSON format 2 (operation / inputs, MySQL 8.3+) ----------

function mysqlV2(o: Record<string, unknown>): PlanNode {
  const n: PlanNode = {
    op: String(o.operation ?? o.access_type ?? "?"),
    table: o.table_name && !String(o.table_name).startsWith("<") ? String(o.table_name) : undefined,
    index: o.index_name ? String(o.index_name) : undefined,
    rows: num(o.estimated_rows),
    actualRows: num(o.actual_rows),
    cost: num(o.estimated_total_cost),
    details: [],
    warnings: [],
    children: ((o.inputs as Record<string, unknown>[] | undefined) ?? []).map(mysqlV2),
  };
  if (o.condition) n.details.push(`condizione: ${o.condition}`);
  if (o.access_type === "table" && n.table && (n.rows ?? 0) >= BIG) n.warnings.push(`scansione completa di ${n.table}: ${(n.rows ?? 0).toLocaleString("it")} righe lette`);
  // In the tree format «Sort» is a filesort (an index would remove the step); «Sort row IDs» too.
  if (/^Sort\b/.test(n.op)) n.warnings.push("ordinamento senza indice (filesort)");
  if (/temporary table/i.test(n.op)) n.warnings.push("tabella temporanea");
  return n;
}

// ---------- SQLite (EXPLAIN QUERY PLAN: id, parent, notused, detail) ----------

function sqlitePlan(rs: ResultSet): PlanNode {
  const root: PlanNode = { op: "query", details: [], warnings: [], children: [] };
  const byId = new Map<string, PlanNode>();
  for (const r of rs.rows) {
    const [id, parent, , detail] = r.map((c) => c ?? "");
    const n: PlanNode = { op: detail, details: [], warnings: [], children: [] };
    const m = /^(SCAN|SEARCH) (\S+)/.exec(detail);
    if (m) n.table = m[2];
    if (/^SCAN /.test(detail) && !/USING (COVERING )?INDEX/.test(detail)) n.warnings.push(`scansione completa di ${n.table}`);
    if (/USE TEMP B-TREE/.test(detail)) n.warnings.push("struttura temporanea per ORDER BY / GROUP BY / DISTINCT");
    byId.set(id, n);
    (byId.get(parent) ?? root).children.push(n);
  }
  return root;
}

/** Every warning in the tree, with the step it belongs to. */
export function allWarnings(n: PlanNode): string[] {
  return [...n.warnings, ...n.children.flatMap(allWarnings)];
}

export function maxRows(n: PlanNode): number {
  return Math.max(n.actualRows ?? n.rows ?? 0, ...n.children.map(maxRows));
}
