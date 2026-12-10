import { Clock, Copy, Loader2, Pencil, Plus, RefreshCw, Save, TextCursorInput, Trash2 } from "lucide-react";
import { ownsKeys, useActiveSide } from "../../lib/active";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { errMsg, rb, redisApi, redisWrite, type ConnectionConfig, type KeyDetail, type KeySearch, type RBytes } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd, prodNote } from "../../lib/prodConfirm";
import { formatJson } from "../../lib/json";
import { fmtBytes, fmtTtl, prettyJson } from "./format";
import { opaqueKind, phpUnserialize } from "../../lib/phpunserialize";
import { PhpTree } from "./PhpTree";
import { FindBar, HighlightTextarea } from "./FindBar";
import { jsonTree, ValueTree } from "./ValueTree";
import { findAll, Highlight, snippet } from "../../lib/highlight";
import { TypeBadge } from "./KeyBrowser";
import { ResizeHandle, useColumnWidths } from "../../lib/colwidths";

const PAGE = 200;

interface Props {
  conn: ConnectionConfig;
  db: number;
  keyName: RBytes;
  onDeleted: (k: RBytes) => void;
  onRenamed: (from: RBytes, to: RBytes) => void;
}

/** Row of a collection: cells to show + the element used by edit/delete. */
interface CollRow {
  id: string;
  cells: (RBytes | string)[];
  el: RBytes;
  extra?: string;
  /** false for binary values: editing them as text would corrupt them. */
  editable?: boolean;
}

