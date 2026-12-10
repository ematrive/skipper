/**
 * «Artisan» in the terminal: the app's commands (from `artisan list --format=json`), searchable,
 * with a small form for arguments and options; the command is typed into the terminal.
 */
import { Loader2, Play, RefreshCw, Search, TerminalSquare, Type } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { laravelApi, toAppError, type ArtisanCommand } from "../../lib/api";
import { Modal } from "../../lib/Modal";

/** Per server and app, for the session: the list takes a second or two on the server. */
const cache = new Map<string, ArtisanCommand[]>();

const quote = (s: string) => (/^[\w@%+=:,./-]+$/.test(s) ? s : `'${s.replace(/'/g, "'\\''")}'`);

/** Commands often used on SinLog servers, first in the list. */
const COMMON = ["queue:retry", "queue:failed", "queue:restart", "queue:work", "schedule:list", "migrate:status", "optimize:clear", "cache:clear", "config:clear", "horizon:status", "tinker", "about", "down", "up"];

export function ArtisanDialog({ serverId, app, onRun, onClose }: { serverId: string; app: string; onRun: (command: string, enter: boolean) => void; onClose: () => void }) {
  const key = `${serverId}|${app}`;
  const [list, setList] = useState<ArtisanCommand[] | null>(cache.get(key) ?? null);
  const [error, setError] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState<ArtisanCommand | null>(null);
  const [args, setArgs] = useState<Record<string, string>>({});
  const [opts, setOpts] = useState<Record<string, string | boolean>>({});

  const load = (force = false) => {
    if (!force && cache.has(key)) return;
    setList(null);
    setError(null);
    laravelApi.artisanList(serverId, app).then(
      (l) => {
        cache.set(key, l);
        setList(l);
      },
      (e) => setError(toAppError(e).message),
    );
  };
  useEffect(() => load(), [key]); // eslint-disable-line react-hooks/exhaustive-deps

  const shown = useMemo(() => {
    const n = q.trim().toLowerCase();
    const l = (list ?? []).filter((c) => !n || c.name.toLowerCase().includes(n) || c.description.toLowerCase().includes(n));
    const rank = (c: ArtisanCommand) => (COMMON.includes(c.name) ? COMMON.indexOf(c.name) : 100);
    return [...l].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
  }, [list, q]);

  const pick = (c: ArtisanCommand) => {
    setSel(c);
    setArgs({});
    setOpts({});
  };

  const base = `php ${app.replace(/\/$/, "")}/artisan`;
  const command = useMemo(() => {
    if (!sel) return "";
    if (sel.name === "tinker") return `cd ${quote(app)} && php artisan tinker`;
    const parts = [base, sel.name];
    for (const a of sel.arguments) {
      const v = (args[a.name] ?? "").trim();
      if (!v) continue;
      parts.push(...(a.array ? v.split(/\s+/).map(quote) : [quote(v)]));
    }
    for (const o of sel.options) {
      const v = opts[o.name];
      if (v === true) parts.push(`--${o.name}`);
      else if (typeof v === "string" && v.trim()) parts.push(`--${o.name}=${quote(v.trim())}`);
    }
    return parts.join(" ");
  }, [sel, args, opts, base, app]);
  const missing = sel?.arguments.filter((a) => a.required && !(args[a.name] ?? "").trim()).map((a) => a.name) ?? [];

  const run = (enter: boolean) => {
    if (!command) return;
    onRun(command, enter);
    onClose();
  };

  return (
    <Modal
      title={`Artisan · ${app}`}
      onClose={onClose}
      wide
      help="terminale#artisan"
      footer={
        <>
          <code className="mr-auto min-w-0 flex-1 truncate rounded bg-zinc-100 px-2 py-1 font-mono text-xs select-text dark:bg-zinc-800" title={command}>
            {command || "scegli un comando"}
          </code>
          <button className="btn" onClick={() => run(false)} disabled={!command} title="Scrive il comando nel terminale senza eseguirlo">
            <Type className="size-4" /> Scrivi
          </button>
          <button className="btn btn-primary" onClick={() => run(true)} disabled={!command || missing.length > 0} title={missing.length ? `Manca: ${missing.join(", ")}` : "Esegue nel terminale"}>
            <Play className="size-4" /> Esegui
          </button>
        </>
      }
    >
      <div className="flex h-[60vh] min-h-0 gap-3">
        <div className="flex w-72 shrink-0 flex-col">
          <div className="relative mb-2 flex items-center gap-1">
            <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
            <input autoFocus className="field py-1 pl-7 text-sm" placeholder="cerca un comando" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === "Enter" && shown[0] && pick(shown[0])} />
            <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Rileggi l'elenco dal server" onClick={() => load(true)}>
              <RefreshCw className="size-3.5" />
            </button>
          </div>
          <button
            className={`mb-1 flex items-center gap-2 rounded px-2 py-1 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800 ${sel?.name === "tinker" ? "bg-sky-100 dark:bg-sky-950" : ""}`}
            onClick={() => pick({ name: "tinker", description: "Console PHP interattiva dell'app (Eloquent, config, code)", arguments: [], options: [] })}
          >
            <TerminalSquare className="size-4 text-sky-600" /> Tinker
          </button>
          <div className="min-h-0 flex-1 overflow-auto rounded border border-zinc-200 dark:border-zinc-800">
            {!list && !error && (
              <p className="flex items-center gap-2 p-3 text-sm text-zinc-500">
                <Loader2 className="size-4 animate-spin" /> php artisan list…
              </p>
            )}
            {error && <p className="p-3 text-sm text-red-700 select-text dark:text-red-400">{error}</p>}
            {shown.map((c) => (
              <button
                key={c.name}
                className={`block w-full px-2 py-1 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800 ${sel?.name === c.name ? "bg-sky-100 dark:bg-sky-950" : ""}`}
                onClick={() => pick(c)}
                onDoubleClick={() => (pick(c), !c.arguments.some((a) => a.required) && onRun(`${base} ${c.name}`, true), !c.arguments.some((a) => a.required) && onClose())}
              >
                <span className="block font-mono text-xs">{c.name}</span>
                <span className="block truncate text-[11px] text-zinc-500">{c.description}</span>
              </button>
            ))}
          </div>
        </div>
        <div className="min-w-0 flex-1 overflow-auto">
          {!sel && <p className="text-sm text-zinc-500">Scegli un comando: compili argomenti e opzioni, poi «Esegui» lo lancia nel terminale (in produzione chiede conferma) e «Scrivi» lo scrive senza eseguirlo. Doppio clic esegue subito un comando senza argomenti obbligatori.</p>}
          {sel && (
            <div className="space-y-3">
              <div>
                <h3 className="font-mono font-semibold">{sel.name}</h3>
                <p className="text-sm text-zinc-600 dark:text-zinc-400">{sel.description}</p>
              </div>
              {sel.arguments.map((a) => (
                <div key={a.name}>
                  <label className="label">
                    {a.name}
                    {a.required ? " *" : ""}
                    {a.array ? " (più valori separati da spazio)" : ""}
                  </label>
                  <input className="field font-mono" value={args[a.name] ?? ""} onChange={(e) => setArgs({ ...args, [a.name]: e.target.value })} placeholder={a.description} />
                </div>
              ))}
              {sel.options.length > 0 && (
                <div className="space-y-1.5">
                  <div className="text-xs font-semibold tracking-wide text-zinc-500 uppercase">Opzioni</div>
                  {sel.options.map((o) =>
                    o.acceptValue ? (
                      <div key={o.name} className="flex items-center gap-2">
                        <label className="w-44 shrink-0 truncate font-mono text-xs" title={o.description}>
                          --{o.name}
                        </label>
                        <input className="field py-1 font-mono text-xs" value={typeof opts[o.name] === "string" ? (opts[o.name] as string) : ""} onChange={(e) => setOpts({ ...opts, [o.name]: e.target.value })} placeholder={o.default ? `predefinito: ${o.default}` : o.description} />
                      </div>
                    ) : (
                      <label key={o.name} className="flex cursor-pointer items-start gap-2 text-xs">
                        <input type="checkbox" className="mt-0.5" checked={opts[o.name] === true} onChange={(e) => setOpts({ ...opts, [o.name]: e.target.checked })} />
                        <span>
                          <span className="font-mono">--{o.name}</span> <span className="text-zinc-500">{o.description}</span>
                        </span>
                      </label>
                    ),
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
