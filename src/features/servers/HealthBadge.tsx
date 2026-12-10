import { AlertTriangle, OctagonAlert } from "lucide-react";
import { shownLevel, type MonitorStatus } from "../../lib/monitor";

/** Warning / problem icon of a watched resource (icon + tooltip, never colour alone). */
export function HealthBadge({ mon, id }: { mon: MonitorStatus | null; id: string }) {
  if (!mon?.watched.includes(id)) return null;
  const e = mon.entries[id];
  const l = shownLevel(e);
  if (l !== "warn" && l !== "bad") return null;
  const title = `${l === "bad" ? "Problemi" : "Attenzione"}: ${e?.check.notes.join(" · ") ?? ""}`;
  return l === "bad" ? (
    <span title={title}>
      <OctagonAlert className="size-3.5 shrink-0 text-red-600" />
    </span>
  ) : (
    <span title={title}>
      <AlertTriangle className="size-3.5 shrink-0 text-amber-500" />
    </span>
  );
}

/** Worst level among some watched resources (for a server row). */
export function worstLevel(mon: MonitorStatus | null, ids: string[]): "warn" | "bad" | null {
  let worst: "warn" | "bad" | null = null;
  for (const id of ids) {
    if (!mon?.watched.includes(id)) continue;
    const l = shownLevel(mon.entries[id]);
    if (l === "bad") return "bad";
    if (l === "warn") worst = "warn";
  }
  return worst;
}
