/**
 * Note and Testi: an (i) that shows the most useful editor shortcuts (several cursors, lines,
 * search, plus the Markdown ones in the Note and the Testi ones). They are CodeMirror's and
 * `sublimeKeymap`'s (textTools.ts), `markdownEditing` (lib/mdEdit.ts) and TextsView's keys.
 */
import { useEffect, useRef, useState } from "react";
import { Info } from "lucide-react";

type Row = [keys: string, what: string];
const GROUPS: { title: string; rows: Row[]; only?: "note" | "testi" }[] = [
  {
    title: "Più cursori",
    rows: [
      ["⌘ clic", "Aggiunge un cursore"],
      ["⌥ trascina", "Selezione a colonna: in verticale, un cursore per riga"],
      ["⇧⌘L", "Un cursore su ogni riga selezionata"],
      ["⌘D", "Seleziona anche la prossima uguale"],
      ["⌃⌘G", "Seleziona tutte le uguali"],
      ["Esc", "Torna a un cursore solo"],
    ],
  },
  {
    title: "Markdown",
    only: "note",
    rows: [
      ["⌘B / ⌘I", "Grassetto / corsivo (di nuovo: li toglie)"],
      ["⌘⏎", "Casella sulla riga, o la spunta"],
      ["Tab / ⇧Tab", "Rientra la voce di elenco"],
      ["Incolla un URL", "Sul testo selezionato diventa un link"],
      ["[[", "Collegamento a un'altra nota"],
    ],
  },
  {
    title: "Righe",
    rows: [
      ["⌥↑ / ⌥↓", "Sposta la riga"],
      ["⇧⌘D", "Duplica la riga"],
      ["⇧⌘K", "Elimina la riga"],
      ["⌘L", "Seleziona la riga"],
      ["⌃J", "Unisce alla riga sotto"],
      ["⌘/", "Commenta"],
      ["⌥⇧⌘V", "Incolla così com'è: senza spostare il rientro né fare link"],
    ],
  },
  {
    title: "Testi",
    only: "testi",
    rows: [
      ["⇧⌥F", "Formatta"],
      ["⌥⌘\\", "Rientra le righe secondo il linguaggio"],
      ["⌘P", "Apri un testo per nome"],
      ["⌥⌘1 / 2 / 3", "Divide in colonne"],
      ["⌘K ⌘U / ⌘K ⌘L", "Maiuscolo / minuscolo"],
    ],
  },
  { title: "Cerca", rows: [["⌘F / ⌥⌘F", "Cerca / sostituisci"]] },
];

export function EditorShortcuts({ kind, up = false }: { kind: "note" | "testi"; up?: boolean }) {
  const btn = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ left: number; top?: number; bottom?: number } | null>(null);
  useEffect(() => {
    if (!at) return;
    const away = (e: MouseEvent) => !box.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node) && setAt(null);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), setAt(null));
    window.addEventListener("mousedown", away);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("mousedown", away);
      window.removeEventListener("keydown", esc, true);
    };
  }, [at]);
  const toggle = () => {
    if (at) return setAt(null);
    const r = btn.current!.getBoundingClientRect();
    const left = Math.max(8, Math.min(r.left, window.innerWidth - 348));
    setAt(up ? { left, bottom: window.innerHeight - r.top + 4 } : { left, top: r.bottom + 4 });
  };
  return (
    <>
      <button ref={btn} type="button" className={`shrink-0 rounded-full p-0.5 hover:bg-zinc-200 hover:text-sky-600 dark:hover:bg-zinc-800 ${at ? "text-sky-600" : "text-zinc-400"}`} title="Scorciatoie dell'editor" onClick={toggle}>
        <Info className="size-3.5" />
      </button>
      {at && (
        <div ref={box} className="fixed z-50 max-h-[70vh] w-[340px] overflow-y-auto rounded-lg border border-zinc-200 bg-white p-3 text-xs whitespace-normal text-zinc-700 shadow-xl dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-300" style={at}>
          {GROUPS.filter((g) => !g.only || g.only === kind).map((g) => (
            <div key={g.title} className="mb-2 last:mb-0">
              <div className="mb-1 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">{g.title}</div>
              <table className="w-full">
                <tbody>
                  {g.rows.map(([k, w]) => (
                    <tr key={k}>
                      <td className="py-0.5 pr-3 align-top whitespace-nowrap">
                        <kbd className="rounded border border-zinc-300 bg-zinc-50 px-1 font-sans dark:border-zinc-600 dark:bg-zinc-800">{k}</kbd>
                      </td>
                      <td className="py-0.5">{w}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
