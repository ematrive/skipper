/** Text helpers of «Notizie» (no Tauri: tested in scripts/tests/news.test.ts). */

export interface NewsLine {
  url: string;
  title: string;
  summary: string;
  source: string;
  published: string;
  also: string[];
}

/** «2 h fa», «ieri 18:40», «3 dic» from an RFC 3339 date. */
/** The day of a news in the list «Per rilevanza»: «Oggi», «Ieri», «mercoledì 2 dicembre». */
export function dayLabel(iso: string, now: Date = new Date()): string {
  const d = new Date(iso);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(now) - day(d)) / 86_400_000);
  if (days <= 0) return "Oggi";
  if (days === 1) return "Ieri";
  const s = d.toLocaleDateString("it-IT", { weekday: "long", day: "numeric", month: "long", ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) });
  return s.charAt(0).toUpperCase() + s.slice(1);
}

export function ago(iso: string, now: Date = new Date()): string {
  const d = new Date(iso);
  const s = (now.getTime() - d.getTime()) / 1000;
  if (!isFinite(s)) return "";
  if (s < 90) return "ora";
  if (s < 3600) return `${Math.round(s / 60)} min fa`;
  const hm = d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(now) - day(d)) / 86_400_000);
  if (days === 0) return s < 6 * 3600 ? `${Math.round(s / 3600)} h fa` : `oggi ${hm}`;
  if (days === 1) return `ieri ${hm}`;
  return d.toLocaleDateString("it-IT", { day: "numeric", month: "short", ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) });
}

/** The text Claude gets for one article: the page's text, or the feed's abstract when it can't be read. */
export function articleContext(item: Pick<NewsLine, "title" | "source" | "summary" | "url">, page: { text: string; problem: string | null }): string {
  const head = `Titolo: ${item.title}\nFonte: ${item.source}\nIndirizzo: ${item.url}`;
  if (page.text && !page.problem) return `${head}\n\nTesto dell'articolo:\n${page.text}`;
  return `${head}\n\nNon è stato possibile leggere l'articolo (${page.problem ?? "testo vuoto"}).\nAbstract del feed: ${item.summary || "(nessuno)"}${page.text ? `\n\nQuel poco che si legge nella pagina:\n${page.text}` : ""}`;
}

/** Minutes to read a text, at 200 words a minute (at least 1). */
export function readingMinutes(text: string): number {
  const words = text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  return Math.max(1, Math.round(words / 200));
}
