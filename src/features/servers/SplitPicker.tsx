/**
 * «Affianca»: what to show on the right, found by typing a few letters (resources and servers
 * can be many). ↑↓ to move, Invio to open, Esc to close. Above the list, the starting sizes of the
 * two sides (Tab to change them): the choice is remembered, like the divider.
 */
import { Activity, Box, FolderOpen, GanttChart, Laptop, ScrollText, Search, Server, SquareTerminal, Waypoints, Webhook, Flame } from "lucide-react";
import { isSplitTool, toolInfo } from "../../lib/toolPanes";
import { WebIcon } from "../web/WebIcon";
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { DbKind } from "../../lib/api";
import { fuzzy } from "../../lib/fuzzy";
import { MenuBackdrop } from "../../lib/ContextMenu";
import { KindIcon } from "./kinds";

export interface SplitChoice {
  id: string;
  label: string;
  /** Group / server it belongs to. */
  detail?: string;
  group: string;
  kind?: DbKind;
  open?: boolean;
  /** «Questo Mac». */
  local?: boolean;
  /** A «Pagina web». */
  web?: boolean;
  /** Its favicon. */
  icon?: string | null;
  /** A section of a server (Terminale, File, Host…). */
  section?: string;
  /** A tool (Procedure, Dashboard…). */
  tool?: string;
  /** Also matched by the search, not shown. */
  keywords?: string;
  /** Color of its server (a section of a server, in the «Fissati»). */
  color?: string;
}

const SECTION_ICON: Record<string, typeof Server> = { terminal: SquareTerminal, files: FolderOpen, host: Activity, laravel: Flame, docker: Box, home: Server, logs: ScrollText, timeline: GanttChart, api: Webhook, tunnels: Waypoints };

/** Icon of a choice: Questo Mac, a web page's favicon, a resource's kind, a tool or a server's section. */
export function ChoiceIcon({ c, className = "size-3.5" }: { c: SplitChoice; className?: string }) {
  if (c.local) return <Laptop className={`${className} shrink-0 text-zinc-500`} />;
  if (c.web) return <WebIcon icon={c.icon} className={className} />;
  if (c.kind) return <KindIcon kind={c.kind} className={`${className} shrink-0`} />;
  const Icon = c.tool && isSplitTool(c.tool) ? toolInfo(c.tool).icon : (SECTION_ICON[c.section ?? "home"] ?? Server);
  return <Icon className={`${className} shrink-0 text-zinc-500`} />;
}

/** Starting sizes: % of the left side. */
const SIZES = [
  { pct: 100 / 3, label: "1/3 · 2/3" },
  { pct: 50, label: "½ · ½" },
  { pct: 200 / 3, label: "2/3 · 1/3" },
];

/**
 * `mode="pin"`: the same list to add a «Fissato» (no sizes); `mode="menu"`: to add a shortcut to the sidebar (no sizes). `onSize`: with «Affianca» already open, a size chosen here is applied at once. `chosen`: the size
 * chosen last, while the divider is where it put it (the window may have narrowed it, see clampPct).
 */
