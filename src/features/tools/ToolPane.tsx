/**
 * A tool (Procedure, Dashboard, …) as a pane of the side-by-side view: a thin bar with its name,
 * «Affianca» on the left side and ✕ on the right side, above the tool itself.
 */
import { Columns2, X } from "lucide-react";
import type { ReactNode } from "react";
import { toolInfo, type SplitTool } from "../../lib/toolPanes";
import { PinBar } from "../pins/pins";

export function ToolPane({ tool, onSplit, onCloseSplit, compact, children }: { tool: SplitTool; onSplit?: (e: React.MouseEvent) => void; onCloseSplit?: () => void; compact?: boolean; children: ReactNode }) {
  const { icon: Icon, label } = toolInfo(tool);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="bar flex shrink-0 items-center gap-2 border-b border-zinc-200 bg-zinc-50 px-3 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900/60">
        <Icon className="size-3.5 shrink-0 text-zinc-500" />
        <span className="min-w-0 truncate font-medium text-zinc-600 dark:text-zinc-300">{label}</span>
        <div className="flex-1" />
        {onSplit && <PinBar small />}
        {onSplit && (
          <button className="btn shrink-0 px-2" onClick={onSplit} title="Affianca un server, una risorsa o un altro strumento a destra">
            <Columns2 className="size-3.5" /> {compact ? "" : "Affianca"}
          </button>
        )}
        {onCloseSplit && (
          <button className="btn shrink-0 px-1.5" onClick={onCloseSplit} title="Chiudi la vista affiancata">
            <X className="size-3.5" />
          </button>
        )}
      </div>
      <div className="relative min-h-0 flex-1">{children}</div>
    </div>
  );
}
