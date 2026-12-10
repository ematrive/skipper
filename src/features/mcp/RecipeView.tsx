/** What a recipe box draws (src/lib/recipe.ts `Shaped`), each kind with its view (./views). */
import { openUrl } from "@tauri-apps/plugin-opener";
import type { RowAction, Shaped } from "../../lib/recipe";
import { Markdown } from "../help/Markdown";
import { DataTable, type TableOpts } from "./DataTable";
import { ChartView } from "./views/ChartView";
import { DonutView } from "./views/DonutView";
import { KpiView } from "./views/KpiView";
import { ListView } from "./views/ListView";
import { ProgressView } from "./views/ProgressView";
import { StatusGridView } from "./views/StatusGridView";
import { TimelineView } from "./views/TimelineView";

export function RecipeView({ s, table, onTable, widthKey, actions, onAction, onAskRow, onPick }: { s: Shaped; table?: TableOpts; onTable?: (o: TableOpts) => void; widthKey?: string; actions?: RowAction[]; onAction?: (a: RowAction, row: Record<string, string>) => void; onAskRow?: (row: Record<string, string>) => void; onPick?: (col: string, value: string) => boolean }) {
  switch (s.render) {
    case "table":
      return <DataTable columns={s.columns} rows={s.rows} opts={table ?? {}} onOpts={onTable ?? (() => {})} widthKey={widthKey} actions={actions} onAction={onAction} onAskRow={onAskRow} onPick={onPick} />;
    case "list":
      return <ListView items={s.items} actions={actions} onAction={onAction} opts={table} onOpts={onTable} onAskRow={onAskRow} />;
    case "status":
      return <StatusGridView items={s.items} opts={table} onOpts={onTable} onAskRow={onAskRow} />;
    case "kpi":
      return <KpiView items={s.items} />;
    case "markdown":
      return (
        <div className="h-full overflow-auto p-3 text-sm select-text">
          <Markdown source={s.text || "_(vuoto)_"} ctx={{ image: () => undefined, link: (h) => void (/^https?:/.test(h) && openUrl(h)) }} />
        </div>
      );
    case "donut":
      return <DonutView items={s.items} format={s.format} />;
    case "progress":
      return <ProgressView items={s.items} />;
    case "timeline":
      return <TimelineView items={s.items} />;
    default:
      return <ChartView s={s} />;
  }
}