export function SplitPicker({ x, y, choices, pct, chosen, onPick, onClose, onSize, mode = "split" }: { x: number; y: number; choices: SplitChoice[]; pct: number; chosen?: number; onPick: (id: string, pct: number, size: number) => void; onClose: () => void; onSize?: (pct: number, size: number) => void; mode?: "split" | "pin" | "menu" }) {
  const pin = mode !== "split";
  const menu = mode === "menu";
  const [q, setQ] = useState("");
  // The size closest to the current one; none when the divider was moved elsewhere (it stays).
  const [size, setSize] = useState(() => chosen ?? SIZES.findIndex((s) => Math.abs(s.pct - pct) < 3));
  const [sel, setSel] = useState(0);
  const ref = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });

  const shown = useMemo(() => {
    const needle = q.trim();
    if (!needle) return choices;
    return choices
      .map((c) => {
        const main = fuzzy(c.label, needle);
        const extra = fuzzy(`${c.detail ?? ""} ${c.label} ${c.group} ${c.keywords ?? ""}`, needle);
        const score = main !== null ? main + 10 : extra;
        return { c, score: score === null ? null : score + (c.open ? 1 : 0) };
      })
      .filter((r): r is { c: SplitChoice; score: number } => r.score !== null)
      .sort((a, b) => b.score - a.score)
      .map((r) => r.c);
  }, [choices, q]);
  const cur = Math.min(sel, Math.max(0, shown.length - 1));

  // Inside the window, where the button was clicked.
  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect();
    if (!r) return;
    setPos({ left: Math.max(4, Math.min(x - r.width + 40, window.innerWidth - r.width - 4)), top: Math.max(4, Math.min(y + 8, window.innerHeight - r.height - 4)) });
  }, [x, y]);
  useLayoutEffect(() => {
    list.current?.querySelector(`[data-i="${cur}"]`)?.scrollIntoView({ block: "nearest" });
  }, [cur]);

  const pick = (c: SplitChoice | undefined) => {
    if (!c) return;
    onClose();
    onPick(c.id, size >= 0 ? SIZES[size].pct : pct, size);
  };
  const choose = (i: number) => {
    setSize(i);
    onSize?.(SIZES[i].pct, i);
  };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") (e.preventDefault(), setSel(Math.min(cur + 1, shown.length - 1)));
    else if (e.key === "ArrowUp") (e.preventDefault(), setSel(Math.max(cur - 1, 0)));
    else if (e.key === "Tab") (e.preventDefault(), !pin && choose(size < 0 ? 1 : (size + (e.shiftKey ? SIZES.length - 1 : 1)) % SIZES.length));
    else if (e.key === "Enter") (e.preventDefault(), pick(shown[cur]));
    else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), onClose());
  };

  return (
    <>
      <MenuBackdrop onClose={onClose} />
      <div
        ref={ref}
        role="dialog"
        aria-label={menu ? "Aggiungi al menu di sinistra" : pin ? "Fissa in alto" : "Affianca a destra"}
        className="anim-pop fixed z-50 flex max-h-[70vh] w-96 max-w-[calc(100vw-8px)] flex-col overflow-hidden rounded-md border border-zinc-200 bg-white font-sans text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
        style={pos}
      >
        <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
          <Search className="size-3.5 shrink-0 text-zinc-400" />
          <input
            autoFocus
            className="min-w-0 flex-1 bg-transparent text-sm outline-none"
            placeholder={menu ? "Aggiungi al menu di sinistra: cerca risorsa, strumento di un server, pagina web…" : pin ? "Fissa in alto: cerca risorsa, strumento di un server o Questo Mac…" : "Affianca a destra: cerca risorsa, server o Questo Mac…"}
            value={q}
            onChange={(e) => (setQ(e.target.value), setSel(0))}
            onKeyDown={onKey}
          />
        </div>
        {!pin && (
        <div className="flex items-center gap-1 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800" role="radiogroup" aria-label="Dimensioni">
          <span className="mr-1 text-[10px] tracking-wide text-zinc-400 uppercase">Dimensioni</span>
          {SIZES.map((s, i) => (
            <button
              key={s.label}
              role="radio"
              aria-checked={i === size}
              tabIndex={-1}
              title={`Lato sinistro ${Math.round(s.pct)}%, destro ${Math.round(100 - s.pct)}%`}
              className={`flex items-center gap-1.5 rounded px-1.5 py-0.5 ${i === size ? "bg-sky-100 text-sky-700 dark:bg-sky-900/40 dark:text-sky-300" : "text-zinc-600 hover:bg-zinc-100 dark:text-zinc-400 dark:hover:bg-zinc-800"}`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => choose(i)}
            >
              <span className="flex h-2.5 w-5 gap-px overflow-hidden rounded-[2px]">
                <span className="bg-current opacity-70" style={{ width: `${s.pct}%` }} />
                <span className="flex-1 bg-current opacity-30" />
              </span>
              {s.label}
            </button>
          ))}
        </div>
        )}
        <div ref={list} className="min-h-0 flex-1 overflow-y-auto py-1">
          {!shown.length && <div className="px-3 py-2 text-zinc-500">{q.trim() ? `Nessuna risorsa o server con «${q.trim()}»` : "Niente da aggiungere"}</div>}
          {shown.map((c, i) => (
            <div key={c.id}>
              {/* Group headers only without a search: with one, the best matches come first. */}
              {!q.trim() && (i === 0 || shown[i - 1].group !== c.group) && (
                <div className={`px-3 pt-1 pb-0.5 text-[10px] tracking-wide text-zinc-400 uppercase ${i ? "mt-1 border-t border-zinc-200 pt-1.5 dark:border-zinc-800" : ""}`}>{c.group}</div>
              )}
              <button
                data-i={i}
                className={`flex w-full items-center gap-2 px-3 py-1 text-left ${i === cur ? "bg-sky-100 dark:bg-sky-900/40" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                onMouseMove={() => i !== cur && setSel(i)}
                onClick={() => pick(c)}
              >
                <ChoiceIcon c={c} />
                <span className="min-w-0 truncate">{c.label}</span>
                {c.open && <span className="size-1.5 shrink-0 rounded-full bg-emerald-500" title="Connessa" />}
                {c.detail && <span className="ml-auto min-w-0 shrink truncate pl-2 text-zinc-500">{c.detail}</span>}
              </button>
            </div>
          ))}
        </div>
        <div className="border-t border-zinc-200 px-3 py-1 text-[10px] text-zinc-400 dark:border-zinc-800">{menu ? "↑↓ per scegliere · Invio per aggiungere · Esc per chiudere" : pin ? "↑↓ per scegliere · Invio per fissare · Esc per chiudere" : "↑↓ per scegliere · Tab per le dimensioni · Invio per aprire · Esc per chiudere"}</div>
      </div>
    </>
  );
}
