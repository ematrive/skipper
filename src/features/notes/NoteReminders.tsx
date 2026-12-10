/**
 * Reminders of the «Note» in the window (the Mac's notification is sent by the backend too): a
 * card top right with Apri, Rimanda (10 minuti, 1 ora, domani alle 9) and Fatto (a to-do) or Chiudi.
 * Always mounted.
 */
import { listen } from "@tauri-apps/api/event";
import { Bell, Check, Clock, X } from "lucide-react";
import { useEffect, useState } from "react";
import { notesApi, noteChangedHere, openNotes, reloadNotes, useNotes } from "../../lib/notes";
import { snoozeTime, whenLabel } from "../../lib/noteText";
import { notify, notifyError } from "../../lib/notify";

interface Due {
  id: string;
  title: string;
  kind: string;
}

const HEAD: Record<string, string> = { todo: "Da fare", meeting: "Riunione" };

export function NoteReminders() {
  const [due, setDue] = useState<Due[]>([]);
  useEffect(() => {
    const un = listen<Due>("notes:reminder", (e) => setDue((d) => [...d.filter((x) => x.id !== e.payload.id), e.payload].slice(-4)));
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  const close = (id: string) => setDue((d) => d.filter((x) => x.id !== id));
  // Rimandato, fatto o cancellato altrove (another window, the Note): the card goes away here too.
  const { notes, loaded } = useNotes();
  useEffect(() => {
    if (!loaded) return;
    const now = Date.now();
    setDue((d) => {
      const left = d.filter((r) => {
        const n = notes.find((x) => x.id === r.id);
        return !!n && !n.done && !!n.remindAt && new Date(n.remindAt).getTime() <= now;
      });
      return left.length === d.length ? d : left;
    });
  }, [notes, loaded]);

  /** The note as saved now (it may have changed since the reminder), changed and saved. */
  const change = async (r: Due, patch: { remindAt?: string; done?: boolean }) => {
    close(r.id);
    try {
      const n = (await notesApi.list()).find((x) => x.id === r.id);
      if (!n) return void reloadNotes();
      noteChangedHere(await notesApi.save({ ...n, ...patch }));
      if (patch.done) notify(`«${r.title}» segnata come fatta: la ritrovi in Note → Completate`);
    } catch (e) {
      notifyError(e, "Nota non salvata");
    }
  };

  if (!due.length) return null;
  return (
    <div className="pointer-events-none fixed top-12 right-4 z-50 flex w-80 flex-col gap-2">
      {due.map((r) => (
        <div key={r.id} className="pointer-events-auto rounded-lg border border-amber-300 bg-white p-3 shadow-lg dark:border-amber-700 dark:bg-zinc-900">
          <div className="flex items-start gap-2">
            <Bell className="mt-0.5 size-4 shrink-0 text-amber-500" />
            <div className="min-w-0 flex-1">
              <div className="text-xs font-medium tracking-wide text-amber-600 uppercase dark:text-amber-500">{HEAD[r.kind] ?? "Promemoria"}</div>
              <button className="block w-full truncate text-left font-medium hover:underline" onClick={() => (openNotes({ select: r.id }), close(r.id))}>
                {r.title}
              </button>
            </div>
            <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi" onClick={() => close(r.id)}>
              <X className="size-3.5" />
            </button>
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-1 text-xs">
            <button className="btn px-2 py-0.5 text-xs" onClick={() => (openNotes({ select: r.id }), close(r.id))}>
              Apri
            </button>
            <Clock className="ml-1 size-3.5 text-zinc-400" />
            {(["10m", "1h", "tomorrow"] as const).map((h) => (
              <button key={h} className="btn px-2 py-0.5 text-xs" title={`Di nuovo ${whenLabel(snoozeTime(h))}`} onClick={() => void change(r, { remindAt: snoozeTime(h) })}>
                {h === "10m" ? "10 min" : h === "1h" ? "1 ora" : "Domani"}
              </button>
            ))}
            <div className="flex-1" />
            {/* Only a to-do gets done; for a note or minutes the reminder just goes away (it fired once). */}
            {r.kind === "todo" ? (
              <button className="btn px-2 py-0.5 text-xs" title="Segna come fatta" onClick={() => void change(r, { done: true })}>
                <Check className="size-3.5" /> Fatto
              </button>
            ) : (
              <button className="btn px-2 py-0.5 text-xs" title="Chiudi il promemoria (la nota resta com'è)" onClick={() => close(r.id)}>
                Chiudi
              </button>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}
