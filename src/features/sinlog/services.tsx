/** Actions on the server's systemd services (Host): menu, buttons and the sudo password they may need. */
import { BadgeCheck, Ban, ChevronDown, Copy, Eraser, FileCog, Loader2, Play, RefreshCw, RotateCw, ScrollText, Square } from "lucide-react";
import { useState, type ReactNode } from "react";
import { sinlogApi, toAppError, type ConnectionConfig, type Service, type ServiceAction, type UnitState } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";

/**
 * The sudo password of a server, asked the same way everywhere (Host, Spazio su disco, Procedure, lotti di Claude Code).
 * `message`/`wrong` come from the backend's `sudoPassword` error. Null when the user gives up.
 */
export async function askSudoPassword({ server, user, message = "", wrong = false }: { server?: string; user?: string; message?: string; wrong?: boolean }): Promise<{ password: string; remember: boolean } | null> {
  const v = await formDialog({
    title: server ? `Password sudo su «${server}»` : "Password sudo",
    body: `${wrong ? `${message.includes("salvata") ? "La password salvata non è più valida (cambiata sul server?)." : "Password errata."} ` : ""}Serve la password sudo dell'utente ${user ?? "SSH"}. Senza «Ricorda» resta in memoria 15 minuti.`,
    fields: [
      { name: "pw", label: "Password sudo", secret: true },
      { name: "remember", label: "Ricorda per questo server: poi basta Touch ID (salvata solo su questo Mac)", checkbox: true, value: "1" },
    ],
    confirmLabel: "Continua",
  });
  return v?.pw ? { password: v.pw, remember: v.remember === "1" } : null;
}

/**
 * Runs `call` (a root action); when sudo wants the password, asks for it and tries again. With
 * «Ricorda» the password is saved for the server and the next actions only ask for Touch ID.
 * Returns null when the user gives up.
 */
export async function withSudo<T>(conn: ConnectionConfig, call: (password?: string, remember?: boolean) => Promise<T>): Promise<T | null> {
  let password: string | undefined;
  let remember = false;
  for (;;) {
    try {
      return await call(password, remember);
    } catch (e) {
      const err = toAppError(e);
      if (err.kind !== "sudoPassword") throw e;
      const v = await askSudoPassword({ server: conn.name, user: conn.ssh?.user, message: err.message, wrong: err.wrong });
      if (!v) return null;
      password = v.password;
      remember = v.remember;
    }
  }
}

const VERB: Record<ServiceAction, [string, string, string]> = {
  start: ["Avvia", "avviato", "Avviare"],
  stop: ["Ferma", "fermato", "Fermare"],
  restart: ["Riavvia", "riavviato", "Riavviare"],
  reload: ["Ricarica la configurazione", "ricaricato", "Ricaricare la configurazione di"],
  enable: ["Abilita all'avvio", "abilitato all'avvio", "Abilitare all'avvio"],
  disable: ["Disabilita all'avvio", "disabilitato all'avvio", "Disabilitare all'avvio"],
  "reset-failed": ["Reimposta errori", "errori reimpostati", "Reimpostare gli errori di"],
};

const short = (unit: string) => unit.replace(/\.service$/, "");

/** Runs an action with confirmation (off production only stop/restart/disable; in production every action, as «danger»). */
export function useServiceActions(conn: ConnectionConfig, onDone: (unit: string, msg: { ok: boolean; text: string }, state?: UnitState) => void) {
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (s: Service, action: ServiceAction) => {
    const risky = action === "stop" || action === "restart" || action === "disable";
    if (risky || conn.production) {
      const stopNote = action === "stop" ? "\n\nIl servizio resta fermo finché non lo riavvii (o fino al prossimo riavvio del server, se è abilitato)." : "";
      const ok = conn.production
        ? await confirmProd({ action: `${VERB[action][2]} ${short(s.unit)}`, target: conn.name, detail: `systemctl ${action} ${s.unit}, con sudo.${stopNote}`, button: VERB[action][0] })
        : await confirmDialog({
            title: `${VERB[action][0]} ${short(s.unit)}?`,
            body: `systemctl ${action} ${s.unit} su «${conn.name}», con sudo.${stopNote}`,
            confirmLabel: VERB[action][0],
            danger: false,
          });
      if (!ok) return;
    }
    setBusy(`${s.unit}:${action}`);
    try {
      const st = await withSudo(conn, (pw, rem) => sinlogApi.serviceAction(conn.id, s.unit, action, pw, rem));
      if (st) onDone(s.unit, { ok: true, text: `${short(s.unit)} ${VERB[action][1]} · ora ${st.active} (${st.sub})` }, st);
    } catch (e) {
      onDone(s.unit, { ok: false, text: `${short(s.unit)}: ${toAppError(e).message}` });
    } finally {
      setBusy(null);
    }
  };
  const reload = async () => {
    if (conn.production && !(await confirmProd({ action: "Ricaricare systemd (daemon-reload)", target: conn.name, detail: "systemctl daemon-reload, con sudo.", button: "Ricarica" }))) return;
    setBusy("daemon-reload");
    try {
      const r = await withSudo(conn, (pw, rem) => sinlogApi.systemdReload(conn.id, pw, rem));
      if (r !== null) onDone("", { ok: true, text: "systemd ricaricato (daemon-reload)" });
    } catch (e) {
      onDone("", { ok: false, text: `daemon-reload: ${toAppError(e).message}` });
    } finally {
      setBusy(null);
    }
  };
  return { busy, run, reload };
}

