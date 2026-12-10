import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, BookOpen, ChevronDown, ChevronLeft, ChevronRight, Search, Sparkles, X } from "lucide-react";
import { ContextMenu } from "../../lib/ContextMenu";
import { useEffect, useMemo, useRef, useState } from "react";
import { Highlight } from "../../lib/highlight";
import { Markdown, type MdContext } from "./Markdown";
import { showGuide, showTour } from "../../lib/help";
import { chapters, imageUrl, resolveTopic, searchManual } from "./manual";
import { guides, tours } from "./tour";

interface Pos {
  chapter: string;
  section: string;
  /** Term highlighted in the page (when opened from a search result). */
  q?: string;
}

/** In-app user manual: chapters from docs/manuale, table of contents, search, internal links. */
export function HelpView({ topic }: { topic: { value?: string; n: number } }) {
  const [pos, setPos] = useState<Pos>({ chapter: chapters[0]?.id ?? "", section: "" });
  const [history, setHistory] = useState<Pos[]>([]);
  const [q, setQ] = useState("");
  const [tourMenu, setTourMenu] = useState<{ x: number; y: number } | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const go = (p: Pos, remember = true) => {
    if (remember) setHistory((h) => [...h.slice(-30), pos]);
    setPos(p);
  };

  // Opened from a "?" button or the shortcut.
  useEffect(() => {
    if (!topic.n) return;
    if (topic.value) {
      setQ("");
      const [c, s] = resolveTopic(topic.value);
      if (chapters.some((x) => x.id === c)) go({ chapter: c, section: s });
    } else {
      searchRef.current?.focus();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [topic.n]);

  useEffect(() => {
    const el = contentRef.current;
    if (!el) return;
    if (pos.section) {
      const target = el.querySelector<HTMLElement>(`#${CSS.escape(pos.section)}`);
      if (target) {
        target.scrollIntoView({ block: "start" });
        target.classList.add("help-flash");
        setTimeout(() => target.classList.remove("help-flash"), 1500);
        return;
      }
    }
    el.scrollTop = 0;
  }, [pos]);

  const chapter = chapters.find((c) => c.id === pos.chapter) ?? chapters[0];
  // Previous / next stay inside the manual or inside the technical pages.
  const group = chapters.filter((c) => c.group === chapter?.group);
  const idx = group.indexOf(chapter);
  const hits = useMemo(() => searchManual(q), [q]);

  const ctx: MdContext = {
    image: imageUrl,
    q: pos.q,
    link: (href) => {
      if (/^https?:/.test(href)) return void openUrl(href);
      if (href.startsWith("tutorial:")) return showTour(href.slice(9));
      if (href.startsWith("guida:")) return showGuide(href.slice(6));
      if (href.startsWith("#")) return go({ chapter: chapter.id, section: href.slice(1) });
      const [c, s] = resolveTopic(href, chapter.id);
      go({ chapter: c, section: s });
    },
  };

  if (!chapter) return <div className="p-6 text-zinc-500">Manuale non disponibile.</div>;

  return (
    <div className="flex h-full min-h-0">
      <aside className="flex w-72 shrink-0 flex-col border-r border-zinc-200 bg-zinc-100/40 dark:border-zinc-800 dark:bg-zinc-900/40">
        <div className="flex items-center gap-2 px-3 pt-3 pb-2 font-semibold">
          <BookOpen className="size-4 text-sky-600" /> Guida di Skipper
        </div>
        <div className="relative px-3 pb-2">
          <Search className="pointer-events-none absolute top-2 left-5 size-3.5 text-zinc-400" />
          <input
            ref={searchRef}
            className="field py-1 pl-7"
            placeholder="Cerca nella guida…"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setQ("");
              if (e.key === "Enter" && hits[0]) go({ chapter: hits[0].chapter.id, section: hits[0].section.id, q });
            }}
          />
          {q && (
            <button className="absolute top-1.5 right-5 rounded p-0.5 text-zinc-400 hover:text-zinc-700" onClick={() => setQ("")} title="Cancella">
              <X className="size-3.5" />
            </button>
          )}
        </div>
        {guides.length > 0 && (
          <div className="flex flex-wrap items-center gap-1 px-3 pb-2 text-xs text-zinc-500">
            <BookOpen className="size-3.5 shrink-0 text-sky-600" />
            <span>Guide passo passo:</span>
            {guides.map((g) => (
              <button key={g.version} className="truncate rounded border border-zinc-300 px-1.5 py-px hover:border-sky-500 hover:text-sky-700 dark:border-zinc-700 dark:hover:text-sky-400" onClick={() => showGuide(g.version)} title={`${g.slides.length} schede`}>
                {g.title}
              </button>
            ))}
          </div>
        )}
        {tours.length > 0 && (
          <div className="flex items-center gap-1 px-3 pb-2 text-xs text-zinc-500">
            <Sparkles className="size-3.5 shrink-0 text-sky-600" />
            <button className="truncate rounded border border-zinc-300 px-1.5 py-px hover:border-sky-500 hover:text-sky-700 dark:border-zinc-700 dark:hover:text-sky-400" onClick={() => showTour(tours[0].version)} title={tours[0].title}>
              Novità della {tours[0].version}
            </button>
            {tours.length > 1 && (
              <button
                className="flex shrink-0 items-center gap-0.5 rounded px-1.5 py-px hover:bg-zinc-200 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  setTourMenu({ x: r.left, y: r.bottom + 2 });
                }}
                title="Tutorial delle versioni precedenti"
              >
                Precedenti <ChevronDown className="size-3" />
              </button>
            )}
          </div>
        )}
        <nav className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
          {q ? (
            hits.length ? (
              hits.map((h, i) => (
                <button
                  key={i}
                  className="mb-1 block w-full rounded-md px-2 py-1.5 text-left hover:bg-zinc-200 dark:hover:bg-zinc-800"
                  onClick={() => go({ chapter: h.chapter.id, section: h.section.id, q })}
                >
                  <div className="text-xs text-zinc-500">{h.chapter.group === "tecnico" ? `Tecnico · ${h.chapter.title}` : h.chapter.title}</div>
                  <div className="font-medium">
                    <Highlight text={h.section.title} q={q.split(/\s+/)[0]} />
                  </div>
                  <div className="line-clamp-2 text-xs text-zinc-500">
                    <Highlight text={h.snippet} q={q.split(/\s+/)[0]} />
                  </div>
                </button>
              ))
            ) : (
              <p className="px-2 py-4 text-center text-zinc-500">Nessun risultato</p>
            )
          ) : (
            chapters.map((c, i) => (
              <div key={c.id} className="mb-0.5">
                {c.group === "tecnico" && chapters[i - 1]?.group !== "tecnico" && (
                  <div className="mt-4 mb-1 border-t border-zinc-200 px-2 pt-3 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:border-zinc-800" title="Documentazione tecnica (docs/tecnico): architettura, convenzioni, note per chi sviluppa Skipper">
                    Come è fatto Skipper
                  </div>
                )}
                <button
                  className={`w-full rounded-md px-2 py-1 text-left ${c.id === chapter.id ? "bg-sky-600 font-medium text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
                  onClick={() => go({ chapter: c.id, section: "" })}
                >
                  {c.title}
                </button>
                {c.id === chapter.id && (
                  <div className="my-0.5 ml-3 border-l border-zinc-300 pl-2 dark:border-zinc-700">
                    {c.sections
                      .filter((s) => s.id)
                      .map((s) => (
                        <button
                          key={s.id}
                          className={`block w-full truncate rounded px-1.5 py-0.5 text-left text-xs ${
                            s.id === pos.section ? "font-semibold text-sky-700 dark:text-sky-400" : "text-zinc-600 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                          }`}
                          onClick={() => go({ chapter: c.id, section: s.id })}
                          title={s.title}
                        >
                          {s.title}
                        </button>
                      ))}
                  </div>
                )}
              </div>
            ))
          )}
        </nav>
      </aside>
      <div ref={contentRef} className="min-w-0 flex-1 overflow-y-auto select-text">
        <article className="mx-auto max-w-3xl px-8 py-6 text-[14px]">
          {history.length > 0 && (
            <button
              className="mb-3 flex items-center gap-1 text-xs text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"
              onClick={() => {
                const prev = history[history.length - 1];
                setHistory((h) => h.slice(0, -1));
                go(prev, false);
              }}
            >
              <ArrowLeft className="size-3.5" /> Indietro
            </button>
          )}
          <Markdown key={chapter.id + (pos.q ?? "")} source={chapter.source} ctx={ctx} />
          <div className="mt-10 flex justify-between border-t border-zinc-200 pt-4 dark:border-zinc-800">
            {idx > 0 ? (
              <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={() => go({ chapter: group[idx - 1].id, section: "" })}>
                <ChevronLeft className="size-4" /> {group[idx - 1].title}
              </button>
            ) : (
              <span />
            )}
            {idx < group.length - 1 && (
              <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={() => go({ chapter: group[idx + 1].id, section: "" })}>
                {group[idx + 1].title} <ChevronRight className="size-4" />
              </button>
            )}
          </div>
        </article>
      </div>
      {tourMenu && (
        <ContextMenu
          x={tourMenu.x}
          y={tourMenu.y}
          items={[{ header: "Tutorial delle novità" }, ...tours.slice(1).map((t) => ({ label: t.title, onClick: () => showTour(t.version) }))]}
          onClose={() => setTourMenu(null)}
        />
      )}
    </div>
  );
}
