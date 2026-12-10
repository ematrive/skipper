/**
 * «Notizie» (backend `news/`): categories with their RSS/Atom feeds, the news read from them,
 * what was read and saved, Claude's digests. The digest and the Italian abstract of an article
 * are one-shot tasks of the Assistente (`newsDigest`, `newsArticle`); the text helpers are in
 * `newsText.ts` (tested in scripts/tests/news.test.ts).
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";

export interface NewsFeed {
  id: string;
  name: string;
  url: string;
  lang: string;
  enabled: boolean;
  checkedAt?: string | null;
  okAt?: string | null;
  error?: string | null;
  count?: number;
}

export interface NewsCategory {
  id: string;
  name: string;
  interests: string;
  catalogId?: string | null;
  feeds: NewsFeed[];
}

export interface CatalogCategory {
  id: string;
  group: string;
  name: string;
  hint: string;
  feeds: { name: string; url: string; lang: string }[];
}

export interface NewsItem {
  categoryId: string;
  key: string;
  url: string;
  title: string;
  summary: string;
  source: string;
  published: string;
  read: boolean;
  saved: boolean;
  also: string[];
  /** Claude's score for the category's interests: 0 out of them … 3 not to miss; null: not scored. */
  relevance: number | null;
}

export interface NewsDigest {
  id: string;
  categoryId: string;
  hours: number;
  items: number;
  text: string;
  createdAt: string;
  /** Made by the morning digest. */
  auto: boolean;
}

/** ⋯ → Impostazioni delle Notizie (backend `news::Settings`). */
export interface NewsSettings {
  background: boolean;
  morning: { enabled: boolean; time: string; weekdaysOnly: boolean; categories: string[] };
  ai: AiPrefs;
  /** «Ripulisci con Claude» in the reader: on request, or every article opened. */
  clean: "button" | "auto";
}
export interface AiPrefs {
  enabled: boolean;
  model: string;
  mask: boolean;
}

export interface FeedCandidate {
  url: string;
  title: string;
  count: number;
  newest: string | null;
  lang: string | null;
}

export type NewsSort = "recent" | "relevance";
/** From local midnight: today, since yesterday, the last 7 days; "": always. */
export type NewsPeriod = "" | "today" | "yesterday" | "week";

/** An article page read by Skipper: `text` is simple markdown (paragraphs, `###`, `- `). */
export interface NewsArticle {
  url: string;
  title: string;
  text: string;
  site: string | null;
  problem: string | null;
  /** The text cleaned by Claude, when it was (`text` stays the whole one). */
  cleaned?: NewsCleaned | null;
}
export interface NewsCleaned {
  text: string;
  /** Blocks removed. */
  removed: number;
}

export type NewsShow = "all" | "unread" | "saved";

export interface RefreshReport {
  read: number;
  newItems: number;
  errors: string[];
}

