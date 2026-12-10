/**
 * «Notizie»: the news of the categories the user follows, read from RSS/Atom feeds by the
 * backend (`news/`). Categories as tabs, the list in the middle (to read, saved, search), the
 * digests of Claude on the right. Titles and abstracts stay in their language; what Claude
 * writes (digest, «Riassumi in italiano») is in Italian. Nothing goes to the team.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { ArrowUp, Check, CheckCheck, Copy, Download, Flame, Loader2, MoreHorizontal, Newspaper, PanelRightClose, PanelRightOpen, Plus, RefreshCw, Search, Settings2, Sparkles, Square, Star, Sun, Trash2, TriangleAlert, X } from "lucide-react";
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { aiAsk, aiConsent, isCancel, type AiRun } from "../../lib/ai";
import { useActive } from "../../lib/active";
import { errMsg } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog } from "../../lib/dialog";
import { Modal } from "../../lib/Modal";
import { ago, dayLabel, newsApi, onNewsCounts, onNewsOpen, takeNewsOpen, type CatalogCategory, type NewsCategory, type NewsDigest, type NewsFeed, type NewsItem, type NewsSettings, type NewsShow, type NewsSort, type NewsPeriod, type FeedCandidate } from "../../lib/news";
import { getSettings, useSettings } from "../../lib/settings";
import { notify } from "../../lib/notify";
import { HelpButton } from "../help/HelpButton";
import { Markdown } from "../help/Markdown";
import { clipboardWrite } from "../terminal/TerminalPane";
import { SourcePicker } from "./SourcePicker";
import { ArticlePanel, askAssistant, FullButton } from "./ArticlePanel";
import { ReadingControls, useReading, useRoom } from "./reading";

/** The feeds are read again every so often while the page is shown. */
const REFRESH_MS = 15 * 60_000;
const FILE_FILTER = [{ name: "Categorie delle Notizie di Skipper", extensions: ["json"] }];
const md = { image: () => undefined, link: (h: string) => void (/^https?:/.test(h) && openUrl(h)) };

const load = <T,>(k: string, def: T): T => {
  try {
    const v = localStorage.getItem(`news:${k}`);
    return v === null ? def : (JSON.parse(v) as T);
  } catch {
    return def;
  }
};
const keep = (k: string, v: unknown) => {
  try {
    localStorage.setItem(`news:${k}`, JSON.stringify(v));
  } catch {
    /* storage unavailable */
  }
};

