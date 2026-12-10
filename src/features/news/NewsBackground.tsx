/**
 * «Notizie» outside the page, always mounted in the main window:
 * - the Assistente's choices (on, model, masking) copied to the backend, which makes the morning
 *   digest and the relevance without a window (`news_ai_prefs`);
 * - the card of the morning digest (`news:morning` from src-tauri/src/news/watch.rs), with
 *   «Apri», which opens Notizie on the digest.
 */
import { listen } from "@tauri-apps/api/event";
import { Sun, TriangleAlert, X } from "lucide-react";
import { useEffect, useState } from "react";
import { newsApi, requestNewsOpen } from "../../lib/news";
import { openTool } from "../../lib/nav";
import { useSettings } from "../../lib/settings";

interface MorningDone {
  categories: { id: string; name: string }[];
  errors: string[];
}

export function NewsBackground() {
  const { aiEnabled, aiConsent, aiModel, aiMask } = useSettings();
  useEffect(() => {
    void newsApi.aiPrefs({ enabled: aiEnabled && aiConsent, model: aiModel, mask: aiMask }).catch(() => {});
  }, [aiEnabled, aiConsent, aiModel, aiMask]);

  const [done, setDone] = useState<MorningDone | null>(null);
  useEffect(() => {
    const un = listen<MorningDone>("news:morning", (e) => setDone(e.payload));
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  if (!done) return null;
  const ok = done.categories.length > 0;
  const open = (category: string) => {
    setDone(null);
    requestNewsOpen({ category, digest: true });
    openTool("news");
  };
  return (
    <div className="pointer-events-none fixed right-4 bottom-12 z-50 w-80">
      <div className={`pointer-events-auto rounded-lg border bg-white p-3 shadow-lg dark:bg-zinc-900 ${ok ? "border-amber-300 dark:border-amber-800" : "border-red-300 dark:border-red-800"}`}>
        <div className="flex items-start gap-2">
          {ok ? <Sun className="mt-0.5 size-4 shrink-0 text-amber-500" /> : <TriangleAlert className="mt-0.5 size-4 shrink-0 text-red-500" />}
          <div className="min-w-0 flex-1">
            <div className={`text-xs font-medium tracking-wide uppercase ${ok ? "text-amber-600" : "text-red-600"}`}>Specchietto del mattino</div>
            <div className="font-medium">{ok ? `Pronto: ${done.categories.map((c) => c.name).join(", ")}` : "Non è riuscito"}</div>
            {done.errors.length > 0 && <div className="mt-0.5 line-clamp-3 text-xs text-zinc-500" title={done.errors.join("\n")}>{done.errors.join(" · ")}</div>}
          </div>
          <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi" onClick={() => setDone(null)}>
            <X className="size-3.5" />
          </button>
        </div>
        {ok && (
          <div className="mt-2 flex flex-wrap items-center gap-1 text-xs">
            {done.categories.map((c, i) => (
              <button key={c.id} className={`btn px-2 py-0.5 text-xs ${i === 0 ? "btn-primary" : ""}`} onClick={() => open(c.id)}>
                {done.categories.length === 1 ? "Apri" : c.name}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
