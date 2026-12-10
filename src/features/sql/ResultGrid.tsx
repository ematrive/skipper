import { useState } from "react";
import type { ResultSet } from "../../lib/api";
import { ContextMenu } from "../../lib/ContextMenu";
import { DataGrid, rowsAs, type CopyFormat } from "./DataGrid";
import { COPY_FORMATS, CopyMenu, ValueBar } from "./TableView";

/** Read-only grid for query results and metadata. */
export function ResultGrid({ result, height, toolbar = false, widthKey }: { result: ResultSet; height?: number; toolbar?: boolean; widthKey?: string }) {
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [active, setActive] = useState<{ row: number; col: number } | null>(null);
  const [ctx, setCtx] = useState<{ x: number; y: number; row: number; col: number } | null>(null);
  const rows = result.rows.map((cells) => ({ cells }));
  const copyRows = (f: CopyFormat, idx: number[]) => navigator.clipboard.writeText(rowsAs(f, result.columns, idx.map((i) => result.rows[i])));
  const menu = () => {
    if (!ctx) return null;
    const v = result.rows[ctx.row]?.[ctx.col];
    if (v === undefined) return null;
    // On a selected row: the whole selection; otherwise just that row.
    const target = selected.has(ctx.row) ? [...selected].sort((a, b) => a - b) : [ctx.row];
    return (
      <ContextMenu
        x={ctx.x}
        y={ctx.y}
        onClose={() => setCtx(null)}
        items={[
          ...(v === null ? [] : [{ label: "Copia valore", onClick: () => navigator.clipboard.writeText(v) }]),
          {
            label: `Copia ${target.length === 1 ? "la riga" : `${target.length} righe`} come`,
            children: COPY_FORMATS.filter((f) => !f.key).map((f) => ({ label: f.label, onClick: () => copyRows(f.id as CopyFormat, target) })),
          },
        ]}
      />
    );
  };
  return (
    <div className="flex h-full min-h-0 flex-col" style={height ? { height } : undefined}>
      {toolbar && (
        <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-1 text-xs text-zinc-500 dark:border-zinc-800">
          <span>
            {result.rows.length} righe{result.truncated ? " (troncato al limite)" : ""}
          </span>
          <div className="flex-1" />
          <CopyMenu
            hasSelection={selected.size > 0}
            onCopy={(f) => copyRows(f as CopyFormat, selected.size ? [...selected].sort((a, b) => a - b) : result.rows.map((_, i) => i))}
          />
        </div>
      )}
      <div className="min-h-0 flex-1 rounded border border-zinc-200 dark:border-zinc-800">
        <DataGrid
          columns={result.columns}
          rows={rows}
          selected={selected}
          onSelect={setSelected}
          onActiveCell={setActive}
          widthKey={widthKey}
          subtitles={result.columns.map((c) => c.typeName.toLowerCase() || undefined)}
          onCellContext={(row, col, e) => setCtx({ x: e.clientX, y: e.clientY, row, col })}
        />
        {menu()}
      </div>
      {toolbar && <ValueBar value={active ? result.rows[active.row]?.[active.col] : undefined} column={active ? result.columns[active.col]?.name : undefined} />}
    </div>
  );
}