export function NewsView() {
  const active = useActive();
  const [cats, setCats] = useState<NewsCategory[] | null>(null);
  const [unread, setUnread] = useState<Record<string, number>>({});
  const [sel, setSelRaw] = useState<string>(() => load("category", ""));
  const [show, setShowRaw] = useState<NewsShow>(() => load("show", "all"));
  const [sort, setSortRaw] = useState<NewsSort>(() => load("sort", "recent"));
  const [ranking, setRanking] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // News arrived meanwhile (background reading): told, not slipped into the list being read.
  const [newer, setNewer] = useState(0);
  const { aiEnabled } = useSettings();
  // With the Assistente off the menu is hidden: the list is by date, whatever was chosen.
  const sortBy: NewsSort = aiEnabled ? sort : "recent";
  // Filters: the period and «In evidenza» stay; the outlet is of the category, and goes with it.
  const [period, setPeriodRaw] = useState<NewsPeriod>(() => load("period", ""));
  const [hot, setHotRaw] = useState<boolean>(() => load("hot", false));
  const [source, setSource] = useState("");
  const [sources, setSources] = useState<{ name: string; count: number }[]>([]);
  const minRelevance = hot && aiEnabled ? 2 : null;
  const [q, setQ] = useState("");
  const [items, setItems] = useState<NewsItem[]>([]);
  const [refreshing, setRefreshing] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const [side, setSideRaw] = useState<boolean>(() => load("side", true));
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [editing, setEditing] = useState<NewsCategory | null>(null);
  const [catalogOpen, setCatalogOpen] = useState(false);
  // The news open in the reader; `summarize` changes to start «Riassumi in italiano» there.
  const [reading, setReading] = useState<NewsItem | null>(null);
  const [summarizeAsk, setSummarizeAsk] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const pane = usePaneSize("newsDigest", { def: 420, min: 300, max: 900, edge: "start" });

  const setSel = (v: string) => (setSelRaw(v), keep("category", v));
  const setShow = (v: NewsShow) => (setShowRaw(v), keep("show", v));
  const setSort = (v: NewsSort) => (setSortRaw(v), keep("sort", v));
  const setPeriod = (v: NewsPeriod) => (setPeriodRaw(v), keep("period", v));
  const setHot = (v: boolean) => (setHotRaw(v), keep("hot", v));
  const clearFilters = () => (setPeriod(""), setHot(false), setSource(""));
  // Narrow (side by side, small window): the digests take the place of the list, closed at first.
  const [width, setWidth] = useState(1200);
  const [sideNarrow, setSideNarrow] = useState(false);
  const ro = useRef<ResizeObserver | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const measure = useCallback((el: HTMLDivElement | null) => {
    ro.current?.disconnect();
    bodyRef.current = el;
    if (!el) return;
    ro.current = new ResizeObserver(([e]) => setWidth(e.contentRect.width));
    ro.current.observe(el);
  }, []);
  const narrow = width < 800;
  const sideOpen = narrow ? sideNarrow : side;
  const setSide = (v: boolean) => (narrow ? setSideNarrow(v) : (setSideRaw(v), keep("side", v)));

  const current = cats?.find((c) => c.id === sel) ?? null;
  // Reader or digests over the whole page (the list hidden); not in a narrow window, already whole.
  // Off when the panel closes, or when there is nothing to show (no news open and «Tutte»).
  const [fullRaw, setFull] = useState(false);
  const fullOk = sideOpen && !narrow && !!(reading || current);
  const full = fullRaw && fullOk;
  const fullCtl = narrow ? null : { on: full, toggle: () => setFull(!full) };
  useEffect(() => {
    if (!fullOk) setFull(false);
  }, [fullOk]);
  // Esc goes back to the list: on the window, since on the Mac a click does not focus a button and
  // the focus is often on the body; not when it is in a dialog, the chat or another view.
  useEffect(() => {
    if (!full) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const t = e.target as Node | null;
      if (t && t !== document.body && !bodyRef.current?.contains(t)) return;
      e.preventDefault();
      setFull(false);
      setTimeout(() => listRef.current?.focus());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full]);
  // A category deleted (or another Mac's choice): back to «Tutte».
  useEffect(() => {
    if (cats && sel && !cats.some((c) => c.id === sel)) setSel("");
  }, [cats, sel]);

  const reloadOverview = useCallback(async () => {
    const o = await newsApi.overview();
    setCats(o.categories);
    setUnread(o.unread);
    return o.categories;
  }, []);

  // The list: the last query wins (typing in the search sends one per key).
  const seq = useRef(0);
  const reloadItems = useCallback(async () => {
    const n = ++seq.current;
    try {
      const list = await newsApi.items({ category: sel || null, show, query: q, limit: 400, sort: sortBy, period, minRelevance, source });
      if (n === seq.current) (setItems(list), setNewer(0));
    } catch (e) {
      notify(errMsg(e), "err");
    }
  }, [sel, show, q, sortBy, period, minRelevance, source]);
  // The outlets of the category, for its menu (again after each reading of the feeds).
  const reloadSources = useCallback(() => void newsApi.sources(sel || null).then(setSources, () => {}), [sel]);
  useEffect(() => {
    setSource("");
    reloadSources();
  }, [reloadSources]);
  useEffect(() => {
    void reloadItems();
  }, [reloadItems]);
  // For what ends later (Claude's scores): the list with the filters of now, not of when it started
  // («Per rilevanza» chosen, then the list reloaded still «Più recenti» once Claude was done).
  const reloadRef = useRef(reloadItems);
  reloadRef.current = reloadItems;

  const busyRef = useRef(false);
  const refresh = useCallback(
    async (force: boolean, category: string | null = null) => {
      setRefreshing(true);
      busyRef.current = true;
      try {
        const r = await newsApi.refresh(category, force);
        setErrors(r.errors);
        if (force && r.newItems) notify(r.newItems === 1 ? "1 notizia nuova" : `${r.newItems} notizie nuove`, "info");
      } catch (e) {
        notify(errMsg(e), "err");
      } finally {
        setRefreshing(false);
        await reloadOverview().catch(() => {});
        reloadSources();
        await reloadItems();
        busyRef.current = false;
      }
    },
    [reloadOverview, reloadItems, reloadSources],
  );

  // Shown: categories, then the feeds not read in the last minutes, and again every 15 minutes.
  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;
  useEffect(() => {
    if (!active) return;
    void reloadOverview().then((c) => {
      if (c.length) void refreshRef.current(false);
    });
    const t = window.setInterval(() => void refreshRef.current(false), REFRESH_MS);
    return () => window.clearInterval(t);
  }, [active, reloadOverview]);

  // Looked at: the number in the sidebar goes (also for what arrives while the page is shown).
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const filterRef = useRef({ sel, show, q, sort: sortBy, period, minRelevance, source });
  filterRef.current = { sel, show, q, sort: sortBy, period, minRelevance, source };
  useEffect(() => {
    if (!active) return;
    void newsApi.seen().catch(() => {});
    return onNewsCounts((c) => {
      setUnread(c.unread);
      if (c.fresh > 0) void newsApi.seen().catch(() => {});
      // New news for this list: «N nuove» above it (not while the page itself reloads it).
      if (busyRef.current) return;
      const f = filterRef.current;
      void newsApi.items({ category: f.sel || null, show: f.show, query: f.q, limit: 400, sort: f.sort, period: f.period, minRelevance: f.minRelevance, source: f.source }).then((list) => {
        const have = new Set(itemsRef.current.map((i) => `${i.categoryId}:${i.key}`));
        setNewer(list.filter((i) => !have.has(`${i.categoryId}:${i.key}`)).length);
      });
    });
  }, [active]);

  // Asked from the Home or the morning card: a category, a news in the reader, the digests.
  useEffect(() => {
    const apply = () => {
      const r = takeNewsOpen();
      if (!r) return;
      if (r.category !== undefined) setSel(r.category);
      if (r.item) read(r.item);
      else if (r.digest) (setReading(null), setSide(true));
    };
    apply();
    return onNewsOpen(apply);
  });

  const mark = async (keys: string[], v: { read?: boolean; saved?: boolean }) => {
    if (!keys.length) return;
    setItems((list) => list.map((i) => (keys.includes(i.key) ? { ...i, ...v } : i)));
    try {
      await newsApi.mark(keys, v);
      if (v.read !== undefined) setUnread((await newsApi.overview()).unread);
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };

  const openItem = (i: NewsItem) => {
    void openUrl(i.url).catch((e) => notify(errMsg(e), "err"));
    if (!i.read) void mark([i.key], { read: true });
  };

  /** Opens the news in the reader (with Claude's abstract started when `summarize`). */
  const read = (i: NewsItem, summarize = false) => {
    setReading({ ...i, read: true });
    if (summarize) setSummarizeAsk(Date.now());
    if (!sideOpen) setSide(true);
    if (!i.read) void mark([i.key], { read: true });
  };
  const readingKey = reading ? `${reading.categoryId}:${reading.key}` : "";
  // The reader follows what changes in the list (saved, read).
  useEffect(() => {
    if (!reading) return;
    const now = items.find((x) => x.categoryId === reading.categoryId && x.key === reading.key);
    if (now && now.saved !== reading.saved) setReading({ ...reading, saved: now.saved });
  }, [items]);

  // ↑/↓ in the list: the previous or next news in the reader.
  const step = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    if (!items.length) return;
    e.preventDefault();
    const at = items.findIndex((x) => `${x.categoryId}:${x.key}` === readingKey);
    const next = items[Math.max(0, Math.min(items.length - 1, at < 0 ? 0 : at + (e.key === "ArrowDown" ? 1 : -1)))];
    read(next);
    listRef.current?.querySelector(`[data-news="${CSS.escape(`${next.categoryId}:${next.key}`)}"]`)?.scrollIntoView({ block: "nearest" });
  };

  const itemMenu = (e: React.MouseEvent, i: NewsItem) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Leggi qui", onClick: () => read(i) },
        { label: "Apri nel browser", hint: "⌘clic", onClick: () => openItem(i) },
        { label: "Riassumi in italiano", hint: "Claude legge l'articolo e lo riassume in italiano", onClick: () => read(i, true) },
        { label: "Chiedi all'Assistente…", onClick: () => askAssistant(i) },
        "sep",
        { label: i.read ? "Segna da leggere" : "Segna come letta", onClick: () => void mark([i.key], { read: !i.read }) },
        { label: i.saved ? "Togli dalle salvate" : "Salva", onClick: () => void mark([i.key], { saved: !i.saved }) },
        { label: "Copia il link", onClick: () => void clipboardWrite(i.url).then(() => notify("Link copiato", "ok")) },
      ],
    });
  };

  /** «Per rilevanza»: Claude scores the news not scored yet of the category (or of all those with
   * interests). `auto`: by itself, for the news just arrived: no message when it went well. */
  const rankingRef = useRef(false);
  const rankNow = async (auto = false) => {
    const targets = (cats ?? []).filter((c) => (!sel || c.id === sel) && c.interests.trim());
    if (!targets.length) return auto || notify("Scrivi in «Fonti» cosa ti interessa: Claude ordina le notizie secondo quello", "warn");
    // One run at a time (chosen «Per rilevanza», the automatic one would start too).
    if (rankingRef.current) return;
    rankingRef.current = true;
    if (!(auto ? getSettings().aiConsent : await aiConsent())) return void (rankingRef.current = false);
    const st = getSettings();
    setRanking(true);
    try {
      let n = 0;
      for (const c of targets) n += await newsApi.rank(c.id, st.aiModel, st.aiMask);
      if (n && !auto) notify(n === 1 ? "Claude ha valutato 1 notizia" : `Claude ha valutato ${n} notizie`, "ok");
      await reloadRef.current();
    } catch (e) {
      // By itself: said once, then no more tries until «Per rilevanza» is chosen again.
      if (auto) autoOff.current = true;
      notify(errMsg(e), "err");
    } finally {
      rankingRef.current = false;
      setRanking(false);
    }
  };
  const autoOff = useRef(false);
  const chooseSort = (v: NewsSort) => {
    setSort(v);
    autoOff.current = false;
    if (v === "relevance") void rankNow();
  };
  // Scored by Claude: the last 48 hours of the categories with «Cosa ti interessa».
  const withInterests = new Set((cats ?? []).filter((c) => c.interests.trim()).map((c) => c.id));
  const unscored = sortBy === "relevance" ? items.filter((i) => i.relevance === null && withInterests.has(i.categoryId) && Date.now() - new Date(i.published).getTime() < 48 * 3600_000).length : 0;
  // The news not scored yet, scored by themselves while the list is «Per rilevanza»: on the
  // category just opened, then for those arriving (at most once a minute per category).
  const lastAuto = useRef(new Map<string, number>());
  useEffect(() => {
    if (!active || sortBy !== "relevance" || !unscored || ranking || rankingRef.current || autoOff.current || Date.now() - (lastAuto.current.get(sel) ?? 0) < 60_000) return;
    lastAuto.current.set(sel, Date.now());
    void rankNow(true);
  }, [active, sortBy, unscored, ranking, sel]);
  // «Per rilevanza» on a category without «Cosa ti interessa» (or «Tutte» with none): Claude has
  // nothing to score against, the list stays by date; said above the list.
  const noInterests = sortBy === "relevance" && !!cats?.length && (current ? !current.interests.trim() : !withInterests.size);

  const moveCategory = async (id: string, by: -1 | 1) => {
    if (!cats) return;
    const i = cats.findIndex((c) => c.id === id);
    const j = i + by;
    if (i < 0 || j < 0 || j >= cats.length) return;
    const next = [...cats];
    [next[i], next[j]] = [next[j], next[i]];
    setCats(next);
    await newsApi.reorder(next.map((c) => c.id)).catch((e) => notify(errMsg(e), "err"));
  };

  const removeCategory = async (c: NewsCategory) => {
    if (!(await confirmDialog({ title: `Eliminare «${c.name}»?`, body: "Spariscono la categoria, le sue fonti, le notizie (anche quelle salvate) e gli specchietti.", confirmLabel: "Elimina", danger: true }))) return;
    try {
      await newsApi.deleteCategory(c.id);
      setEditing(null);
      await reloadOverview();
      await reloadItems();
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };

  const tabMenu = (e: React.MouseEvent, c: NewsCategory) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Fonti e interessi…", onClick: () => setEditing(c) },
        { label: "Aggiorna questa categoria", onClick: () => void refresh(true, c.id) },
        { label: "Segna tutte come lette", onClick: () => void newsApi.items({ category: c.id, show: "unread", limit: 1000 }).then((l) => mark(l.map((x) => x.key), { read: true })) },
        "sep",
        { label: "Sposta a sinistra", disabled: cats?.[0]?.id === c.id, onClick: () => void moveCategory(c.id, -1) },
        { label: "Sposta a destra", disabled: cats?.[cats.length - 1]?.id === c.id, onClick: () => void moveCategory(c.id, 1) },
        "sep",
        { label: "Elimina…", onClick: () => void removeCategory(c) },
      ],
    });
  };

  const moreMenu = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    setMenu({
      x: r.left,
      y: r.bottom + 4,
      items: [
        { label: "Aggiungi dal catalogo…", onClick: () => setCatalogOpen(true) },
        { label: "Nuova categoria vuota…", onClick: () => setEditing({ id: "", name: "", interests: "", feeds: [] }) },
        "sep",
        { label: "Impostazioni delle Notizie…", hint: "lettura in background, specchietto del mattino", onClick: () => setSettingsOpen(true) },
        "sep",
        { label: "Esporta le categorie…", disabled: !cats?.length, onClick: () => void exportCategories() },
        { label: "Importa categorie…", onClick: () => void importCategories() },
      ],
    });
  };

  const exportCategories = async () => {
    const path = await saveDialog({ title: "Esporta le categorie delle Notizie", defaultPath: "notizie.skipper-news.json", filters: FILE_FILTER });
    if (!path) return;
    try {
      await newsApi.exportTo(path);
      notify("Categorie esportate", "ok");
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };

  const importCategories = async () => {
    const path = await openDialog({ title: "Importa categorie delle Notizie", multiple: false, filters: FILE_FILTER });
    if (!path || Array.isArray(path)) return;
    try {
      const r = await newsApi.importFrom(path);
      const parts = [r.added.length && `aggiunte: ${r.added.join(", ")}`, r.merged.length && `fonti unite a: ${r.merged.join(", ")}`].filter(Boolean);
      notify(parts.length ? `Categorie importate (${parts.join("; ")})` : "Nessuna categoria nel file", parts.length ? "ok" : "warn");
      await reloadOverview();
      void refresh(false);
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };

  const added = async (c: NewsCategory) => {
    await reloadOverview();
    setSel(c.id);
    void refresh(false, c.id);
  };

  const totalUnread = Object.values(unread).reduce((a, b) => a + b, 0);
  const sidePanel = reading ? (
    <ArticlePanel
      item={reading}
      summarize={summarizeAsk}
      narrow={narrow}
      full={fullCtl}
      onClose={() => (setReading(null), narrow && setSide(false), listRef.current?.focus())}
      onSave={() => (setReading({ ...reading, saved: !reading.saved }), void mark([reading.key], { saved: !reading.saved }))}
    />
  ) : (
    <DigestPanel cat={current} full={fullCtl} />
  );
  const shownUnread = items.filter((i) => !i.read).map((i) => i.key);
  const catName = (id: string) => cats?.find((c) => c.id === id)?.name ?? "";

  if (cats && !cats.length) {
    return (
      <div className="flex h-full flex-col">
        <Header refreshing={false} onRefresh={undefined} onMore={moreMenu} side={null} />
        <div className="min-h-0 flex-1 overflow-y-auto p-6">
          <div className="max-w-3xl">
            <h2 className="text-lg font-semibold">Scegli gli argomenti da seguire</h2>
            <p className="mt-1 mb-4 text-sm text-zinc-500">
              Ogni categoria raccoglie le notizie di alcune testate e blog (feed RSS), in italiano e in inglese. Puoi cambiare le fonti, aggiungerne di tue e scrivere cosa ti interessa: Claude ne tiene conto negli specchietti.
            </p>
            <CatalogPicker cats={cats} onAdded={added} />
            <button className="btn mt-4" onClick={() => setEditing({ id: "", name: "", interests: "", feeds: [] })}>
              <Plus className="size-4" /> Crea una categoria con le tue fonti
            </button>
          </div>
        </div>
        {editing && <CategoryEditor cat={editing} onClose={() => setEditing(null)} onSaved={(c) => (setEditing(null), void added(c))} onDelete={removeCategory} />}
        {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <Header refreshing={refreshing} onRefresh={() => void refresh(true, sel || null)} onMore={moreMenu} side={{ open: sideOpen, toggle: () => setSide(!sideOpen) }} />
      {/* Categories */}
      <div className="flex items-center gap-1 overflow-x-auto border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <Tab label="Tutte" count={totalUnread} active={!sel} onClick={() => setSel("")} />
        {cats?.map((c) => (
          <Tab key={c.id} label={c.name} count={unread[c.id] ?? 0} active={sel === c.id} warn={c.feeds.some((f) => f.enabled && f.error)} onClick={() => setSel(c.id)} onContextMenu={(e) => tabMenu(e, c)} />
        ))}
        <button className="shrink-0 rounded-md p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Aggiungi una categoria dal catalogo" onClick={() => setCatalogOpen(true)}>
          <Plus className="size-4" />
        </button>
      </div>
      <div ref={measure} className="flex min-h-0 flex-1">
        <div className={`min-w-0 flex-1 flex-col ${(narrow && sideOpen) || full ? "hidden" : "flex"}`}>
          {/* Filters */}
          <div className="bar flex flex-wrap items-center gap-2 px-3 py-2">
            <div className="relative min-w-48 flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-zinc-400" />
              <input className="field pl-7 text-xs" placeholder="Cerca nei titoli, negli abstract e nelle fonti…" value={q} onChange={(e) => setQ(e.target.value)} />
            </div>
            <div className="flex h-7 shrink-0 overflow-hidden rounded-md border border-zinc-300 text-xs font-medium dark:border-zinc-700">
              {(
                [
                  ["all", "Tutte"],
                  ["unread", "Da leggere"],
                  ["saved", "Salvate"],
                ] as [NewsShow, string][]
              ).map(([v, l]) => (
                <button key={v} className={`px-2.5 ${show === v ? "bg-sky-600 text-white" : "bg-white hover:bg-zinc-100 dark:bg-zinc-900 dark:hover:bg-zinc-800"}`} onClick={() => setShow(v)}>
                  {l}
                </button>
              ))}
            </div>
            <button className="btn" disabled={!shownUnread.length} title="Segna come lette le notizie dell'elenco" onClick={() => void mark(shownUnread, { read: true })}>
              <CheckCheck className="size-3.5" /> Segna lette
            </button>
            {aiEnabled && (
              <select className="field w-auto text-xs" value={sort} disabled={ranking} title="Per rilevanza: Claude valuta le notizie secondo «Cosa ti interessa»" onChange={(e) => chooseSort(e.target.value as NewsSort)}>
                <option value="recent">Più recenti</option>
                <option value="relevance">Per rilevanza</option>
              </select>
            )}
            <select className={`field w-auto text-xs ${period ? "border-sky-500 text-sky-700 dark:text-sky-300" : ""}`} value={period} title="Periodo, dalla mezzanotte" onChange={(e) => setPeriod(e.target.value as NewsPeriod)} data-news-period>
              <option value="">Sempre</option>
              <option value="today">Oggi</option>
              <option value="yesterday">Da ieri</option>
              <option value="week">Ultimi 7 giorni</option>
            </select>
            {(sources.length > 1 || source) && <SourcePicker sources={sources} value={source} onChange={setSource} />}
            {aiEnabled && (hot || (current ? !!current.interests.trim() : withInterests.size > 0)) && (
              <button
                className={`btn ${hot ? "border-violet-500 bg-violet-600 text-white hover:bg-violet-700" : ""}`}
                title="Solo le notizie da non perdere e interessanti, secondo Claude"
                aria-pressed={hot}
                onClick={() => setHot(!hot)}
              >
                <Flame className={`size-3.5 ${hot ? "" : "text-violet-500"}`} /> In evidenza
              </button>
            )}
            {current && (
              <button className="btn" title="Fonti e cosa ti interessa" onClick={() => setEditing(current)}>
                <Settings2 className="size-3.5" /> Fonti
              </button>
            )}
          </div>
          {noInterests && (
            <div className="mx-3 mb-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-zinc-500" data-news-no-interests>
              <Sparkles className="size-3.5 text-violet-500" />
              {current ? `«${current.name}» non ha «Cosa ti interessa»: le notizie restano in ordine di data.` : "Nessuna categoria ha «Cosa ti interessa»: le notizie restano in ordine di data."}
              {current && (
                <button className="text-violet-600 hover:underline" onClick={() => setEditing(current)}>
                  Scrivi cosa ti interessa
                </button>
              )}
            </div>
          )}
          {(ranking || (sortBy === "relevance" && unscored > 0) || newer > 0) && (
            <div className="mx-3 mb-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-zinc-500">
              {ranking ? (
                <span className="flex items-center gap-1.5 text-violet-600">
                  <Loader2 className="size-3.5 animate-spin" /> Claude valuta le notizie secondo quello che ti interessa…
                </span>
              ) : (
                sortBy === "relevance" &&
                unscored > 0 && (
                  <button className="flex items-center gap-1.5 text-violet-600 hover:underline" onClick={() => void rankNow()}>
                    <Sparkles className="size-3.5" /> {unscored === 1 ? "1 notizia da valutare" : `${unscored} notizie da valutare`}
                  </button>
                )
              )}
              {newer > 0 && (
                <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={() => void reloadItems().then(() => listRef.current?.scrollTo({ top: 0 }))}>
                  <ArrowUp className="size-3.5" /> {newer === 1 ? "1 nuova" : `${newer} nuove`} · mostra
                </button>
              )}
            </div>
          )}
          {errors.length > 0 && (
            <div className="mx-3 mb-2 flex items-start gap-2 rounded-md border border-amber-300 bg-amber-50 px-3 py-1.5 text-xs text-amber-800 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-300">
              <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
              <span className="min-w-0 flex-1" title={errors.join("\n")}>
                {errors.length === 1 ? "Una fonte non si legge" : `${errors.length} fonti non si leggono`}: {errors.slice(0, 2).join(" · ")}
                {errors.length > 2 ? " …" : ""}
              </span>
              <button className="shrink-0 opacity-60 hover:opacity-100" onClick={() => setErrors([])}>
                <X className="size-3.5" />
              </button>
            </div>
          )}
          {/* News */}
          <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto outline-none" tabIndex={0} onKeyDown={step}>
            {items.map((i, n) => (
              <Fragment key={`${i.categoryId}:${i.key}`}>
              {sortBy === "relevance" && (n === 0 || dayLabel(items[n - 1].published) !== dayLabel(i.published)) && (
                <div className="sticky top-0 z-10 border-b border-zinc-200 bg-zinc-50/95 px-3 py-1 text-xs font-semibold text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/95" data-news-day>
                  {dayLabel(i.published)}
                </div>
              )}
              <div
                data-news={`${i.categoryId}:${i.key}`}
                className={`group flex scroll-mt-7 cursor-pointer gap-2 border-b border-zinc-100 px-3 py-2 dark:border-zinc-800/60 ${readingKey === `${i.categoryId}:${i.key}` && sideOpen ? "bg-sky-50 dark:bg-sky-950/40" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/40"}`}
                onClick={(e) => (e.metaKey || e.ctrlKey ? openItem(i) : read(i))}
                onContextMenu={(e) => itemMenu(e, i)}
                title={`${i.url}\n⌘clic: apri nel browser`}
              >
                <span className={`mt-1.5 size-2 shrink-0 rounded-full ${i.read ? "" : "bg-sky-500"}`} />
                <div className="min-w-0 flex-1">
                  <div className={`text-sm ${i.read ? "text-zinc-600 dark:text-zinc-400" : "font-semibold"}`}>
                    {(i.relevance ?? 0) >= 2 && <Flame className={`mr-1 inline size-3.5 align-[-2px] ${i.relevance === 3 ? "text-violet-600" : "text-violet-400"}`} aria-label={i.relevance === 3 ? "Da non perdere" : "Interessante"} />}
                    {i.title}
                  </div>
                  <div className="mt-0.5 truncate text-xs text-zinc-500">
                    {[i.source, ago(i.published), !sel && catName(i.categoryId), i.also.length ? `anche su ${i.also.join(", ")}` : "", i.relevance === 0 && "fuori dai tuoi interessi"].filter(Boolean).join(" · ")}
                  </div>
                  {i.summary && <div className="mt-0.5 line-clamp-2 text-xs text-zinc-500">{i.summary}</div>}
                </div>
                <div className="flex shrink-0 items-start gap-0.5">
                  <button
                    className="rounded p-1 text-zinc-400 opacity-0 group-hover:opacity-100 hover:bg-zinc-200 hover:text-violet-600 dark:hover:bg-zinc-700"
                    title="Riassumi in italiano (Claude legge l'articolo)"
                    onClick={(e) => (e.stopPropagation(), read(i, true))}
                  >
                    <Sparkles className="size-3.5" />
                  </button>
                  <button
                    className={`rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700 ${i.saved ? "text-amber-500" : "text-zinc-400 opacity-0 group-hover:opacity-100"}`}
                    title={i.saved ? "Togli dalle salvate" : "Salva (resta oltre i 30 giorni)"}
                    onClick={(e) => (e.stopPropagation(), void mark([i.key], { saved: !i.saved }))}
                  >
                    <Star className={`size-3.5 ${i.saved ? "fill-current" : ""}`} />
                  </button>
                </div>
              </div>
              </Fragment>
            ))}
            {cats && !items.length && (period || source || minRelevance) && (
              <p className="p-6 text-sm text-zinc-500">
                Nessuna notizia con questi filtri.{" "}
                <button className="text-sky-600 hover:underline" onClick={clearFilters}>
                  Togli i filtri
                </button>
              </p>
            )}
            {cats && !items.length && !(period || source || minRelevance) && (
              <p className="p-6 text-sm text-zinc-500">
                {q.trim()
                  ? "Nessuna notizia trovata."
                  : show === "unread"
                    ? "Niente da leggere: sei in pari."
                    : show === "saved"
                      ? "Nessuna notizia salvata: la stella ☆ accanto a una notizia la tiene anche dopo 30 giorni."
                      : refreshing
                        ? "Leggo le fonti…"
                        : "Ancora nessuna notizia: ↻ rilegge le fonti."}
              </p>
            )}
          </div>
        </div>
        {sideOpen &&
          (narrow || full ? (
            <div className="flex min-w-0 flex-1 flex-col">{sidePanel}</div>
          ) : (
            <div className="relative flex shrink-0 flex-col border-l border-zinc-200 dark:border-zinc-800" style={{ width: Math.min(pane.size, Math.round(width / 2)) }}>
              {pane.handle}
              {sidePanel}
            </div>
          ))}
      </div>
      {editing && <CategoryEditor cat={editing} onClose={() => setEditing(null)} onSaved={(c) => (setEditing(null), void (editing.id ? refresh(false, c.id) : added(c)))} onDelete={removeCategory} />}
      {catalogOpen && (
        <Modal title="Aggiungi categorie" wide help="notizie#categorie-e-fonti" onClose={() => setCatalogOpen(false)} footer={<button className="btn" onClick={() => setCatalogOpen(false)}>Chiudi</button>}>
          <CatalogPicker cats={cats ?? []} onAdded={added} />
          <button className="btn mt-4" onClick={() => (setCatalogOpen(false), setEditing({ id: "", name: "", interests: "", feeds: [] }))}>
            <Plus className="size-4" /> Crea una categoria con le tue fonti
          </button>
        </Modal>
      )}
      {settingsOpen && <SettingsModal cats={cats ?? []} onClose={() => setSettingsOpen(false)} />}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

function Header({ refreshing, onRefresh, onMore, side }: { refreshing: boolean; onRefresh?: () => void; onMore: (e: React.MouseEvent) => void; side: { open: boolean; toggle: () => void } | null }) {
  return (
    <header className="bar flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
      <h1 className="flex items-center gap-2 font-semibold">
        <Newspaper className="size-4 text-sky-600" /> Notizie
      </h1>
      <div className="flex-1" />
      {onRefresh && (
        <button className="btn" disabled={refreshing} title="Rileggi le fonti adesso" onClick={onRefresh}>
          <RefreshCw className={`size-3.5 ${refreshing ? "animate-spin" : ""}`} /> Aggiorna
        </button>
      )}
      <button className="btn px-2" title="Categorie: aggiungi, esporta, importa" onClick={onMore}>
        <MoreHorizontal className="size-3.5" />
      </button>
      {side && (
        <button className="btn px-2" title={side.open ? "Nascondi il pannello (lettore e specchietti)" : "Mostra gli specchietti di Claude"} onClick={side.toggle}>
          {side.open ? <PanelRightClose className="size-3.5" /> : <PanelRightOpen className="size-3.5" />}
        </button>
      )}
      <HelpButton topic="notizie" />
    </header>
  );
}

function Tab({ label, count, active, warn, onClick, onContextMenu }: { label: string; count: number; active: boolean; warn?: boolean; onClick: () => void; onContextMenu?: (e: React.MouseEvent) => void }) {
  return (
    <button
      className={`flex shrink-0 items-center gap-1.5 rounded-full px-3 py-1 text-sm ${active ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
      onClick={onClick}
      onContextMenu={onContextMenu}
      title={onContextMenu ? "Tasto destro: fonti, ordine, elimina" : undefined}
    >
      {warn && <TriangleAlert className={`size-3 ${active ? "" : "text-amber-500"}`} />}
      {label}
      {count > 0 && <span className={`rounded-full px-1.5 text-[10px] font-semibold ${active ? "bg-white/25" : "bg-zinc-200 text-zinc-600 dark:bg-zinc-700 dark:text-zinc-300"}`}>{count > 999 ? "999+" : count}</span>}
    </button>
  );
}

// ---------- digests ----------

function DigestPanel({ cat, full }: { cat: NewsCategory | null; full: { on: boolean; toggle: () => void } | null }) {
  const look = useReading();
  const [room, roomRef] = useRoom();
  const [list, setList] = useState<NewsDigest[]>([]);
  const [shown, setShown] = useState<NewsDigest | null>(null);
  const [hours, setHours] = useState<number>(() => load("digestHours", 24));
  const [running, setRunning] = useState<{ text: string; run: AiRun } | null>(null);

  useEffect(() => {
    setShown(null);
    setList([]);
    if (!cat) return;
    let gone = false;
    void newsApi.digests(cat.id).then((l) => {
      if (gone) return;
      setList(l);
      setShown(l[0] ?? null);
    });
    return () => {
      gone = true;
    };
  }, [cat?.id]);

  if (!cat) {
    return (
      <div className="p-4 text-sm text-zinc-500">
        <h2 className="mb-1 flex items-center gap-2 font-semibold text-zinc-700 dark:text-zinc-300">
          <Sparkles className="size-4 text-violet-500" /> Specchietti
        </h2>
        Scegli una categoria: Claude ne legge le notizie e ti scrive uno specchietto in italiano, con prima quello che ti interessa.
      </div>
    );
  }

  const start = async () => {
    try {
      const ctx = await newsApi.digestContext(cat.id, hours);
      if (!ctx.count) return notify(`Nessuna notizia nelle ultime ${hours === 24 ? "24 ore" : "settimana"} in «${cat.name}»`, "warn");
      const run = aiAsk("newsDigest", ctx.text, { onText: (text) => setRunning((r) => (r ? { ...r, text } : r)) });
      setRunning({ text: "", run });
      setShown(null);
      const text = await run.done;
      const d = await newsApi.saveDigest(cat.id, hours, ctx.count, text);
      setList((l) => [d, ...l]);
      setShown(d);
    } catch (e) {
      if (!isCancel(e)) notify(errMsg(e), "err");
    } finally {
      setRunning(null);
    }
  };

  const remove = async (d: NewsDigest) => {
    await newsApi.deleteDigest(d.id).catch((e) => notify(errMsg(e), "err"));
    const rest = list.filter((x) => x.id !== d.id);
    setList(rest);
    if (shown?.id === d.id) setShown(rest[0] ?? null);
  };

  const period = (h: number) => (h <= 24 ? "24 ore" : "7 giorni");
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="bar flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <h2 className="flex items-center gap-1.5 text-sm font-semibold">
          <Sparkles className="size-4 text-violet-500" /> Specchietto
        </h2>
        <div className="flex-1" />
        <ReadingControls room={room} />
        <select className="field w-auto text-xs" value={hours} disabled={!!running} onChange={(e) => (setHours(Number(e.target.value)), keep("digestHours", Number(e.target.value)))}>
          <option value={24}>Ultime 24 ore</option>
          <option value={168}>Ultimi 7 giorni</option>
        </select>
        {running ? (
          <button className="btn" onClick={() => running.run.cancel()}>
            <Square className="size-3.5" /> Ferma
          </button>
        ) : (
          <button className="btn btn-primary" title={cat.interests.trim() ? `Con quello che ti interessa: ${cat.interests}` : "Scrivi in «Fonti» cosa ti interessa: Claude lo metterà in evidenza"} onClick={() => void start()}>
            <Sparkles className="size-3.5" /> Riassumi
          </button>
        )}
        <FullButton full={full} />
      </div>
      <div ref={roomRef} className="min-h-0 flex-1 overflow-y-auto px-4 py-3 text-sm">
        <div className={`mx-auto ${look.widthCls} ${look.font}`} style={{ zoom: look.zoom }} data-news-text>
        {running ? (
          running.text ? (
            <Markdown source={running.text} ctx={md} />
          ) : (
            <p className="flex items-center gap-2 text-zinc-500">
              <Loader2 className="size-4 animate-spin" /> Claude legge le notizie di «{cat.name}»…
            </p>
          )
        ) : shown ? (
          <>
            <div className="mb-2 flex items-center gap-2 text-xs text-zinc-500">
              <span className="flex flex-1 items-center gap-1">
                {shown.auto && <Sun className="size-3.5 text-amber-500" aria-label="Specchietto del mattino" />}
                {new Date(shown.createdAt).toLocaleString("it-IT", { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })} · ultime {period(shown.hours)} · {shown.items} notizie
              </span>
              <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Copia" onClick={() => void clipboardWrite(shown.text).then(() => notify("Specchietto copiato", "ok"))}>
                <Copy className="size-3.5" />
              </button>
              <button className="rounded p-0.5 hover:bg-zinc-200 hover:text-red-600 dark:hover:bg-zinc-800" title="Elimina questo specchietto" onClick={() => void remove(shown)}>
                <Trash2 className="size-3.5" />
              </button>
            </div>
            <Markdown source={shown.text} ctx={md} />
          </>
        ) : (
          <p className="text-zinc-500">
            <b>Riassumi</b> fa leggere a Claude le notizie di «{cat.name}» e scrive uno specchietto in italiano: prima le più importanti per te, poi le altre per tema, con i link alle fonti.
            {!cat.interests.trim() && " Scrivi in «Fonti» cosa ti interessa per dargli la direzione."}
          </p>
        )}
        </div>
      </div>
      {list.length > 1 && !running && (
        <div className="max-h-40 overflow-y-auto border-t border-zinc-200 py-1 text-xs dark:border-zinc-800">
          {list.map((d) => (
            <button key={d.id} className={`block w-full truncate px-3 py-1 text-left ${shown?.id === d.id ? "bg-zinc-200 dark:bg-zinc-800" : "hover:bg-zinc-100 dark:hover:bg-zinc-800/60"}`} onClick={() => setShown(d)}>
              {d.auto && <Sun className="mr-1 inline size-3 align-[-1px] text-amber-500" />}
              {new Date(d.createdAt).toLocaleString("it-IT", { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })} · {period(d.hours)}
              {d.auto ? " · del mattino" : ""}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

// ---------- catalog and category settings ----------

function CatalogPicker({ cats, onAdded }: { cats: NewsCategory[]; onAdded: (c: NewsCategory) => void | Promise<void> }) {
  const [catalog, setCatalog] = useState<CatalogCategory[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  useEffect(() => {
    void newsApi.catalog().then(setCatalog);
  }, []);
  const groups = useMemo(() => [...new Set(catalog.map((c) => c.group))], [catalog]);
  const has = (c: CatalogCategory) => cats.some((x) => x.catalogId === c.id || x.name.toLowerCase() === c.name.toLowerCase());
  const add = async (c: CatalogCategory) => {
    setBusy(c.id);
    try {
      await onAdded(await newsApi.addFromCatalog(c.id));
    } catch (e) {
      notify(errMsg(e), "err");
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="flex flex-col gap-4">
      {groups.map((g) => (
        <div key={g}>
          <h3 className="mb-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase">{g}</h3>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-2">
            {catalog
              .filter((c) => c.group === g)
              .map((c) => {
                const on = has(c);
                return (
                  <button
                    key={c.id}
                    disabled={on || busy !== null}
                    className={`flex flex-col items-start rounded-lg border px-3 py-2 text-left ${on ? "border-sky-300 bg-sky-50 dark:border-sky-800 dark:bg-sky-950/40" : "border-zinc-200 hover:border-sky-400 hover:bg-zinc-50 dark:border-zinc-700 dark:hover:bg-zinc-800/50"}`}
                    onClick={() => void add(c)}
                    title={c.feeds.map((f) => `${f.name} (${f.lang})`).join("\n")}
                  >
                    <span className="flex w-full items-center gap-1.5 text-sm font-medium">
                      <span className="flex-1">{c.name}</span>
                      {busy === c.id ? <Loader2 className="size-3.5 animate-spin" /> : on ? <Check className="size-3.5 text-sky-600" /> : <Plus className="size-3.5 text-zinc-400" />}
                    </span>
                    <span className="mt-0.5 line-clamp-2 text-xs text-zinc-500">{c.feeds.map((f) => f.name.replace(/ · .*/, "")).filter((n, i, a) => a.indexOf(n) === i).join(", ")}</span>
                  </button>
                );
              })}
          </div>
        </div>
      ))}
    </div>
  );
}

function CategoryEditor({ cat, onClose, onSaved, onDelete }: { cat: NewsCategory; onClose: () => void; onSaved: (c: NewsCategory) => void; onDelete: (c: NewsCategory) => void }) {
  const [draft, setDraft] = useState<NewsCategory>(() => structuredClone(cat));
  const [url, setUrl] = useState("");
  const [testing, setTesting] = useState(false);
  const [candidates, setCandidates] = useState<FeedCandidate[]>([]);
  const [saving, setSaving] = useState(false);
  const [hint, setHint] = useState("");
  useEffect(() => {
    if (cat.catalogId) void newsApi.catalog().then((l) => setHint(l.find((c) => c.id === cat.catalogId)?.hint ?? ""));
  }, [cat.catalogId]);

  const setFeed = (id: string, v: Partial<NewsFeed>) => setDraft((d) => ({ ...d, feeds: d.feeds.map((f) => (f.id === id ? { ...f, ...v } : f)) }));

  const pushFeed = (u: string, name: string, lang: string) => setDraft((d) => (d.feeds.some((f) => f.url === u) ? d : { ...d, feeds: [...d.feeds, { id: `new-${crypto.randomUUID()}`, name, url: u, lang, enabled: true }] }));

  const addFeed = async () => {
    const u = url.trim();
    if (!u) return;
    setTesting(true);
    setCandidates([]);
    try {
      const t = await newsApi.testFeed(u);
      if (t.candidates.length === 1) {
        // The address of a site with one feed: that one.
        const c = t.candidates[0];
        pushFeed(c.url, c.title, c.lang ?? "");
        notify(`Trovato il feed del sito: ${c.title || c.url} (${c.count} notizie)`, "ok");
      } else if (t.candidates.length) {
        setCandidates(t.candidates);
        return;
      } else {
        pushFeed(u, t.title || "", "");
        notify(`Feed letto: ${t.count} notizie${t.newest ? `, l'ultima ${ago(t.newest)}` : ""}`, "ok");
      }
      setUrl("");
    } catch (e) {
      notify(errMsg(e), "err", { ms: 9000 });
    } finally {
      setTesting(false);
    }
  };

  const save = async () => {
    setSaving(true);
    try {
      const c = await newsApi.saveCategory({ ...draft, feeds: draft.feeds.map((f) => (f.id.startsWith("new-") ? { ...f, id: "" } : f)) });
      onSaved(c);
    } catch (e) {
      notify(errMsg(e), "err");
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      title={cat.id ? `Fonti di «${cat.name}»` : "Nuova categoria"}
      wide
      help="notizie#categorie-e-fonti"
      onClose={onClose}
      footer={
        <>
          {cat.id && (
            <button className="btn btn-danger mr-auto" onClick={() => onDelete(cat)}>
              <Trash2 className="size-4" /> Elimina la categoria
            </button>
          )}
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={saving || !draft.name.trim()} onClick={() => void save()}>
            Salva
          </button>
        </>
      }
    >
      <div className="flex flex-col gap-4 text-sm">
        <label className="flex flex-col gap-1">
          <span className="text-zinc-500">Nome</span>
          <input className="field" value={draft.name} placeholder="Il mio stack, Energia, Clienti…" autoFocus={!cat.id} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-zinc-500">Cosa ti interessa (Claude lo usa negli specchietti per scegliere cosa mettere in evidenza)</span>
          <textarea className="field min-h-16" value={draft.interests} placeholder={hint || "Es.: dai più peso a…, ignora…"} onChange={(e) => setDraft({ ...draft, interests: e.target.value })} />
        </label>
        <div className="flex flex-col gap-1">
          <span className="text-zinc-500">Fonti</span>
          <div className="flex flex-col divide-y divide-zinc-100 rounded-md border border-zinc-200 dark:divide-zinc-800 dark:border-zinc-700">
            {draft.feeds.map((f) => (
              <div key={f.id} className="flex items-center gap-2 px-2 py-1.5">
                <input type="checkbox" checked={f.enabled} title={f.enabled ? "Attiva: la leggo" : "Spenta: non la leggo"} onChange={(e) => setFeed(f.id, { enabled: e.target.checked })} />
                <div className="min-w-0 flex-1">
                  <input className="w-full bg-transparent text-sm outline-none" value={f.name} onChange={(e) => setFeed(f.id, { name: e.target.value })} />
                  <div className="truncate text-xs text-zinc-500" title={f.url}>
                    {f.url}
                  </div>
                  {f.error ? (
                    <div className="truncate text-xs text-amber-600" title={f.error}>
                      ⚠ {f.error}
                    </div>
                  ) : f.okAt ? (
                    <div className="text-xs text-zinc-400">
                      letta {ago(f.okAt)} · {f.count} notizie nel feed
                    </div>
                  ) : null}
                </div>
                <select className="field w-auto py-0.5 text-xs" value={f.lang} title="Lingua della fonte" onChange={(e) => setFeed(f.id, { lang: e.target.value })}>
                  <option value="">—</option>
                  <option value="it">IT</option>
                  <option value="en">EN</option>
                </select>
                <button className="rounded p-1 text-zinc-400 hover:bg-zinc-200 hover:text-red-600 dark:hover:bg-zinc-800" title="Togli la fonte (le sue notizie non salvate spariscono)" onClick={() => setDraft({ ...draft, feeds: draft.feeds.filter((x) => x.id !== f.id) })}>
                  <X className="size-4" />
                </button>
              </div>
            ))}
            {!draft.feeds.length && <div className="px-3 py-2 text-xs text-zinc-500">Nessuna fonte: aggiungi l'indirizzo di un feed RSS o Atom.</div>}
          </div>
          <form
            className="mt-1 flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              void addFeed();
            }}
          >
            <input className="field flex-1" value={url} placeholder="Indirizzo del sito o del feed (www.sito.it, …/feed), oppure una ricerca di Google News" onChange={(e) => (setUrl(e.target.value), setCandidates([]))} />
            <button type="submit" className="btn" disabled={testing || !url.trim()} title="Legge il feed (o cerca quelli del sito) per controllarlo e lo aggiunge">
              {testing ? <Loader2 className="size-4 animate-spin" /> : <Download className="size-4" />} Prova e aggiungi
            </button>
          </form>
          {candidates.length > 0 && (
            <div className="rounded-md border border-sky-200 bg-sky-50 p-2 text-xs dark:border-sky-900 dark:bg-sky-950/40">
              <div className="mb-1 font-medium">Questo sito ha questi feed:</div>
              {candidates.map((c) => (
                <div key={c.url} className="flex items-center gap-2 py-0.5">
                  <span className="min-w-0 flex-1 truncate" title={c.url}>
                    <b>{c.title || c.url}</b> · {c.count} notizie{c.newest ? `, l'ultima ${ago(c.newest)}` : ""}
                    <span className="ml-1 text-zinc-500">{c.url}</span>
                  </span>
                  <button className="btn px-2 py-0.5 text-xs" disabled={draft.feeds.some((f) => f.url === c.url)} onClick={() => pushFeed(c.url, c.title, c.lang ?? "")}>
                    {draft.feeds.some((f) => f.url === c.url) ? "Aggiunto" : "Aggiungi"}
                  </button>
                </div>
              ))}
            </div>
          )}
          <p className="text-xs text-zinc-500">
            Per seguire un argomento qualsiasi usa una ricerca di Google News come feed (per esempio <code>q=Laravel+when:1d</code>): funziona per un lettore personale, ma Google non la garantisce.
          </p>
        </div>
      </div>
    </Modal>
  );
}


// ---------- settings ----------

function SettingsModal({ cats, onClose }: { cats: NewsCategory[]; onClose: () => void }) {
  const [s, setS] = useState<NewsSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const { aiEnabled } = useSettings();
  useEffect(() => {
    void newsApi.settings().then(setS, (e) => notify(errMsg(e), "err"));
  }, []);
  const m = s?.morning;
  const setM = (patch: Partial<NewsSettings["morning"]>) => s && setS({ ...s, morning: { ...s.morning, ...patch } });
  const save = async () => {
    if (!s) return;
    setSaving(true);
    try {
      const st = getSettings();
      if ((s.morning.enabled || s.clean === "auto") && !(await aiConsent())) return;
      await newsApi.saveSettings({ ...s, ai: { enabled: st.aiEnabled && getSettings().aiConsent, model: st.aiModel, mask: st.aiMask } });
      notify("Impostazioni delle Notizie salvate", "ok");
      onClose();
    } catch (e) {
      notify(errMsg(e), "err");
    } finally {
      setSaving(false);
    }
  };
  return (
    <Modal
      title="Impostazioni delle Notizie"
      help="notizie#impostazioni-delle-notizie"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!s || saving} onClick={() => void save()}>
            Salva
          </button>
        </>
      }
    >
      {!s || !m ? (
        <Loader2 className="size-4 animate-spin text-zinc-400" />
      ) : (
        <div className="space-y-4 text-sm">
          <label className="flex items-start gap-2">
            <input type="checkbox" className="mt-1" checked={s.background} onChange={(e) => setS({ ...s, background: e.target.checked })} />
            <span>
              <b>Leggi le fonti anche a pagina chiusa</b>
              <span className="block text-xs text-zinc-500">Ogni 30 minuti, finché Skipper è aperto. Il numero accanto a Notizie, nella barra laterale, dice quante ne sono arrivate da quando l'hai aperta l'ultima volta.</span>
            </span>
          </label>
          <div className={!aiEnabled ? "opacity-60" : ""}>
            <label className="flex items-start gap-2">
              <input type="checkbox" className="mt-1" disabled={!aiEnabled} checked={m.enabled} onChange={(e) => setM({ enabled: e.target.checked })} />
              <span>
                <b>Specchietto del mattino</b>
                <span className="block text-xs text-zinc-500">
                  {aiEnabled
                    ? "All'ora scelta Claude prepara lo specchietto delle ultime 24 ore di ogni categoria scelta, e ti avvisa con una notifica. Se il Mac dormiva, lo fa al risveglio (entro 6 ore)."
                    : "Usa l'Assistente, che è spento (Impostazioni → Assistente)."}
                </span>
              </span>
            </label>
            {m.enabled && (
              <div className="mt-2 ml-6 space-y-2">
                <div className="flex flex-wrap items-center gap-3">
                  <label className="flex items-center gap-2">
                    Alle
                    <input type="time" className="field w-auto" value={m.time} onChange={(e) => setM({ time: e.target.value })} />
                  </label>
                  <label className="flex items-center gap-1.5">
                    <input type="checkbox" checked={m.weekdaysOnly} onChange={(e) => setM({ weekdaysOnly: e.target.checked })} /> solo dal lunedì al venerdì
                  </label>
                </div>
                <div>
                  <div className="label">Categorie (uno specchietto per ognuna)</div>
                  <div className="flex flex-wrap gap-x-4 gap-y-1">
                    {cats.map((c) => (
                      <label key={c.id} className="flex items-center gap-1.5">
                        <input type="checkbox" checked={m.categories.includes(c.id)} onChange={(e) => setM({ categories: e.target.checked ? [...m.categories, c.id] : m.categories.filter((x) => x !== c.id) })} />
                        {c.name}
                      </label>
                    ))}
                  </div>
                  <p className="mt-1 text-xs text-zinc-500">Nelle categorie con «Cosa ti interessa», Claude prima valuta le notizie e mette in evidenza le più rilevanti.</p>
                </div>
              </div>
            )}
          </div>
          <div className={!aiEnabled ? "opacity-60" : ""}>
            <div className="font-semibold">Ripulisci gli articoli con Claude</div>
            <p className="text-xs text-zinc-500">
              {aiEnabled
                ? "Nel lettore Skipper toglie già da solo menu, pulsanti e avvisi. Claude toglie anche quello che resta e non fa parte dell'articolo (newsletter, biografie, domande suggerite, pubblicità), senza riscrivere il testo."
                : "Usa l'Assistente, che è spento (Impostazioni → Assistente)."}
            </p>
            <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
              <label className="flex items-center gap-1.5">
                <input type="radio" name="news-clean" disabled={!aiEnabled} checked={s.clean !== "auto"} onChange={() => setS({ ...s, clean: "button" })} /> a richiesta, con «Ripulisci» nel lettore
              </label>
              <label className="flex items-center gap-1.5">
                <input type="radio" name="news-clean" disabled={!aiEnabled} checked={s.clean === "auto"} onChange={() => setS({ ...s, clean: "auto" })} /> sempre, quando apri un articolo
              </label>
            </div>
          </div>
        </div>
      )}
    </Modal>
  );
}
