/** The result of an MCP tool: a table when it is a list of objects, a list, or text (JSON pretty-printed, or Markdown). */
import { openUrl } from "@tauri-apps/plugin-opener";
import { AlertTriangle, Copy, Loader2 } from "lucide-react";
import { useMemo, useState } from "react";
import type { McpCallOutput } from "../../lib/api";
import { prettyText, tableOf } from "../../lib/mcpForm";
import { notify } from "../../lib/notify";
import { Markdown } from "../help/Markdown";
import { DataTable, type TableOpts } from "./DataTable";
import { ListView } from "./views/ListView";
import { columnKind } from "../../lib/cellFormat";
import type { ListItem, RowAction } from "../../lib/recipe";

/** Rows of a table as list items: the name as title, a status or priority as badge, a date on the right, a link, the rest below. */
function listOf(columns: string[], rows: string[][]): ListItem[] {
  const find = (re: RegExp) => columns.findIndex((c) => re.test(c));
  const kinds = columns.map((c, j) => columnKind(c, rows.slice(0, 100).map((r) => r[j] ?? "")));
  const ti = Math.max(0, find(/^(name|nome|title|titolo|subject|oggetto|label)$/i));
  const bi = kinds.findIndex((k) => k === "status");
  const mi = kinds.findIndex((k, j) => k === "date" && j !== ti);
  const ui = kinds.findIndex((k) => k === "url");
  return rows.map((r) => ({
    title: r[ti] ?? "",
    badge: bi >= 0 ? r[bi] || undefined : undefined,
    meta: mi >= 0 ? r[mi] || undefined : undefined,
    url: ui >= 0 ? r[ui] || undefined : undefined,
    subtitle:
      r
        .filter((v, j) => v && j !== ti && j !== bi && j !== mi && j !== ui && !/^(id|_id|uuid)$/i.test(columns[j]))
        .slice(0, 3)
        .join(" · ") || undefined,
    data: Object.fromEntries(columns.map((c, j) => [c, r[j] ?? ""])),
  }));
}
import { clipboardWrite } from "../terminal/TerminalPane";

export type Result = { out?: McpCallOutput; error?: string; running?: boolean; at?: number };
export type ResultMode = "auto" | "table" | "list" | "text";

export function McpResult({ r, mode = "auto", compact, table: tableOpts, onTable, widthKey, actions, onAction, onAskRow }: { r: Result; mode?: ResultMode; compact?: boolean; table?: TableOpts; onTable?: (o: TableOpts) => void; widthKey?: string; actions?: RowAction[]; onAction?: (a: RowAction, row: Record<string, string>) => void; onAskRow?: (row: Record<string, string>) => void }) {
  const [filter, setFilter] = useState("");
  // Table options: the box's (saved) or, without a box, kept here.
  const [local, setLocal] = useState<TableOpts>({ dense: false });
  const opts = tableOpts ?? local;
  const setOpts = onTable ?? setLocal;
  const table = useMemo(() => (r.out && mode !== "text" ? tableOf(r.out) : null), [r.out, mode]);
  const rows = useMemo(() => {
    if (!table) return [];
    const q = filter.trim().toLowerCase();
    return q ? table.rows.filter((row) => row.some((c) => c.toLowerCase().includes(q))) : table.rows;
  }, [table, filter]);
  if (r.running && !r.out)
    return (
      <p className="flex items-center gap-2 p-3 text-xs text-zinc-500">
        <Loader2 className="size-3.5 animate-spin" /> In corso…
      </p>
    );
  if (r.error) return <p className="p-3 text-xs whitespace-pre-wrap text-red-600">{r.error}</p>;
  const out = r.out;
  if (!out) return null;
  const pretty = prettyText(out.text);
  const copy = () =>
    table
      ? void clipboardWrite([table.columns, ...rows].map((row) => row.join("\t")).join("\n")).then(() => notify("Tabella copiata (incollabile in un foglio di calcolo)"))
      : void clipboardWrite(pretty.text).then(() => notify("Copiato"));
  const showBar = !compact || out.isError || (table && table.rows.length > 8);
  return (
    <div className="flex h-full min-h-0 flex-col">
      {showBar && (
        <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
          {out.isError ? (
            <span className="flex items-center gap-1 text-red-600">
              <AlertTriangle className="size-3" /> Lo strumento ha risposto con un errore
            </span>
          ) : (
            <span>{table ? `${rows.length}${rows.length !== table.rows.length ? ` di ${table.rows.length}` : ""} righe` : "Risultato"}</span>
          )}
          {!compact && <span>· {out.ms} ms</span>}
          <span className="flex-1" />
          {table && <input className="field w-40 py-0.5 text-xs" placeholder="Filtra…" value={filter} onChange={(e) => setFilter(e.target.value)} />}
          <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={table ? "Copia la tabella" : "Copia il risultato"} onClick={copy}>
            <Copy className="size-3.5" />
          </button>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto select-text">
        {table && !out.isError && (mode === "list" || (mode === "auto" && compact && table.columns.length <= 2)) ? (
          <ListView items={listOf(table.columns, rows)} actions={actions} onAction={onAction} noSearch />
        ) : table && !out.isError ? (
          <DataTable columns={table.columns} rows={rows} opts={opts} onOpts={setOpts} widthKey={widthKey} actions={actions} onAction={onAction} onAskRow={onAskRow} noSearch />
        ) : pretty.json ? (
          <pre className="p-3 font-mono text-xs">{pretty.text}</pre>
        ) : (
          <div className="p-3 text-sm">
            <Markdown source={out.text || "_(nessun testo)_"} ctx={{ image: () => undefined, link: (h) => void (/^https?:/.test(h) && openUrl(h)) }} />
          </div>
        )}
      </div>
    </div>
  );
}
