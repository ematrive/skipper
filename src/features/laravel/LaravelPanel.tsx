/** The app's state and safe actions (scheduler, Horizon, maintenance) in the «Laravel» section; a one-line summary in Host. */
import { Activity, CalendarClock, CircleCheck, Construction, Eraser, Info, ListChecks, Loader2, Pause, Play, RotateCw, type LucideIcon } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { laravelApi, toAppError, type ConnectionConfig, type LaravelState } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { HelpButton } from "../help/HelpButton";

interface Action {
  action: string;
  label: string;
  hint: string;
  icon: LucideIcon;
  /** The «way back» of a pair (Riprendi, Fine manutenzione): shown in green. */
  back?: boolean;
}

const READ: Action[] = [
  { action: "schedule:list", label: "Scheduler", hint: "I comandi pianificati con l'espressione cron e la prossima esecuzione", icon: CalendarClock },
  { action: "horizon:status", label: "Horizon", hint: "Se Horizon è attivo, in pausa o fermo", icon: Activity },
  { action: "migrate:status", label: "Stato migrazioni", hint: "Le migrazioni eseguite e quelle da eseguire, secondo artisan", icon: ListChecks },
  { action: "about", label: "About", hint: "Versioni di Laravel e PHP, ambiente, driver di cache, code e sessioni", icon: Info },
];

const WRITE: Action[] = [
  { action: "queue:restart", label: "Riavvia i worker", hint: "queue:restart: i worker finiscono il job in corso e ripartono con il codice nuovo", icon: RotateCw },
  { action: "optimize:clear", label: "Svuota le cache", hint: "optimize:clear: cache di configurazione, route, viste ed eventi", icon: Eraser },
  { action: "horizon:pause", label: "Pausa Horizon", hint: "horizon:pause: smette di prendere nuovi job", icon: Pause },
  { action: "horizon:continue", label: "Riprendi Horizon", hint: "horizon:continue: torna a prendere i job", icon: Play, back: true },
  { action: "down", label: "Manutenzione", hint: "down: l'app risponde 503 «in manutenzione» a tutti", icon: Construction },
  { action: "up", label: "Fine manutenzione", hint: "up: l'app torna disponibile", icon: CircleCheck, back: true },
];

/** Which button of a pair to show; unknown state = both. */
function visible(action: string, st: LaravelState | null): boolean {
  if (!st) return true;
  switch (action) {
    case "horizon:status":
      return st.horizon !== "missing";
    case "horizon:pause":
      return st.horizon !== "paused" && st.horizon !== "missing";
    case "horizon:continue":
      return st.horizon === "paused" || st.horizon === null;
    case "down":
      return !st.down;
    case "up":
      return st.down;
    default:
      return true;
  }
}

const HORIZON: Record<string, [string, string]> = {
  running: ["Horizon attivo", "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"],
  paused: ["Horizon in pausa", "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300"],
  inactive: ["Horizon fermo", "bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300"],
};

/** One line in Host: each app with its maintenance / Horizon badges, and the way to the «Laravel» section. */
export function LaravelStatusLine({ server, apps, onOpen }: { server: ConnectionConfig; apps: ConnectionConfig[]; onOpen: () => void }) {
  const paths = [...new Set([server.appPath, ...apps.map((a) => a.appPath)].filter((p): p is string => !!p?.trim()))];
  const [states, setStates] = useState<Record<string, LaravelState | null>>({});
  const key = paths.join("|");
  useEffect(() => {
    let live = true;
    for (const p of paths)
      laravelApi.state(server.id, p).then(
        (st) => live && setStates((s) => ({ ...s, [p]: st })),
        () => live && setStates((s) => ({ ...s, [p]: null })),
      );
    return () => {
      live = false;
    };
  }, [server.id, key]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!paths.length) return null;
  return (
    <section className="mb-4 flex flex-wrap items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3 py-2 text-xs dark:border-zinc-800 dark:bg-zinc-900/40">
      <span className="text-sm font-semibold">Laravel</span>
      {paths.map((p) => {
        const st = states[p];
        return (
          <span key={p} className="flex items-center gap-1.5">
            <span className="font-mono text-zinc-500">{p}</span>
            {st?.down && <span className="rounded bg-red-100 px-1.5 text-[11px] font-medium text-red-800 dark:bg-red-950 dark:text-red-300">app in manutenzione</span>}
            {st?.horizon && HORIZON[st.horizon] && <span className={`rounded px-1.5 text-[11px] font-medium ${HORIZON[st.horizon][1]}`}>{HORIZON[st.horizon][0]}</span>}
          </span>
        );
      })}
      <div className="flex-1" />
      <button className="text-sky-600 hover:underline" onClick={onOpen} title="Stato e azioni, code e migrazioni, log, Artisan">
        Apri Laravel →
      </button>
    </section>
  );
}

