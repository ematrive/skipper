/**
 * «Fissati»: up to 5 shortcuts next to «Affianca» (like the pinned sites of a browser), to the
 * resources and tools used every day: a resource, a section of a server («Initech · Terminale»),
 * Questo Mac, a web page, a tool. Reordered by dragging, the same in every pane header.
 * A pin's id is the one `openSplit` takes; a pin whose target is gone is not shown, and is
 * dropped at the next change.
 */
import { Pin } from "lucide-react";
import { createContext, useContext, useRef, useState } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { alivePins, MAX_PINS, movePin, togglePin } from "../../lib/pins";
import { setSetting, useSettings } from "../../lib/settings";
import { ChoiceIcon, SplitPicker, type SplitChoice } from "../servers/SplitPicker";

export interface PinsApi {
  /** Everything that can be pinned. */
  choices: SplitChoice[];
  /** Opens a pin: in front, or on the right (`side`). */
  open: (id: string, side: boolean) => void;
  /** The pin of what is shown on the left, if any. */
  current: string | null;
}

export const PinsContext = createContext<PinsApi | null>(null);

/** The «Fissati» still pointing at something, and their changes. */
export function usePins() {
  const api = useContext(PinsContext);
  const { pinned } = useSettings();
  const byId = new Map((api?.choices ?? []).map((c) => [c.id, c]));
  const alive = alivePins(pinned, (id) => byId.has(id));
  const set = (ids: string[]) => setSetting("pinned", ids.slice(0, MAX_PINS));
  return {
    api,
    alive,
    items: alive.map((id) => byId.get(id)!),
    full: alive.length >= MAX_PINS,
    has: (id: string) => alive.includes(id),
    toggle: (id: string) => set(togglePin(alive, id)),
    set,
  };
}

/** «Fissa in alto» / «Togli dai fissati», for the context menus. */
export function pinMenuItem(p: ReturnType<typeof usePins>, id: string): MenuItem {
  if (p.has(id)) return { label: "Togli dai fissati", onClick: () => p.toggle(id) };
  return { label: "Fissa in alto", hint: p.full ? `Al massimo ${MAX_PINS}: prima togline uno` : "Accanto ad «Affianca», nell'intestazione in alto", disabled: p.full, onClick: () => p.toggle(id) };
}

/** The pins, then a button to add one: in the header of the left pane, before «Affianca». */
export function PinBar({ small }: { small?: boolean }) {
  const p = usePins();
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [picker, setPicker] = useState<{ x: number; y: number } | null>(null);
  // Dragging with pointer events (HTML drag and drop is unreliable in the webview), as useToolOrder.
  const drag = useRef<{ id: string; x0: number; moved: boolean } | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const api = p.api;
  if (!api) return null;
  const icon = small ? "size-3.5" : "size-4";
  // What is shown on the left, if it can be pinned and is not yet: first in the list, chosen with Invio.
  const here = !p.full && api.current && !p.has(api.current) ? api.choices.find((c) => c.id === api.current) : undefined;
  const addable = [...(here ? [{ ...here, group: "Questa pagina" }] : []), ...api.choices.filter((c) => !p.has(c.id) && c.id !== here?.id)];

  const onPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0) return;
    drag.current = { id, x0: e.clientX, moved: false };
    let order = p.alive;
    const move = (ev: PointerEvent) => {
      const d = drag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientX - d.x0) < 5) return;
      d.moved = true;
      setDragging(d.id);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-pin-id]")?.dataset.pinId;
      if (!over || over === d.id) return;
      order = movePin(order, d.id, over);
      p.set(order);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragging(null);
      // The click that ends a drag does not open the pin.
      if (drag.current?.moved) setTimeout(() => (drag.current = null), 0);
      else drag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const pinMenu = (e: React.MouseEvent, c: SplitChoice) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: c.label },
        { label: "Apri", onClick: () => api.open(c.id, false) },
        { label: "Apri affiancato", hint: "A destra (anche con ⌘-clic)", onClick: () => api.open(c.id, true) },
        "sep",
        { label: "Togli dai fissati", onClick: () => p.toggle(c.id) },
        { label: "Trascina un fissato per spostarlo", disabled: true },
      ],
    });
  };

  return (
    <div className="flex shrink-0 items-center gap-0.5" role="toolbar" aria-label="Fissati">
      {p.items.map((c) => (
        <button
          key={c.id}
          data-pin-id={c.id}
          aria-label={c.label}
          title={`${c.label}${c.detail ? ` · ${c.detail}` : ""}\n⌘-clic: affiancato a destra · trascina per spostarlo`}
          className={`relative rounded-md p-1.5 ${api.current === c.id ? "bg-zinc-200 text-zinc-800 dark:bg-zinc-800 dark:text-zinc-100" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-300 dark:hover:bg-zinc-800"} ${dragging === c.id ? "opacity-60 ring-1 ring-sky-500" : ""}`}
          onPointerDown={(e) => onPointerDown(e, c.id)}
          onClick={(e) => !drag.current?.moved && api.open(c.id, e.metaKey)}
          onContextMenu={(e) => pinMenu(e, c)}
        >
          <ChoiceIcon c={c} className={icon} />
          {c.color && <span className="absolute right-0.5 bottom-0.5 size-1.5 rounded-full ring-1 ring-white dark:ring-zinc-900" style={{ background: c.color }} />}
        </button>
      ))}
      {!p.full && (
        <button
          className="rounded-md p-1.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-600 dark:hover:bg-zinc-800 dark:hover:text-zinc-300"
          title={`Fissa qui una risorsa o uno strumento che usi spesso (al massimo ${MAX_PINS})${here ? `\nPrima nell'elenco: questa pagina (${here.label}), Invio per fissarla · tasto destro: fissala subito` : ""}`}
          aria-label="Aggiungi un fissato"
          onClick={(e) => setPicker({ x: e.clientX, y: e.clientY })}
          onContextMenu={(e) => {
            e.preventDefault();
            setMenu({
              x: e.clientX,
              y: e.clientY,
              items: [
                here ? { label: "Fissa questa pagina", hint: here.label, onClick: () => p.set([...p.alive, here.id]) } : { label: api.current && p.has(api.current) ? "Questa pagina è già fissata" : "Questa pagina non si può fissare", disabled: true },
                { label: "Scegli cosa fissare…", onClick: () => setPicker({ x: e.clientX, y: e.clientY }) },
              ],
            });
          }}
        >
          <Pin className={small ? "size-3" : "size-3.5"} />
        </button>
      )}
      {p.items.length > 0 && <span className="mx-1 h-4 w-px bg-zinc-200 dark:bg-zinc-700" />}
      {picker && (
        <SplitPicker
          mode="pin"
          {...picker}
          choices={addable}
          pct={50}
          onPick={(id) => p.set([...p.alive, id])}
          onClose={() => setPicker(null)}
        />
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
