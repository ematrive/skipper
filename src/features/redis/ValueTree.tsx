import { ChevronDown, ChevronRight, Copy, Route } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Highlight, matches } from "../../lib/highlight";
import { phpToJson, type PhpValue } from "../../lib/phpunserialize";

/** Display node shared by the JSON and PHP trees. */
export interface TNode {
  label: string;
  path: string;
  hint?: string;
  /** Leaf text (already formatted), or undefined for containers. */
  scalar?: string;
  cls?: string;
  /** Container summary, e.g. `{3}` or `array(2)`. */
  head?: string;
  children?: TNode[];
  /** Text put on the clipboard by «copia valore». */
  copy: () => string;
}

const COLORS = {
  string: "text-emerald-700 dark:text-emerald-400",
  number: "text-sky-700 dark:text-sky-400",
  bool: "text-violet-700 dark:text-violet-400",
  null: "text-zinc-400 italic",
};

const IDENT = /^[A-Za-z_$][\w$]*$/;
const childPath = (parent: string, key: string | number) =>
  typeof key === "number" ? `${parent}[${key}]` : IDENT.test(key) ? `${parent}.${key}` : `${parent}[${JSON.stringify(key)}]`;

// ---------------------------------------------------------------- JSON

/** Number kept as written (big integers, 10.50, 1e3). */
type JNum = { __num: string };
type J = null | boolean | string | JNum | J[] | { [k: string]: J };
const isNum = (v: unknown): v is JNum => typeof v === "object" && v !== null && "__num" in v;

function serialize(v: J, indent: string, depth = 0): string {
  if (v === null || typeof v === "boolean") return String(v);
  if (typeof v === "string") return JSON.stringify(v);
  if (isNum(v)) return v.__num;
  const nl = indent ? "\n" + indent.repeat(depth + 1) : "";
  const end = indent ? "\n" + indent.repeat(depth) : "";
  if (Array.isArray(v)) return v.length ? `[${nl}${v.map((x) => serialize(x, indent, depth + 1)).join("," + nl)}${end}]` : "[]";
  const ks = Object.keys(v);
  return ks.length ? `{${nl}${ks.map((k) => `${JSON.stringify(k)}:${indent ? " " : ""}${serialize(v[k], indent, depth + 1)}`).join("," + nl)}${end}}` : "{}";
}

function jsonNode(v: J, label: string, path: string): TNode {
  if (v === null) return { label, path, scalar: "null", cls: COLORS.null, copy: () => "null" };
  if (typeof v === "boolean") return { label, path, scalar: String(v), cls: COLORS.bool, copy: () => String(v) };
  if (typeof v === "string") return { label, path, scalar: `"${v}"`, cls: COLORS.string, copy: () => v };
  if (isNum(v)) return { label, path, scalar: v.__num, cls: COLORS.number, copy: () => v.__num };
  const copy = () => serialize(v, "  ");
  if (Array.isArray(v)) return { label, path, head: `[${v.length}]`, children: v.map((x, i) => jsonNode(x, String(i), childPath(path, i))), copy };
  const ks = Object.keys(v);
  return { label, path, head: `{${ks.length}}`, children: ks.map((k) => jsonNode(v[k], k, childPath(path, k))), copy };
}

