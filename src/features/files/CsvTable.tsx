/**
 * Table view of a CSV (read only): the first row as a sticky header, row numbers, at most
 * 5,000 rows. A click on a cell puts the editor's cursor on that field.
 */
import { useMemo } from "react";
import { detectSeparator, fieldText, parseCsv } from "./csv";

const MAX_ROWS = 5000;

export function CsvTable({ text, onPick, className = "" }: { text: string; onPick?: (pos: number) => void; className?: string }) {
  const { rows, cols, total } = useMemo(() => {
    const sep = detectSeparator(text.slice(0, 64_000));
    const { rows } = parseCsv(text, sep, MAX_ROWS + 1);
    // How many rows in all (a line count is enough when the table is cut).
    const total = rows.length > MAX_ROWS ? text.split("\n").filter((l) => l.trim()).length : rows.length;
    return { rows: rows.slice(0, MAX_ROWS + 1), cols: Math.max(0, ...rows.map((r) => r.fields.length)), total };
  }, [text]);
  if (!rows.length) return <div className={`p-4 text-xs text-zinc-500 ${className}`}>Nessuna riga</div>;
  const [head, ...body] = rows;
  const cell = "border-r border-b border-zinc-200 px-2 py-0.5 whitespace-pre dark:border-zinc-800";
  return (
    <div className={`overflow-auto text-xs select-text ${className}`} data-csv-table>
      <table className="border-separate border-spacing-0 font-mono">
        <thead className="sticky top-0 z-10 bg-zinc-100 dark:bg-zinc-900">
          <tr>
            <th className={`${cell} text-right text-zinc-400`}>#</th>
            {Array.from({ length: cols }, (_, i) => {
              const f = head.fields[i];
              return (
                <th key={i} className={`${cell} cursor-pointer text-left font-semibold`} onClick={() => f && onPick?.(f.from)}>
                  {f ? fieldText(text, f) : ""}
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {body.slice(0, MAX_ROWS - 1).map((r, n) => (
            <tr key={r.from} className={r.fields.length !== head.fields.length ? "bg-amber-50 dark:bg-amber-950/40" : "hover:bg-sky-50 dark:hover:bg-sky-950/40"}>
              <td className={`${cell} text-right text-zinc-400 tabular-nums`}>{n + 2}</td>
              {Array.from({ length: cols }, (_, i) => {
                const f = r.fields[i];
                return (
                  <td key={i} className={`${cell} ${onPick ? "cursor-pointer" : ""}`} onClick={() => f && onPick?.(f.from)}>
                    {f ? fieldText(text, f) : ""}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
      {total > MAX_ROWS && <div className="px-2 py-1 text-zinc-500">prime {MAX_ROWS.toLocaleString("it")} righe di {total.toLocaleString("it")}: le altre nell'editor</div>}
    </div>
  );
}
