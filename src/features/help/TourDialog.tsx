/** «What's new» tutorial: the slides of a release, one at a time (docs/novita/<version>.md). */
import { isMainWindow } from "../../lib/window";
import { BookOpen, ChevronLeft, ChevronRight, Sparkles, X } from "lucide-react";
import { useEffect, useState } from "react";
import { lastSeenVersion, markVersionSeen, openHelp } from "../../lib/help";
import { getSettings, setSetting } from "../../lib/settings";
import { imageUrl } from "./manualImages";
import { Markdown, type MdContext } from "./Markdown";
import { guideFor, tourFor, type Tour } from "./tour";

export function TourDialog({ tour, auto, onClose }: { tour: Tour; auto: boolean; onClose: () => void }) {
  const [i, setI] = useState(0);
  const [never, setNever] = useState(false);
  const last = tour.slides.length - 1;
  const slide = tour.slides[Math.min(i, last)];

  const close = () => {
    if (auto && never) setSetting("whatsNewTour", false);
    onClose();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close();
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        setI((n) => Math.min(n + 1, last));
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        setI((n) => Math.max(n - 1, 0));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const ctx: MdContext = {
    image: (src) => imageUrl(src.replace(/^(\.\.\/manuale\/|\.\/)/, "")),
    link: (href) => {
      if (/^https?:/.test(href)) return;
      close();
      openHelp(href.replace(/^\.\.\/manuale\//, ""));
    },
  };

  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40" onClick={close}>
      <div
        role="dialog"
        aria-label={tour.title}
        className="anim-pop flex max-h-[90vh] w-[760px] max-w-[calc(100vw-32px)] flex-col rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {tour.guide ? <BookOpen className="size-4 shrink-0 text-sky-600" /> : <Sparkles className="size-4 shrink-0 text-sky-600" />}
          <span className="min-w-0 flex-1 truncate text-sm text-zinc-500">
            {tour.title} · <span className="tabular-nums">{i + 1} di {tour.slides.length}</span>
          </span>
          <button className="btn py-0.5 text-xs" onClick={close} title={tour.guide ? "Chiudi la guida (Esc)" : "Chiudi il tutorial (Esc)"}>
            {tour.guide ? "Chiudi" : "Salta"} <X className="size-3.5" />
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-auto px-6 py-5 text-[14px] select-text">
          <h2 className="mb-3 text-xl font-semibold">{slide.title}</h2>
          <Markdown key={i} source={slide.body} ctx={ctx} />
        </div>
        <footer className="flex items-center gap-3 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {auto ? (
            <label className="flex min-w-0 cursor-pointer items-center gap-1.5 text-xs text-zinc-500" title="Il tutorial di ogni versione resta in Guida → Tutorial delle novità">
              <input type="checkbox" checked={never} onChange={(e) => setNever(e.target.checked)} /> Non mostrare più dopo un aggiornamento
            </label>
          ) : (
            <span />
          )}
          <div className="flex flex-1 justify-center gap-1.5">
            {tour.slides.map((s, n) => (
              <button key={n} className={`size-2 rounded-full ${n === i ? "bg-sky-600" : "bg-zinc-300 hover:bg-zinc-400 dark:bg-zinc-700"}`} title={s.title} aria-label={s.title} onClick={() => setI(n)} />
            ))}
          </div>
          <button className="btn" onClick={() => setI(i - 1)} disabled={i === 0}>
            <ChevronLeft className="size-4" /> Indietro
          </button>
          {i < last ? (
            <button className="btn btn-primary" onClick={() => setI(i + 1)}>
              Avanti <ChevronRight className="size-4" />
            </button>
          ) : (
            <button className="btn btn-primary" onClick={close}>
              Fine
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}

/**
 * Mounted once: opens a tutorial on showTour(version), and by itself on the first start of a
 * version that has one (unless switched off in Impostazioni).
 */
export function TourHost() {
  const [open, setOpen] = useState<{ tour: Tour; auto: boolean } | null>(null);
  useEffect(() => {
    const onTour = (e: Event) => {
      const t = tourFor((e as CustomEvent<string>).detail);
      if (t) setOpen({ tour: t, auto: false });
    };
    window.addEventListener("connector:tour", onTour);
    const onGuide = (e: Event) => {
      const g = guideFor((e as CustomEvent<string>).detail);
      if (g) setOpen({ tour: g, auto: false });
    };
    window.addEventListener("connector:guide", onGuide);
    const t = tourFor(__APP_VERSION__);
    // Once, in the main window (not again in every window opened with ⌘⇧N).
    const timer = t && isMainWindow() && lastSeenVersion() !== __APP_VERSION__ && getSettings().whatsNewTour ? setTimeout(() => setOpen((cur) => cur ?? { tour: t, auto: true }), 800) : undefined;
    return () => {
      window.removeEventListener("connector:tour", onTour);
      window.removeEventListener("connector:guide", onGuide);
      if (timer) clearTimeout(timer);
    };
  }, []);
  if (!open) return null;
  return (
    <TourDialog
      tour={open.tour}
      auto={open.auto}
      onClose={() => {
        if (!open.tour.guide && open.tour.version === __APP_VERSION__) markVersionSeen();
        setOpen(null);
      }}
    />
  );
}