const item = (icon: ReactNode, label: string) => (
  <span className="flex items-center gap-2">
    {icon}
    {label}
  </span>
);

/** The right-click menu of a service. */
/** `buttons`: the panel already shows Riavvia, Ferma/Avvia and Ricarica. */
export function serviceMenu(s: Service, run: (a: ServiceAction) => void, extra: { onLog?: () => void; onEdit: () => void; buttons?: boolean }): MenuItem[] {
  const up = s.active === "active" || s.active === "activating" || s.active === "reloading";
  const main: MenuItem[] = extra.buttons
    ? []
    : [
        { label: item(<RotateCw className="size-3.5" />, "Riavvia"), onClick: () => run("restart") },
        ...(s.canReload ? [{ label: item(<RefreshCw className="size-3.5" />, "Ricarica la configurazione"), onClick: () => run("reload") }] : []),
        up ? { label: item(<Square className="size-3.5" />, "Ferma"), onClick: () => run("stop") } : { label: item(<Play className="size-3.5" />, "Avvia"), onClick: () => run("start") },
      ];
  const items: MenuItem[] = [
    { header: s.unit },
    ...main,
    ...(s.active === "failed" ? [{ label: item(<Eraser className="size-3.5" />, "Reimposta errori"), onClick: () => run("reset-failed") }] : []),
    ...(main.length || s.active === "failed" ? ["sep" as const] : []),
    s.enabled === "enabled"
      ? { label: item(<Ban className="size-3.5" />, "Disabilita all'avvio"), onClick: () => run("disable") }
      : { label: item(<BadgeCheck className="size-3.5" />, "Abilita all'avvio"), onClick: () => run("enable"), disabled: s.enabled === "static" || s.enabled === "generated", hint: s.enabled ?? undefined },
    { label: item(<FileCog className="size-3.5" />, "Modifica il file dell'unità…"), onClick: extra.onEdit },
    "sep",
    ...(extra.onLog ? [{ label: item(<ScrollText className="size-3.5" />, "Log in tempo reale"), onClick: extra.onLog }] : []),
    { label: item(<Copy className="size-3.5" />, "Copia il nome"), onClick: () => void navigator.clipboard.writeText(s.unit) },
  ];
  return items;
}

/** The same actions as buttons, for the service's log panel. */
export function ServiceButtons({ s, busy, run, onEdit }: { s: Service; busy: string | null; run: (a: ServiceAction) => void; onEdit: () => void }) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const up = s.active === "active" || s.active === "activating" || s.active === "reloading";
  const b = (action: ServiceAction, icon: ReactNode, label: string, tone = "") => (
    <button className={`btn px-2 py-1 text-xs ${tone}`} disabled={!!busy} onClick={() => run(action)} title={`systemctl ${action}`}>
      {busy === `${s.unit}:${action}` ? <Loader2 className="size-3.5 animate-spin" /> : icon} {label}
    </button>
  );
  return (
    <>
      {b("restart", <RotateCw className="size-3.5" />, "Riavvia")}
      {up ? b("stop", <Square className="size-3.5" />, "Ferma") : b("start", <Play className="size-3.5" />, "Avvia", "border-emerald-500 text-emerald-700 dark:border-emerald-700 dark:text-emerald-400")}
      {s.canReload && b("reload", <RefreshCw className="size-3.5" />, "Ricarica")}
      <button className="btn px-2 py-1 text-xs" disabled={!!busy} onClick={(e) => setMenu({ x: e.clientX, y: e.clientY })}>
        Altro <ChevronDown className="size-3.5" />
      </button>
      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={serviceMenu(s, run, { onEdit, buttons: true })}
        />
      )}
    </>
  );
}

const STATE_DOT: Record<string, string> = { active: "bg-emerald-500", failed: "bg-red-500", activating: "bg-amber-500", inactive: "bg-zinc-400" };
export const stateDot = (active: string) => STATE_DOT[active] ?? STATE_DOT.inactive;
