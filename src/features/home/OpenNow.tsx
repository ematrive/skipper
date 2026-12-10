/**
 * «In corso» in the Home: one card per server (and Questo Mac, web pages) with what is open in
 * it, the most recently used first. A click brings it in front.
 */
import { Activity, Box, Cable, Circle, Code2, Cpu, Diff, FileCode, FileText, FolderOpen, GanttChart, Globe, Laptop, ListChecks, ListOrdered, Network, Repeat, ScrollText, Search, Server, SquareTerminal, Table2, Users, Waypoints, Webhook, X, type LucideIcon, Flame } from "lucide-react";
import type { DbKind } from "../../lib/api";
import { groupOpen, useOpenItems, visibleOpen, type OpenItem } from "../../lib/openitems";
import { KindIcon, serverDot } from "../servers/kinds";

const TOOL_ICONS: Record<string, LucideIcon> = { files: FolderOpen, terminal: SquareTerminal, texts: FileText, host: Cpu, laravel: Flame, connections: Network, logs: ScrollText, docker: Box, tunnels: Waypoints, timeline: GanttChart, api: Webhook, serial: Cable };
const SQL_ICONS: Record<string, LucideIcon> = { table: Table2, query: FileCode, ddl: Code2, users: Users, search: Search, queues: ListChecks, migrations: ListOrdered, replica: Repeat, datadiff: Diff, processes: Activity };

/** Icon of an open item (lucide component), for the palette. */
export function openIcon(icon: string): LucideIcon {
  const [k, v] = icon.split(":");
  if (k === "tool") return TOOL_ICONS[v] ?? Box;
  if (k === "sql") return SQL_ICONS[v] ?? Table2;
  if (k === "kind") return Server;
  return icon === "terminal" ? SquareTerminal : icon === "text" ? FileText : icon === "file" ? FileCode : icon === "web" ? Globe : Box;
}

export function OpenIcon({ icon, className }: { icon: string; className?: string }) {
  if (icon.startsWith("kind:")) return <KindIcon kind={icon.slice(5) as DbKind} className={className} />;
  const C = openIcon(icon);
  return <C className={className} />;
}

/** Status dot: pulsing green = in progress, blue = finished / to read, amber = unsaved, green = connected. */
export function OpenStatusDot({ it }: { it: Pick<OpenItem, "status" | "statusText"> }) {
  if (!it.status) return null;
  const cls =
    it.status === "busy" || it.status === "running"
      ? "fill-emerald-500 text-emerald-500 motion-safe:animate-pulse"
      : it.status === "done"
        ? "fill-sky-500 text-sky-500"
        : it.status === "dirty"
          ? "fill-amber-500 text-amber-500"
          : "fill-emerald-500 text-emerald-500";
  return (
    <span title={it.statusText} aria-label={it.statusText} className="shrink-0">
      <Circle className={`size-2 ${cls}`} />
    </span>
  );
}

/** Open things: the tabs, and the sections without tabs (a Redis, Host, a web page). */
export function countOpen(all: OpenItem[]): number {
  const items = visibleOpen(all);
  return items.filter((i) => i.tab !== undefined || !items.some((t) => t.pane === i.pane && t.section === i.section && t.tab !== undefined)).length;
}

export function OpenNow({ onGo }: { onGo: (it: OpenItem) => void }) {
  const { items, panes } = useOpenItems();
  const groups = groupOpen(items, panes);
  if (!groups.length) return null;
  return (
    <section>
      <h2 className="mb-2 flex items-center gap-2 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
        <Activity className="size-3.5" /> In corso
        <span className="font-normal normal-case">· {countOpen(items)} aperte</span>
      </h2>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        {groups.map((g) => {
          const recent = [...g.sections].sort((a, b) => b.item.lastActive - a.item.lastActive)[0]?.item;
          return (
            <div key={g.pane} className={`flex flex-col rounded-lg border bg-white dark:bg-zinc-900 ${g.info.production ? "border-red-400 dark:border-red-800" : "border-zinc-200 dark:border-zinc-800"}`}>
              <button
                className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-left font-semibold hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-800/60"
                onClick={() => recent && onGo(recent)}
                title={`Vai a ${g.info.title}`}
              >
                {g.pane === "local" ? (
                  <Laptop className="size-3.5 shrink-0 text-zinc-500" />
                ) : g.pane === "web:" ? (
                  <Globe className="size-3.5 shrink-0 text-zinc-500" />
                ) : (
                  <span className="size-2 shrink-0 rounded-full" style={{ background: serverDot({ color: g.info.color ?? null }) }} />
                )}
                <span className="min-w-0 flex-1 truncate">{g.info.title}</span>
                {g.info.production && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
              </button>
              <div className="p-1">
                {g.sections.map(({ item, tabs }) => (
                  <div key={item.key}>
                    <div className="group flex items-center rounded hover:bg-zinc-100 dark:hover:bg-zinc-800">
                      <button className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1 text-left" onClick={() => onGo(item)} title={item.detail ? `${item.title} · ${item.detail}` : item.title}>
                        <OpenIcon icon={item.icon} className="size-3.5 shrink-0 opacity-60" />
                        <span className="min-w-0 truncate">{item.title}</span>
                        {item.detail && <span className="min-w-0 truncate text-xs text-zinc-500">{item.detail}</span>}
                        <span className="flex-1" />
                        <OpenStatusDot it={item} />
                      </button>
                      {item.close && (
                        <button
                          className="mr-1 rounded p-0.5 text-zinc-500 opacity-0 group-hover:opacity-70 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700"
                          title={item.icon === "web" ? "Chiudi la pagina" : item.status === "connected" ? "Disconnetti e togli dalla barra" : "Togli dalla barra"}
                          onClick={() => item.close?.()}
                        >
                          <X className="size-3" />
                        </button>
                      )}
                    </div>
                    {tabs.length > 0 && (
                      <div className="mb-1 ml-5 flex flex-wrap gap-1 pr-1">
                        {tabs.map((t) => (
                          <button
                            key={t.key}
                            className={`flex max-w-full items-center gap-1 rounded border px-1.5 py-0.5 text-xs hover:bg-zinc-100 dark:hover:bg-zinc-800 ${t.status === "done" ? "border-sky-300 bg-sky-50 dark:border-sky-800 dark:bg-sky-950/40" : "border-zinc-200 dark:border-zinc-700"}`}
                            onClick={() => onGo(t)}
                            title={[t.title, t.detail, t.statusText].filter(Boolean).join(" · ")}
                          >
                            <OpenIcon icon={t.icon} className="size-3 shrink-0 opacity-60" />
                            <span className="truncate">{t.title}</span>
                            <OpenStatusDot it={t} />
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
