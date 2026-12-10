/**
 * «Notizie» in the Home: the first news to read of every category (the most relevant first when
 * Claude scored them), how many arrived since the page was looked at, and today's digest. Only
 * the database: nothing is read from the web here. Hidden without categories.
 */
import { Flame, Newspaper, Sun } from "lucide-react";
import { useEffect, useState } from "react";
import { ago, newsApi, onNewsCounts, requestNewsOpen, useNewsCounts, type NewsDigest, type NewsItem } from "../../lib/news";
import { openTool } from "../../lib/nav";

const SHOWN = 5;

export function NewsCard() {
  const [items, setItems] = useState<NewsItem[] | null>(null);
  const [cats, setCats] = useState<{ id: string; name: string }[]>([]);
  const [today, setToday] = useState<NewsDigest | null>(null);
  const { fresh } = useNewsCounts();

  useEffect(() => {
    let alive = true;
    const load = async () => {
      const o = await newsApi.overview();
      if (!alive) return;
      setCats(o.categories.map((c) => ({ id: c.id, name: c.name })));
      if (!o.categories.length) return setItems([]);
      const list = await newsApi.items({ show: "unread", limit: 40 });
      // The most relevant first (not scored counts as normal), the ones out of the interests out.
      const ranked = list
        .filter((i) => i.relevance !== 0)
        .map((i, n) => ({ i, n }))
        .sort((a, b) => (b.i.relevance ?? 1) - (a.i.relevance ?? 1) || a.n - b.n)
        .map((x) => x.i);
      const start = new Date();
      start.setHours(0, 0, 0, 0);
      const digests = (await Promise.all(o.categories.map((c) => newsApi.digests(c.id).catch(() => [] as NewsDigest[])))).flat();
      const latest = digests.filter((d) => new Date(d.createdAt) >= start).sort((a, b) => b.createdAt.localeCompare(a.createdAt))[0] ?? null;
      if (!alive) return;
      setItems(ranked.slice(0, SHOWN));
      setToday(latest);
    };
    void load().catch(() => {});
    const off = onNewsCounts(() => void load().catch(() => {}));
    return () => {
      alive = false;
      off();
    };
  }, []);

  if (!cats.length || !items) return null;
  const open = (r: Parameters<typeof requestNewsOpen>[0]) => {
    requestNewsOpen(r);
    openTool("news");
  };
  const catName = (id: string) => cats.find((c) => c.id === id)?.name ?? "";
  return (
    <section className="rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900" data-home-news>
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:border-zinc-800">
        <Newspaper className="size-3.5" />
        <button className="hover:underline" onClick={() => open({})}>
          Notizie
        </button>
        {fresh > 0 && <span className="rounded-full bg-sky-600 px-1.5 text-[10px] text-white normal-case">{fresh > 99 ? "99+" : fresh} nuove</span>}
        <div className="flex-1" />
        {today && (
          <button className="flex items-center gap-1 font-medium text-amber-600 normal-case hover:underline" onClick={() => open({ category: today.categoryId, digest: true })}>
            <Sun className="size-3.5" /> Specchietto di oggi · {catName(today.categoryId)}
          </button>
        )}
      </header>
      {items.length ? (
        <ul className="p-1">
          {items.map((i) => (
            <li key={`${i.categoryId}:${i.key}`}>
              <button className="flex w-full items-baseline gap-2 rounded px-2 py-1 text-left hover:bg-zinc-50 dark:hover:bg-zinc-800/40" onClick={() => open({ category: i.categoryId, item: i })}>
                <span className="min-w-0 flex-1 truncate">
                  {(i.relevance ?? 0) >= 2 && <Flame className="mr-1 inline size-3.5 align-[-2px] text-violet-500" />}
                  {i.title}
                </span>
                <span className="shrink-0 text-xs text-zinc-500">
                  {i.source} · {ago(i.published)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="px-3 py-2 text-sm text-zinc-500">Niente da leggere: sei in pari.</p>
      )}
    </section>
  );
}
