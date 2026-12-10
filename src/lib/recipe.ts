/**
 * Boxes built by Claude in «Servizi MCP» and in the personal dashboards (src-tauri/src/mcp/dashboard.rs):
 * a recipe is a few calls (MCP tools, or GETs of the personal API collection) and the body of a
 * JavaScript function of their results. Skipper runs it again by itself,
 * without Claude: the calls through the backend, the function in a QuickJS of its own in the
 * backend (no I/O, stopped after a timeout), then the value is checked
 * against the box's `render`. The pure parts (dates, shapes) are tested by scripts/tests/recipe.test.ts.
 */
import { invoke } from "@tauri-apps/api/core";

/** A call of a recipe: a tool of an MCP server (`server`: "" the page's, "skipper", or a server's id) or a GET of the personal API collection (`api`, personal dashboards only). */
export interface RecipeCall {
  server?: string;
  tool?: string;
  args?: Record<string, unknown>;
  api?: { request: string; environment?: string; query?: Record<string, unknown>; pathParams?: Record<string, unknown> };
}
export interface Recipe {
  calls: RecipeCall[];
  transform: string;
  render: Render;
}
export type Render = "table" | "list" | "kpi" | "markdown" | "bar" | "line" | "donut" | "progress" | "timeline" | "status";

/** A tile of a status grid: a monitor, a server, a service. */
export interface StatusTile {
  label: string;
  /** Its status as text (UP, DOWN, ok, errore…): coloured as statuses are. */
  status?: string;
  /** red | amber | green | blue | gray: wins over `status`. */
  tone?: string;
  /** A short value (178 ms, 99,9%). */
  value?: string;
  hint?: string;
  group?: string;
  url?: string;
  /** Every field of the tile as text («Chiedi su questa riga»). */
  data?: Record<string, string>;
}

export interface ListItem {
  title: string;
  subtitle?: string;
  badge?: string;
  /** Shown on the right (a date, hours…), formatted like a table cell. */
  meta?: string;
  url?: string;
  group?: string;
  done?: boolean;
  /** Every field of the item as text, for the row actions. */
  data?: Record<string, string>;
}

/** A button on each row of a box: a tool called with the row's values (`{{campo}}`). */
export interface RowAction {
  label: string;
  /** The MCP server's id (personal dashboards); on a server's page, that server. */
  server?: string;
  tool: string;
  args?: Record<string, unknown>;
  /** false: no confirmation when the tool is allowed freely. */
  confirm?: boolean;
}

/** The arguments of an action for a row, as form values (`{{campo}}` from the row, dates as in recipes). */
export function actionValues(a: RowAction, row: Record<string, string>): Record<string, string> {
  const fill = (v: string) => v.replace(/\{\{\s*([^}]+?)\s*\}\}/g, (m, k: string) => (k in row ? row[k] : m));
  return Object.fromEntries(Object.entries(resolveDates(a.args ?? {})).map(([k, v]) => [k, typeof v === "string" ? fill(v) : typeof v === "object" ? JSON.stringify(v) : String(v)]));
}

/** An action that only opens a link (its arguments are just `url`). */
export const actionUrl = (a: RowAction, row: Record<string, string>): string | null => {
  const keys = Object.keys(a.args ?? {});
  return keys.length === 1 && keys[0] === "url" ? actionValues(a, row).url : null;
};
export interface Kpi {
  label: string;
  value: string;
  /** The number, when the value is one (for format and target). */
  num?: number;
  format?: string;
  delta?: number;
  /** Which way is good for `delta` (default up). */
  deltaGood?: "up" | "down";
  target?: number;
  trend?: number[];
  tone?: string;
  hint?: string;
}

export type Shaped =
  | { render: "table"; columns: string[]; rows: string[][] }
  | { render: "list"; items: ListItem[] }
  | { render: "kpi"; items: Kpi[] }
  | { render: "markdown"; text: string }
  | { render: "bar" | "line"; labels: string[]; series: { name: string; values: number[] }[]; format?: string; horizontal?: boolean; stacked?: boolean }
  | { render: "donut"; items: { label: string; value: number }[]; format?: string }
  | { render: "progress"; items: { label: string; value: number; max: number; format?: string; tone?: string }[] }
  | { render: "timeline"; items: { label: string; start: number; end: number; group: string }[] }
  | { render: "status"; items: StatusTile[] };

