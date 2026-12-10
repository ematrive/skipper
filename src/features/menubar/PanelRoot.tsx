import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { MenubarTarget, WidgetKind } from "../../lib/menubar";
import { PANEL_DATA_EVENT, PANEL_SHOW_EVENT, panelApi, type ClaudeSnapshot, type ClaudeWindow, type NetCause, type NetCell, type NetDetail, type NetGrade, type NetQuality, type SysPoint, type SysSample } from "../../lib/menubarPanel";
import { useTheme } from "../../lib/theme";
import { SERIES } from "../sql/ResultChart";
import { TimeChart } from "./TimeChart";

/**
 * The window a menu bar widget opens (src-tauri/src/menubar_panel.rs): the last minutes as a
 * graph and the details. Its own small root, not the whole app. Fixed width (a popover, not a
 * division of the interface: no usePaneSize); the height follows the content.
 */

// ---------- numbers ----------

const num = (v: number) => (v < 9.95 ? v.toFixed(1).replace(".", ",") : v.toFixed(0));
function size(b: number, base: number): string {
  const U = ["B", "KB", "MB", "GB", "TB"];
  let v = b;
  let i = 0;
  while (v >= base && i < U.length - 1) {
    v /= base;
    i++;
  }
  return i === 0 ? `${Math.round(b)} B` : `${num(v)} ${U[i]}`;
}
/** Memory, 1024-based like Monitoraggio Attività. */
const memSize = (b: number) => size(b, 1024);
/** Disk and traffic, 1000-based like the Finder. */
const diskSize = (b: number) => size(b, 1000);
const rate = (bps: number) => `${diskSize(Math.max(0, bps))}/s`;
const pct = (v: number) => `${Math.round(v)}%`;
const load = (v: number) => v.toFixed(2).replace(".", ",");
function uptime(s: number): string {
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  return d ? `${d} g ${h} h` : h ? `${h} h ${m} min` : `${m} min`;
}
const isNetbird = (ip: string) => {
  const [a, b] = ip.split(".").map(Number);
  return a === 100 && b >= 64 && b < 128;
};

// ---------- pieces ----------

const RANGES = [
  { ms: 60_000, label: "1 min" },
  { ms: 600_000, label: "10 min" },
  { ms: 3_600_000, label: "1 h" },
];
const RANGE_KEY = "connector:menubar-panel-range";

function readRange(): number {
  try {
    const v = Number(localStorage.getItem(RANGE_KEY));
    return RANGES.some((r) => r.ms === v) ? v : 600_000;
  } catch {
    return 600_000;
  }
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="border-t border-zinc-200 px-3 py-2 dark:border-zinc-800">
      <div className="mb-1 text-[10px] font-semibold tracking-wide text-zinc-500 uppercase">{title}</div>
      {children}
    </div>
  );
}

function Row({ label, value, title }: { label: string; value: React.ReactNode; title?: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3 py-px" title={title}>
      <span className="text-zinc-500">{label}</span>
      <span className="truncate text-right tabular-nums">{value}</span>
    </div>
  );
}

/** Names with a bar: the heaviest apps, the volumes. `frac` 0–1. */
function BarRow({ name, frac, value, onClick, title }: { name: string; frac: number; value: string; onClick?: () => void; title?: string }) {
  const { resolved } = useTheme();
  return (
    <button type="button" onClick={onClick} disabled={!onClick} title={title} className="flex w-full items-center gap-2 rounded px-1 py-0.5 text-left enabled:hover:bg-zinc-100 dark:enabled:hover:bg-zinc-800">
      <span className="w-28 shrink-0 truncate">{name}</span>
      <span className="h-1.5 min-w-0 flex-1 rounded-full bg-zinc-200 dark:bg-zinc-800">
        <span className="block h-full rounded-full" style={{ width: `${Math.max(2, Math.min(100, frac * 100))}%`, background: SERIES[resolved][0] }} />
      </span>
      <span className="w-14 shrink-0 text-right tabular-nums">{value}</span>
    </button>
  );
}

/** Each core as a thin column, in the system's order. */
function Cores({ values, kinds }: { values: number[]; kinds: [string, number][] }) {
  const { resolved } = useTheme();
  if (!values.length) return null;
  const kindName = (n: string) => (/^perf/i.test(n) ? "performance" : /^eff/i.test(n) ? "efficienza" : n);
  return (
    <div>
      <div className="flex h-10 items-end gap-0.5" role="img" aria-label={`Uso di ciascun core: ${values.map((v) => pct(v)).join(", ")}`}>
        {values.map((v, i) => (
          <div key={i} className="flex h-full flex-1 items-end rounded-sm bg-zinc-200 dark:bg-zinc-800" title={`Core ${i + 1}: ${pct(v)}`}>
            <div className="w-full rounded-sm" style={{ height: `${Math.max(3, v)}%`, background: SERIES[resolved][0] }} />
          </div>
        ))}
      </div>
      <div className="mt-0.5 text-[10px] text-zinc-500">
        {values.length} core{kinds.length > 1 && `: ${kinds.map(([n, c]) => `${c} ${kindName(n)}`).join(" · ")}`}
      </div>
    </div>
  );
}

