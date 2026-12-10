/**
 * «Connessioni» of Questo Mac: the apps with network connections on the left (speed, how many,
 * in which direction), their connections on the right; the history of every destination and the
 * alerts for new ones. Read every 3 s while the tab is visible.
 */
import { ArrowDownLeft, ArrowUpRight, Bell, BellOff, History, Radio, RefreshCw, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useActive } from "../../lib/active";
import { usePaneSize, useTableColumns } from "../../lib/colwidths";
import { fmtSize } from "../../lib/jobs";
import { netwatchApi, type NetConn, type NetDir, type NetHistRow, type NetwatchState } from "../../lib/netwatch";
import { notify } from "../../lib/notify";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { addRule, askLimit, newRule, type BlockRule } from "../../lib/netblock";
import { formDialog } from "../../lib/dialog";
import { confirmRisky, LocalBlocks } from "./LocalBlocks";
import { toAppError } from "../../lib/api";

type Filter = "all" | NetDir;
const DAY = 86400;
const LOCAL_KEY = "connector:netwatch:loopback";

const rate = (bps: number) => (bps >= 1 ? `${fmtSize(Math.round(bps))}/s` : "");
const when = (s: number | null) => (s ? new Date(s * 1000).toLocaleString("it-IT", { dateStyle: "short", timeStyle: "short" }) : "");
const errText = (e: unknown) => toAppError(e).message;

const DIRS: Record<NetDir, { label: string; icon: React.ReactNode; title: string }> = {
  out: { label: "Uscita", icon: <ArrowUpRight className="size-3.5 text-sky-600" />, title: "Aperta dall'app verso l'esterno" },
  in: { label: "Entrata", icon: <ArrowDownLeft className="size-3.5 text-amber-600" />, title: "Arrivata da fuori su una porta in cui l'app è in ascolto" },
  listen: { label: "Ascolto", icon: <Radio className="size-3.5 text-violet-600" />, title: "Porta aperta: l'app accetta connessioni (TCP) o riceve dati (UDP)" },
};

/** The far end as shown: the name and the address, or the open port. */
function target(c: NetConn): { main: string; sub: string } {
  if (c.dir === "listen") {
    const where = !c.localIp ? "tutte le interfacce" : c.loopback ? "solo da questo Mac" : c.localIp;
    return { main: `porta ${c.localPort ?? "?"}`, sub: where };
  }
  const ip = c.remoteIp ?? "";
  return { main: c.host ?? ip, sub: c.host ? ip : "" };
}

/** For incoming connections the port is the service's (this Mac's), not the caller's. */
const portOf = (c: NetConn) => (c.dir === "out" ? c.remotePort : c.localPort);

interface AppRow {
  app: string;
  rx: number;
  tx: number;
  n: number;
  dirs: Record<NetDir, number>;
  fresh: boolean;
}

const HEADS: [string, boolean][] = [
  ["App", false],
  ["Direzione", false],
  ["Host", false],
  ["Porta", true],
  ["Protocollo", false],
  ["Stato", false],
  ["Interfaccia", false],
  ["↓ Arrivo", true],
  ["↑ Uscita", true],
  ["Totale", true],
  ["Prima volta", false],
];

const HIST_HEADS: [string, boolean][] = [
  ["App", false],
  ["Direzione", false],
  ["Host", false],
  ["Porta", true],
  ["Protocollo", false],
  ["Prima volta", false],
  ["Ultima volta", false],
  ["↓ Totale", true],
  ["↑ Totale", true],
];

