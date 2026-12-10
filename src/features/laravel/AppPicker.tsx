/** Choice of the Laravel app when the server has more than one; with one, its path only (or nothing with `quiet`).
 *  `all`: also «Tutte le app» (value ALL_APPS), where reading every app makes sense (logs, investigations). */
import { ALL_APPS, type LaravelApp } from "./apps";

export function AppPicker({ apps, value, onChange, quiet, all, className = "" }: { apps: LaravelApp[]; value: string; onChange: (path: string) => void; quiet?: boolean; all?: boolean; className?: string }) {
  if (apps.length <= 1) return quiet || !apps[0] ? null : <span className={`font-mono text-xs text-zinc-500 ${className}`}>{apps[0].path}</span>;
  const isAll = all && value === ALL_APPS;
  const cur = apps.find((a) => a.path === value) ?? apps[0];
  return (
    <select className={`field w-auto py-0.5 text-xs ${className}`} value={isAll ? ALL_APPS : cur.path} onChange={(e) => onChange(e.target.value)} title={isAll ? "Tutte le app Laravel del server" : `App Laravel: ${cur.path}`} aria-label="App Laravel">
      {all && <option value={ALL_APPS}>Tutte le app ({apps.length})</option>}
      {apps.map((a) => (
        <option key={a.path} value={a.path}>
          {a.label} · {a.path}
        </option>
      ))}
    </select>
  );
}