/** Tree of a JSON object/array, or null when `text` is not one. */
export function jsonTree(text: string): TNode | null {
  const t = text.trim();
  if (!(t.startsWith("{") || t.startsWith("["))) return null;
  try {
    const v = JSON.parse(t, function (this: unknown, _k: string, val: unknown, ctx?: { source?: string }) {
      return typeof val === "number" ? { __num: ctx?.source ?? String(val) } : val;
    } as (k: string, v: unknown) => unknown) as J;
    return jsonNode(v, "", "$");
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------- PHP

function phpScalar(v: PhpValue): [string, string] | null {
  switch (v.t) {
    case "null":
      return ["null", COLORS.null];
    case "bool":
      return [v.v ? "true" : "false", COLORS.bool];
    case "int":
    case "float":
      return [v.v, COLORS.number];
    case "string":
      return [`"${v.v}"`, COLORS.string];
    case "enum":
      return [`enum ${v.v}`, ""];
    case "ref":
      return [`→ riferimento #${v.v}`, ""];
    case "custom":
      return [`${v.cls} (${v.data.length} byte serializzati)`, ""];
    default:
      return null;
  }
}

export function phpTree(v: PhpValue, label = "", path = "$", hint?: string): TNode {
  const s = phpScalar(v);
  if (s) return { label, path, hint, scalar: s[0], cls: s[1], copy: () => (v.t === "string" ? v.v : s[0]) };
  const copy = () => JSON.stringify(phpToJson(v), null, 2);
  if (v.t === "array") {
    return {
      label,
      path,
      hint,
      head: `array(${v.entries.length})`,
      copy,
      children: v.entries.map(([k, x]) => {
        const key = k.t === "string" ? k.v : (phpScalar(k)?.[0] ?? "?");
        return phpTree(x, k.t === "string" ? JSON.stringify(k.v) : key, childPath(path, k.t === "int" ? Number(key) : key));
      }),
    };
  }
  if (v.t === "object") {
    return {
      label,
      path,
      hint,
      head: v.cls,
      copy,
      children: v.props.map((p) =>
        phpTree(p.value, p.name, childPath(path, p.name), p.visibility === "public" ? undefined : p.visibility === "private" ? `private (${p.owner})` : "protected"),
      ),
    };
  }
  return { label, path, hint, scalar: "?", copy: () => "" };
}

// ---------------------------------------------------------------- filter + render

interface Shown {
  node: TNode;
  /** Children to render (pruned to the matching branches while searching). */
  kids?: Shown[];
  hit: boolean;
  open: boolean;
}

/**
 * Keeps the nodes whose key or value matches and the branches leading to them. A
 * matching container keeps all its children, collapsed.
 */
function filterTree(n: TNode, q: string, cs: boolean, count: { n: number }): Shown | null {
  const hit = matches(n.label, q, cs) || (n.scalar !== undefined && matches(n.scalar, q, cs)) || (!!n.head && matches(n.head, q, cs));
  if (hit) count.n++;
  const kids = n.children?.map((c) => filterTree(c, q, cs, count)).filter((x): x is Shown => !!x);
  if (kids?.length) return { node: n, kids, hit, open: true };
  if (hit) return { node: n, hit, open: false };
  return null;
}

const PAGE = 500;

function Row({ s, depth, q, cs }: { s: Shown; depth: number; q: string; cs: boolean }) {
  const n = s.node;
  const [open, setOpen] = useState(q ? s.open : depth < 2);
  const [limit, setLimit] = useState(PAGE);
  const kids = s.kids ?? n.children?.map((c) => ({ node: c, hit: false, open: false }));
  const actions = (
    <span className="ml-1 hidden shrink-0 gap-0.5 group-hover/row:inline-flex">
      <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-700" title={`Copia percorso: ${n.path}`} onClick={(e) => (e.stopPropagation(), navigator.clipboard.writeText(n.path))}>
        <Route className="size-3" />
      </button>
      <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-700" title="Copia valore" onClick={(e) => (e.stopPropagation(), navigator.clipboard.writeText(n.copy()))}>
        <Copy className="size-3" />
      </button>
    </span>
  );
  const label = n.label ? (
    <span className="shrink-0 text-zinc-500">
      <Highlight text={n.label} q={q} cs={cs} />
    </span>
  ) : null;
  if (n.scalar !== undefined) {
    return (
      <div className="group/row flex items-start gap-1.5 py-px hover:bg-zinc-100 dark:hover:bg-zinc-800/60" style={{ paddingLeft: depth * 14 + 14 }} title={n.path}>
        {label}
        {n.hint && <span className="shrink-0 text-[10px] text-zinc-400">{n.hint}</span>}
        <span className={`min-w-0 break-all whitespace-pre-wrap ${n.cls ?? ""}`}>
          <Highlight text={n.scalar} q={q} cs={cs} />
        </span>
        {actions}
      </div>
    );
  }
  return (
    <div>
      <div
        className="group/row flex cursor-pointer items-center gap-1 py-px hover:bg-zinc-100 dark:hover:bg-zinc-800/60"
        style={{ paddingLeft: depth * 14 }}
        onClick={() => setOpen(!open)}
        title={n.path}
      >
        {open ? <ChevronDown className="size-3 shrink-0" /> : <ChevronRight className="size-3 shrink-0" />}
        {label}
        {n.hint && <span className="text-[10px] text-zinc-400">{n.hint}</span>}
        <span className="font-semibold text-amber-700 dark:text-amber-400">
          <Highlight text={n.head ?? ""} q={q} cs={cs} />
        </span>
        {q && s.kids && s.kids.length < (n.children?.length ?? 0) && (
          <span className="text-[10px] text-zinc-400">
            {s.kids.length} di {n.children?.length} con risultati
          </span>
        )}
        {actions}
      </div>
      {open &&
        kids?.slice(0, limit).map((c, i) => <Row key={i} s={c} depth={depth + 1} q={q} cs={cs} />)}
      {open && kids && kids.length > limit && (
        <button className="my-0.5 text-xs text-sky-600 hover:underline" style={{ paddingLeft: depth * 14 + 14 }} onClick={() => setLimit(limit + PAGE)}>
          mostra altri {Math.min(PAGE, kids.length - limit)} di {kids.length - limit}…
        </button>
      )}
    </div>
  );
}

/**
 * Read-only tree with search: while `q` is set only the matching keys/values and the
 * branches leading to them are shown. Hover a row to copy its path or value.
 */
export function ValueTree({ root, q = "", cs = false, onCount }: { root: TNode; q?: string; cs?: boolean; onCount?: (n: number) => void }) {
  const shown = useMemo(() => {
    if (!q) return { s: { node: root, hit: false, open: true } as Shown, count: 0 };
    const count = { n: 0 };
    const s = filterTree(root, q, cs, count);
    return { s, count: count.n };
  }, [root, q, cs]);
  useEffect(() => onCount?.(shown.count), [shown.count, onCount]);
  return (
    <div className="font-mono text-xs select-text">
      {q && !shown.s ? (
        <>
          <p className="mb-1 font-sans text-amber-600">Nessuna corrispondenza per «{q}»</p>
          <Row key="all" s={{ node: root, hit: false, open: true }} depth={0} q="" cs={cs} />
        </>
      ) : (
        <Row key={q + String(cs)} s={shown.s!} depth={0} q={q} cs={cs} />
      )}
    </div>
  );
}
