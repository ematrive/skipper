/**
 * «Questo Mac → Seriale» (src/lib/serial.ts, src-tauri/src/serial.rs): the ports of the Mac and the
 * saved profiles on the left, one tab per open port. A tab shows the port as a terminal (consoles
 * of switches, routers, firewalls) or as messages with their time, in text or hex (boards, PLCs,
 * binary protocols), with a bar to send text or hex and quick commands. Break, DTR, RTS, the speed
 * changed on the fly, a log file with the time of each line, export.
 */
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { Cable, Circle, Download, Eraser, FileText, Network, Plug, Plus, RefreshCw, Send, Settings2, SquareTerminal, Unplug, X, Zap } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useActive } from "../../lib/active";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { notify, notifyError } from "../../lib/notify";
import {
  BAUDS,
  bytesToSend,
  defaultConfig,
  defaultOptions,
  ENDING,
  ENDING_LABEL,
  fromB64,
  isNetwork,
  serialApi,
  shortConfig,
  timeLabel,
  toHex,
  toMessages,
  visible,
  type Chunk,
  type LineEnding,
  type ModemLines,
  type PortInfo,
  type QuickSend,
  type SerialConfig,
  type SerialEvent,
  type SerialOptions,
  type SerialProfile,
} from "../../lib/serial";
import { SerialTerm, type SerialTermApi } from "./SerialTerm";

interface Tab {
  id: string;
  label: string;
  profileId: string | null;
  config: SerialConfig;
  opts: SerialOptions;
  quick: QuickSend[];
}