const pad = (n: number) => String(n).padStart(2, "0");
const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** {{oggi}}, {{ieri}}, {{lunedi}}, {{inizio_mese}} in the string arguments, as dates YYYY-MM-DD. */
export function resolveDates<T>(v: T, now = new Date()): T {
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const at = (n: number) => ymd(new Date(day.getFullYear(), day.getMonth(), day.getDate() + n));
  const tokens: Record<string, string> = {
    oggi: ymd(day),
    ieri: at(-1),
    lunedi: at(-((day.getDay() + 6) % 7)),
    inizio_mese: ymd(new Date(day.getFullYear(), day.getMonth(), 1)),
  };
  const walk = (x: unknown): unknown => {
    if (typeof x === "string") return x.replace(/\{\{\s*(oggi|ieri|lunedi|inizio_mese)\s*\}\}/g, (_, k: string) => tokens[k]);
    if (Array.isArray(x)) return x.map(walk);
    if (x && typeof x === "object") return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
    return x;
  };
  return walk(v) as T;
}

/** `{{var.nome}}` in the string arguments: the value chosen for that variable of the dashboard. */
export function resolveVars<T>(v: T, vars: Record<string, string>): T {
  const walk = (x: unknown): unknown => {
    if (typeof x === "string")
      return x.replace(/\{\{\s*var\.([a-z0-9_]+)\s*\}\}/g, (_m, k: string) => {
        if (!(k in vars)) throw new Error(`la variabile «${k}» non c'è più nella dashboard`);
        return vars[k];
      });
    if (Array.isArray(x)) return x.map(walk);
    if (x && typeof x === "object") return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
    return x;
  };
  return walk(v) as T;
}