/** State and safe artisan actions of an app. With `app` the path is chosen outside (the «Laravel» section). */
export function LaravelPanel({ server, apps, app: chosen }: { server: ConnectionConfig; apps: ConnectionConfig[]; app?: string }) {
  const paths = [...new Set([server.appPath, ...apps.map((a) => a.appPath)].filter((p): p is string => !!p?.trim()))];
  const [own, setApp] = useState(paths[0] ?? "");
  const app = chosen ?? own;
  const [busy, setBusy] = useState<string | null>(null);
  const [out, setOut] = useState<{ action: string; ok: boolean; text: string } | null>(null);
  const [st, setSt] = useState<LaravelState | null>(null);
  const refresh = useCallback(() => {
    if (!app) return;
    laravelApi
      .state(server.id, app)
      .then(setSt)
      .catch(() => setSt(null));
  }, [server.id, app]);
  useEffect(() => {
    setSt(null);
    refresh();
  }, [refresh]);
  if (!paths.length) return null;

  const run = async (action: string, write: boolean, hint: string) => {
    if (
      write &&
      !(await (server.production
        ? confirmProd({ action: `Eseguire php artisan ${action}`, target: server.name, detail: `${hint}\n\nIn ${app}, come utente ${server.ssh?.user ?? "SSH"}.`, button: "Esegui" })
        : confirmDialog({
            title: `php artisan ${action}?`,
            body: `${hint}\n\nIn ${app} su «${server.name}», come utente ${server.ssh?.user ?? "SSH"}.`,
            confirmLabel: "Esegui",
            danger: action === "down",
          })))
    )
      return;
    setBusy(action);
    try {
      const r = await laravelApi.action(server.id, action, app);
      setOut({ action, ok: r.ok, text: r.output.trim() || "(nessun output)" });
    } catch (e) {
      setOut({ action, ok: false, text: toAppError(e).message });
    } finally {
      setBusy(null);
      if (write || action === "horizon:status") refresh();
    }
  };

  const btn = (a: Action, write: boolean) => {
    if (!visible(a.action, st)) return null;
    const Icon = busy === a.action ? Loader2 : a.icon;
    const tone = a.back && st ? "border-emerald-500 text-emerald-700 hover:bg-emerald-50 dark:border-emerald-700 dark:text-emerald-400 dark:hover:bg-emerald-950" : "";
    return (
      <button key={a.action} className={`btn px-2 py-1 text-xs ${tone}`} title={a.hint} disabled={!!busy} onClick={() => void run(a.action, write, a.hint)}>
        <Icon className={`size-3.5 ${busy === a.action ? "animate-spin" : ""}`} /> {a.label}
      </button>
    );
  };

  return (
    <section className="mb-4">
      <div className="mb-1 flex items-center gap-2">
        <h3 className="font-semibold">{chosen ? "Stato e azioni" : "Laravel"}</h3>
        {chosen ? null : paths.length > 1 ? (
          <select className="field w-auto py-0.5 font-mono text-xs" value={app} onChange={(e) => setApp(e.target.value)}>
            {paths.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        ) : (
          <span className="font-mono text-xs text-zinc-500">{app}</span>
        )}
        {!chosen && <HelpButton topic="server-e-code#laravel" />}
        {st?.down && <span className="rounded bg-red-100 px-1.5 text-[11px] font-medium text-red-800 dark:bg-red-950 dark:text-red-300">app in manutenzione</span>}
        {st?.horizon && HORIZON[st.horizon] && <span className={`rounded px-1.5 text-[11px] font-medium ${HORIZON[st.horizon][1]}`}>{HORIZON[st.horizon][0]}</span>}
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        {READ.map((a) => btn(a, false))}
        <span className="mx-1 h-4 border-l border-zinc-300 dark:border-zinc-700" />
        {WRITE.map((a) => btn(a, true))}
      </div>
      {out && (
        <div className={`mt-2 rounded-md border p-2 ${out.ok ? "border-zinc-200 dark:border-zinc-800" : "border-red-300 dark:border-red-900"}`}>
          <div className="mb-1 flex items-center gap-2 text-xs text-zinc-500">
            php artisan {out.action}
            {!out.ok && <span className="text-red-600">non riuscito</span>}
            <button className="ml-auto underline" onClick={() => setOut(null)}>
              chiudi
            </button>
          </div>
          <pre className="max-h-72 overflow-auto font-mono text-[11px] whitespace-pre select-text">{out.text}</pre>
        </div>
      )}
    </section>
  );
}