function Pressure({ points }: { points: SysPoint[] }) {
  const last = [...points].reverse().find((p) => p.pressure != null)?.pressure;
  const label = last === 1 ? "normale" : last === 2 ? "in attenzione" : last === 4 ? "critica" : "non disponibile";
  const tone = last === 4 ? "text-red-600 dark:text-red-400" : last === 2 ? "text-amber-600 dark:text-amber-400" : "";
  const marks = last === 4 ? "▲ " : last === 2 ? "● " : "";
  return <Row label="Pressione" value={<span className={tone}>{marks + label}</span>} />;
}

/** The memory split in one bar: app, wired, compressed, cache (the series' colors) and free (grey). */
function MemSplit({ parts, total }: { parts: NonNullable<SysSample["memParts"]>; total: number }) {
  const { resolved } = useTheme();
  const c = SERIES[resolved];
  const free = resolved === "dark" ? "#3f3f46" : "#d4d4d8";
  const segs = [
    { label: "App", v: parts.app, color: c[0], hint: "La memoria delle app e dei loro processi" },
    { label: "Wired", v: parts.wired, color: c[1], hint: "Del sistema, non può essere compressa né spostata su disco" },
    { label: "Compressa", v: parts.compressed, color: c[2], hint: "Compressa per fare spazio invece di andare su disco" },
    { label: "File in cache", v: parts.cache, color: c[3], hint: "File letti di recente: macOS la riprende subito se serve" },
    { label: "Libera", v: parts.free, color: free, hint: "Non usata" },
  ];
  const sum = total || segs.reduce((a, x) => a + x.v, 0) || 1;
  return (
    <div>
      <div className="flex h-2.5 gap-0.5 overflow-hidden rounded-full" role="img" aria-label={segs.map((x) => `${x.label} ${memSize(x.v)}`).join(", ")}>
        {segs.map((x) =>
          x.v > 0 ? <div key={x.label} className="h-full first:rounded-l-full last:rounded-r-full" style={{ width: `${(x.v * 100) / sum}%`, background: x.color }} title={`${x.label}: ${memSize(x.v)}`} /> : null,
        )}
      </div>
      <div className="mt-1.5 grid grid-cols-2 gap-x-4">
        {segs.map((x) => (
          <div key={x.label} className="flex items-center gap-1.5 py-px" title={x.hint}>
            <span className="inline-block size-2 shrink-0 rounded-sm" style={{ background: x.color }} />
            <span className="text-zinc-500">{x.label}</span>
            <span className="ml-auto tabular-nums">{memSize(x.v)}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function Link({ label, target }: { label: string; target: MenubarTarget }) {
  return (
    <button type="button" onClick={() => void panelApi.goto(target)} className="block w-full rounded px-1 py-0.5 text-left text-sky-700 hover:bg-zinc-100 dark:text-sky-400 dark:hover:bg-zinc-800">
      {label}
    </button>
  );
}

// ---------- the panels ----------

interface View {
  s: SysSample;
  hist: SysPoint[];
  range: number;
  now: number;
}

const series = (hist: SysPoint[], key: keyof SysPoint) => hist.map((p) => (p[key] ?? null) as number | null);
const peak = (hist: SysPoint[], key: keyof SysPoint, from: number) => Math.max(0, ...hist.filter((p) => p.t >= from).map((p) => (p[key] as number | undefined) ?? 0));

function CpuPanel({ s, hist, range, now }: View) {
  const times = useMemo(() => hist.map((p) => p.t), [hist]);
  const split = hist.some((p) => p.user != null);
  const ser = useMemo(() => (split ? [{ label: "Utente", values: series(hist, "user") }, { label: "Sistema", values: series(hist, "sys") }] : [{ label: "CPU", values: series(hist, "cpu") }]), [hist, split]);
  return (
    <>
      <div className="px-3 pb-2">
        <TimeChart times={times} series={ser} range={range} now={now} max={100} fmt={pct} stack />
      </div>
      <Section title="Adesso">
        {s.cpuUser != null && s.cpuSys != null && <Row label="Utente · sistema" value={`${pct(s.cpuUser)} · ${pct(s.cpuSys)}`} />}
        <Row label="Carico medio (1 · 5 · 15 min)" value={`${load(s.load[0])} · ${load(s.load[1])} · ${load(s.load[2])}`} title="Processi in esecuzione o in attesa: confrontalo col numero di core" />
        <Row label="Acceso da" value={uptime(s.uptime)} />
        <div className="mt-1.5">
          <Cores values={s.perCore} kinds={s.coreKinds} />
        </div>
      </Section>
      <Section title="App che usano più CPU">
        {s.topCpu.length === 0 && <div className="text-zinc-500">In lettura…</div>}
        {s.topCpu.map(([n, c]) => (
          <BarRow key={n} name={n} frac={c / 100 / Math.max(1, s.cores)} value={pct(c)} title="Percentuale di un core, come Monitoraggio Attività" onClick={() => void panelApi.goto("procs")} />
        ))}
      </Section>
      <Section title="In Skipper">
        <Link label="Apri CPU e memoria per app…" target="procs" />
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

function MemPanel({ s, hist, range, now }: View) {
  const times = useMemo(() => hist.map((p) => p.t), [hist]);
  const ser = useMemo(() => [{ label: "Memoria usata", values: series(hist, "mem") }], [hist]);
  return (
    <>
      <div className="px-3 pb-2">
        <TimeChart times={times} series={ser} range={range} now={now} max={100} fmt={pct} />
      </div>
      <Section title="Adesso">
        <Row label="Usata" value={`${memSize(s.memUsed)} di ${memSize(s.memTotal)}`} />
        <Pressure points={hist} />
        <Row label="Swap" value={s.swapTotal > 0 ? `${memSize(s.swapUsed)} di ${memSize(s.swapTotal)}` : "non usato"} />
        {s.memParts && (
          <div className="mt-2">
            <MemSplit parts={s.memParts} total={s.memTotal} />
          </div>
        )}
      </Section>
      <Section title="App che usano più memoria">
        {s.topMem.length === 0 && <div className="text-zinc-500">In lettura…</div>}
        {s.topMem.map(([n, m]) => (
          <BarRow key={n} name={n} frac={s.memTotal ? m / s.memTotal : 0} value={memSize(m)} onClick={() => void panelApi.goto("procs")} />
        ))}
      </Section>
      <Section title="In Skipper">
        <Link label="Apri CPU e memoria per app…" target="procs" />
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

function NetPanel({ s, hist, range, now }: View) {
  const times = useMemo(() => hist.map((p) => p.t), [hist]);
  const ser = useMemo(() => [{ label: "In arrivo", values: series(hist, "rx") }, { label: "In uscita", values: series(hist, "tx") }], [hist]);
  const from = now - range;
  return (
    <>
      <div className="px-3 pb-2">
        <TimeChart times={times} series={ser} range={range} now={now} fmt={(v) => diskSize(v).replace(" ", "")} tip={rate} mirror />
      </div>
      <NetQualityView />
      <Section title="Adesso">
        <Row label="In arrivo · in uscita" value={`↓ ${rate(s.netRx)} · ↑ ${rate(s.netTx)}`} />
        <Row label="Picco nel periodo" value={`↓ ${rate(peak(hist, "rx", from))} · ↑ ${rate(peak(hist, "tx", from))}`} />
        <Row label="Totale" title="Da quando Skipper è aperto" value={`↓ ${diskSize(s.netRxSession)} · ↑ ${diskSize(s.netTxSession)}`} />
      </Section>
      <NetApps d={s.netDetail} />
      <Router d={s.netDetail} hist={hist} now={now} />
      <Section title="Interfacce">
        {s.ifaces.length === 0 && <div className="text-zinc-500">Nessuna rete</div>}
        {s.ifaces.map((i) => (
          <Row key={i.name} label={i.name + (i.ipv4.some(isNetbird) ? " (NetBird)" : "")} value={<span className="select-text">{i.ipv4.join(", ")}</span>} />
        ))}
      </Section>
      <Section title="In Skipper">
        <Link label="Apri Connessioni…" target="conns" />
        <Link label="Apri Host di Questo Mac…" target="host" />
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

const GRADE_BG: Record<NetGrade, string> = { green: "bg-emerald-500", yellow: "bg-amber-400", red: "bg-red-500" };
const GRADE_TEXT: Record<NetGrade, string> = { green: "ok", yellow: "al limite", red: "lento" };
const CAUSE_TEXT: Record<NetCause, string> = { local: "Wi-Fi o rete locale", internet: "linea Internet" };
const hhmm = (t: number) => new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" });

function cellText(c: NetCell): string {
  const when = c.minutes === 1 ? hhmm(c.start) : `${hhmm(c.start)}–${hhmm(c.start + c.minutes * 60_000)}`;
  if (!c.grade) return `${when} · nessun dato`;
  const head = `${when} · ${GRADE_TEXT[c.grade]}${c.cause ? ` (${CAUSE_TEXT[c.cause]})` : ""}`;
  if (c.minutes === 1) {
    const part = (name: string, t: number | null, l: number | null) => `${name} ${t == null ? "nessuna risposta" : ms(t)}${l ? `, ${Math.round(l * 100)}% persi` : ""}`;
    return `${head} · ${part("router", c.rMs, c.rLoss)} · ${part("Internet", c.iMs, c.iLoss)}`;
  }
  return `${head} · ${c.red} minuti lenti, ${c.yellow} al limite su ${c.measured}`;
}

function Squares({ cells, onHover }: { cells: NetCell[]; onHover: (c: NetCell | null) => void }) {
  return (
    <div className="flex h-3.5 gap-px" onMouseLeave={() => onHover(null)}>
      {cells.map((c) => (
        <div key={c.start} className={`min-w-0 flex-1 rounded-[2px] ${c.grade ? GRADE_BG[c.grade] : "bg-zinc-200 dark:bg-zinc-800"}`} onMouseEnter={() => onHover(c)} title={cellText(c)} />
      ))}
    </div>
  );
}

/** «Qualità della rete»: a square per minute of the last hour and per half hour of the day. */
function NetQualityView() {
  const [q, setQ] = useState<NetQuality | null>(null);
  const [hover, setHover] = useState<NetCell | null>(null);
  useEffect(() => {
    const load = () => void panelApi.netQuality().then(setQ, () => {});
    load();
    const t = setInterval(load, 10_000);
    return () => clearInterval(t);
  }, []);
  if (!q) return null;
  if (!q.enabled)
    return (
      <Section title="Qualità della rete">
        <div className="text-zinc-500">Spenta. Accendila per vedere se la rete ha rallentato negli ultimi minuti e nelle ultime ore: un ping ogni 10 secondi al router e a Internet.</div>
        <Link label="Accendi in Attività in background…" target="background" />
      </Section>
    );
  const measured = q.day.some((c) => c.measured > 0);
  const summary = q.lastRed
    ? `Ultimo rallentamento forte: ${new Date(q.lastRed).toDateString() === new Date().toDateString() ? "oggi" : "ieri"} alle ${hhmm(q.lastRed)}${q.lastRedCause ? ` (${CAUSE_TEXT[q.lastRedCause]})` : ""}`
    : measured
      ? "Nessun rallentamento forte nelle ultime 24 ore"
      : "In misura: il primo quadratino arriva fra un minuto";
  return (
    <Section title="Qualità della rete">
      <div className="mb-0.5 flex justify-between text-[10px] text-zinc-500">
        <span>Ultima ora</span>
        <span>adesso</span>
      </div>
      <Squares cells={q.hour} onHover={setHover} />
      <div className="mt-1.5 mb-0.5 flex justify-between text-[10px] text-zinc-500">
        <span>Ultime 24 ore</span>
        <span>adesso</span>
      </div>
      <Squares cells={q.day} onHover={setHover} />
      <div className="mt-1.5 min-h-4 text-[11px]">{hover ? cellText(hover) : summary}</div>
      {q.inetUnmeasurable && <div className="mt-0.5 text-[10px] text-zinc-500">Internet non risponde ai ping da un'ora mentre il router sì: la tua rete li blocca, conta solo il router.</div>}
      <div className="mt-1 flex flex-wrap gap-x-3 text-[10px] text-zinc-500">
        {(["green", "yellow", "red"] as NetGrade[]).map((g) => (
          <span key={g} className="flex items-center gap-1">
            <span className={`inline-block size-2 rounded-[2px] ${GRADE_BG[g]}`} />
            {GRADE_TEXT[g]}
          </span>
        ))}
        <span className="flex items-center gap-1">
          <span className="inline-block size-2 rounded-[2px] bg-zinc-200 dark:bg-zinc-800" />
          nessun dato
        </span>
      </div>
    </Section>
  );
}

const ms = (v: number) => `${v < 10 ? v.toFixed(1).replace(".", ",") : Math.round(v)} ms`;

function NetApps({ d }: { d: NetDetail | null }) {
  return (
    <Section title="App che usano più rete">
      {d && !d.appsAvailable && <div className="text-zinc-500">Non disponibile su questo sistema</div>}
      {d?.appsAvailable && !d.appsReady && <div className="text-zinc-500">In lettura…</div>}
      {d?.appsReady && d.topNet.length === 0 && <div className="text-zinc-500">Nessuna app sta usando la rete</div>}
      {d?.appsReady && d.topNet.length > 0 && (
        <>
          <div className="flex gap-2 px-1 text-[10px] text-zinc-500">
            <span className="min-w-0 flex-1" />
            <span className="w-20 text-right">In arrivo</span>
            <span className="w-20 text-right">In uscita</span>
          </div>
          {d.topNet.map((a) => (
            <div key={a.name} className="flex items-baseline gap-2 px-1 py-0.5">
              <span className="min-w-0 flex-1 truncate">{a.name}</span>
              <span className="w-20 text-right tabular-nums">{a.rx > 0 ? rate(a.rx) : "–"}</span>
              <span className="w-20 text-right tabular-nums">{a.tx > 0 ? rate(a.tx) : "–"}</span>
            </div>
          ))}
          {d.topNet.some((a) => /netbird/i.test(a.name)) && <div className="mt-0.5 text-[10px] text-zinc-500">NetBird conta anche il traffico delle altre app che passa nella VPN.</div>}
        </>
      )}
    </Section>
  );
}

/** The router with its answer times over the last minute, and the public address. */
function Router({ d, hist, now }: { d: NetDetail | null; hist: SysPoint[]; now: number }) {
  const recent = useMemo(() => hist.filter((p) => p.t >= now - 60_000), [hist, now]);
  const times = useMemo(() => recent.map((p) => p.t), [recent]);
  const ser = useMemo(() => [{ label: "Risposta del router", values: series(recent, "ping") }], [recent]);
  const pings = recent.filter((p) => p.ping != null).length;
  return (
    <Section title="Router e Internet">
      <Row label="Router" value={d?.gateway ? <span className="select-text">{d.gateway + (d.iface ? ` (${d.iface})` : "")}</span> : d ? "non trovato" : "…"} />
      <Row label="Risposta del router" title="Quanto ci mette il router a rispondere (ping), ogni 2 secondi" value={d?.pingLost ? <span className="text-amber-600 dark:text-amber-400">● nessuna risposta</span> : d?.pingMs != null ? ms(d.pingMs) : "…"} />
      {pings > 1 && (
        <div className="mt-1">
          <TimeChart times={times} series={ser} range={60_000} now={now} fmt={(v) => ms(v).replace(" ", "")} tip={ms} height={56} />
          <div className="pl-[34px] text-[10px] text-zinc-500">Ultimo minuto</div>
        </div>
      )}
      <Row label="IP pubblico" title="Come ti vedono i siti; chiesto ad api.ipify.org al massimo ogni 5 minuti, solo col pannello aperto" value={d?.publicIp ? <span className="select-text">{d.publicIp}</span> : d?.publicIpOff ? "spento nelle Impostazioni" : d?.publicIpFailed ? "non disponibile" : "…"} />
    </Section>
  );
}

function DiskPanel({ s, hist, range, now }: View) {
  const times = useMemo(() => hist.map((p) => p.t), [hist]);
  const ser = useMemo(() => [{ label: "Lettura", values: series(hist, "rd") }, { label: "Scrittura", values: series(hist, "wr") }], [hist]);
  const from = now - range;
  return (
    <>
      <div className="px-3 pb-2">
        <TimeChart times={times} series={ser} range={range} now={now} fmt={(v) => diskSize(v).replace(" ", "")} tip={rate} mirror />
      </div>
      <Section title="Adesso">
        <Row label="Lettura · scrittura" value={`${rate(s.diskRead)} · ${rate(s.diskWrite)}`} />
        <Row label="Picco nel periodo" value={`${rate(peak(hist, "rd", from))} · ${rate(peak(hist, "wr", from))}`} />
      </Section>
      <Section title="Volumi">
        {s.volumes.length === 0 && <div className="text-zinc-500">Nessun volume</div>}
        {s.volumes.map((v) => (
          <BarRow key={v.mount} name={v.name} frac={v.total ? (v.total - Math.min(v.avail, v.total)) / v.total : 0} value={diskSize(v.avail)} title={`${diskSize(v.avail)} liberi di ${diskSize(v.total)} (${v.mount})`} onClick={() => void panelApi.goto("disk")} />
        ))}
        <div className="mt-0.5 text-[10px] text-zinc-500">Barra: spazio usato · numero: spazio libero</div>
      </Section>
      <Section title="App che leggono e scrivono di più">
        {s.topDisk.length === 0 && <div className="text-zinc-500">Nessuna app sta leggendo o scrivendo</div>}
        {s.topDisk.length > 0 && (
          <div className="flex gap-2 px-1 text-[10px] text-zinc-500">
            <span className="min-w-0 flex-1" />
            <span className="w-20 text-right">Lettura</span>
            <span className="w-20 text-right">Scrittura</span>
          </div>
        )}
        {s.topDisk.map((a) => (
          <div key={a.name} className="flex items-baseline gap-2 px-1 py-0.5">
            <span className="min-w-0 flex-1 truncate">{a.name}</span>
            <span className="w-20 text-right tabular-nums">{a.read > 0 ? rate(a.read) : "–"}</span>
            <span className="w-20 text-right tabular-nums">{a.write > 0 ? rate(a.write) : "–"}</span>
          </div>
        ))}
      </Section>
      <Section title="In Skipper">
        <Link label="Apri Spazio su disco…" target="disk" />
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

function BatPanel({ s, hist, range, now }: View) {
  const times = useMemo(() => hist.map((p) => p.t), [hist]);
  const ser = useMemo(() => [{ label: "Carica", values: series(hist, "bat") }], [hist]);
  const b = s.battery;
  const state: Record<string, string> = { charging: "in carica", "finishing charge": "quasi carica", charged: "carica", discharging: "in uso", "AC attached": "collegata, non in carica" };
  const charging = b?.state === "charging" || b?.state === "finishing charge";
  return (
    <>
      <div className="px-3 pb-2">
        <TimeChart times={times} series={ser} range={range} now={now} max={100} fmt={pct} />
      </div>
      <Section title="Adesso">
        {!b && <div className="text-zinc-500">Nessuna batteria</div>}
        {b && (
          <>
            <Row label="Batteria" value={`${b.pct}% · ${state[b.state] ?? b.state}`} />
            {b.remaining && <Row label={charging ? "Carica completa fra" : "Autonomia"} value={b.remaining} />}
            <Row label="Alimentazione" value={b.onAc ? "rete elettrica" : "batteria"} />
          </>
        )}
      </Section>
      <Section title="In Skipper">
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

// ---------- Claude ----------

const PLANS: Record<string, string> = { free: "Free", pro: "Pro", max: "Max", team: "Team", enterprise: "Enterprise" };

/** «tra 2 h 13 min», «tra 3 g 4 h». */
function until(ms: number, now: number): string {
  const m = Math.max(0, Math.round((ms - now) / 60_000));
  if (m < 1) return "a momenti";
  const d = Math.floor(m / 1440);
  const h = Math.floor((m % 1440) / 60);
  const mm = m % 60;
  return d ? `tra ${d} g ${h} h` : h ? `tra ${h} h ${mm} min` : `tra ${mm} min`;
}

/** «alle 18:20», «venerdì 27 alle 13:00». */
function at(ms: number, now: number): string {
  const d = new Date(ms);
  const hm = d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === new Date(now).toDateString()) return `alle ${hm}`;
  return `${d.toLocaleDateString("it-IT", { weekday: "long", day: "numeric" })} alle ${hm}`;
}

function ago(ms: number, now: number): string {
  const m = Math.round((now - ms) / 60_000);
  return m < 1 ? "adesso" : m < 60 ? `${m} min fa` : `${Math.round(m / 60)} h fa`;
}

function windowLabel(w: ClaudeWindow): string {
  switch (w.kind) {
    case "session":
      return "Sessione (5 ore)";
    case "week":
      return "Settimana, tutti i modelli";
    case "model":
      return `Settimana, ${w.model ?? ""}`;
    default:
      return w.label;
  }
}

const levelBg = (v: number) => (v < 60 ? "bg-emerald-500" : v < 85 ? "bg-amber-500" : "bg-red-500");

function Limit({ w, now }: { w: ClaudeWindow; now: number }) {
  const reset = w.resetsAt != null ? `Si azzera ${until(w.resetsAt, now)} · ${at(w.resetsAt, now)}` : w.resets ? `Si azzera ${w.resets}` : "";
  return (
    <div className="py-1">
      <div className="flex items-baseline justify-between gap-3">
        <span>{windowLabel(w)}</span>
        <span className="text-sm font-semibold tabular-nums">{pct(w.pct)}</span>
      </div>
      <div className="mt-1 h-2 rounded-full bg-zinc-200 dark:bg-zinc-800" role="img" aria-label={`${windowLabel(w)}: ${pct(w.pct)} usato`}>
        <div className={`h-full rounded-full ${levelBg(w.pct)}`} style={{ width: `${Math.max(w.pct > 0 ? 2 : 0, Math.min(100, w.pct))}%` }} />
      </div>
      {reset && (
        <div className="mt-0.5 text-[10px] text-zinc-500" title={w.resets ?? undefined}>
          {reset}
        </div>
      )}
    </div>
  );
}

const COMPONENT_STATES: Record<string, string> = { degraded_performance: "prestazioni ridotte", partial_outage: "interruzione parziale", major_outage: "interruzione grave", under_maintenance: "in manutenzione" };
const IMPACTS: Record<string, string> = { none: "", minor: "lieve", major: "grave", critical: "critico", maintenance: "manutenzione" };

function Services({ c, now }: { c: ClaudeSnapshot; now: number }) {
  const st = c.status;
  if (!st) return <div className="text-zinc-500">{c.statusError ? `Non raggiungibile: ${c.statusError}` : "In lettura…"}</div>;
  const dot = st.indicator === "none" ? "bg-emerald-500" : st.indicator === "minor" ? "bg-amber-500" : "bg-red-500";
  const label = st.indicator === "none" ? "Tutti i servizi funzionano" : st.description;
  return (
    <>
      <div className="flex items-center gap-1.5 py-px">
        <span className={`inline-block size-2 shrink-0 rounded-full ${dot}`} />
        <span>{label}</span>
        {c.statusAt != null && <span className="ml-auto text-[10px] text-zinc-500">{ago(c.statusAt, now)}</span>}
      </div>
      {st.components.map((x) => (
        <Row key={x.name} label={x.name} value={COMPONENT_STATES[x.status] ?? x.status} />
      ))}
      {st.incidents.map((i) => (
        <button key={i.name} type="button" disabled={!i.url} onClick={() => i.url && void openUrl(i.url).catch(() => {})} className="block w-full rounded px-1 py-0.5 text-left enabled:hover:bg-zinc-100 dark:enabled:hover:bg-zinc-800">
          <span className="text-red-600 dark:text-red-400">●</span> {i.name}
          {IMPACTS[i.impact] ? <span className="text-zinc-500"> · {IMPACTS[i.impact]}</span> : null}
        </button>
      ))}
      <button type="button" onClick={() => void openUrl("https://status.claude.com").catch(() => {})} className="mt-0.5 block w-full rounded px-1 py-0.5 text-left text-sky-700 hover:bg-zinc-100 dark:text-sky-400 dark:hover:bg-zinc-800">
        Apri status.claude.com…
      </button>
    </>
  );
}

const SPANS: Record<string, string> = { "24h": "Ultime 24 ore", "7d": "Ultimi 7 giorni" };
const TOPS: Record<string, string> = { skills: "Skill", subagents: "Subagent" };

function ClaudePanel({ s, now }: View) {
  const c = s.claude;
  const [busy, setBusy] = useState(false);
  // «Aggiorna» pressed: until a new reading arrives (or a fault), at most 35 s.
  useEffect(() => {
    setBusy(false);
  }, [c?.fetched, c?.fault?.message]);
  useEffect(() => {
    if (!busy) return;
    const t = setTimeout(() => setBusy(false), 35_000);
    return () => clearTimeout(t);
  }, [busy]);
  if (!c) return <div className="px-3 pb-3 text-zinc-500">In lettura da Claude Code…</div>;
  const plan = c.account?.plan ? (PLANS[c.account.plan] ?? c.account.plan) : null;
  const windows = c.usage?.windows ?? [];
  return (
    <>
      <div className="flex items-center gap-2 px-3 pb-1.5 text-[11px] text-zinc-500">
        <span className="min-w-0 flex-1 truncate">{[plan && `Piano ${plan}`, c.account?.org].filter(Boolean).join(" · ") || "Abbonamento Claude"}</span>
        {c.fetched != null && <span>{c.loading || busy ? "aggiornamento…" : `letto ${ago(c.fetched, now)}`}</span>}
        <button
          type="button"
          disabled={c.loading || busy}
          onClick={() => {
            setBusy(true);
            void panelApi.claudeRefresh();
          }}
          className="rounded border border-zinc-200 px-1.5 py-px text-[10px] enabled:hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:enabled:hover:bg-zinc-800"
        >
          Aggiorna
        </button>
      </div>
      {c.fault && (
        <div className="mx-3 mb-2 rounded-md bg-amber-50 px-2 py-1.5 text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
          {c.fault.message}
          {windows.length > 0 && <div className="mt-0.5 text-[10px] opacity-80">Sotto, l'ultima lettura riuscita.</div>}
        </div>
      )}
      {windows.length > 0 && (
        <Section title="Limiti">
          {windows.map((w) => (
            <Limit key={w.label} w={w} now={now} />
          ))}
        </Section>
      )}
      {!windows.length && !c.fault && <div className="px-3 pb-2 text-zinc-500">In lettura da Claude Code…</div>}
      {c.raw && (
        <Section title="Risposta di /usage">
          <pre className="max-h-40 overflow-auto font-mono text-[10px] whitespace-pre-wrap text-zinc-600 dark:text-zinc-400">{c.raw}</pre>
        </Section>
      )}
      {(c.usage?.activity.length ?? 0) > 0 && (
        <Section title="Attività di Claude Code su questo Mac">
          {c.usage!.activity.map((p) => (
            <div key={p.span} className="py-0.5">
              <Row label={SPANS[p.span] ?? p.span} value={[p.requests != null && `${p.requests.toLocaleString("it-IT")} richieste`, p.sessions != null && `${p.sessions} sessioni`].filter(Boolean).join(" · ")} />
              {p.top.map(([k, v]) => (
                <Row key={k} label={TOPS[k] ?? k} value={v} />
              ))}
            </div>
          ))}
          {c.usage!.activity[0].tips.length > 0 && (
            <details className="mt-1">
              <summary className="cursor-default text-[10px] text-zinc-500">Cosa pesa di più (consigli di Claude Code, ultime 24 ore)</summary>
              {c.usage!.activity[0].tips.map((t) => (
                <div key={t.text} className="flex gap-2 py-px">
                  <span className="w-8 shrink-0 text-right tabular-nums">{t.pct}%</span>
                  <span className="min-w-0 flex-1 text-zinc-600 dark:text-zinc-400">{t.text}</span>
                </div>
              ))}
            </details>
          )}
        </Section>
      )}
      <Section title="Stato dei servizi Anthropic">
        <Services c={c} now={now} />
      </Section>
      <Section title="In Skipper">
        <Link label="Impostazioni della barra dei menu…" target="settings" />
      </Section>
    </>
  );
}

const TITLES: Record<WidgetKind, string> = { cpu: "CPU", mem: "Memoria", net: "Rete", disk: "Disco", bat: "Batteria", claude: "Claude" };

function headline(kind: WidgetKind, s: SysSample): string {
  switch (kind) {
    case "cpu":
      return pct(s.cpu);
    case "mem":
      return pct(s.memTotal ? (s.memUsed * 100) / s.memTotal : 0);
    case "net":
      return `↓ ${rate(s.netRx)}`;
    case "disk": {
      const v = s.volumes.find((x) => x.mount === "/") ?? s.volumes[0];
      return v ? `${diskSize(v.avail)} liberi` : "";
    }
    case "bat":
      return s.battery ? `${s.battery.pct}%` : "";
    case "claude": {
      const w = s.claude?.usage?.windows ?? [];
      const v = Math.max(-1, ...w.filter((x) => x.kind === "session" || x.kind === "week").map((x) => x.pct));
      return v >= 0 ? pct(v) : "";
    }
  }
}

const MAX_POINTS = 4000;

export function PanelRoot() {
  const [kind, setKind] = useState<WidgetKind | null>(null);
  const [hist, setHist] = useState<SysPoint[]>([]);
  const [sample, setSample] = useState<SysSample | null>(null);
  const [range, setRange] = useState(readRange);
  const [now, setNow] = useState(Date.now());
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const load = () =>
      void panelApi.state().then((st) => {
        setKind(st.kind);
        setHist(st.history);
        setSample(st.sample);
        setNow(Date.now());
      });
    load();
    const un1 = listen<WidgetKind>(PANEL_SHOW_EVENT, () => load());
    const un2 = listen<{ sample: SysSample; point: SysPoint }>(PANEL_DATA_EVENT, (e) => {
      setSample(e.payload.sample);
      setHist((h) => [...(h.length >= MAX_POINTS ? h.slice(-MAX_POINTS + 1) : h), e.payload.point]);
      setNow(Date.now());
    });
    const esc = (e: KeyboardEvent) => e.key === "Escape" && void panelApi.close();
    window.addEventListener("keydown", esc);
    return () => {
      void un1.then((f) => f());
      void un2.then((f) => f());
      window.removeEventListener("keydown", esc);
    };
  }, []);

  // The window takes the content's height.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    let last = 0;
    const ro = new ResizeObserver(() => {
      // Not taller than the screen under the menu bar: the rest scrolls.
      const h = Math.min(Math.ceil(el.getBoundingClientRect().height), window.screen.availHeight - 40);
      if (h !== last) {
        last = h;
        void panelApi.resize(h);
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const pick = (ms: number) => {
    setRange(ms);
    try {
      localStorage.setItem(RANGE_KEY, String(ms));
    } catch {
      /* not remembered */
    }
  };
  const view = sample ? { s: sample, hist, range, now } : null;

  return (
    <div ref={root} className="bg-white text-xs text-zinc-900 dark:bg-zinc-900 dark:text-zinc-100">
      <div className="flex items-center gap-2 px-3 pt-2.5 pb-1.5">
        <span className="font-semibold">{kind ? TITLES[kind] : "…"}</span>
        <span className="text-sm font-semibold tabular-nums">{kind && sample ? headline(kind, sample) : ""}</span>
        <div className="flex-1" />
        <div className={`${kind === "claude" ? "hidden" : "flex"} rounded-md border border-zinc-200 p-px dark:border-zinc-700`} role="group" aria-label="Periodo del grafico">
          {RANGES.map((r) => (
            <button key={r.ms} type="button" onClick={() => pick(r.ms)} aria-pressed={range === r.ms} className={`rounded px-1.5 py-px text-[10px] ${range === r.ms ? "bg-zinc-200 font-medium dark:bg-zinc-700" : "text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"}`}>
              {r.label}
            </button>
          ))}
        </div>
      </div>
      {!view && <div className="px-3 pb-3 text-zinc-500">In lettura…</div>}
      {view && kind === "cpu" && <CpuPanel {...view} />}
      {view && kind === "mem" && <MemPanel {...view} />}
      {view && kind === "net" && <NetPanel {...view} />}
      {view && kind === "disk" && <DiskPanel {...view} />}
      {view && kind === "bat" && <BatPanel {...view} />}
      {view && kind === "claude" && <ClaudePanel {...view} />}
    </div>
  );
}
