import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronDown, ChevronRight, FileUp, Folder, ListTree, Loader2, Plus, RefreshCw, Rows3, Search, Wand2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, rb, redisApi, redisWrite, type ConnectionConfig, type KeyEntry, type RBytes } from "../../lib/api";
import { formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { fmtTtl, TYPE_COLORS } from "./format";
import { KeyViewer } from "./KeyViewer";
import { usePaneWidth } from "../../lib/colwidths";
import { importKeys, PatternActions } from "./PatternActions";

const TYPES = ["", "string", "hash", "list", "set", "zset", "stream"];
const SEP = ":";
const ROW_H = 24;

export const sameKey = (a: RBytes | null, b: RBytes | null) => !!a && !!b && a.text === b.text && a.hex === b.hex;

export function TypeBadge({ kind }: { kind: string }) {
  return (
    <span className={`shrink-0 rounded px-1 text-[10px] font-semibold uppercase ${TYPE_COLORS[kind] ?? "bg-zinc-200 dark:bg-zinc-800"}`}>
      {kind === "string" ? "str" : kind}
    </span>
  );
}

interface TreeNode {
  name: string;
  path: string;
  children: Map<string, TreeNode>;
  entry?: KeyEntry;
  count: number;
}

type Row = { depth: number; node: TreeNode } | { depth: number; entry: KeyEntry };

function buildTree(keys: KeyEntry[]): TreeNode {
  const root: TreeNode = { name: "", path: "", children: new Map(), count: 0 };
  for (const k of keys) {
    const parts = k.key.text.split(SEP);
    let n = root;
    n.count++;
    for (let i = 0; i < parts.length - 1; i++) {
      const path = parts.slice(0, i + 1).join(SEP);
      let c = n.children.get(path);
      if (!c) {
        c = { name: parts[i], path, children: new Map(), count: 0 };
        n.children.set(path, c);
      }
      c.count++;
      n = c;
    }
    const leaf = `\0${k.key.text}${k.key.hex ?? ""}`;
    n.children.set(leaf, { name: parts[parts.length - 1], path: leaf, children: new Map(), entry: k, count: 1 });
  }
  return root;
}

function flatten(root: TreeNode, expanded: Set<string>): Row[] {
  const rows: Row[] = [];
  const walk = (n: TreeNode, depth: number) => {
    const kids = [...n.children.values()].sort((a, b) => {
      const fa = a.entry ? 1 : 0;
      const fb = b.entry ? 1 : 0;
      return fa - fb || a.name.localeCompare(b.name);
    });
    for (const c of kids) {
      if (c.entry) rows.push({ depth, entry: c.entry });
      else {
        rows.push({ depth, node: c });
        if (expanded.has(c.path)) walk(c, depth + 1);
      }
    }
  };
  walk(root, 0);
  return rows;
}

export function KeyBrowser({ conn, db, onChanged, focusKey }: { conn: ConnectionConfig; db: number; onChanged: () => void; focusKey?: RBytes | null }) {
  const [pattern, setPattern] = useState("*");
  const [kind, setKind] = useState("");
  const [keys, setKeys] = useState<KeyEntry[]>([]);
  const [cursor, setCursor] = useState("0");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<RBytes | null>(null);
  const [tree, setTree] = useState(true);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const query = useRef({ pattern: "*", kind: "" });
  const [actions, setActions] = useState(false);
  useEffect(() => {
    if (focusKey) setSelected(focusKey);
  }, [focusKey]);

  const load = useCallback(
    async (more: boolean) => {
      setLoading(true);
      setError(null);
      try {
        if (!more) query.current = { pattern, kind };
        const q = query.current;
        const page = await redisApi.scan(conn.id, db, more ? cursor : "0", q.pattern, q.kind || null, 1000);
        setKeys((prev) => {
          if (!more) return page.keys;
          const seen = new Set(prev.map((k) => k.key.text + (k.key.hex ?? "")));
          return [...prev, ...page.keys.filter((k) => !seen.has(k.key.text + (k.key.hex ?? "")))];
        });
        setCursor(page.cursor);
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setLoading(false);
      }
    },
    [conn.id, db, cursor, pattern, kind],
  );

  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => void load(false), [conn.id, db]);

  const rows = useMemo<Row[]>(
    () => (tree ? flatten(buildTree(keys), expanded) : keys.map((entry) => ({ depth: 0, entry }))),
    [keys, tree, expanded],
  );

  const parent = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => parent.current, estimateSize: () => ROW_H, overscan: 30 });

  const toggle = (path: string) =>
    setExpanded((s) => {
      const n = new Set(s);
      if (n.has(path)) n.delete(path);
      else n.add(path);
      return n;
    });

  const createKey = async () => {
    const f = await formDialog({
      title: `Nuova chiave (DB ${db})`,
      fields: [
        { name: "type", label: "Tipo", options: TYPES.filter(Boolean).map((t) => ({ value: t, label: t })) },
        { name: "key", label: "Chiave", placeholder: "es. app:test" },
        { name: "field", label: "Campo (hash, stream) o score (zset)", placeholder: "lascia vuoto per string, list, set" },
        { name: "value", label: "Valore", multiline: true },
        { name: "ttl", label: "TTL in secondi (vuoto = nessuna scadenza)" },
      ],
      confirmLabel: "Crea",
    });
    if (!f || !f.key) return;
    try {
      const exists = await redisApi.exec(conn.id, db, ["EXISTS", f.key]);
      if (exists.t === "int" && exists.v > 0) throw { kind: "other", message: `La chiave ${f.key} esiste già` };
      const args: Record<string, string[]> = {
        string: ["SET", f.key, f.value, "NX"],
        hash: ["HSET", f.key, f.field, f.value],
        list: ["RPUSH", f.key, f.value],
        set: ["SADD", f.key, f.value],
        zset: ["ZADD", f.key, f.field || "0", f.value],
        stream: ["XADD", f.key, "*", f.field || "value", f.value],
      };
      if (conn.production && !(await confirmProd({ action: "Eseguire il comando", target: conn.name, detail: args[f.type].join(" "), button: "Esegui" }))) return;
      await redisWrite(conn.id, db, args[f.type]);
      if (f.ttl.trim()) await redisWrite(conn.id, db, ["EXPIRE", f.key, f.ttl.trim()]);
      const entry: KeyEntry = { key: rb(f.key), kind: f.type, ttlMs: f.ttl.trim() ? Number(f.ttl) * 1000 : -1 };
      setKeys((k) => [entry, ...k]);
      setSelected(entry.key);
      onChanged();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const onDeleted = (k: RBytes) => {
    setKeys((ks) => ks.filter((x) => !sameKey(x.key, k)));
    setSelected(null);
    onChanged();
  };
  const onRenamed = (from: RBytes, to: RBytes) => {
    setKeys((ks) => ks.map((x) => (sameKey(x.key, from) ? { ...x, key: to } : x)));
    setSelected(to);
  };

  const pane = usePaneWidth("redisKeys", 320, 220, 800);
  return (
    <div className="flex h-full min-h-0">
      <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: pane.width, maxWidth: "50%" }}>
        {pane.handle}
        <form
          className="flex flex-col gap-1.5 border-b border-zinc-200 p-2 dark:border-zinc-800"
          onSubmit={(e) => {
            e.preventDefault();
            load(false);
          }}
        >
          <div className="flex gap-1.5">
            <div className="relative flex-1">
              <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
              <input className="field py-1 pl-7 font-mono" value={pattern} onChange={(e) => setPattern(e.target.value)} placeholder="pattern, es. laravel:*" />
            </div>
            <select className="field w-24 py-1" value={kind} onChange={(e) => setKind(e.target.value)}>
              {TYPES.map((t) => (
                <option key={t} value={t}>
                  {t || "tutti"}
                </option>
              ))}
            </select>
          </div>
          <div className="flex items-center gap-1">
            <button type="submit" className="btn px-2 py-1" title="Cerca / ricarica">
              {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
            </button>
            <button type="button" className="btn px-2 py-1" title={tree ? "Elenco" : "Albero (separatore :)"} onClick={() => setTree(!tree)}>
              {tree ? <Rows3 className="size-3.5" /> : <ListTree className="size-3.5" />}
            </button>
            <button type="button" className="btn px-2 py-1" onClick={createKey} title="Nuova chiave">
              <Plus className="size-3.5" />
            </button>
            <button type="button" className="btn px-2 py-1" onClick={() => setActions(true)} title="Azioni su tutte le chiavi del pattern: esporta, copia, TTL, elimina">
              <Wand2 className="size-3.5" />
            </button>
            <button type="button" className="btn px-2 py-1" onClick={() => importKeys(conn, db)} title="Importa chiavi da un file .jsonl">
              <FileUp className="size-3.5" />
            </button>
            {actions && <PatternActions conn={conn} db={db} pattern={query.current.pattern} kind={query.current.kind} onClose={() => setActions(false)} />}
            <span className="ml-auto text-xs text-zinc-500">
              {keys.length} chiavi{cursor !== "0" ? "+" : ""}
            </span>
          </div>
        </form>
        {error && <div className="bg-red-50 px-2 py-1.5 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
        <div ref={parent} className="min-h-0 flex-1 overflow-auto">
          <div style={{ height: v.getTotalSize(), position: "relative" }}>
            {v.getVirtualItems().map((vi) => {
              const r = rows[vi.index];
              const style = { position: "absolute" as const, top: 0, left: 0, right: 0, height: ROW_H, transform: `translateY(${vi.start}px)`, paddingLeft: 6 + r.depth * 14 };
              if ("node" in r) {
                const open = expanded.has(r.node.path);
                return (
                  <div key={vi.key} style={style} className="flex cursor-default items-center gap-1 pr-2 hover:bg-zinc-100 dark:hover:bg-zinc-900" onClick={() => toggle(r.node.path)}>
                    {open ? <ChevronDown className="size-3.5 shrink-0" /> : <ChevronRight className="size-3.5 shrink-0" />}
                    <Folder className="size-3.5 shrink-0 text-zinc-400" />
                    <span className="truncate font-mono text-xs">{r.node.name}</span>
                    <span className="ml-auto text-[11px] text-zinc-400">{r.node.count}</span>
                  </div>
                );
              }
              const k = r.entry;
              const sel = sameKey(selected, k.key);
              return (
                <div
                  key={vi.key}
                  style={style}
                  className={`flex cursor-default items-center gap-1.5 pr-2 ${sel ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
                  onClick={() => setSelected(k.key)}
                  title={k.key.text}
                >
                  {tree && <span className="w-3.5 shrink-0" />}
                  <TypeBadge kind={k.kind} />
                  <span className={`truncate font-mono text-xs ${k.key.hex ? "text-amber-700 dark:text-amber-400" : ""}`}>
                    {tree ? k.key.text.split(SEP).pop() : k.key.text}
                  </span>
                  {k.ttlMs >= 0 && <span className="ml-auto shrink-0 text-[10px] text-zinc-400">{fmtTtl(k.ttlMs)}</span>}
                </div>
              );
            })}
          </div>
          {cursor !== "0" && !loading && (
            <button className="m-2 w-[calc(100%-1rem)] btn justify-center" onClick={() => load(true)}>
              Carica altre chiavi
            </button>
          )}
          {!loading && keys.length === 0 && !error && <p className="p-4 text-center text-zinc-500">Nessuna chiave</p>}
        </div>
      </div>
      <div className="min-w-0 flex-1">
        {selected ? (
          <KeyViewer key={selected.text + (selected.hex ?? "")} conn={conn} db={db} keyName={selected} onDeleted={onDeleted} onRenamed={onRenamed} />
        ) : (
          <div className="flex h-full items-center justify-center text-zinc-500">Seleziona una chiave</div>
        )}
      </div>
    </div>
  );
}