export const newsApi = {
  overview: () => invoke<{ categories: NewsCategory[]; unread: Record<string, number>; fresh: number }>("news_overview"),
  settings: () => invoke<NewsSettings>("news_settings_get"),
  saveSettings: (settings: NewsSettings) => invoke<NewsSettings>("news_settings_set", { settings }),
  aiPrefs: (prefs: AiPrefs) => invoke<void>("news_ai_prefs", { prefs }),
  /** The page was looked at: the number in the sidebar goes. */
  seen: () => invoke<void>("news_seen"),
  digestContext: (category: string, hours: number) => invoke<{ text: string; count: number }>("news_digest_context", { category, hours }),
  rank: (category: string, model: string, mask: boolean) => invoke<number>("news_rank", { category, model, mask }),
  catalog: () => invoke<CatalogCategory[]>("news_catalog"),
  addFromCatalog: (catalogId: string) => invoke<NewsCategory>("news_category_add_catalog", { catalogId }),
  saveCategory: (category: NewsCategory) => invoke<NewsCategory>("news_category_save", { category }),
  deleteCategory: (id: string) => invoke<void>("news_category_delete", { id }),
  reorder: (ids: string[]) => invoke<void>("news_categories_reorder", { ids }),
  /** A feed (its news), or the address of a site: then `candidates`, the feeds found for it. */
  testFeed: (url: string) => invoke<{ title: string; count: number; newest: string | null; sample: string[]; candidates: FeedCandidate[] }>("news_feed_test", { url }),
  refresh: (category: string | null, force: boolean) => invoke<RefreshReport>("news_refresh", { category, force }),
  items: (filter: { category?: string | null; show?: NewsShow; query?: string; sinceHours?: number | null; limit?: number; sort?: NewsSort; period?: NewsPeriod; minRelevance?: number | null; source?: string }) =>
    invoke<NewsItem[]>("news_items", { filter: { show: "all", query: "", sort: "recent", period: "", source: "", ...filter } }),
  /** The outlets of a category (none: of all), the ones with more news first. */
  sources: (category: string | null) => invoke<{ name: string; count: number }[]>("news_sources", { category }),
  mark: (keys: string[], v: { read?: boolean; saved?: boolean }) => invoke<void>("news_mark", { keys, read: v.read ?? null, saved: v.saved ?? null }),
  digests: (category: string) => invoke<NewsDigest[]>("news_digests", { category }),
  saveDigest: (category: string, hours: number, items: number, text: string) => invoke<NewsDigest>("news_digest_save", { category, hours, items, text }),
  deleteDigest: (id: string) => invoke<void>("news_digest_delete", { id }),
  article: (url: string) => invoke<NewsArticle>("news_article", { url }),
  /** «Ripulisci con Claude»: the text without what is not the article, kept for the next time. */
  clean: (url: string, title: string, text: string, model: string, mask: boolean) => invoke<NewsCleaned>("news_article_clean", { url, title, text, model, mask }),
  exportTo: (path: string) => invoke<void>("news_export", { path }),
  importFrom: (path: string) => invoke<{ added: string[]; merged: string[] }>("news_import", { path }),
};

export { ago, articleContext, dayLabel, readingMinutes } from "./newsText";

// ---------- counts pushed by the backend (`news:changed`) ----------

export interface NewsCounts {
  unread: Record<string, number>;
  /** Arrived since the page was last looked at: the number in the sidebar. */
  fresh: number;
}
let counts: NewsCounts = { unread: {}, fresh: 0 };
const countSubs = new Set<() => void>();
let listening = false;
const setCounts = (c: NewsCounts) => {
  counts = c;
  countSubs.forEach((f) => f());
};
function startCounts() {
  if (listening) return;
  listening = true;
  void listen<NewsCounts>("news:changed", (e) => setCounts(e.payload)).catch(() => {});
  void newsApi
    .overview()
    .then((o) => setCounts({ unread: o.unread, fresh: o.fresh }))
    .catch(() => {});
}
export function useNewsCounts(): NewsCounts {
  startCounts();
  return useSyncExternalStore(
    (f) => (countSubs.add(f), () => void countSubs.delete(f)),
    () => counts,
  );
}
export const onNewsCounts = (f: (c: NewsCounts) => void) => {
  startCounts();
  const g = () => f(counts);
  countSubs.add(g);
  return () => void countSubs.delete(g);
};

// ---------- «open this» from elsewhere (Home, the morning card) ----------

export interface NewsOpen {
  /** A category to select ("" = Tutte). */
  category?: string;
  /** A news to open in the reader. */
  item?: NewsItem;
  /** Show the digests (the latest of the category). */
  digest?: boolean;
}
let pending: NewsOpen | null = null;
const openSubs = new Set<() => void>();
/** Asks the Notizie page to show something; call `openTool("news")` too. */
export function requestNewsOpen(r: NewsOpen) {
  pending = r;
  openSubs.forEach((f) => f());
}
export function takeNewsOpen(): NewsOpen | null {
  const r = pending;
  pending = null;
  return r;
}
export const onNewsOpen = (f: () => void) => (openSubs.add(f), () => void openSubs.delete(f));
