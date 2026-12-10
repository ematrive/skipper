/**
 * «Oggi» in the Home: the next events of today from Google Calendar (calendars chosen in
 * Impostazioni → Google), with Meet and the servers named in the title as buttons.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { CalendarDays, Server, Video } from "lucide-react";
import { useEffect, useState } from "react";
import { googleApi, type ServerConfig, type TodayEvent } from "../../lib/api";

const hm = (iso: string) => new Date(iso).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" });
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Servers named in a title: «[Initech]», or the name as a whole word (longer names first). */
export function serversIn(title: string, servers: ServerConfig[]): ServerConfig[] {
  const t = title.toLowerCase();
  const out: ServerConfig[] = [];
  for (const s of [...servers].sort((a, b) => b.name.length - a.name.length)) {
    const n = s.name.trim().toLowerCase();
    if (!n) continue;
    const word = new RegExp(`(^|[^\\p{L}\\p{N}])${escape(n)}($|[^\\p{L}\\p{N}])`, "u");
    if (t.includes(`[${n}]`) || word.test(t)) {
      // «Initech UAT» already found: «Initech» is part of it, not another server.
      if (!out.some((o) => o.name.toLowerCase().includes(n))) out.push(s);
    }
  }
  return out;
}

export function TodayCard({ servers, onOpen }: { servers: ServerConfig[]; onOpen: (serverId: string) => void }) {
  const [events, setEvents] = useState<TodayEvent[] | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () =>
      void googleApi
        .status()
        .then((s) => (s.calendar ? googleApi.today() : []))
        .then((l) => alive && setEvents(l), () => alive && setEvents([]));
    load();
    const t = window.setInterval(load, 5 * 60_000);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, []);
  if (!events?.length) return null;
  return (
    <section className="rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:border-zinc-800">
        <CalendarDays className="size-3.5" /> Oggi
      </header>
      <ul className="p-1">
        {events.map((e) => {
          const now = Date.now();
          const live = !e.allDay && Date.parse(e.start) <= now && Date.parse(e.end) > now;
          return (
            <li key={e.id} className="flex items-center gap-2 rounded px-2 py-1 hover:bg-zinc-50 dark:hover:bg-zinc-800/40">
              <span className={`w-24 shrink-0 text-xs tabular-nums ${live ? "font-semibold text-emerald-600" : "text-zinc-500"}`}>{e.allDay ? "tutto il giorno" : `${hm(e.start)}–${hm(e.end)}`}</span>
              <button className="min-w-0 flex-1 truncate text-left hover:underline" onClick={() => e.link && void openUrl(e.link)} title="Apri in Google Calendar">
                {e.title}
              </button>
              {serversIn(e.title, servers).map((s) => (
                <button key={s.id} className="btn shrink-0 px-1.5 py-0 text-xs" onClick={() => onOpen(s.id)} title={`Apri ${s.name}`}>
                  <Server className="size-3" /> {s.name}
                </button>
              ))}
              {e.meet && (
                <button className={`btn shrink-0 px-1.5 py-0 text-xs ${live ? "btn-primary" : ""}`} onClick={() => void openUrl(e.meet!)} title="Partecipa con Google Meet">
                  <Video className="size-3" /> Partecipa
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