export function KeyViewer({ conn, db, keyName, onDeleted, onRenamed }: Props) {
  const [d, setD] = useState<KeyDetail | null>(null);
  const [rows, setRows] = useState<CollRow[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [offset, setOffset] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<RBytes | null>(null);
  const k = keyName;
  // Search across the whole collection (server side), replacing the paged rows.
  const [sq, setSq] = useState("");
  const [scs, setScs] = useState(false);
  const [found, setFound] = useState<{ q: string; cs: boolean; res: KeySearch } | null>(null);
  const [searching, setSearching] = useState(false);
  const findRef = useRef<HTMLInputElement>(null);
  useFindShortcut(findRef);
  const search = useCallback(
    async (q: string, cs: boolean) => {
      if (!q) return setFound(null);
      setSearching(true);
      setError(null);
      try {
        setFound({ q, cs, res: await redisApi.searchInKey(conn.id, db, k, q, cs) });
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setSearching(false);
      }
    },
    [conn.id, db, k],
  );

  const load = useCallback(
    async (cursor = "0", append = false) => {
      setLoading(true);
      setError(null);
      try {
        const det = await redisApi.get(conn.id, db, k, cursor, PAGE);
        setD(det);
        const v = det.value;
        let r: CollRow[] = [];
        let nx: string | null = null;
        switch (v.type) {
          case "hash":
            r = v.entries.map(([f, val]) => ({ id: f.text + (f.hex ?? ""), cells: [f, val], el: f, editable: !val.hex }));
            nx = v.cursor !== "0" ? v.cursor : null;
            break;
          case "set":
            r = v.members.map((m) => ({ id: m.text + (m.hex ?? ""), cells: [m], el: m }));
            nx = v.cursor !== "0" ? v.cursor : null;
            break;
          case "list":
            r = v.items.map((it, i) => ({ id: String(v.offset + i), cells: [String(v.offset + i), it], el: it, extra: String(v.offset + i), editable: !it.hex }));
            setOffset(v.offset);
            break;
          case "zset":
            r = v.members.map(([m, s]) => ({ id: m.text + (m.hex ?? ""), cells: [m, String(s)], el: m, extra: String(s) }));
            setOffset(v.offset);
            break;
          case "stream":
            r = v.entries.map((e) => ({
              id: e.id,
              cells: [e.id, rb(e.fields.map(([a, b]) => `${a.text}=${b.text}`).join("  "))],
              el: rb(e.id),
            }));
            nx = v.entries.length === PAGE ? `(${v.entries[v.entries.length - 1].id}` : null;
            break;
        }
        setRows((prev) => (append ? [...prev, ...r] : r));
        setNext(nx);
      } catch (e) {
        setError(errMsg(e));
      } finally {
        setLoading(false);
      }
    },
    [conn.id, db, k],
  );

  useEffect(() => void load(), [load]);

  const write = async (args: (RBytes | string)[], what?: string) => {
    const desc = what ?? args.map((a) => (typeof a === "string" ? a : a.text)).join(" ");
    if (conn.production && !(await confirmProd({ action: "Eseguire il comando", target: conn.name, detail: desc.length > 400 ? desc.slice(0, 400) + "…" : desc, button: "Esegui" }))) return false;
    try {
      await redisWrite(conn.id, db, args);
      return true;
    } catch (e) {
      setError(errMsg(e));
      return false;
    }
  };

  const del = async () => {
    const ok = await confirmDialog({
      title: `${conn.production ? "PRODUZIONE — " : ""}Eliminare la chiave?`,
      body: `${k.text}${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
      confirmLabel: "Elimina",
      danger: true,
    });
    if (!ok) return;
    try {
      // UNLINK frees memory in background: DEL on a huge key blocks the server.
      await redisWrite(conn.id, db, ["UNLINK", k]);
      onDeleted(k);
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const rename = async () => {
    const f = await formDialog({ title: "Rinomina chiave", fields: [{ name: "to", label: "Nuovo nome", value: k.hex ? "" : k.text }], confirmLabel: "Rinomina" });
    if (!f?.to || f.to === k.text) return;
    if (conn.production && !(await confirmProd({ action: "Rinominare la chiave", target: conn.name, detail: `RENAMENX ${k.text} ${f.to}`, button: "Rinomina" }))) return;
    try {
      const r = await redisWrite(conn.id, db, ["RENAMENX", k, f.to]);
      if (r.t === "int" && r.v === 0) throw { kind: "other", message: `Esiste già una chiave ${f.to}` };
      onRenamed(k, rb(f.to));
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const ttl = async () => {
    const cur = d && d.ttlMs >= 0 ? String(Math.round(d.ttlMs / 1000)) : "";
    const f = await formDialog({ title: "Scadenza (TTL)", body: "Secondi; vuoto = nessuna scadenza.", fields: [{ name: "s", label: "TTL (s)", value: cur }] });
    if (!f) return;
    const s = f.s.trim();
    if (s && !/^\d+$/.test(s)) return setError("TTL non valido");
    if (await write(s ? ["EXPIRE", k, s] : ["PERSIST", k])) load();
  };

  const copyName = () => navigator.clipboard.writeText(k.text);

  const shownRows: CollRow[] = !found
    ? rows
    : found.res.matches.map((m, i): CollRow => {
        const id = `${i}:${m.el.text}${m.el.hex ?? ""}`;
        switch (found.res.kind) {
          case "hash":
            return { id, cells: [m.el, m.value], el: m.el, editable: !m.value.hex };
          case "list":
            return { id, cells: [m.extra ?? "", m.el], el: m.el, extra: m.extra ?? undefined, editable: !m.el.hex };
          case "zset":
            return { id, cells: [m.el, m.extra ?? ""], el: m.el, extra: m.extra ?? undefined };
          case "stream":
            return { id, cells: [m.extra ?? m.el.text, m.value], el: m.el };
          default:
            return { id, cells: [m.el], el: m.el };
        }
      });
  /** After a write: re-run the search if one is shown, otherwise reload the page. */
  const reloadColl = (cursor?: string) => (found ? search(found.q, found.cs) : load(cursor));
  const findBar = (
    <FindBar
      q={sq}
      onQ={(v) => {
        setSq(v);
        if (!v) setFound(null);
      }}
      cs={scs}
      onCs={(v) => {
        setScs(v);
        if (found) search(found.q, v);
      }}
      count={found && found.q === sq ? found.res.matches.length : null}
      onEnter={() => search(sq, scs)}
      onClear={() => setFound(null)}
      inputRef={findRef}
      busy={searching}
      placeholder="Cerca in tutta la chiave, campi e valori… ↵ (⌘F)"
    />
  );
  const foundInfo = found && (
    <div className="flex items-center gap-2 border-t border-sky-200 bg-sky-50 px-3 py-1 text-xs text-sky-800 dark:border-sky-900 dark:bg-sky-950 dark:text-sky-300">
      {found.res.matches.length} {found.res.matches.length === 1 ? "elemento trovato" : "elementi trovati"} su {found.res.scanned.toLocaleString("it-IT")} analizzati
      {!found.res.complete && <span className="text-amber-700 dark:text-amber-400">· ricerca interrotta (limite di risultati o di tempo): affina il testo</span>}
      <button className="ml-auto text-sky-700 hover:underline dark:text-sky-300" onClick={() => (setFound(null), setSq(""))}>
        mostra tutti gli elementi
      </button>
    </div>
  );

  if (!d) {
    return (
      <div className="flex h-full items-center justify-center text-zinc-500">
        {error ? <p className="text-red-700 select-text dark:text-red-400">{error}</p> : <Loader2 className="size-5 animate-spin" />}
      </div>
    );
  }

  const v = d.value;
  const readOnlyBinary = !!k.hex;

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <TypeBadge kind={d.kind} />
        <span className="min-w-0 truncate font-mono font-semibold select-text" title={k.text}>
          {k.text}
        </span>
        <button className="rounded p-1 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Copia nome" onClick={copyName}>
          <Copy className="size-3.5" />
        </button>
        <div className="flex-1" />
        <button className="btn px-2 py-1" onClick={ttl} title="Imposta scadenza">
          <Clock className="size-3.5" /> {fmtTtl(d.ttlMs)}
        </button>
        <button className="btn px-2 py-1" onClick={rename} title="Rinomina">
          <TextCursorInput className="size-3.5" />
        </button>
        <button className="btn px-2 py-1" onClick={() => load()} title="Ricarica">
          {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
        </button>
        <button className="btn btn-danger px-2 py-1" onClick={del} title="Elimina chiave">
          <Trash2 className="size-3.5" />
        </button>
      </div>
      <div className="flex gap-4 border-b border-zinc-200 px-3 py-1 text-xs text-zinc-500 dark:border-zinc-800">
        <span>{d.kind === "string" ? `${fmtBytes(d.length)}` : `${d.length} elementi`}</span>
        <span>memoria {fmtBytes(d.memory)}</span>
        {d.encoding && <span>encoding {d.encoding}</span>}
        {d.truncated && <span className="text-amber-600">caricati {d.kind === "string" ? "i primi 1 MB" : `${rows.length}`}</span>}
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}

      {v.type === "none" && <p className="p-6 text-zinc-500">La chiave non esiste più (scaduta o eliminata).</p>}
      {v.type === "other" && <p className="p-6 text-zinc-500">Tipo «{v.kind}» non supportato dal visualizzatore: usa la Console.</p>}
      {v.type === "string" && (
        <StringEditor
          value={v.value}
          readOnly={readOnlyBinary || !!v.value.hex || d.truncated}
          truncated={d.truncated}
          onSave={async (text) => (await write(["SET", k, text, "KEEPTTL"], `SET ${k.text} (${text.length} caratteri)`)) && load()}
        />
      )}
      {v.type === "hash" && (
        <Collection
          headers={["Campo", "Valore"]}
          rows={shownRows}
          find={findBar}
          foundInfo={foundInfo}
          q={found?.q ?? ""}
          cs={found?.cs ?? false}
          onPreview={setPreview}
          preview={preview}
          onAdd={async () => {
            const f = await formDialog({ title: "Nuovo campo", fields: [{ name: "f", label: "Campo" }, { name: "v", label: "Valore", multiline: true }] });
            if (f?.f && (await write(["HSET", k, f.f, f.v]))) reloadColl();
          }}
          onEdit={async (r) => {
            const cur = r.cells[1] as RBytes;
            const f = await formDialog({ title: `Modifica ${r.el.text}`, fields: [{ name: "v", label: "Valore", multiline: true, value: cur.text }] });
            if (f && (await write(["HSET", k, r.el, f.v]))) reloadColl();
          }}
          onDelete={async (r) => (await write(["HDEL", k, r.el])) && reloadColl()}
          more={next && !found ? () => load(next, true) : null}
        />
      )}
      {v.type === "set" && (
        <Collection
          headers={["Membro"]}
          rows={shownRows}
          find={findBar}
          foundInfo={foundInfo}
          q={found?.q ?? ""}
          cs={found?.cs ?? false}
          onPreview={setPreview}
          preview={preview}
          onAdd={async () => {
            const f = await formDialog({ title: "Nuovo membro", fields: [{ name: "m", label: "Membro", multiline: true }] });
            if (f?.m && (await write(["SADD", k, f.m]))) reloadColl();
          }}
          onDelete={async (r) => (await write(["SREM", k, r.el])) && reloadColl()}
          more={next && !found ? () => load(next, true) : null}
        />
      )}
      {v.type === "list" && (
        <Collection
          headers={["#", "Valore"]}
          rows={shownRows}
          find={findBar}
          foundInfo={foundInfo}
          q={found?.q ?? ""}
          cs={found?.cs ?? false}
          onPreview={setPreview}
          preview={preview}
          onAdd={async () => {
            const f = await formDialog({
              title: "Aggiungi elemento",
              fields: [
                { name: "side", label: "Posizione", options: [{ value: "RPUSH", label: "in fondo (RPUSH)" }, { value: "LPUSH", label: "in testa (LPUSH)" }] },
                { name: "v", label: "Valore", multiline: true },
              ],
            });
            if (f && (await write([f.side, k, f.v]))) reloadColl(String(offset));
          }}
          onEdit={async (r) => {
            const f = await formDialog({ title: `Modifica elemento ${r.extra}`, fields: [{ name: "v", label: "Valore", multiline: true, value: r.el.text }] });
            if (f && (await write(["LSET", k, r.extra!, f.v]))) reloadColl(String(offset));
          }}
          onDelete={async (r) => (await write(["LREM", k, "1", r.el], `LREM ${k.text} 1 (prima occorrenza di «${r.el.text.slice(0, 80)}»)`)) && reloadColl(String(offset))}
          pager={found ? undefined : { offset, total: d.length, onPage: (o) => load(String(o)) }}
        />
      )}
      {v.type === "zset" && (
        <Collection
          headers={["Membro", "Score"]}
          rows={shownRows}
          find={findBar}
          foundInfo={foundInfo}
          q={found?.q ?? ""}
          cs={found?.cs ?? false}
          onPreview={setPreview}
          preview={preview}
          onAdd={async () => {
            const f = await formDialog({ title: "Nuovo membro", fields: [{ name: "s", label: "Score", value: "0" }, { name: "m", label: "Membro", multiline: true }] });
            if (f?.m && (await write(["ZADD", k, f.s, f.m]))) reloadColl(String(offset));
          }}
          onEdit={async (r) => {
            const f = await formDialog({ title: `Score di ${r.el.text}`, fields: [{ name: "s", label: "Score", value: r.extra }] });
            if (f && (await write(["ZADD", k, "XX", f.s, r.el]))) reloadColl(String(offset));
          }}
          onDelete={async (r) => (await write(["ZREM", k, r.el])) && reloadColl(String(offset))}
          pager={found ? undefined : { offset, total: d.length, onPage: (o) => load(String(o)) }}
        />
      )}
      {v.type === "stream" && (
        <Collection
          headers={["ID", "Campi"]}
          rows={shownRows}
          find={findBar}
          foundInfo={foundInfo}
          q={found?.q ?? ""}
          cs={found?.cs ?? false}
          onPreview={setPreview}
          preview={preview}
          onAdd={async () => {
            const f = await formDialog({ title: "Nuova voce (XADD)", fields: [{ name: "f", label: "Campo" }, { name: "v", label: "Valore", multiline: true }] });
            if (f?.f && (await write(["XADD", k, "*", f.f, f.v]))) reloadColl();
          }}
          onDelete={async (r) => (await write(["XDEL", k, r.el])) && reloadColl()}
          more={next && !found ? () => load(next, true) : null}
        />
      )}
    </div>
  );
}

/** Focuses `ref` on ⌘F / Ctrl+F while it is visible on screen. */
function useFindShortcut(ref: React.RefObject<HTMLInputElement | null>) {
  const activeSide = useActiveSide();
  const sideRef = useRef(activeSide);
  sideRef.current = activeSide;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Visible and on the side being worked on (two Redis side by side: not the other one's box).
      if (e.key.toLowerCase() === "f" && (e.metaKey || e.ctrlKey) && !e.shiftKey && ref.current && ownsKeys(ref.current, sideRef.current)) {
        e.preventDefault();
        ref.current.focus();
        ref.current.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ref]);
}

type StrMode = "tree" | "json" | "raw" | "php";
const MODE_LABEL: Record<StrMode, string> = { tree: "Albero", json: "JSON", raw: "Testo", php: "PHP" };

function StringEditor({ value, readOnly, truncated, onSave }: { value: RBytes; readOnly: boolean; truncated: boolean; onSave: (text: string) => void }) {
  const pretty = prettyJson(value.text);
  const tree = useMemo(() => (value.hex ? null : jsonTree(value.text)), [value]);
  const php = useMemo(() => (value.hex ? null : phpUnserialize(value.text)), [value]);
  const opaque = opaqueKind(value.text, value.hex);
  const modes: StrMode[] = php ? ["php", "raw"] : pretty ? (tree ? ["tree", "json", "raw"] : ["json", "raw"]) : [];
  const [mode, setMode] = useState<StrMode>(modes[0] ?? "raw");
  const initial = mode === "json" && pretty ? pretty : value.text;
  const [text, setText] = useState(initial);
  useEffect(() => {
    setText(mode === "json" && pretty ? pretty : value.text);
  }, [value.text, mode, pretty]);
  const dirty = text !== initial;

  const [q, setQ] = useState("");
  const [cs, setCs] = useState(false);
  const [cur, setCur] = useState(0);
  const [treeCount, setTreeCount] = useState(0);
  const findRef = useRef<HTMLInputElement>(null);
  useFindShortcut(findRef);
  const textMode = mode === "json" || mode === "raw";
  const textHits = useMemo(() => (textMode ? findAll(text, q, cs).length : 0), [textMode, text, q, cs]);
  const count = textMode ? textHits : treeCount;
  useEffect(() => setCur(0), [q, cs, mode]);
  const step = (dir: 1 | -1) => count && setCur((c) => (c + dir + count) % count);

  const save = () => {
    let out = text;
    if (mode === "json") {
      // Whitespace-only compaction: numbers and key order stay exactly as typed.
      const compact = formatJson(text, "");
      if (compact === null) return alertJson();
      out = compact;
    }
    onSave(out);
  };
  const alertJson = () => confirmDialog({ title: "JSON non valido", body: "Correggi il JSON oppure passa alla vista Testo.", confirmLabel: "OK" });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 px-3 py-1.5">
        {modes.length > 0 && (
          <div className="flex shrink-0 overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
            {modes.map((m) => (
              <button
                key={m}
                className={`px-2 py-0.5 text-xs ${mode === m ? "bg-zinc-200 dark:bg-zinc-700" : ""}`}
                onClick={() => setMode(m)}
                disabled={dirty}
                title={m === "tree" ? "Albero navigabile: la ricerca mostra solo i rami con risultati" : undefined}
              >
                {MODE_LABEL[m]}
              </button>
            ))}
          </div>
        )}
        <div className="max-w-md min-w-40 flex-1">
          <FindBar
            q={q}
            onQ={setQ}
            cs={cs}
            onCs={setCs}
            count={q ? count : null}
            current={textMode ? cur : undefined}
            onStep={textMode ? step : undefined}
            inputRef={findRef}
            placeholder={mode === "tree" || mode === "php" ? "Cerca chiavi e valori… (⌘F)" : "Cerca nel testo… (⌘F)"}
          />
        </div>
        {opaque && <span className="text-xs text-amber-600">{opaque}</span>}
        {readOnly && <span className="text-xs text-amber-600">sola lettura{truncated ? " (troncato a 1 MB: la ricerca vede solo questa parte)" : " (valore binario)"}</span>}
        <div className="flex-1" />
        {dirty && (
          <button className="btn px-2 py-1" onClick={() => setText(initial)}>
            Annulla
          </button>
        )}
        {(textMode || !modes.length) && (
          <button className="btn btn-primary px-2 py-1" disabled={!dirty || readOnly} onClick={save}>
            <Save className="size-3.5" /> Salva
          </button>
        )}
      </div>
      {mode === "php" && php ? (
        <div className="min-h-0 flex-1 overflow-auto border-t border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-950">
          <PhpTree value={php} q={q} cs={cs} onCount={setTreeCount} />
        </div>
      ) : mode === "tree" && tree ? (
        <div className="min-h-0 flex-1 overflow-auto border-t border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-950">
          <p className="mb-1 text-xs text-zinc-500">Passa il mouse su una riga per copiarne il percorso o il valore · per modificare usa la vista JSON</p>
          <ValueTree root={tree} q={q} cs={cs} onCount={setTreeCount} />
        </div>
      ) : (
        <HighlightTextarea
          value={text}
          onChange={setText}
          readOnly={readOnly}
          q={q}
          cs={cs}
          current={cur}
          onKeyDown={(e) => {
            if (e.key === "s" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              if (dirty && !readOnly) save();
            }
          }}
        />
      )}
    </div>
  );
}

function Collection({
  headers,
  rows,
  preview,
  onPreview,
  onAdd,
  onEdit,
  onDelete,
  more,
  pager,
  find,
  foundInfo,
  q,
  cs,
}: {
  find: ReactNode;
  foundInfo: ReactNode;
  q: string;
  cs: boolean;
  headers: string[];
  rows: CollRow[];
  preview: RBytes | null;
  onPreview: (v: RBytes | null) => void;
  onAdd: () => void;
  onEdit?: (r: CollRow) => void;
  onDelete: (r: CollRow) => void;
  more?: (() => void) | null;
  pager?: { offset: number; total: number; onPage: (offset: number) => void };
}) {
  // The value-like column fills the remaining space; the others can be resized.
  const fillIdx = headers.includes("Score") ? 0 : headers.length - 1;
  const DEF: Record<string, number> = { "#": 64, Score: 140, ID: 180 };
  const { custom, set } = useColumnWidths(`redis_coll:${headers.join(",")}`);
  const colW = (h: string) => custom[h] ?? DEF[h] ?? 300;
  const cell = (c: RBytes | string): ReactNode => {
    if (typeof c === "string") return <Highlight text={c} q={q} cs={cs} />;
    return (
      <span className={c.hex ? "text-amber-700 dark:text-amber-400" : ""}>
        <Highlight text={snippet(c.text, q, cs)} q={q} cs={cs} />
      </span>
    );
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 px-3 py-1.5">
        <button className="btn px-2 py-1" onClick={onAdd}>
          <Plus className="size-3.5" /> Aggiungi
        </button>
        <div className="max-w-lg min-w-48 flex-1">{find}</div>
        {pager && (
          <div className="ml-auto flex items-center gap-1 text-xs text-zinc-500">
            <button className="btn px-2 py-0.5" disabled={pager.offset === 0} onClick={() => pager.onPage(Math.max(0, pager.offset - PAGE))}>
              ‹
            </button>
            {pager.offset + 1}–{Math.min(pager.offset + PAGE, pager.total)} di {pager.total}
            <button className="btn px-2 py-0.5" disabled={pager.offset + PAGE >= pager.total} onClick={() => pager.onPage(pager.offset + PAGE)}>
              ›
            </button>
          </div>
        )}
      </div>
      {foundInfo}
      <div className="min-h-0 flex-1 overflow-auto border-t border-zinc-200 dark:border-zinc-800">
        {foundInfo && !rows.length && <p className="p-4 text-center text-zinc-500">Nessun elemento contiene «{q}»</p>}
        <table className="rtable w-full text-left text-xs">
          <colgroup>
            {headers.map((h, i) => (
              <col key={h} style={i === fillIdx ? undefined : { width: colW(h) }} />
            ))}
            <col style={{ width: 64 }} />
          </colgroup>
          <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
            <tr>
              {headers.map((h, i) => (
                <th key={h} className="px-2 py-1 font-semibold">
                  {h}
                  {i !== fillIdx && <ResizeHandle width={colW(h)} onResize={(w) => set(h, w)} />}
                </th>
              ))}
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const last = r.cells[r.cells.length - 1];
              const val = typeof last === "string" ? r.el : last;
              return (
                <tr
                  key={r.id}
                  className={`group border-b border-zinc-100 dark:border-zinc-800 ${preview === val ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
                  onClick={() => onPreview(val)}
                >
                  {r.cells.map((c, i) => (
                    <td key={i} className="truncate px-2 py-1 font-mono">
                      {cell(c)}
                    </td>
                  ))}
                  <td className="px-1 text-right whitespace-nowrap opacity-0 group-hover:opacity-100">
                    {onEdit && r.editable !== false && (
                      <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Modifica" onClick={(e) => (e.stopPropagation(), onEdit(r))}>
                        <Pencil className="size-3" />
                      </button>
                    )}
                    <button className="rounded p-1 text-red-600 hover:bg-red-100 dark:hover:bg-red-950" title="Elimina" onClick={(e) => (e.stopPropagation(), onDelete(r))}>
                      <Trash2 className="size-3" />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {more && (
          <button className="btn m-2" onClick={more}>
            Carica altri
          </button>
        )}
      </div>
      {preview && <ValuePreview value={preview} q={q} cs={cs} />}
    </div>
  );
}

/** Bottom preview of a collection element: PHP tree, JSON tree or raw text. */
function ValuePreview({ value, q, cs }: { value: RBytes; q: string; cs: boolean }) {
  const php = useMemo(() => (value.hex ? null : phpUnserialize(value.text)), [value]);
  const tree = useMemo(() => (value.hex || php ? null : jsonTree(value.text)), [value, php]);
  const opaque = opaqueKind(value.text, value.hex);
  // Filter the tree only when the match is inside this value (not just in the field name).
  const inValue = !!q && findAll(value.text, q, cs, 1).length > 0;
  return (
    <div className="h-1/3 shrink-0 overflow-auto border-t border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-950">
      {opaque && <p className="mb-1 text-xs text-amber-600">{opaque}</p>}
      {php ? (
        <PhpTree value={php} q={inValue ? q : ""} cs={cs} />
      ) : tree ? (
        <ValueTree root={tree} q={inValue ? q : ""} cs={cs} />
      ) : (
        <pre className="font-mono text-xs whitespace-pre-wrap select-text">
          <Highlight text={value.text} q={q} cs={cs} />
        </pre>
      )}
    </div>
  );
}
