import type { MenuItem } from "./ContextMenu";
import { formDialog } from "./dialog";
import { maintenanceOf, setMaintenance, type MonitorStatus } from "./monitor";

export function hoursUntilTomorrowMorning(): number {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(8, 0, 0, 0);
  return (d.getTime() - Date.now()) / 3_600_000;
}

export const untilLabel = (ts: number) => new Date(ts * 1000).toLocaleString("it", { weekday: "short", hour: "2-digit", minute: "2-digit" });

/** Asks duration and note, then puts the server under maintenance (no notifications, no ntfy alerts). */
export async function startMaintenance(serverId: string, name: string) {
  const v = await formDialog({
    title: `Manutenzione di ${name}`,
    body: "Durante la manutenzione il monitoraggio continua a registrare, ma non giudica i controlli e non manda notifiche né messaggi ntfy.",
    fields: [
      {
        name: "hours",
        label: "Durata",
        value: "2",
        options: [
          { value: "1", label: "1 ora" },
          { value: "2", label: "2 ore" },
          { value: "4", label: "4 ore" },
          { value: "8", label: "8 ore" },
          { value: "morning", label: "fino a domani mattina" },
        ],
      },
      { name: "note", label: "Nota (facoltativa)", placeholder: "es. aggiornamento di PHP" },
    ],
    confirmLabel: "Inizia la manutenzione",
  });
  if (!v) return;
  const hours = v.hours === "morning" ? hoursUntilTomorrowMorning() : Number(v.hours) || 2;
  await setMaintenance(serverId, hours, v.note?.trim() ?? "");
}

/** Context menu entries for a server's maintenance. */
export function maintenanceItems(mon: MonitorStatus | null, serverId: string, name: string): MenuItem[] {
  const m = maintenanceOf(mon, serverId);
  return m
    ? [{ label: `Termina la manutenzione (fino a ${untilLabel(m.until)})`, onClick: () => void setMaintenance(serverId, 0) }]
    : [{ label: "Manutenzione…", onClick: () => void startMaintenance(serverId, name) }];
}
