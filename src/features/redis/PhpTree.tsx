import { Copy } from "lucide-react";
import { useMemo } from "react";
import { phpToJson, type PhpValue } from "../../lib/phpunserialize";
import { phpTree, ValueTree } from "./ValueTree";

/** Read-only tree of a PHP-serialized value (Laravel cache, sessions, queued jobs). */
export function PhpTree({ value, q = "", cs = false, onCount, className = "" }: { value: PhpValue; q?: string; cs?: boolean; onCount?: (n: number) => void; className?: string }) {
  const root = useMemo(() => phpTree(value), [value]);
  return (
    <div className={className}>
      <div className="mb-1 flex items-center gap-2 text-xs text-zinc-500">
        <span>Valore PHP serializzato (sola lettura)</span>
        <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={() => navigator.clipboard.writeText(JSON.stringify(phpToJson(value), null, 2))}>
          <Copy className="size-3" /> copia come JSON
        </button>
      </div>
      <ValueTree root={root} q={q} cs={cs} onCount={onCount} />
    </div>
  );
}