/** `blocksRequest`: a timestamp, changed to open «Blocchi» (from the menu bar). */
export function LocalConnections({ blocksRequest = 0 }: { blocksRequest?: number }) {
  const active = useActive();
  const [conns, setConns] = useState<NetConn[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [st, setSt] = useState<NetwatchState | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [search, setSearch] = useState("");
  const [onlyNew, setOnlyNew] = useState(false);
  const [showLocal, setShowLocal] = useState(() => {
    try {
      return localStorage.getItem(LOCAL_KEY) === "1";
    } catch {
      return false;
    }
  });
  const [app, setApp] = useState<string | null>(null);
  const [view, setView] = useState<"live" | "history" | "blocks">("live");
  const [menu, setMenu] = useState<{ x: number; y: number; c: NetConn } | null>(null);
  const [hist, setHist] = useState<NetHistRow[]>([]);
  const appsPane = usePaneSize("netwatchApps", { def: 300, min: 200, max: 640 });
  const cols = useTableColumns(
    HEADS.map(([h]) => h),
    [160, 90, 280, 70, 80, 100, 90, 90, 90, 90, 120],
    "netwatchConns",
  );
  const hcols = useTableColumns(
    HIST_HEADS.map(([h]) => h),
    [160, 90, 300, 70, 80, 120, 120, 90, 90],
    "netwatchHistory",
  );

  useEffect(() => {
    void netwatchApi.settings().then(setSt, () => {});
  }, []);
  useEffect(() => {
    if (blocksRequest) setView("blocks");
  }, [blocksRequest]);

  // One reading at a time: nettop can take longer than the interval.
  const busy = useRef(false);
  const refresh = async () => {
    if (busy.current) return;
    busy.current = true;
    try {
      setConns(await netwatchApi.snapshot());
      setError(null);
    } catch (e) {
      setError(errText(e));
    } finally {
      busy.current = false;
    }
  };

  // Read every 3 s while the tab is in view.
  useEffect(() => {
    if (!active || view !== "live" || st?.available === false) return;
    void refresh();
    const t = setInterval(() => !document.hidden && void refresh(), 3000);
    return () => clearInterval(t);
  }, [active, view, st?.available]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (view !== "history") return;
    const t = setTimeout(() => void netwatchApi.history(search).then(setHist, (e) => setError(errText(e))), 250);
    return () => clearTimeout(t);
  }, [view, search]);

  const now = Date.now() / 1000;
  // At the first opening everything is «first seen» today: new only once the history is a day old.
  const learnt = st?.historySince != null && now - st.historySince >= DAY;
  const isNew = (c: NetConn) => learnt && c.firstSeen !== null && now - c.firstSeen < DAY;
  const q = search.trim().toLowerCase();
  const visible = useMemo(
    () =>
      (conns ?? []).filter(
        (c) =>
          (showLocal || !c.loopback) &&
          (filter === "all" || c.dir === filter) &&
          (!onlyNew || isNew(c)) &&
          (!q || [c.app, c.host ?? "", c.remoteIp ?? "", String(portOf(c) ?? "")].some((x) => x.toLowerCase().includes(q))),
      ),
    [conns, showLocal, filter, onlyNew, q], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const apps = useMemo(() => {
    const m = new Map<string, AppRow>();
    for (const c of visible) {
      const a = m.get(c.app) ?? { app: c.app, rx: 0, tx: 0, n: 0, dirs: { out: 0, in: 0, listen: 0 }, fresh: false };
      a.rx += c.rx;
      a.tx += c.tx;
      a.n += 1;
      a.dirs[c.dir] += 1;
      a.fresh ||= isNew(c);
      m.set(c.app, a);
    }
    return [...m.values()].sort((a, b) => b.rx + b.tx - (a.rx + a.tx) || b.n - a.n || a.app.localeCompare(b.app));
  }, [visible]); // eslint-disable-line react-hooks/exhaustive-deps
  const rows = app ? visible.filter((c) => c.app === app) : visible;
  const sorted = [...rows].sort((a, b) => b.rx + b.tx - (a.rx + a.tx) || a.app.localeCompare(b.app) || (a.dir > b.dir ? 1 : -1));
  const totals = visible.reduce((t, c) => ({ rx: t.rx + c.rx, tx: t.tx + c.tx }), { rx: 0, tx: 0 });

  const saveSettings = async (patch: Partial<NetwatchState["settings"]>) => {
    if (!st) return;
    try {
      setSt(await netwatchApi.setSettings({ ...st.settings, ...patch }));
    } catch (e) {
      notify(errText(e), "err");
    }
  };
  const muted = (a: string) => st?.settings.muted.includes(a) ?? false;
  const toggleMute = (a: string) => void saveSettings({ muted: muted(a) ? st!.settings.muted.filter((x) => x !== a) : [...(st?.settings.muted ?? []), a] });

  /** Adds a block from a connection (saved; applied from «Blocchi»). */
  const block = async (rule: BlockRule) => {
    if (!(await confirmRisky(rule, conns ?? []))) return;
    try {
      await addRule(rule);
      notify("Regola aggiunta: applicala in «Blocchi»", "ok");
      setView("blocks");
    } catch (e) {
      notify(errText(e), "err");
    }
  };
  const blockItems = (c: NetConn): MenuItem[] => {
    const items: MenuItem[] = [{ header: "Blocca (vale per tutto il Mac)" }];
    const proto = c.proto === "TCP" ? "tcp" : "udp";
    if (c.dir === "out" && c.remoteIp && !c.loopback && !c.netbird) {
      if (c.host) items.push({ label: `Blocca ${c.host} in uscita`, onClick: () => void block(newRule({ type: "host", name: c.host! }, "out", "any", null, c.app)) });
      items.push({ label: `Blocca l'indirizzo ${c.remoteIp} in uscita`, onClick: () => void block(newRule({ type: "net", net: c.remoteIp! }, "out", "any", null, c.app)) });
      if (c.remotePort) items.push({ label: `Blocca ${c.remoteIp}, solo la porta ${c.remotePort}`, onClick: () => void block(newRule({ type: "net", net: c.remoteIp! }, "out", proto, c.remotePort, c.app)) });
      items.push("sep", { header: "Limita la banda (vale per tutto il Mac)" });
      const limitRule = async (target: BlockRule["target"], name: string) => {
        const limit = await askLimit(`Limita la banda di ${name}`, "Download e upload massimi verso questo host, per tutte le app insieme. Si applica da «Blocchi».", formDialog, (m) => notify(m, "err"));
        if (limit) await block({ ...newRule(target, "both", "any", null, c.app), limit });
      };
      if (c.host) items.push({ label: `Limita la banda di ${c.host}…`, onClick: () => void limitRule({ type: "host", name: c.host! }, c.host!) });
      items.push({ label: `Limita la banda dell'indirizzo ${c.remoteIp}…`, onClick: () => void limitRule({ type: "net", net: c.remoteIp! }, c.remoteIp!) });
    }
    if (c.dir === "in" && c.remoteIp && !c.loopback && !c.netbird) {
      items.push({ label: `Blocca le connessioni da ${c.host ?? c.remoteIp}`, onClick: () => void block(newRule({ type: "net", net: c.remoteIp! }, "in", "any", null, c.app)) });
    }
    if ((c.dir === "listen" || c.dir === "in") && c.localPort && !c.loopback) {
      items.push({ label: `Blocca la porta ${c.localPort} in entrata (${c.proto === "TCP" ? "TCP" : "UDP"})`, onClick: () => void block(newRule({ type: "any" }, "in", proto, c.localPort, c.app)) });
    }
    if ((c.dir === "listen" || c.dir === "in") && c.exe && !c.loopback) {
      items.push({ label: `Blocca in entrata solo ${c.app}`, hint: "firewall delle applicazioni di macOS", onClick: () => void block(newRule({ type: "app", path: c.exe! }, "in", "any", null, c.app)) });
    }
    if (items.length === 1) items.push({ label: c.loopback ? "Connessione interna al Mac: non si blocca" : c.netbird ? "NetBird: non si blocca" : "Niente da bloccare qui", disabled: true });
    return items;
  };

  if (st && !st.available) return <div className="p-4 text-zinc-500">Le connessioni si leggono solo su macOS.</div>;

  const seg = <T extends string>(value: T, options: [T, string][], set: (v: T) => void) => (
    <div className="flex overflow-hidden rounded-md border border-zinc-300 text-xs dark:border-zinc-700" role="radiogroup">
      {options.map(([v, l]) => (
        <button key={v} role="radio" aria-checked={value === v} className={`px-2 py-1 ${value === v ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => set(v)}>
          {l}
        </button>
      ))}
    </div>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-2 text-xs dark:border-zinc-800">
        {seg(view, [["live", "Adesso"], ["history", "Storico"], ["blocks", "Blocchi"]], setView)}
        {view === "live" &&
          seg(filter, [
            ["all", "Tutte"],
            ["out", "In uscita"],
            ["in", "In entrata"],
            ["listen", "In ascolto"],
          ], setFilter)}
        <div className={`relative ${view === "blocks" ? "hidden" : ""}`}>
          <Search className="pointer-events-none absolute top-1.5 left-2 size-3.5 text-zinc-400" />
          <input className="field w-52 py-1 pl-7" placeholder="app, host, indirizzo, porta" value={search} onChange={(e) => setSearch(e.target.value)} />
        </div>
        {view === "live" && (
          <>
            <label className="flex items-center gap-1" title={learnt ? "Connessioni comparse per la prima volta nelle ultime 24 ore" : "Disponibile dopo 24 ore di storico: all'inizio ogni connessione è vista per la prima volta"}>
              <input type="checkbox" className="size-3.5" checked={onlyNew} onChange={(e) => setOnlyNew(e.target.checked)} /> Solo nuove
            </label>
            <label className="flex items-center gap-1" title="Anche le connessioni fra programmi di questo Mac (localhost)">
              <input
                type="checkbox"
                className="size-3.5"
                checked={showLocal}
                onChange={(e) => {
                  setShowLocal(e.target.checked);
                  try {
                    localStorage.setItem(LOCAL_KEY, e.target.checked ? "1" : "0");
                  } catch {
                    /* not remembered */
                  }
                }}
              />{" "}
              Interne al Mac
            </label>
            <button className="btn py-0.5" onClick={() => void refresh()} title="Leggi adesso (si aggiorna da solo ogni 3 secondi)">
              <RefreshCw className="size-3.5" />
            </button>
          </>
        )}
        <div className="flex-1" />
        {view === "live" && (
          <span className="text-zinc-500" title="Totale delle connessioni mostrate. Tasto destro su una connessione per bloccarla.">
            ↓ {rate(totals.rx) || "0 B/s"} · ↑ {rate(totals.tx) || "0 B/s"}
          </span>
        )}
        {st && (
          <label
            className="flex items-center gap-1"
            title="Una notifica quando un'app si collega a un host mai contattato, apre una porta nuova o riceve una connessione da internet. Le prime 24 ore servono a imparare cosa fanno di solito le app."
          >
            <input type="checkbox" className="size-3.5" checked={st.settings.alerts} onChange={(e) => void saveSettings({ alerts: e.target.checked })} />
            <Bell className="size-3.5" /> Avvisa per le nuove
            {st.learningUntil && <span className="text-zinc-500">(impara fino al {when(st.learningUntil)})</span>}
          </label>
        )}
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-xs text-red-700 dark:bg-red-950 dark:text-red-300">{error}</div>}

      {view === "blocks" ? (
        <LocalBlocks conns={conns ?? []} />
      ) : view === "history" ? (
        <div className="min-h-0 flex-1 overflow-auto p-3">
          <p className="mb-1 text-xs text-zinc-500">Ogni destinazione di ogni app negli ultimi 30 giorni (le connessioni interne al Mac non sono registrate).</p>
          <table ref={hcols.tableRef} style={hcols.tableStyle} className="rtable text-left text-xs">
            <colgroup>{hcols.cols}</colgroup>
            <thead className="bg-zinc-100 dark:bg-zinc-900">
              <tr>
                {HIST_HEADS.map(([h, right], i) => (
                  <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""}`}>
                    {h}
                    {hcols.handle(i)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {hist.map((r) => (
                <tr key={`${r.app}|${r.dir}|${r.proto}|${r.remote}|${r.port}`} className="border-t border-zinc-100 dark:border-zinc-800">
                  <td className="truncate px-2 py-1" title={r.app}>
                    {r.app}
                  </td>
                  <td className="px-2 py-1" title={DIRS[r.dir]?.title}>
                    <span className="flex items-center gap-1">
                      {DIRS[r.dir]?.icon} {DIRS[r.dir]?.label}
                    </span>
                  </td>
                  <td className="truncate px-2 py-1 font-mono" title={[r.host, r.remote].filter(Boolean).join(" · ")}>
                    {r.dir === "listen" ? "—" : (r.host ?? r.remote)}
                    {r.host && <span className="ml-1 text-zinc-500">{r.remote}</span>}
                  </td>
                  <td className="px-2 py-1 text-right font-mono">{r.port || ""}</td>
                  <td className="px-2 py-1">{r.proto}</td>
                  <td className="px-2 py-1 whitespace-nowrap text-zinc-500">{when(r.firstSeen)}</td>
                  <td className="px-2 py-1 whitespace-nowrap text-zinc-500">{when(r.lastSeen)}</td>
                  <td className="px-2 py-1 text-right font-mono">{r.bytesIn ? fmtSize(r.bytesIn) : ""}</td>
                  <td className="px-2 py-1 text-right font-mono">{r.bytesOut ? fmtSize(r.bytesOut) : ""}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {!hist.length && <p className="mt-2 text-xs text-zinc-500">Niente nello storico{search ? " per questa ricerca" : ""}: si riempie mentre questa scheda è aperta o con gli avvisi attivi.</p>}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1">
          <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: appsPane.size }}>
            {appsPane.handle}
            <div className="min-h-0 flex-1 overflow-auto text-xs">
              <button className={`flex w-full items-center gap-2 px-3 py-1.5 text-left ${app === null ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setApp(null)}>
                <span className="flex-1 font-medium">Tutte le app</span>
                <span className="text-zinc-500">{visible.length}</span>
              </button>
              {apps.map((a) => (
                <button
                  key={a.app}
                  className={`flex w-full items-center gap-2 px-3 py-1.5 text-left ${app === a.app ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                  onClick={() => setApp(a.app)}
                  title={`${a.dirs.out} in uscita, ${a.dirs.in} in entrata, ${a.dirs.listen} in ascolto`}
                >
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-1">
                      <span className="truncate font-medium">{a.app}</span>
                      {a.fresh && <span className="rounded bg-amber-100 px-1 text-[10px] text-amber-800 dark:bg-amber-900 dark:text-amber-200">nuova</span>}
                      {muted(a.app) && <BellOff className="size-3 shrink-0 text-zinc-400" />}
                    </span>
                    <span className="flex gap-2 text-zinc-500">
                      {a.dirs.out > 0 && <span className="flex items-center gap-0.5">{DIRS.out.icon}{a.dirs.out}</span>}
                      {a.dirs.in > 0 && <span className="flex items-center gap-0.5">{DIRS.in.icon}{a.dirs.in}</span>}
                      {a.dirs.listen > 0 && <span className="flex items-center gap-0.5">{DIRS.listen.icon}{a.dirs.listen}</span>}
                    </span>
                  </span>
                  <span className="shrink-0 text-right font-mono text-[11px] text-zinc-500">
                    {rate(a.rx) && <span className="block">↓ {rate(a.rx)}</span>}
                    {rate(a.tx) && <span className="block">↑ {rate(a.tx)}</span>}
                  </span>
                </button>
              ))}
              {conns && !apps.length && <p className="px-3 py-2 text-zinc-500">Nessuna connessione{q || filter !== "all" || onlyNew ? " con questi filtri" : ""}.</p>}
              {!conns && !error && <p className="px-3 py-2 text-zinc-500">Lettura…</p>}
            </div>
          </div>
          <div className="min-h-0 min-w-0 flex-1 overflow-auto p-3">
            {app && (
              <div className="mb-2 flex items-center gap-2 text-xs">
                <span className="font-medium">{app}</span>
                {st && (
                  <button className="btn py-0.5" onClick={() => toggleMute(app)} title="Le notifiche delle connessioni nuove per questa app">
                    {muted(app) ? <Bell className="size-3.5" /> : <BellOff className="size-3.5" />} {muted(app) ? "Riattiva gli avvisi" : "Silenzia gli avvisi"}
                  </button>
                )}
              </div>
            )}
            <table ref={cols.tableRef} style={cols.tableStyle} className="rtable text-left text-xs">
              <colgroup>{cols.cols}</colgroup>
              <thead className="bg-zinc-100 dark:bg-zinc-900">
                <tr>
                  {HEADS.map(([h, right], i) => (
                    <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""}`}>
                      {h}
                      {cols.handle(i)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {sorted.map((c) => {
                  const t = target(c);
                  return (
                    <tr
                      key={`${c.pid}|${c.proto}${c.v6 ? 6 : 4}|${c.localIp}:${c.localPort}|${c.remoteIp}:${c.remotePort}|${c.iface}|${c.n}`}
                      className="border-t border-zinc-100 dark:border-zinc-800"
                      onContextMenu={(e) => (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, c }))}
                    >
                      <td className="truncate px-2 py-1" title={`${c.app} (pid ${c.pid})`}>
                        {c.app}
                      </td>
                      <td className="px-2 py-1" title={DIRS[c.dir].title}>
                        <span className="flex items-center gap-1">
                          {DIRS[c.dir].icon} {DIRS[c.dir].label}
                        </span>
                      </td>
                      <td className="truncate px-2 py-1" title={[t.main, t.sub].filter(Boolean).join(" · ")}>
                        <span className="font-mono">{t.main}</span>
                        {t.sub && <span className="ml-1 text-zinc-500">{t.sub}</span>}
                        {c.netbird && <span className="ml-1 rounded bg-emerald-100 px-1 text-[10px] text-emerald-800 dark:bg-emerald-900 dark:text-emerald-200">NetBird</span>}
                        {isNew(c) && <span className="ml-1 rounded bg-amber-100 px-1 text-[10px] text-amber-800 dark:bg-amber-900 dark:text-amber-200">nuova</span>}
                        {c.leak && (
                          <span className="ml-1 rounded bg-red-100 px-1 text-[10px] text-red-800 dark:bg-red-900 dark:text-red-200" title="Questo indirizzo è bloccato ma la connessione è aperta: il blocco non funziona (vedi Blocchi)">
                            non bloccata
                          </span>
                        )}
                      </td>
                      <td className="px-2 py-1 text-right font-mono" title={c.dir === "in" && c.remotePort ? `da porta ${c.remotePort}` : ""}>
                        {portOf(c) ?? ""}
                      </td>
                      <td className="px-2 py-1">
                        {c.proto}
                        {c.v6 && <span className="ml-1 text-zinc-500">v6</span>}
                      </td>
                      <td className="truncate px-2 py-1 text-zinc-500">{c.state}</td>
                      <td className="px-2 py-1 text-zinc-500">{c.iface}</td>
                      <td className="px-2 py-1 text-right font-mono">{rate(c.rx)}</td>
                      <td className="px-2 py-1 text-right font-mono">{rate(c.tx)}</td>
                      <td className="px-2 py-1 text-right font-mono text-zinc-500" title={`ricevuti ${fmtSize(c.bytesIn)}, inviati ${fmtSize(c.bytesOut)}`}>
                        {c.bytesIn + c.bytesOut ? fmtSize(c.bytesIn + c.bytesOut) : ""}
                      </td>
                      <td className="px-2 py-1 whitespace-nowrap text-zinc-500">{when(c.firstSeen)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={blockItems(menu.c)} onClose={() => setMenu(null)} />}
      <div className="border-t border-zinc-200 px-3 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
        <History className="mr-1 inline size-3" />
        Letto con nettop ogni 3 secondi mentre questa scheda è aperta: una connessione brevissima fra due letture può sfuggire. I nomi degli host vengono dal DNS inverso del sistema.
      </div>
    </div>
  );
}