const baseName = (path: string) => path.split("/").pop()?.replace(/^cu\./, "") || path;
const newId = () => `ser-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;

/** The settings of a port (a new one, or a tab or profile changed): null if cancelled. */
async function askConfig(title: string, config: SerialConfig, opts: SerialOptions, name: string, nameLabel: string, confirmLabel: string) {
  const net = isNetwork(config.path);
  const v = await formDialog({
    title,
    body: net ? "Server seriale di rete in modalità TCP grezza (Moxa, Lantronix…): velocità e formato si impostano sul server." : "Le impostazioni sono sul manuale del dispositivo: molte console di rete usano 9600 8N1, le schede 115200 8N1.",
    confirmLabel,
    fields: [
      { name: "path", label: "Porta (o host:porta per un server seriale di rete)", value: config.path, placeholder: "/dev/cu.usbserial-… oppure 10.0.0.20:4001" },
      { name: "baud", label: "Velocità (baud)", value: String(config.baud), placeholder: "9600, 115200 o un valore libero" },
      { name: "format", label: "Bit di dati, parità, bit di stop", value: `${config.dataBits}${config.parity[0].toUpperCase()}${config.stopBits}`, options: ["8N1", "8E1", "8O1", "8N2", "7E1", "7O1", "7N1", "7E2"].map((f) => ({ value: f, label: f })) },
      { name: "flow", label: "Controllo di flusso", value: config.flow, options: [{ value: "none", label: "Nessuno" }, { value: "rtscts", label: "Hardware (RTS/CTS)" }, { value: "xonxoff", label: "Software (XON/XOFF)" }] },
      { name: "ending", label: "Fine riga in invio (Invio nel terminale)", value: opts.lineEnding, options: (["cr", "crlf", "lf", "none"] as LineEnding[]).map((e) => ({ value: e, label: ENDING_LABEL[e] })) },
      { name: "lf", label: "Un \\n ricevuto va anche a capo (schede che mandano solo \\n)", checkbox: true, value: opts.lfAsCrLf ? "1" : "" },
      { name: "echo", label: "Eco locale: mostra anche quello che invii", checkbox: true, value: opts.echo ? "1" : "" },
      { name: "delay", label: "Pausa tra i caratteri inviati (ms, 0 = nessuna)", value: String(opts.charDelayMs) },
      { name: "name", label: nameLabel, value: name, placeholder: "Es. Switch HP ufficio" },
    ],
  });
  if (!v) return null;
  const path = v.path.trim();
  if (!path) return notify("Manca la porta", "err"), null;
  const baud = Number(v.baud);
  if (!isNetwork(path) && (!Number.isInteger(baud) || baud < 50 || baud > 12_000_000)) return notify(`Velocità non valida: ${v.baud}`, "err"), null;
  const f = v.format;
  const next: SerialConfig = {
    path,
    baud: baud || config.baud,
    dataBits: Number(f[0]) as SerialConfig["dataBits"],
    parity: f[1] === "E" ? "even" : f[1] === "O" ? "odd" : "none",
    stopBits: Number(f[2]) as 1 | 2,
    flow: v.flow as SerialConfig["flow"],
  };
  const nextOpts: SerialOptions = { ...opts, lineEnding: v.ending as LineEnding, lfAsCrLf: v.lf === "1", echo: v.echo === "1", charDelayMs: Math.max(0, Math.min(1000, Number(v.delay) || 0)) };
  return { config: next, opts: nextOpts, name: v.name.trim() };
}

export function SerialView() {
  const side = usePaneSize("serialSide", { def: 250, min: 180, max: 480 });
  const active = useActive();
  const [ports, setPorts] = useState<PortInfo[] | null>(null);
  const [profiles, setProfiles] = useState<SerialProfile[]>([]);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [cur, setCur] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const refresh = () => void serialApi.ports().then(setPorts, (e) => (notifyError(e, "Porte seriali non lette"), setPorts([])));
  useEffect(() => void serialApi.profiles().then(setProfiles, () => {}), []);
  // Adapters plugged and unplugged: the list follows (and a tab whose adapter is back reconnects).
  useEffect(() => {
    if (!active) return;
    refresh();
    const iv = window.setInterval(refresh, 2000);
    return () => window.clearInterval(iv);
  }, [active]); // eslint-disable-line react-hooks/exhaustive-deps

  const saveProfiles = (next: SerialProfile[]) => {
    setProfiles(next);
    void serialApi.saveProfiles(next).catch((e) => notifyError(e, "Profili non salvati"));
  };

  const openTab = (t: Omit<Tab, "id">) => {
    const busy = tabs.find((x) => x.config.path === t.config.path);
    if (busy) return setCur(busy.id);
    const tab = { ...t, id: newId() };
    setTabs((v) => [...v, tab]);
    setCur(tab.id);
  };

  const newPort = async (path: string) => {
    const r = await askConfig(isNetwork(path) || !path ? "Collega un server seriale di rete" : `Collega ${baseName(path)}`, defaultConfig(path), defaultOptions(), "", "Salva come profilo (nome, facoltativo)", "Collega");
    if (!r) return;
    let profileId: string | null = null;
    if (r.name) {
      profileId = newId();
      saveProfiles([...profiles, { id: profileId, name: r.name, config: r.config, opts: r.opts, quick: [] }]);
    }
    openTab({ label: r.name || baseName(r.config.path), profileId, config: r.config, opts: r.opts, quick: [] });
  };

  const openProfile = (p: SerialProfile) => openTab({ label: p.name, profileId: p.id, config: p.config, opts: { ...defaultOptions(), ...p.opts }, quick: p.quick ?? [] });

  const editProfile = async (p: SerialProfile) => {
    const r = await askConfig(`Profilo «${p.name}»`, p.config, { ...defaultOptions(), ...p.opts }, p.name, "Nome del profilo", "Salva");
    if (!r) return;
    saveProfiles(profiles.map((x) => (x.id === p.id ? { ...x, name: r.name || x.name, config: r.config, opts: r.opts } : x)));
  };

  const deleteProfile = async (p: SerialProfile) => {
    if (!(await confirmDialog({ title: `Eliminare il profilo «${p.name}»?`, body: "Le impostazioni e i comandi rapidi del profilo vengono cancellati; la porta non cambia.", confirmLabel: "Elimina", danger: true }))) return;
    saveProfiles(profiles.filter((x) => x.id !== p.id));
  };

  /** A tab changed (options, quick commands, settings): its profile too. */
  const changeTab = (t: Tab) => {
    setTabs((v) => v.map((x) => (x.id === t.id ? t : x)));
    if (t.profileId) setProfiles((ps) => {
      const next = ps.map((p) => (p.id === t.profileId ? { ...p, config: t.config, opts: t.opts, quick: t.quick } : p));
      void serialApi.saveProfiles(next).catch((e) => notifyError(e, "Profilo non salvato"));
      return next;
    });
  };

  const closeTab = (id: string) => {
    setTabs((v) => {
      const next = v.filter((x) => x.id !== id);
      if (cur === id) setCur(next[next.length - 1]?.id ?? null);
      return next;
    });
  };

  const profileOf = (path: string) => profiles.filter((p) => p.config.path === path);

  return (
    <div className="flex h-full min-h-0">
      <aside className="relative flex shrink-0 flex-col overflow-y-auto border-r border-zinc-200 bg-zinc-50/60 text-sm dark:border-zinc-800 dark:bg-zinc-900/40" style={{ width: side.size }}>
        {side.handle}
        <div className="flex items-center gap-1 px-3 pt-2 pb-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
          Porte <div className="flex-1" />
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Aggiorna l'elenco" onClick={refresh}>
            <RefreshCw className="size-3.5" />
          </button>
        </div>
        {ports && !ports.length && <p className="px-3 py-1 text-xs text-zinc-500">Nessuna porta seriale. Collega un adattatore USB-seriale: compare qui da solo, senza driver da installare per i più comuni.</p>}
        {ports?.map((p) => (
          <button key={p.path} data-serial-port={p.path} className="mx-1 flex flex-col items-start rounded px-2 py-1 text-left hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => (p.open ? (tabs.some((t) => t.config.path === p.path) ? setCur(tabs.find((t) => t.config.path === p.path)!.id) : notify(`${baseName(p.path)} è aperta in un'altra finestra di Skipper`, "warn")) : profileOf(p.path)[0] ? openProfile(profileOf(p.path)[0]) : void newPort(p.path))} title={p.path}>
            <span className="flex w-full items-center gap-1.5">
              <Cable className="size-3.5 shrink-0 text-sky-600" />
              <span className="min-w-0 flex-1 truncate font-mono text-xs">{baseName(p.path)}</span>
              {p.open && <Circle className="size-2 shrink-0 fill-emerald-500 text-emerald-500" />}
            </span>
            {(p.hint || profileOf(p.path)[0]) && <span className="ml-5 truncate text-[11px] text-zinc-500">{profileOf(p.path)[0]?.name ?? p.hint}</span>}
          </button>
        ))}
        <button className="mx-1 flex items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800" onClick={() => void newPort("")}>
          <Network className="size-3.5" /> Server seriale di rete (TCP)…
        </button>
        <div className="mt-3 px-3 pb-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">Profili</div>
        {!profiles.length && <p className="px-3 text-xs text-zinc-500">Salva le impostazioni di un dispositivo come profilo quando lo colleghi: lo ritrovi qui, con i suoi comandi rapidi.</p>}
        {profiles.map((p) => (
          <button
            key={p.id}
            data-serial-profile={p.name}
            className="mx-1 flex flex-col items-start rounded px-2 py-1 text-left hover:bg-zinc-200 dark:hover:bg-zinc-800"
            onClick={() => openProfile(p)}
            onContextMenu={(e) => {
              e.preventDefault();
              setMenu({ x: e.clientX, y: e.clientY, items: [{ label: "Collega", onClick: () => openProfile(p) }, { label: "Modifica…", onClick: () => void editProfile(p) }, "sep", { label: "Elimina…", onClick: () => void deleteProfile(p) }] });
            }}
            title={`${p.config.path} · ${shortConfig(p.config)} · tasto destro per modificarlo`}
          >
            <span className="w-full truncate">{p.name}</span>
            <span className="truncate font-mono text-[11px] text-zinc-500">
              {baseName(p.config.path)} · {shortConfig(p.config)}
            </span>
          </button>
        ))}
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        {tabs.length > 0 && (
          <div className="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
            {tabs.map((t) => (
              <div key={t.id} className={`group flex shrink-0 items-center rounded-md text-sm ${cur === t.id ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}>
                <button className="flex max-w-56 items-center gap-1.5 py-1 pl-2.5" onClick={() => setCur(t.id)} title={`${t.config.path} · ${shortConfig(t.config)}`}>
                  {isNetwork(t.config.path) ? <Network className="size-3.5" /> : <Cable className="size-3.5" />}
                  <span className="truncate">{t.label}</span>
                </button>
                <button className="mx-1 rounded p-0.5 opacity-60 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700" title="Chiudi la porta" onClick={() => closeTab(t.id)}>
                  <X className="size-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
        <div className="relative min-h-0 flex-1">
          {tabs.map((t) => (
            <div key={t.id} className={cur === t.id ? "absolute inset-0 flex flex-col" : "hidden"}>
              <SerialSession tab={t} visible={active && cur === t.id} ports={ports} onChange={changeTab} />
            </div>
          ))}
          {!tabs.length && (
            <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm text-zinc-500">
              <Cable className="size-8 text-zinc-400" />
              <p className="max-w-md">Scegli una porta o un profilo a sinistra: la console di uno switch, di un router o di un UPS, una scheda come Arduino o ESP32, un PLC. Puoi vederla come terminale o come messaggi in testo ed esadecimale.</p>
              <button className="btn" onClick={() => void newPort("")}>
                <Network className="size-4" /> Server seriale di rete…
              </button>
            </div>
          )}
        </div>
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** Kept in the window per port: about 2 MB, the oldest dropped first. */
const KEEP_BYTES = 2_000_000;
const SHOWN = 2000;

function SerialSession({ tab, visible: shown, ports, onChange }: { tab: Tab; visible: boolean; ports: PortInfo[] | null; onChange: (t: Tab) => void }) {
  const [status, setStatus] = useState<"connecting" | "open" | "closed">("connecting");
  const [why, setWhy] = useState("");
  /** The adapter went away: it reconnects when it comes back. */
  const [waiting, setWaiting] = useState(false);
  const [lines, setLines] = useState<ModemLines | null>(null);
  const [dtr, setDtr] = useState(true);
  const [rts, setRts] = useState(true);
  const [logging, setLogging] = useState(false);
  const [version, setVersion] = useState(0);
  const [filter, setFilter] = useState("");
  const [input, setInput] = useState("");
  const [hexIn, setHexIn] = useState(false);
  const chunks = useRef<Chunk[]>([]);
  const kept = useRef(0);
  const term = useRef<SerialTermApi>(null);
  const list = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);
  const history = useRef<string[]>([]);
  const histAt = useRef(-1);
  const bump = useRef<number | null>(null);
  const latest = useRef(tab);
  latest.current = tab;
  const net = isNetwork(tab.config.path);
  const o = tab.opts;
  const setOpts = (p: Partial<SerialOptions>) => onChange({ ...tab, opts: { ...tab.opts, ...p } });

  const toTerm = (dir: "rx" | "tx", b: Uint8Array) => {
    const { lfAsCrLf, echo } = latest.current.opts;
    if (dir === "tx" && !echo) return;
    // A bare LF (or, echoed, the CR of Enter) also goes back to the start of the line.
    const out: number[] = [];
    for (let i = 0; i < b.length; i++) {
      const c = b[i];
      if (dir === "rx" && c === 0x0a && lfAsCrLf && b[i - 1] !== 0x0d) out.push(0x0d);
      out.push(c);
      if (dir === "tx" && c === 0x0d && b[i + 1] !== 0x0a) out.push(0x0a);
    }
    term.current?.write(new Uint8Array(out));
  };

  const onEvent = (e: SerialEvent) => {
    if (e.type === "closed") {
      setStatus("closed");
      setWhy(e.reason);
      setLines(null);
      if (!e.requested) setWaiting(!isNetwork(latest.current.config.path));
      return;
    }
    const c: Chunk = { ts: e.ts, dir: e.dir, bytes: fromB64(e.b64) };
    chunks.current.push(c);
    kept.current += c.bytes.length;
    while (kept.current > KEEP_BYTES && chunks.current.length > 1) kept.current -= chunks.current.shift()!.bytes.length;
    toTerm(c.dir, c.bytes);
    if (bump.current === null) bump.current = window.setTimeout(() => ((bump.current = null), setVersion((v) => v + 1)), 120);
  };

  /** The opening the events belong to: the previous one's «closed» (its reader stops up to 200 ms later) is ignored. */
  const gen = useRef(0);
  const connect = async () => {
    const g = ++gen.current;
    setStatus("connecting");
    setWhy("");
    setWaiting(false);
    try {
      await serialApi.open(tab.id, latest.current.label, latest.current.config, (e) => g === gen.current && onEvent(e));
      if (g !== gen.current) return;
      setStatus("open");
      setDtr(true);
      setRts(true);
      setLogging(false);
      term.current?.focus();
    } catch (e) {
      if (g !== gen.current) return;
      setStatus("closed");
      setWhy(e instanceof Error ? e.message : String((e as { message?: string })?.message ?? e));
    }
  };

  useEffect(() => {
    void connect();
    return () => {
      gen.current++;
      void serialApi.close(tab.id);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // The adapter is back (same device name): open again.
  useEffect(() => {
    if (waiting && status === "closed" && ports?.some((p) => p.path === tab.config.path && !p.open)) void connect();
  }, [ports, waiting, status]); // eslint-disable-line react-hooks/exhaustive-deps

  // The modem lines of an adapter, while the tab is in front.
  useEffect(() => {
    if (!shown || status !== "open" || net) return;
    const read = () => void serialApi.signal(tab.id, {}).then(setLines, () => setLines(null));
    read();
    const iv = window.setInterval(read, 1500);
    return () => window.clearInterval(iv);
  }, [shown, status, net, tab.id]);

  const send = async (bytes: Uint8Array, typed = false) => {
    if (status !== "open") return notify("La porta non è aperta", "err");
    if (!bytes.length) return;
    // Typed keys do not come back as messages: echoed here.
    if (typed) toTerm("tx", bytes);
    try {
      await serialApi.write(tab.id, bytes, latest.current.opts.charDelayMs, typed);
    } catch (e) {
      notifyError(e, "Invio non riuscito");
    }
  };

  /** Typed in the terminal: Enter becomes the profile's line ending. */
  const typed = (b: Uint8Array) => {
    const end = latest.current.opts.lineEnding;
    if (end === "cr" || end === "none" || !b.includes(0x0d)) return void send(b, true);
    const out: number[] = [];
    for (const c of b) {
      if (c === 0x0d) for (const x of ENDING[end]) out.push(x.charCodeAt(0));
      else out.push(c);
    }
    void send(new Uint8Array(out), true);
  };

  const sendInput = (text = input, hex = hexIn) => {
    let bytes: Uint8Array;
    try {
      bytes = bytesToSend(text, hex, latest.current.opts.lineEnding);
    } catch (e) {
      return notify((e as Error).message, "err");
    }
    void send(bytes);
    if (text === input) {
      if (text && history.current[0] !== text) history.current.unshift(text);
      history.current = history.current.slice(0, 50);
      histAt.current = -1;
      setInput("");
    }
  };

  const signal = async (s: { dtr?: boolean; rts?: boolean; brk?: number }) => {
    try {
      setLines(await serialApi.signal(tab.id, s));
      if (s.dtr !== undefined) setDtr(s.dtr);
      if (s.rts !== undefined) setRts(s.rts);
      if (s.brk) notify("Break inviato");
    } catch (e) {
      notifyError(e, "Segnale non inviato");
    }
  };

  const setBaud = async (baud: number) => {
    const config = { ...tab.config, baud };
    try {
      if (status === "open") await serialApi.reconfigure(tab.id, config);
      onChange({ ...tab, config });
    } catch (e) {
      notifyError(e, "Velocità non cambiata");
    }
  };

  const settings = async () => {
    const r = await askConfig(`Impostazioni di ${tab.label}`, tab.config, tab.opts, tab.label, "Nome della scheda", "Applica");
    if (!r) return;
    const samePort = r.config.path === tab.config.path;
    const next = { ...tab, label: r.name || tab.label, config: r.config, opts: r.opts };
    onChange(next);
    latest.current = next;
    try {
      if (samePort && status === "open" && !net) await serialApi.reconfigure(tab.id, r.config);
      else if (!samePort || JSON.stringify(r.config) !== JSON.stringify(tab.config)) await connect();
    } catch (e) {
      notifyError(e, "Impostazioni non applicate");
    }
  };

  const stamp = () => new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-");
  const fileName = (ext: string) => `seriale_${tab.label.replace(/[^\w.-]+/g, "-")}_${stamp()}.${ext}`;

  const toggleLog = async () => {
    try {
      if (logging) {
        await serialApi.log(tab.id, null);
        setLogging(false);
        return;
      }
      const path = await saveDialog({ title: "Registra la porta in un file", defaultPath: fileName("log") });
      if (!path) return;
      await serialApi.log(tab.id, path, `${tab.label} · ${tab.config.path} · ${shortConfig(tab.config)} · ${new Date().toLocaleString("it-IT")}`);
      setLogging(true);
      notify("Registrazione avviata: ogni riga con la sua ora");
    } catch (e) {
      notifyError(e, "Registrazione non avviata");
    }
  };

  const clear = () => {
    chunks.current = [];
    kept.current = 0;
    term.current?.clear();
    setVersion((v) => v + 1);
  };

  // Only while shown: a talkative board would make it run every 120 ms on up to 2 MB.
  const showing = shown && o.view === "messages";
  const messages = useMemo(() => (showing ? toMessages(chunks.current, o.gapMs) : []), [version, o.gapMs, showing]); // eslint-disable-line react-hooks/exhaustive-deps
  const filtered = useMemo(() => {
    const f = filter.trim().toLowerCase();
    if (!f) return messages;
    return messages.filter((m) => visible(m.bytes).toLowerCase().includes(f) || toHex(m.bytes).toLowerCase().includes(f));
  }, [messages, filter]);
  const rows = filtered.slice(-SHOWN);

  useEffect(() => {
    const el = list.current;
    if (el && atBottom.current) el.scrollTop = el.scrollHeight;
  }, [rows.length, version, o.view]);

  const exportMessages = async (fmt: "txt" | "csv") => {
    const path = await saveDialog({ title: "Esporta i messaggi", defaultPath: fileName(fmt) });
    if (!path) return;
    const q = (s: string) => `"${s.replace(/"/g, '""')}"`;
    const text =
      fmt === "csv"
        ? ["ora,direzione,testo,hex", ...filtered.map((m) => [new Date(m.ts).toISOString(), m.dir === "rx" ? "ricevuto" : "inviato", q(visible(m.bytes)), q(toHex(m.bytes))].join(","))].join("\n")
        : filtered.map((m) => `${timeLabel(m.ts)} ${m.dir === "rx" ? "<" : ">"} ${o.show === "hex" ? toHex(m.bytes) : visible(m.bytes)}`).join("\n");
    await invoke("save_local_text", { path, text }).then(() => notify("Messaggi esportati"), (e) => notifyError(e, "Esportazione non riuscita"));
  };

  const addQuick = async () => {
    const v = await formDialog({
      title: "Nuovo comando rapido",
      body: tab.profileId ? "Resta nel profilo di questa porta." : "Resta finché la scheda è aperta: salva la porta come profilo (Impostazioni) per tenerlo.",
      confirmLabel: "Aggiungi",
      fields: [
        { name: "name", label: "Nome", placeholder: "Es. Riavvia" },
        { name: "data", label: "Da inviare", value: input, placeholder: "AT+RST, oppure 01 03 00 00 00 0A in esadecimale" },
        { name: "hex", label: "In esadecimale", checkbox: true, value: hexIn ? "1" : "" },
      ],
    });
    if (!v || !v.data.trim()) return;
    if (v.hex === "1") {
      try {
        bytesToSend(v.data, true, "none");
      } catch (e) {
        return notify((e as Error).message, "err");
      }
    }
    onChange({ ...tab, quick: [...tab.quick, { name: v.name.trim() || v.data.trim().slice(0, 20), data: v.data, hex: v.hex === "1" }] });
  };
  const [quickMenu, setQuickMenu] = useState<{ x: number; y: number; i: number } | null>(null);

  const dot = (on: boolean | undefined, label: string, title: string) => (
    <span className={`rounded px-1 font-mono text-[10px] ${on ? "bg-emerald-500/20 text-emerald-700 dark:text-emerald-300" : "text-zinc-400"}`} title={title}>
      {label}
    </span>
  );
  const seg = (on: boolean) => `px-2 py-0.5 ${on ? "bg-white shadow-sm dark:bg-zinc-700" : "text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"}`;

  return (
    <div className="flex h-full min-h-0 flex-col" data-serial-session={tab.label}>
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        <span className={`flex items-center gap-1 rounded px-1.5 py-0.5 ${status === "open" ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300" : status === "connecting" ? "text-zinc-500" : "bg-amber-500/15 text-amber-700 dark:text-amber-300"}`}>
          <Circle className={`size-2 ${status === "open" ? "fill-emerald-500 text-emerald-500" : "fill-current"}`} />
          {status === "open" ? "aperta" : status === "connecting" ? "apertura…" : "chiusa"}
        </span>
        <span className="font-mono text-zinc-600 dark:text-zinc-400" title={tab.config.path}>
          {baseName(tab.config.path)}
        </span>
        {!net && (
          <select className="field w-auto py-0 text-xs" value={BAUDS.includes(tab.config.baud) ? tab.config.baud : "x"} onChange={(e) => e.target.value !== "x" && void setBaud(Number(e.target.value))} title="Velocità: cambia senza chiudere la porta">
            {!BAUDS.includes(tab.config.baud) && <option value="x">{tab.config.baud}</option>}
            {BAUDS.map((b) => (
              <option key={b} value={b}>
                {b}
              </option>
            ))}
          </select>
        )}
        <span className="text-zinc-500">{shortConfig(tab.config).replace(/^\d+ /, "")}</span>
        <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void settings()} title="Impostazioni della porta, fine riga, eco, nome">
          <Settings2 className="size-3.5" />
        </button>
        {!net && status === "open" && (
          <>
            <span className="mx-1 h-4 w-px bg-zinc-300 dark:bg-zinc-700" />
            <button className={`btn px-1.5 py-0.5 text-xs ${dtr ? "" : "opacity-60"}`} onClick={() => void signal({ dtr: !dtr })} title={`DTR ${dtr ? "attivo" : "spento"}: clic per ${dtr ? "spegnerlo" : "attivarlo"} (molte schede si riavviano quando cambia)`}>
              DTR {dtr ? "on" : "off"}
            </button>
            <button className={`btn px-1.5 py-0.5 text-xs ${rts ? "" : "opacity-60"}`} onClick={() => void signal({ rts: !rts })} title={`RTS ${rts ? "attivo" : "spento"}`}>
              RTS {rts ? "on" : "off"}
            </button>
            <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void signal({ brk: 500 })} title="Break di mezzo secondo (ROM monitor dei Cisco, recupero password)">
              <Zap className="size-3.5" /> Break
            </button>
            {lines && (
              <span className="flex items-center gap-0.5">
                {dot(lines.cts, "CTS", "Clear To Send")}
                {dot(lines.dsr, "DSR", "Data Set Ready")}
                {dot(lines.cd, "CD", "Carrier Detect")}
                {dot(lines.ri, "RI", "Ring Indicator")}
              </span>
            )}
          </>
        )}
        <div className="flex-1" />
        <div className="flex overflow-hidden rounded-md bg-zinc-100 dark:bg-zinc-800">
          <button className={seg(o.view === "terminal")} onClick={() => setOpts({ view: "terminal" })} title="Come terminale: console di switch, router, firewall">
            <SquareTerminal className="inline size-3.5" /> Terminale
          </button>
          <button className={seg(o.view === "messages")} onClick={() => setOpts({ view: "messages" })} title="Come messaggi, con l'ora, in testo o esadecimale">
            <FileText className="inline size-3.5" /> Messaggi
          </button>
        </div>
        <button className={`btn px-1.5 py-0.5 text-xs ${logging ? "border-red-500 text-red-600" : ""}`} disabled={status !== "open"} onClick={() => void toggleLog()} title={logging ? "Ferma la registrazione" : "Registra tutto in un file, ogni riga con la sua ora"}>
          <Circle className={`size-2.5 ${logging ? "fill-red-500 text-red-500" : ""}`} /> {logging ? "REC" : "Registra"}
        </button>
        <button className="btn px-1.5 py-0.5 text-xs" onClick={clear} title="Pulisci (⌘K nel terminale)">
          <Eraser className="size-3.5" />
        </button>
      </div>
      {status === "closed" && (
        <div className="flex shrink-0 items-center gap-2 border-b border-amber-300 bg-amber-50 px-3 py-1.5 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-200">
          <Unplug className="size-3.5 shrink-0" />
          <span className="min-w-0 flex-1 truncate select-text" title={why}>
            {why || "Porta chiusa"}
            {waiting && " · si ricollega da sola quando l'adattatore torna"}
          </span>
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void connect()}>
            <Plug className="size-3.5" /> Riconnetti
          </button>
        </div>
      )}
      <div className="relative min-h-0 flex-1">
        <div className={o.view === "terminal" ? "absolute inset-0" : "hidden"}>
          <SerialTerm ref={term} onInput={typed} />
        </div>
        {o.view === "messages" && (
          <div className="absolute inset-0 flex flex-col">
            <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
              <div className="flex overflow-hidden rounded-md bg-zinc-100 dark:bg-zinc-800">
                {(["text", "hex", "both"] as const).map((s) => (
                  <button key={s} className={seg(o.show === s)} onClick={() => setOpts({ show: s })}>
                    {s === "text" ? "Testo" : s === "hex" ? "Hex" : "Entrambi"}
                  </button>
                ))}
              </div>
              <input className="field w-48 py-0.5 text-xs" placeholder="Filtra (testo o hex)" value={filter} onChange={(e) => setFilter(e.target.value)} />
              <label className="flex items-center gap-1 text-zinc-500" title="Una pausa più lunga di questa chiude il messaggio ricevuto (anche un a capo lo chiude)">
                pausa
                <input className="field w-14 py-0.5 text-xs" type="number" min={1} max={5000} value={o.gapMs} onChange={(e) => setOpts({ gapMs: Math.max(1, Math.min(5000, Number(e.target.value) || 50)) })} />
                ms
              </label>
              <div className="flex-1" />
              <span className="text-zinc-500">{filtered.length === messages.length ? `${messages.length} messaggi` : `${filtered.length} di ${messages.length}`}</span>
              <button className="btn px-1.5 py-0.5 text-xs" disabled={!filtered.length} onClick={() => void exportMessages("txt")} title="Esporta in testo">
                <Download className="size-3.5" /> TXT
              </button>
              <button className="btn px-1.5 py-0.5 text-xs" disabled={!filtered.length} onClick={() => void exportMessages("csv")} title="Esporta in CSV (ora, direzione, testo, hex)">
                CSV
              </button>
            </div>
            <div ref={list} className="min-h-0 flex-1 overflow-y-auto font-mono text-xs select-text" onScroll={(e) => (atBottom.current = e.currentTarget.scrollHeight - e.currentTarget.scrollTop - e.currentTarget.clientHeight < 30)}>
              {filtered.length > rows.length && <p className="px-3 py-1 text-zinc-500">… {filtered.length - rows.length} messaggi più vecchi (nel file esportato ci sono tutti)</p>}
              {!messages.length && <p className="p-3 font-sans text-zinc-500">Ancora niente. Quello che arriva e quello che invii compare qui, con l'ora.</p>}
              {rows.map((m, i) => (
                <div key={i} data-serial-msg={m.dir} className={`flex gap-2 border-b border-zinc-100 px-2 py-0.5 dark:border-zinc-900 ${m.dir === "tx" ? "bg-sky-50 dark:bg-sky-950/30" : ""}`}>
                  <span className="shrink-0 text-zinc-400">{timeLabel(m.ts)}</span>
                  <span className={`shrink-0 font-bold ${m.dir === "tx" ? "text-sky-600" : "text-emerald-600"}`} title={m.dir === "tx" ? "Inviato" : "Ricevuto"}>
                    {m.dir === "tx" ? "→" : "←"}
                  </span>
                  <span className="min-w-0 flex-1 break-all whitespace-pre-wrap">
                    {o.show !== "hex" && <span>{visible(m.bytes)}</span>}
                    {o.show === "both" && <br />}
                    {o.show !== "text" && <span className="text-zinc-500">{toHex(m.bytes)}</span>}
                  </span>
                  <span className="shrink-0 text-zinc-400">{m.bytes.length}</span>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-1 border-t border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        {tab.quick.map((q, i) => (
          <button
            key={i}
            className="btn px-2 py-0.5 text-xs"
            disabled={status !== "open"}
            title={`${q.hex ? "Hex: " : ""}${q.data}${q.hex ? "" : ` + ${ENDING_LABEL[o.lineEnding]}`} · tasto destro per toglierlo`}
            onClick={() => sendInput(q.data, q.hex)}
            onContextMenu={(e) => (e.preventDefault(), setQuickMenu({ x: e.clientX, y: e.clientY, i }))}
          >
            {q.name}
          </button>
        ))}
        <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Nuovo comando rapido" onClick={() => void addQuick()}>
          <Plus className="size-3.5" />
        </button>
        <div className="flex overflow-hidden rounded-md bg-zinc-100 dark:bg-zinc-800">
          <button className={seg(!hexIn)} onClick={() => setHexIn(false)} title={`Testo, con ${ENDING_LABEL[o.lineEnding]} in fondo`}>
            Testo
          </button>
          <button className={seg(hexIn)} onClick={() => setHexIn(true)} title="Byte in esadecimale, come 02 41 0D">
            Hex
          </button>
        </div>
        <input
          className="field min-w-40 flex-1 py-0.5 font-mono text-xs"
          data-serial-input
          placeholder={hexIn ? "02 41 0D" : `Testo da inviare (↩ invia con ${ENDING_LABEL[o.lineEnding]}, ↑ i precedenti)`}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") sendInput();
            else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
              const h = history.current;
              if (!h.length) return;
              e.preventDefault();
              histAt.current = Math.max(-1, Math.min(h.length - 1, histAt.current + (e.key === "ArrowUp" ? 1 : -1)));
              setInput(histAt.current < 0 ? "" : h[histAt.current]);
            }
          }}
        />
        <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={status !== "open"} onClick={() => sendInput()}>
          <Send className="size-3.5" /> Invia
        </button>
      </div>
      {quickMenu && (
        <ContextMenu
          x={quickMenu.x}
          y={quickMenu.y}
          onClose={() => setQuickMenu(null)}
          items={[
            { label: `Invia «${tab.quick[quickMenu.i]?.name}»`, onClick: () => tab.quick[quickMenu.i] && sendInput(tab.quick[quickMenu.i].data, tab.quick[quickMenu.i].hex) },
            { label: "Togli", onClick: () => onChange({ ...tab, quick: tab.quick.filter((_, j) => j !== quickMenu.i) }) },
          ]}
        />
      )}
    </div>
  );
}