/** Whether a recipe uses the dashboard's variables (it runs again when one changes). */
export const usesVars = (r: Recipe) => /\{\{\s*var\./.test(JSON.stringify(r.calls)) || /\bvars\b/.test(r.transform);

/** What a call gives to the transformation: structured content, else the text as JSON, else the text. */
export function callValue(out: { structured: unknown; text: string }): unknown {
  if (out.structured != null) return out.structured;
  try {
    return JSON.parse(out.text);
  } catch {
    return out.text;
  }
}

const str = (v: unknown) => (v == null ? "" : typeof v === "object" ? JSON.stringify(v) : String(v));
const isObj = (x: unknown): x is Record<string, unknown> => !!x && typeof x === "object" && !Array.isArray(x);

const num = (x: unknown): number | undefined => {
  if (typeof x === "number" && Number.isFinite(x)) return x;
  if (typeof x === "string" && /^-?\d+([.,]\d+)?$/.test(x.trim())) return Number(x.trim().replace(",", "."));
  return undefined;
};
const opt = (x: unknown) => (x == null || x === "" ? undefined : str(x));

/** Minutes from midnight of «HH:MM» or of an ISO time (local). */
export function minutesOf(x: unknown): number | undefined {
  const t = str(x).trim();
  const m = t.match(/^(\d{1,2}):(\d{2})/);
  if (m) return Number(m[1]) * 60 + Number(m[2]);
  const d = new Date(t);
  return Number.isNaN(d.getTime()) || !/\d{4}-\d{2}-\d{2}T/.test(t) ? undefined : d.getHours() * 60 + d.getMinutes();
}

/** The transformation's value checked and made drawable for `render`; an error says what was expected. */
export function shape(render: Render, v: unknown): Shaped {
  switch (render) {
    case "table": {
      if (isObj(v) && Array.isArray(v.columns) && Array.isArray(v.rows)) return { render, columns: v.columns.map(str), rows: (v.rows as unknown[]).map((r) => (Array.isArray(r) ? r.map(str) : [str(r)])) };
      if (Array.isArray(v) && v.every(isObj)) {
        const columns: string[] = [];
        for (const r of v.slice(0, 200)) for (const k of Object.keys(r)) if (!columns.includes(k)) columns.push(k);
        return { render, columns, rows: v.map((r) => columns.map((c) => str(r[c]))) };
      }
      throw new Error("per «table» serve un array di oggetti o {columns, rows}");
    }
    case "list":
      if (!Array.isArray(v)) throw new Error("per «list» serve un array");
      return {
        render,
        items: v.map((x) =>
          isObj(x)
            ? { title: str(x.title ?? x.name ?? x.label ?? Object.values(x)[0]), subtitle: opt(x.subtitle), badge: opt(x.badge), meta: opt(x.meta), url: opt(x.url), group: opt(x.group), done: x.done === true || x.done === "true" || undefined, data: Object.fromEntries(Object.entries(x).map(([k, y]) => [k, str(y)])) }
            : { title: str(x) },
        ),
      };
    case "kpi": {
      const arr = Array.isArray(v) ? v : isObj(v) ? Object.entries(v).map(([label, value]) => ({ label, value })) : null;
      if (!arr) throw new Error("per «kpi» serve [{label, value}] o un oggetto");
      return {
        render,
        items: arr.map((x) => {
          if (!isObj(x)) return { label: "", value: str(x), num: num(x) };
          const trend = Array.isArray(x.trend) ? x.trend.map((n) => Number(n) || 0) : undefined;
          return { label: str(x.label), value: str(x.value), num: num(x.value), format: opt(x.format), delta: num(x.delta), deltaGood: x.deltaGood === "down" ? "down" : undefined, target: num(x.target), trend, tone: opt(x.tone), hint: opt(x.hint) } as Kpi;
        }),
      };
    }
    case "markdown":
      return { render, text: typeof v === "string" ? v : "```json\n" + JSON.stringify(v, null, 2) + "\n```" };
    case "bar":
    case "line": {
      const extra = isObj(v) ? { format: opt(v.format), horizontal: v.horizontal === true || undefined, stacked: v.stacked === true || undefined } : {};
      if (isObj(v) && Array.isArray(v.labels) && Array.isArray(v.series))
        return { render, labels: v.labels.map(str), series: (v.series as unknown[]).filter(isObj).map((s) => ({ name: str(s.name), values: (Array.isArray(s.values) ? s.values : []).map((n) => Number(n) || 0) })), ...extra };
      const items = Array.isArray(v) ? v : isObj(v) && Array.isArray(v.items) ? v.items : null;
      if (items && items.every(isObj)) return { render, labels: items.map((x) => str(x.label ?? x.name)), series: [{ name: "", values: items.map((x) => Number(x.value) || 0) }], ...extra };
      throw new Error(`per «${render}» serve {labels, series:[{name, values}]} o [{label, value}]`);
    }
    case "donut": {
      const items = Array.isArray(v) ? v : isObj(v) && Array.isArray(v.items) ? v.items : null;
      if (!items || !items.every(isObj)) throw new Error("per «donut» serve [{label, value}] o {items, format}");
      return { render, items: items.map((x) => ({ label: str(x.label ?? x.name), value: Math.max(0, Number(x.value) || 0) })), format: isObj(v) ? opt(v.format) : undefined };
    }
    case "progress": {
      if (!Array.isArray(v) || !v.every(isObj)) throw new Error("per «progress» serve [{label, value, max}]");
      return { render, items: v.map((x) => ({ label: str(x.label ?? x.name), value: Number(x.value) || 0, max: Number(x.max) || 0, format: opt(x.format), tone: opt(x.tone) })) };
    }
    case "timeline": {
      const items = Array.isArray(v) ? v : isObj(v) && Array.isArray(v.items) ? v.items : null;
      if (!items || !items.every(isObj)) throw new Error("per «timeline» serve {items:[{label, start, end, group?}]}");
      const out = items.flatMap((x) => {
        const start = minutesOf(x.start);
        const end = minutesOf(x.end);
        return start == null || end == null || end <= start ? [] : [{ label: str(x.label), start, end, group: str(x.group ?? x.label) }];
      });
      if (items.length && !out.length) throw new Error("per «timeline» start ed end sono orari HH:MM (o ISO), con end dopo start");
      return { render, items: out };
    }
    case "status": {
      const items = Array.isArray(v) ? v : isObj(v) && Array.isArray(v.items) ? v.items : null;
      if (!items || !items.every(isObj)) throw new Error("per «status» serve [{label, status?, tone?, value?, hint?, group?, url?}]");
      const tones = ["red", "amber", "green", "blue", "gray"];
      return {
        render,
        items: items.map((x) => {
          const tone = opt(x.tone);
          return { label: str(x.label ?? x.name ?? x.title), status: opt(x.status), tone: tone && tones.includes(tone) ? tone : undefined, value: opt(x.value), hint: opt(x.hint), group: opt(x.group), url: opt(x.url), data: Object.fromEntries(Object.entries(x).map(([k, y]) => [k, str(y)])) };
        }),
      };
    }
  }
}

/**
 * Runs the transformation in a QuickJS of its own in the backend (`src-tauri/src/recipe_js.rs`:
 * no I/O, memory limit, stopped after 3 s), the same that runs the boxes in the background. Not in
 * the page: its CSP has no `unsafe-eval`. `vars`: the dashboard's variables.
 */
export function transform(code: string, results: unknown[], vars: Record<string, string> = {}): Promise<unknown> {
  return invoke<unknown>("recipe_transform", { code, results, vars }).catch((e: unknown) => {
    throw new Error(typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e));
  });
}
