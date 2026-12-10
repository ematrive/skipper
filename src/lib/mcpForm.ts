/**
 * «Servizi MCP»: the form of a tool from its `inputSchema` (JSON Schema), its values (strings,
 * as typed; `{{nome}}` asked when a saved call runs) turned into arguments, and the result as a
 * table when it is a list of objects. Pure (tested by scripts/tests/mcpForm.test.ts).
 */

export interface FieldSpec {
  name: string;
  label: string;
  type: "string" | "number" | "integer" | "boolean" | "enum" | "list" | "json";
  required: boolean;
  description?: string;
  options?: string[];
  /** A long text (multi-line). */
  long?: boolean;
}

type Schema = { type?: unknown; enum?: unknown; items?: Schema; description?: unknown; title?: unknown; format?: unknown; anyOf?: Schema[]; oneOf?: Schema[] };

/** The type of a property: the first one that is not null (`["string","null"]`, anyOf). */
function kind(p: Schema): string | undefined {
  if (Array.isArray(p.type)) return p.type.find((t) => t !== "null") as string | undefined;
  if (typeof p.type === "string") return p.type;
  const alt = (p.anyOf ?? p.oneOf)?.find((x) => x.type && x.type !== "null");
  return alt ? kind(alt) : undefined;
}

export function fieldsOf(schema: unknown): FieldSpec[] {
  const s = (schema ?? {}) as { properties?: Record<string, Schema>; required?: string[] };
  const req = new Set(Array.isArray(s.required) ? s.required : []);
  return Object.entries(s.properties ?? {}).map(([name, p]) => {
    const t = kind(p);
    const description = typeof p.description === "string" ? p.description : undefined;
    const base = { name, label: typeof p.title === "string" ? p.title : name, required: req.has(name), description };
    if (Array.isArray(p.enum) && p.enum.every((x) => typeof x === "string")) return { ...base, type: "enum", options: p.enum as string[] };
    if (t === "boolean") return { ...base, type: "boolean" };
    if (t === "number" || t === "integer") return { ...base, type: t };
    if (t === "array" && p.items && ["string", "number", "integer"].includes(kind(p.items) ?? "")) return { ...base, type: "list" };
    if (t === "string" || t === undefined) return { ...base, type: "string", long: /descr|note|body|text|content|testo|commento/i.test(name) };
    return { ...base, type: "json" };
  });
}

/** The arguments from the form's values; empty optional fields are left out. */
export function buildArgs(fields: FieldSpec[], values: Record<string, string>): { args: Record<string, unknown>; error?: string } {
  const args: Record<string, unknown> = {};
  for (const f of fields) {
    const raw = values[f.name] ?? "";
    const v = raw.trim();
    if (f.type === "boolean") {
      if (v === "1" || v === "true") args[f.name] = true;
      else if (v === "0" || v === "false") args[f.name] = false;
      else if (f.required) args[f.name] = false;
      continue;
    }
    if (!v) {
      if (f.required) return { args, error: `«${f.label}» è obbligatorio` };
      continue;
    }
    switch (f.type) {
      case "number":
      case "integer": {
        const n = Number(v.replace(",", "."));
        if (!Number.isFinite(n) || (f.type === "integer" && !Number.isInteger(n))) return { args, error: `«${f.label}»: serve un numero${f.type === "integer" ? " intero" : ""}` };
        args[f.name] = n;
        break;
      }
      case "list":
        args[f.name] = v
          .split(/[,\n]/)
          .map((x) => x.trim())
          .filter(Boolean)
          .map((x) => (/^-?\d+(\.\d+)?$/.test(x) ? Number(x) : x));
        break;
      case "json":
        try {
          args[f.name] = JSON.parse(v);
        } catch {
          return { args, error: `«${f.label}»: JSON non valido` };
        }
        break;
      default:
        args[f.name] = raw;
    }
  }
  return { args };
}

const PLACEHOLDER = /\{\{\s*([A-Za-z_]\w*)\s*\}\}/g;

/** The `{{nome}}` in the values, in order. */
export function placeholders(values: Record<string, string>): string[] {
  return [...new Set(Object.values(values).flatMap((v) => [...v.matchAll(PLACEHOLDER)].map((m) => m[1])))];
}

/** The values with each `{{nome}}` replaced (as is: they are arguments, not shell). */
export function fillValues(values: Record<string, string>, answers: Record<string, string>): Record<string, string> {
  return Object.fromEntries(Object.entries(values).map(([k, v]) => [k, v.replace(PLACEHOLDER, (_, n: string) => answers[n] ?? "")]));
}

export interface Table {
  columns: string[];
  rows: string[][];
}

const isRow = (x: unknown) => !!x && typeof x === "object" && !Array.isArray(x);
const cell = (v: unknown) => (v == null ? "" : typeof v === "object" ? JSON.stringify(v) : String(v));

function asTable(v: unknown): Table | null {
  let list: unknown = v;
  // `{ "tasks": [...] }`, `{ "items": [...], "total": 3 }`: the one list of objects.
  if (isRow(v)) {
    const lists = Object.values(v as Record<string, unknown>).filter((x) => Array.isArray(x) && x.length > 0 && x.every(isRow));
    if (lists.length === 1) list = lists[0];
  }
  if (!Array.isArray(list) || !list.length || !list.every(isRow)) return null;
  const columns: string[] = [];
  for (const r of list.slice(0, 200)) for (const k of Object.keys(r as object)) if (!columns.includes(k)) columns.push(k);
  return { columns, rows: list.map((r) => columns.map((c) => cell((r as Record<string, unknown>)[c]))) };
}

/** The result as a table: `structuredContent`, or text that is JSON; null otherwise. */
export function tableOf(out: { structured: unknown; text: string }): Table | null {
  if (out.structured != null) {
    const t = asTable(out.structured);
    if (t) return t;
  }
  const s = out.text.trim();
  if (!/^[[{]/.test(s)) return null;
  try {
    return asTable(JSON.parse(s));
  } catch {
    return null;
  }
}

/** The text pretty-printed when it is JSON. */
export function prettyText(text: string): { json: boolean; text: string } {
  const s = text.trim();
  if (/^[[{]/.test(s)) {
    try {
      return { json: true, text: JSON.stringify(JSON.parse(s), null, 2) };
    } catch {
      /* not JSON */
    }
  }
  return { json: false, text };
}
