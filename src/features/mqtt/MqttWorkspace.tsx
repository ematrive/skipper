/**
 * MQTT broker workspace: subscriptions on the left (saved or on the fly), the received
 * messages as a list or a topic tree, the detail of a message, and the publish bar with
 * history and templates.
 */
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRight, Copy, Download, Eraser, FileText, History, ListTree, MessageSquare, Pause, PencilLine, Play, Plus, Repeat, Search, Send, Star, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, mqttApi, type ConnectionConfig, type MqttEncoding, type MqttEvent, type MqttItem, type MqttMsg, type MqttProps, type MqttPublish, type MqttStatus, type MqttTemplateData, type MqttTopicData } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { formatJson, isJson } from "../../lib/json";
import { usePaneSize } from "../../lib/colwidths";
import { HelpButton } from "../help/HelpButton";

const MAX = 5000;
const RENDER = 1000;
const COLORS = ["#0284c7", "#16a34a", "#ca8a04", "#9333ea", "#dc2626", "#0d9488", "#db2777", "#64748b"];
const COLOR_NAMES = ["azzurro", "verde", "giallo", "viola", "rosso", "verde acqua", "rosa", "grigio"];

type SavedTopic = MqttItem<MqttTopicData>;
/** A row of the Subscriptions panel: saved (persisted) or added on the fly; enabled = subscribed. */
interface SubRow {
  topic: string;
  qos: number;
  active: boolean;
  item?: SavedTopic;
}

type Row = (MqttMsg & { seq: number; notice?: undefined }) | { seq: number; notice: string; atMs: number };
type Msg = MqttMsg & { seq: number };

/** MQTT topic filter match (+ one level, # the rest; $-topics only explicitly). */
export function mqttMatch(filter: string, topic: string): boolean {
  const f = filter.split("/");
  const t = topic.split("/");
  if (topic.startsWith("$") && (f[0] === "+" || f[0] === "#")) return false;
  for (let i = 0; i < f.length; i++) {
    if (f[i] === "#") return true;
    if (i >= t.length) return false;
    if (f[i] !== "+" && f[i] !== t[i]) return false;
  }
  return f.length === t.length;
}

function bytesOf(m: MqttMsg): Uint8Array {
  if (m.payload.hex) return new Uint8Array((m.payload.hex.match(/../g) ?? []).map((h) => parseInt(h, 16)));
  return new TextEncoder().encode(m.payload.text);
}
const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join(" ");
const toB64 = (b: Uint8Array) => btoa(Array.from(b, (x) => String.fromCharCode(x)).join(""));
const time = (ms: number) => new Date(ms).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit", second: "2-digit" }) + "." + String(ms % 1000).padStart(3, "0");

interface TreeNode {
  name: string;
  path: string;
  children: Map<string, TreeNode>;
  count: number;
  last?: Msg;
}

/**
 * Subscriptions changed in a workspace: the other copy of the same resource («Affianca») reads
 * them again (one client per resource, so they are the same subscriptions).
 */
const MQTT_CHANGED = "connector:mqtt-changed";

export function MqttWorkspace({ conn }: { conn: ConnectionConfig }) {
  const v5 = conn.mqtt?.version !== 3;
  const [status, setStatus] = useState<MqttStatus | null>(null);
  const [rows, setRows] = useState<Row[]>([]);
  const [stats, setStats] = useState<Map<string, { count: number; last: Msg }>>(new Map());
  const [paused, setPaused] = useState(false);
  const pausedRef = useRef(false);
  pausedRef.current = paused;
  const [filter, setFilter] = useState("");
  const [tab, setTab] = useState<"list" | "tree">("list");
  const [sel, setSel] = useState<Msg | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedTopic[]>([]);
  /** On-the-fly topics switched off: kept in the list for the session, ready to be switched on again. */
  const [off, setOff] = useState<[string, number][]>([]);
  const [newTopic, setNewTopic] = useState("");
  const [newQos, setNewQos] = useState(0);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const seq = useRef(0);
  // Resizable: subscriptions column, message list above the detail, publish bar.
  const subsPane = usePaneSize("mqttSubs", { def: 288, min: 200, max: 640 });
  const listPane = usePaneSize("mqttList", { axis: "y", def: 260, min: 80, max: 1200, reserve: 260 });
  const pubPane = usePaneSize("mqttPublish", { axis: "y", def: 124, min: 96, max: 700, edge: "start", reserve: 240 });

  // Publish bar.
  const [pub, setPub] = useState<MqttPublish>({ topic: "", payload: "", encoding: "text", qos: 0, retain: false });
  const [showProps, setShowProps] = useState(false);
  const [userProps, setUserProps] = useState("");
  const [sentNote, setSentNote] = useState<string | null>(null);

  const onEvents = useCallback((batch: MqttEvent[]) => {
    const add: Row[] = [];
    const msgs: Msg[] = [];
    for (const e of batch) {
      if (e.type === "msg") {
        const { type: _t, ...m } = e;
        const msg = { ...m, seq: ++seq.current };
        msgs.push(msg);
        if (!pausedRef.current) add.push(msg);
      } else if (e.type === "state") {
        setStatus((s) => (s ? { ...s, connected: e.connected, error: e.error } : s));
        add.push({ seq: ++seq.current, atMs: Date.now(), notice: e.connected ? "Riconnesso al broker: sottoscrizioni ripristinate." : `Connessione persa: ${e.error ?? "riprovo"}…` });
      } else {
        add.push({ seq: ++seq.current, atMs: Date.now(), notice: e.text });
      }
    }
    if (msgs.length)
      setStats((s) => {
        const n = new Map(s);
        for (const m of msgs) n.set(m.topic, { count: (n.get(m.topic)?.count ?? 0) + 1, last: m });
        return n;
      });
    if (add.length)
      setRows((r) => {
        const next = r.concat(add);
        return next.length > MAX ? next.slice(next.length - MAX) : next;
      });
  }, []);

  // Stream + saved subscriptions (re-applied when the resource is opened).
  useEffect(() => {
    const sid = crypto.randomUUID();
    let live = true;
    void mqttApi.stream(conn.id, sid, onEvents).catch((e) => setError(errMsg(e)));
    (async () => {
      try {
        const [st, items] = await Promise.all([mqttApi.status(conn.id), mqttApi.items<MqttTopicData>(conn.id, "topic")]);
        if (!live) return;
        setSaved(items);
        const missing = items.filter((t) => t.data.active !== false && !st.subscriptions.some(([f]) => f === t.data.topic));
        setStatus(missing.length ? await mqttApi.subscribe(conn.id, missing.map((t) => [t.data.topic, t.data.qos])) : st);
      } catch (e) {
        if (live) setError(errMsg(e));
      }
    })();
    return () => {
      live = false;
      void mqttApi.stop(sid);
    };
  }, [conn.id, onEvents]);

  const me = useMemo(() => crypto.randomUUID(), []);
  const announce = useCallback(() => window.dispatchEvent(new CustomEvent(MQTT_CHANGED, { detail: { connId: conn.id, from: me } })), [conn.id, me]);
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ connId: string; from: string }>).detail;
      if (d.connId !== conn.id || d.from === me) return;
      void Promise.all([mqttApi.status(conn.id), mqttApi.items<MqttTopicData>(conn.id, "topic")])
        .then(([st, items]) => {
          setStatus(st);
          setSaved(items);
        })
        .catch(() => {});
    };
    window.addEventListener(MQTT_CHANGED, on);
    return () => window.removeEventListener(MQTT_CHANGED, on);
  }, [conn.id, me]);

  const subs = status?.subscriptions ?? [];
  const colorOf = useCallback(
    (topic: string) => {
      for (const t of saved) if (mqttMatch(t.data.topic, topic)) return t.data.color;
      const i = subs.findIndex(([f]) => mqttMatch(f, topic));
      return i >= 0 ? COLORS[(saved.length + i) % COLORS.length] : "#a1a1aa";
    },
    [saved, subs],
  );

  const run = async (f: () => Promise<MqttStatus | void>) => {
    setError(null);
    try {
      const st = await f();
      if (st) setStatus(st);
      announce();
    } catch (e) {
      setError(errMsg(e));
    }
  };
  const subscribe = (topic: string, qos: number) => run(() => mqttApi.subscribe(conn.id, [[topic, qos]]));
  const unsubscribe = (topic: string) => run(() => mqttApi.unsubscribe(conn.id, [topic]));
  const saveTopic = async (topic: string, qos: number, active = true) => {
    const item = await mqttApi.saveItem<MqttTopicData>({ id: "", connId: conn.id, kind: "topic", data: { topic, qos, color: COLORS[saved.length % COLORS.length], active } });
    setSaved((s) => [...s, item]);
    setOff((o) => o.filter(([f]) => f !== topic));
    announce();
  };
  const updateSaved = async (item: SavedTopic, data: Partial<MqttTopicData>) => {
    const next = await mqttApi.saveItem({ ...item, data: { ...item.data, ...data } });
    setSaved((s) => s.map((x) => (x.id === item.id ? next : x)));
    announce();
  };
  /** Deletes the saved topic; if it was switched off it stays in the list (for the session). */
  const forget = async (item: SavedTopic) => {
    await mqttApi.deleteItem(item.id);
    setSaved((s) => s.filter((x) => x.id !== item.id));
    announce();
    if (!subs.some(([f]) => f === item.data.topic)) setOff((o) => [...o.filter(([f]) => f !== item.data.topic), [item.data.topic, item.data.qos]]);
  };

  const addTopic = async (andSave: boolean) => {
    const t = newTopic.trim();
    if (!t) return;
    await subscribe(t, newQos);
    if (andSave && !saved.some((s) => s.data.topic === t)) await saveTopic(t, newQos).catch((e) => setError(errMsg(e)));
    setNewTopic("");
  };

  // Subscriptions panel: saved ones (active or not), those added on the fly, and the on-the-fly ones switched off.
  const subRows = useMemo(() => {
    const out: SubRow[] = saved.map((s) => ({
      topic: s.data.topic,
      qos: subs.find(([f]) => f === s.data.topic)?.[1] ?? s.data.qos,
      active: subs.some(([f]) => f === s.data.topic),
      item: s,
    }));
    for (const [f, q] of subs) if (!saved.some((s) => s.data.topic === f)) out.push({ topic: f, qos: q, active: true });
    for (const [f, q] of off) if (!out.some((r) => r.topic === f)) out.push({ topic: f, qos: q, active: false });
    return out;
  }, [saved, subs, off]);

  /** Checkbox / «Disattiva»: the row stays, the broker stops sending. */
  const setEnabled = async (s: SubRow, on: boolean) => {
    await (on ? subscribe(s.topic, s.qos) : unsubscribe(s.topic));
    if (s.item) await updateSaved(s.item, { active: on }).catch((e) => setError(errMsg(e)));
    else setOff((o) => (on ? o.filter(([f]) => f !== s.topic) : [...o.filter(([f]) => f !== s.topic), [s.topic, s.qos]]));
  };
  /** X / «Rimuovi»: unsubscribes and forgets the topic. */
  const remove = async (s: SubRow) => {
    if (s.item && !(await confirmDialog({ title: `Rimuovere ${s.topic}?`, body: "Il topic è salvato: non si riattiverà più alle prossime connessioni.", confirmLabel: "Rimuovi", danger: true }))) return;
    if (s.active) await unsubscribe(s.topic);
    if (s.item) {
      await mqttApi.deleteItem(s.item.id).catch((e) => setError(errMsg(e)));
      setSaved((x) => x.filter((i) => i.id !== s.item!.id));
    }
    setOff((o) => o.filter(([f]) => f !== s.topic));
  };
  /** «Modifica…»: topic, QoS and (saved topics) colour; a changed filter is re-subscribed. */
  const edit = async (s: SubRow) => {
    const color = s.item?.data.color ?? "";
    const v = await formDialog({
      title: "Modifica sottoscrizione",
      fields: [
        { name: "topic", label: "Topic", value: s.topic, placeholder: "es. fabbrica/+/stato" },
        { name: "qos", label: "QoS", value: String(s.qos), options: [0, 1, 2].map((q) => ({ value: String(q), label: `QoS ${q}` })) },
        ...(s.item ? [{ name: "color", label: "Colore", value: COLORS.includes(color) ? color : COLORS[0], options: COLORS.map((c, i) => ({ value: c, label: COLOR_NAMES[i] })) }] : []),
      ],
      confirmLabel: "Salva",
    });
    const topic = v?.topic?.trim();
    if (!v || !topic) return;
    const qos = Number(v.qos);
    if (topic !== s.topic && subRows.some((r) => r.topic === topic)) return setError(`${topic} è già nell'elenco.`);
    if (s.active && (topic !== s.topic || qos !== s.qos)) {
      if (topic !== s.topic) await unsubscribe(s.topic);
      await subscribe(topic, qos);
    }
    if (s.item) await updateSaved(s.item, { topic, qos, color: v.color || color }).catch((e) => setError(errMsg(e)));
    else if (!s.active) setOff((o) => o.map((x) => (x[0] === s.topic ? [topic, qos] : x)));
  };
  const subMenu = (s: SubRow) => (e: React.MouseEvent) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: s.topic },
        { label: "Modifica…", onClick: () => void edit(s) },
        s.active ? { label: "Disattiva", hint: "Resta nell'elenco, spenta", onClick: () => void setEnabled(s, false) } : { label: "Attiva", onClick: () => void setEnabled(s, true) },
        s.item
          ? { label: "Non salvare più", hint: "Resta solo per questa sessione", onClick: () => void forget(s.item!).catch((err) => setError(errMsg(err))) }
          : { label: "Salva", hint: "Si riattiva a ogni connessione", onClick: () => void saveTopic(s.topic, s.qos, s.active).catch((err) => setError(errMsg(err))) },
        "sep",
        { label: "Filtra i messaggi", onClick: () => setFilter(s.topic.replace(/[/]?[#+].*$/, "")) },
        { label: "Copia topic", onClick: () => void navigator.clipboard.writeText(s.topic) },
        "sep",
        { label: "Rimuovi", onClick: () => void remove(s) },
      ],
    });
  };

  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    const r = f ? rows.filter((m) => (m.notice !== undefined ? m.notice.toLowerCase().includes(f) : m.topic.toLowerCase().includes(f) || m.payload.text.toLowerCase().includes(f))) : rows;
    return r;
  }, [rows, filter]);
  const msgCount = rows.filter((r) => r.notice === undefined).length;

  // ---- publish
  const publish = async (m: MqttPublish) => {
    if (!m.topic.trim()) return;
    if (
      conn.production &&
      !(await confirmProd({
        action: `Pubblicare su ${m.topic}`,
        target: conn.name,
        detail: `Dispositivi e servizi iscritti riceveranno il messaggio${m.retain ? " (retain: resta sul broker per chi si iscrive dopo)" : ""}:\n\n${m.payload.slice(0, 400)}`,
        button: "Pubblica",
      }))
    )
      return;
    setError(null);
    try {
      await mqttApi.publish(conn.id, m);
      setSentNote(`inviato alle ${new Date().toLocaleTimeString("it")}`);
    } catch (e) {
      setError(errMsg(e));
    }
  };
  const currentPub = (): MqttPublish => {
    const ups = userProps
      .split("\n")
      .map((l) => l.split("="))
      .filter((p) => p[0]?.trim())
      .map(([k, ...v]) => [k.trim(), v.join("=").trim()] as [string, string]);
    const props: MqttProps | undefined = v5 && showProps ? { ...pub.props, userProperties: ups.length ? ups : undefined } : undefined;
    return { ...pub, topic: pub.topic.trim(), props };
  };
  const loadPub = (m: MqttPublish) => {
    setPub({ topic: m.topic, payload: m.payload, encoding: m.encoding ?? "text", qos: m.qos ?? 0, retain: !!m.retain, props: m.props });
    setUserProps((m.props?.userProperties ?? []).map(([k, v]) => `${k}=${v}`).join("\n"));
    setShowProps(!!m.props && Object.keys(m.props).length > 0);
  };
  const asPublish = (m: Msg): MqttPublish => ({
    topic: m.topic,
    payload: m.payload.hex ? m.payload.hex : m.payload.text,
    encoding: m.payload.hex ? "hex" : "text",
    qos: m.qos,
    retain: m.retain,
    props: m.props,
  });

  const historyMenu = async (e: React.MouseEvent) => {
    const { clientX: x, clientY: y } = e;
    try {
      const sent = await mqttApi.items<MqttPublish>(conn.id, "sent");
      setMenu({
        x,
        y,
        items: sent.length
          ? [{ header: "Ultimi messaggi inviati" }, ...sent.map((s) => ({ key: s.id, label: <span className="font-mono">{s.data.topic}</span>, hint: s.data.payload.slice(0, 80) || "(vuoto)", onClick: () => loadPub(s.data) }))]
          : [{ header: "Nessun messaggio inviato" }],
      });
    } catch (err) {
      setError(errMsg(err));
    }
  };
  const templatesMenu = async (e: React.MouseEvent) => {
    const { clientX: x, clientY: y } = e;
    try {
      const ts = await mqttApi.items<MqttTemplateData>(conn.id, "template");
      setMenu({
        x,
        y,
        items: [
          { header: "Modelli" },
          ...ts.map((t) => ({
            key: t.id,
            label: t.data.name,
            hint: `${t.data.topic}${t.connId ? "" : " · tutti i broker"}`,
            children: [
              { label: "Usa", onClick: () => loadPub(t.data) },
              { label: "Elimina", onClick: () => void mqttApi.deleteItem(t.id).catch((err) => setError(errMsg(err))) },
            ],
          })),
          ...(ts.length ? ["sep" as const] : []),
          { label: "Salva il messaggio come modello…", disabled: !pub.topic.trim(), onClick: () => void saveTemplate() },
        ],
      });
    } catch (err) {
      setError(errMsg(err));
    }
  };
  const saveTemplate = async () => {
    const v = await formDialog({
      title: "Salva come modello",
      fields: [
        { name: "name", label: "Nome", value: pub.topic.split("/").pop() ?? "" },
        { name: "scope", label: "Disponibile per", value: "this", options: [{ value: "this", label: `solo ${conn.name}` }, { value: "all", label: "tutti i broker" }] },
      ],
      confirmLabel: "Salva",
    });
    if (!v?.name?.trim()) return;
    await mqttApi.saveItem<MqttTemplateData>({ id: "", connId: v.scope === "all" ? null : conn.id, kind: "template", data: { ...currentPub(), name: v.name.trim() } }).catch((e) => setError(errMsg(e)));
  };

  const exportMsgs = async (fmt: "json" | "csv") => {
    const list = shown.filter((m): m is Msg => m.notice === undefined);
    const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-");
    const path = await saveDialog({ title: "Esporta i messaggi", defaultPath: `mqtt_${conn.name.replace(/[^\w.-]+/g, "-")}_${stamp}.${fmt}` });
    if (!path) return;
    const text =
      fmt === "json"
        ? JSON.stringify(list.map((m) => ({ time: new Date(m.atMs).toISOString(), topic: m.topic, qos: m.qos, retain: m.retain, payload: m.payload.text, hex: m.payload.hex, props: m.props })), null, 2)
        : ["time,topic,qos,retain,payload", ...list.map((m) => [new Date(m.atMs).toISOString(), m.topic, m.qos, m.retain, m.payload.text].map((v) => `"${String(v).replace(/"/g, '""')}"`).join(","))].join("\n");
    await invoke("save_local_text", { path, text }).catch((e) => setError(errMsg(e)));
  };

  const jsonBad = pub.encoding === "text" && /^\s*[[{]/.test(pub.payload) && !isJson(pub.payload);

  return (
    <div className="flex h-full min-h-0">
      {/* Subscriptions */}
      <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: subsPane.size }}>
        {subsPane.handle}
        <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-1.5 text-xs font-semibold dark:border-zinc-800">
          <span className={`size-2 rounded-full ${status?.connected === false ? "bg-amber-500" : "bg-emerald-500"}`} title={status?.connected === false ? (status.error ?? "riconnessione") : "Connesso"} />
          Sottoscrizioni
          <HelpButton className="ml-auto" topic="mqtt" />
        </div>
        <div className="space-y-1.5 border-b border-zinc-200 p-2 dark:border-zinc-800">
          <input
            className="field py-1 font-mono text-xs"
            placeholder="topic, es. fabbrica/+/stato o #"
            value={newTopic}
            onChange={(e) => setNewTopic(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void addTopic(e.metaKey || e.ctrlKey)}
          />
          <div className="flex items-center gap-1.5">
            <select className="field w-auto py-0.5 text-xs" value={newQos} onChange={(e) => setNewQos(Number(e.target.value))} title="QoS della sottoscrizione">
              <option value={0}>QoS 0</option>
              <option value={1}>QoS 1</option>
              <option value={2}>QoS 2</option>
            </select>
            <button className="btn flex-1 justify-center px-2 py-1 text-xs" onClick={() => void addTopic(false)} disabled={!newTopic.trim()} title="Iscriviti solo per questa sessione (Invio)">
              <Plus className="size-3.5" /> Iscriviti
            </button>
            <button className="btn px-2 py-1 text-xs" onClick={() => void addTopic(true)} disabled={!newTopic.trim()} title="Iscriviti e salva il topic: si riattiva a ogni connessione (⌘Invio)">
              <Star className="size-3.5" />
            </button>
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-auto p-1 text-xs">
          {subRows.map((s) => (
            <div key={s.topic} className={`group flex items-center gap-1.5 rounded px-1.5 py-1 hover:bg-zinc-100 dark:hover:bg-zinc-800 ${s.active ? "" : "text-zinc-400 dark:text-zinc-500"}`} onContextMenu={subMenu(s)}>
              <input type="checkbox" checked={s.active} title={s.active ? "Disattiva (resta nell'elenco)" : "Attiva"} onChange={(e) => void setEnabled(s, e.target.checked)} />
              <button
                className="size-2.5 shrink-0 rounded-full"
                style={{ background: s.item ? s.item.data.color : colorOf(s.topic), opacity: s.active ? 1 : 0.4 }}
                title={s.item ? "Cambia colore" : undefined}
                onClick={() => s.item && void updateSaved(s.item, { color: COLORS[(COLORS.indexOf(s.item.data.color) + 1) % COLORS.length] })}
              />
              <button className="min-w-0 flex-1 truncate text-left font-mono" title={`${s.topic} · clic: filtra i messaggi · tasto destro: modifica, disattiva, rimuovi`} onClick={() => setFilter(s.topic.replace(/[/]?[#+].*$/, ""))}>
                {s.topic}
              </button>
              <span className="text-[10px] text-zinc-500">Q{s.qos}</span>
              <button
                className={`rounded p-0.5 ${s.item ? "text-amber-500" : "text-zinc-400 opacity-0 group-hover:opacity-100"}`}
                title={s.item ? "Salvato: clic per non salvarlo più" : "Salva: si riattiva a ogni connessione"}
                onClick={() => void (s.item ? forget(s.item) : saveTopic(s.topic, s.qos)).catch((e) => setError(errMsg(e)))}
              >
                <Star className={`size-3.5 ${s.item ? "fill-current" : ""}`} />
              </button>
              <button
                className="rounded p-0.5 text-zinc-400 opacity-0 group-hover:opacity-100 hover:text-red-600"
                title="Rimuovi dall'elenco"
                onClick={() => void remove(s)}
              >
                <X className="size-3.5" />
              </button>
            </div>
          ))}
          {!subRows.length && <p className="p-2 text-zinc-500">Nessuna sottoscrizione. Scrivi un topic qui sopra: «#» riceve tutto (attenzione in produzione).</p>}
        </div>
      </div>

      {/* Messages */}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
          <div className="flex overflow-hidden rounded-md border border-zinc-300 text-xs dark:border-zinc-700">
            <button className={`flex items-center gap-1 px-2 py-1 ${tab === "list" ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setTab("list")}>
              <MessageSquare className="size-3.5" /> Messaggi
            </button>
            <button className={`flex items-center gap-1 px-2 py-1 ${tab === "tree" ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setTab("tree")}>
              <ListTree className="size-3.5" /> Albero
            </button>
          </div>
          <button className={`btn px-2 py-1 ${paused ? "border-amber-500" : ""}`} onClick={() => setPaused(!paused)} title={paused ? "Riprendi" : "Sospendi la lista (l'albero continua ad aggiornarsi)"}>
            {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />}
          </button>
          <button
            className="btn px-2 py-1"
            onClick={() => {
              setRows([]);
              setStats(new Map());
              setSel(null);
            }}
            title="Pulisci messaggi e albero"
          >
            <Eraser className="size-3.5" />
          </button>
          <button
            className="btn px-2 py-1"
            title="Esporta i messaggi mostrati"
            onClick={(e) =>
              setMenu({ x: e.clientX, y: e.clientY, items: [{ label: "JSON", onClick: () => void exportMsgs("json") }, { label: "CSV", onClick: () => void exportMsgs("csv") }] })
            }
          >
            <Download className="size-3.5" />
          </button>
          <div className="relative w-64">
            <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
            <input className="field py-1 pl-7 text-xs" placeholder="filtra per topic o contenuto" value={filter} onChange={(e) => setFilter(e.target.value)} />
          </div>
          <span className="ml-auto text-xs text-zinc-500">
            {paused && <span className="mr-2 text-amber-600">in pausa</span>}
            {msgCount} messaggi · {stats.size} topic
          </span>
        </div>
        {error && (
          <div className="flex items-start gap-2 bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">
            <span className="flex-1">{error}</span>
            <button onClick={() => setError(null)}>
              <X className="size-4" />
            </button>
          </div>
        )}
        {status && !status.connected && <div className="bg-amber-50 px-3 py-1.5 text-xs text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">Broker non raggiungibile: {status.error ?? "riconnessione"}. Riprovo da solo.</div>}
        <div className={`relative min-h-0 ${sel ? "shrink-0" : "flex-1"}`} style={sel ? { height: listPane.size } : undefined}>
          {sel && listPane.handle}
          <div className="h-full overflow-auto">
            {tab === "list" ? (
              <div className="font-mono text-[11px]">
                {shown
                  .slice(-RENDER)
                  .reverse()
                  .map((m) =>
                    m.notice !== undefined ? (
                      <div key={m.seq} className="border-b border-zinc-100 bg-amber-50/60 px-3 py-0.5 font-sans text-amber-800 dark:border-zinc-800 dark:bg-amber-950/30 dark:text-amber-300">
                        {time(m.atMs)} · {m.notice}
                      </div>
                    ) : (
                      <div
                        key={m.seq}
                        className={`flex cursor-pointer gap-2 border-b border-zinc-100 px-3 py-0.5 dark:border-zinc-800 ${sel?.seq === m.seq ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
                        onClick={() => setSel(m)}
                      >
                        <span className="shrink-0 text-zinc-400">{time(m.atMs)}</span>
                        <span className="w-1 shrink-0 rounded" style={{ background: colorOf(m.topic) }} />
                        <span className="max-w-[40%] shrink-0 truncate text-sky-700 dark:text-sky-400" title={m.topic}>
                          {m.topic}
                        </span>
                        {m.retain && <span className="shrink-0 rounded bg-zinc-200 px-1 text-[9px] text-zinc-600 dark:bg-zinc-700 dark:text-zinc-300">R</span>}
                        {m.qos > 0 && <span className="shrink-0 text-[9px] text-zinc-500">Q{m.qos}</span>}
                        <span className="truncate">{m.payload.text}</span>
                      </div>
                    ),
                  )}
                {shown.length > RENDER && <p className="p-2 font-sans text-xs text-zinc-500">Mostrati gli ultimi {RENDER} di {shown.length}: usa il filtro o esporta.</p>}
                {!rows.length && <p className="p-4 font-sans text-xs text-zinc-500">I messaggi dei topic sottoscritti compaiono qui, i più recenti in alto. Si tengono gli ultimi {MAX}.</p>}
              </div>
            ) : (
              <TopicTree stats={stats} filter={filter} sel={sel} onSelect={setSel} colorOf={colorOf} />
            )}
          </div>
        </div>
        {sel && (
          <MessageDetail
            m={sel}
            onClose={() => setSel(null)}
            onRepublish={() => void publish(asPublish(sel))}
            onEdit={() => loadPub(asPublish(sel))}
            onCopy={(t) => void navigator.clipboard.writeText(t)}
          />
        )}

        {/* Publish */}
        <div className="relative flex shrink-0 flex-col border-t border-zinc-200 px-3 py-2 dark:border-zinc-800" style={{ height: pubPane.size }}>
          {pubPane.handle}
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <input className="field w-56 min-w-0 flex-1 py-1 font-mono text-xs" placeholder="topic di pubblicazione" value={pub.topic} onChange={(e) => setPub({ ...pub, topic: e.target.value })} />
            <select className="field w-auto py-0.5 text-xs" value={pub.qos} onChange={(e) => setPub({ ...pub, qos: Number(e.target.value) })}>
              <option value={0}>QoS 0</option>
              <option value={1}>QoS 1</option>
              <option value={2}>QoS 2</option>
            </select>
            <label className="flex items-center gap-1 text-xs" title="Il broker conserva il messaggio e lo manda a chi si iscrive dopo (un payload vuoto con retain lo cancella)">
              <input type="checkbox" checked={pub.retain} onChange={(e) => setPub({ ...pub, retain: e.target.checked })} /> retain
            </label>
            <select className="field w-auto py-0.5 text-xs" value={pub.encoding} onChange={(e) => setPub({ ...pub, encoding: e.target.value as MqttEncoding })} title="Come leggere il payload scritto qui">
              <option value="text">testo</option>
              <option value="hex">esadecimale</option>
              <option value="base64">base64</option>
            </select>
            {v5 && (
              <label className="flex items-center gap-1 text-xs">
                <input type="checkbox" checked={showProps} onChange={(e) => setShowProps(e.target.checked)} /> proprietà
              </label>
            )}
            {pub.encoding === "text" && isJson(pub.payload) && (
              <button className="btn px-2 py-0.5 text-xs" onClick={() => setPub({ ...pub, payload: formatJson(pub.payload) ?? pub.payload })} title="Formatta: indenta il JSON">
                <FileText className="size-3.5" />
              </button>
            )}
            {jsonBad && <span className="text-xs text-amber-600">JSON non valido</span>}
            {sentNote && <span className="text-xs text-zinc-500">{sentNote}</span>}
            <button className="btn px-2 py-1 text-xs" onClick={(e) => void historyMenu(e)} title="Ultimi 50 messaggi inviati">
              <History className="size-3.5" /> Cronologia
            </button>
            <button className="btn px-2 py-1 text-xs" onClick={(e) => void templatesMenu(e)} title="Messaggi salvati con un nome">
              <Star className="size-3.5" /> Modelli
            </button>
          </div>
          {v5 && showProps && (
            <div className="mt-2 grid shrink-0 grid-cols-3 gap-2 text-xs">
              <input className="field py-1 font-mono text-xs" placeholder="content type (es. application/json)" value={pub.props?.contentType ?? ""} onChange={(e) => setPub({ ...pub, props: { ...pub.props, contentType: e.target.value || undefined } })} />
              <input className="field py-1 font-mono text-xs" placeholder="response topic" value={pub.props?.responseTopic ?? ""} onChange={(e) => setPub({ ...pub, props: { ...pub.props, responseTopic: e.target.value || undefined } })} />
              <input className="field py-1 font-mono text-xs" placeholder="correlation data" value={pub.props?.correlationData ?? ""} onChange={(e) => setPub({ ...pub, props: { ...pub.props, correlationData: e.target.value || undefined } })} />
              <textarea className="field col-span-3 h-12 py-1 font-mono text-xs" placeholder={"proprietà utente, una per riga: chiave=valore"} value={userProps} onChange={(e) => setUserProps(e.target.value)} />
            </div>
          )}
          <div className="mt-2 flex min-h-8 flex-1 items-end gap-2">
            <textarea
              className="field h-full min-h-8 flex-1 resize-none py-1 font-mono text-xs"
              placeholder={pub.encoding === "hex" ? "es. 01 ff 3a" : pub.encoding === "base64" ? "es. AQL/" : 'payload, es. {"stato": "ok"}  ·  ⌘Invio per inviare'}
              value={pub.payload}
              onChange={(e) => setPub({ ...pub, payload: e.target.value })}
              onKeyDown={(e) => e.key === "Enter" && (e.metaKey || e.ctrlKey) && (e.preventDefault(), void publish(currentPub()))}
              spellCheck={false}
            />
            <button className="btn btn-primary" onClick={() => void publish(currentPub())} disabled={!pub.topic.trim()}>
              <Send className="size-4" /> Pubblica
            </button>
          </div>
        </div>
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

function MessageDetail({ m, onClose, onRepublish, onEdit, onCopy }: { m: Msg; onClose: () => void; onRepublish: () => void; onEdit: () => void; onCopy: (t: string) => void }) {
  const json = !m.payload.hex ? formatJson(m.payload.text) : null;
  const [view, setView] = useState<"auto" | "text" | "hex" | "base64">("auto");
  const bytes = useMemo(() => bytesOf(m), [m]);
  const body = view === "hex" ? toHex(bytes) : view === "base64" ? toB64(bytes) : view === "text" ? m.payload.text : (json ?? m.payload.text);
  const p = m.props;
  return (
    <div className="flex min-h-0 flex-1 flex-col border-t border-zinc-200 dark:border-zinc-800">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1 text-xs dark:border-zinc-800">
        <span className="font-mono font-semibold select-text">{m.topic}</span>
        <span className="text-zinc-500">
          {time(m.atMs)} · QoS {m.qos}
          {m.retain ? " · retain" : ""} · {bytes.length} byte
        </span>
        <div className="flex overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
          {(["auto", "text", "hex", "base64"] as const).map((v) => (
            <button key={v} className={`px-1.5 py-0.5 ${view === v ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setView(v)}>
              {v === "auto" ? (json ? "JSON" : "testo") : v === "text" ? "grezzo" : v}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => onCopy(body)} title="Copia il payload">
          <Copy className="size-3.5" />
        </button>
        <button className="btn px-2 py-0.5 text-xs" onClick={onEdit} title="Copia topic e payload nella barra di pubblicazione">
          <PencilLine className="size-3.5" /> Modifica e invia
        </button>
        <button className="btn px-2 py-0.5 text-xs" onClick={onRepublish} title="Pubblica di nuovo lo stesso messaggio">
          <Repeat className="size-3.5" /> Ripubblica
        </button>
        <button className="rounded p-0.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose}>
          <X className="size-4" />
        </button>
      </div>
      {p && (
        <div className="flex flex-wrap gap-x-4 border-b border-zinc-200 px-3 py-1 font-mono text-[11px] text-zinc-600 select-text dark:border-zinc-800 dark:text-zinc-400">
          {p.contentType && <span>content-type: {p.contentType}</span>}
          {p.responseTopic && <span>response-topic: {p.responseTopic}</span>}
          {p.correlationData && <span>correlation: {p.correlationData}</span>}
          {p.messageExpiry != null && <span>scade fra {p.messageExpiry} s</span>}
          {p.userProperties?.map(([k, v], i) => (
            <span key={i}>
              {k}={v}
            </span>
          ))}
        </div>
      )}
      <pre className="min-h-0 flex-1 overflow-auto p-3 font-mono text-xs whitespace-pre-wrap select-text">{body || <span className="text-zinc-400">(payload vuoto)</span>}</pre>
    </div>
  );
}

/** Topics seen so far as a tree (like MQTT Explorer): last value and count per topic. */
function TopicTree({ stats, filter, sel, onSelect, colorOf }: { stats: Map<string, { count: number; last: Msg }>; filter: string; sel: Msg | null; onSelect: (m: Msg) => void; colorOf: (t: string) => string }) {
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const root = useMemo(() => {
    const r: TreeNode = { name: "", path: "", children: new Map(), count: 0 };
    const f = filter.trim().toLowerCase();
    for (const [topic, s] of stats) {
      if (f && !topic.toLowerCase().includes(f) && !s.last.payload.text.toLowerCase().includes(f)) continue;
      let n = r;
      const parts = topic.split("/");
      parts.forEach((name, i) => {
        const path = parts.slice(0, i + 1).join("/");
        let c = n.children.get(name);
        if (!c) {
          c = { name, path, children: new Map(), count: 0 };
          n.children.set(name, c);
        }
        c.count += s.count;
        n = c;
      });
      n.last = s.last;
    }
    return r;
  }, [stats, filter]);
  const render = (n: TreeNode, depth: number): React.ReactNode =>
    [...n.children.values()]
      .sort((a, b) => a.name.localeCompare(b.name, "it", { numeric: true }))
      .map((c) => {
        const open = !closed.has(c.path);
        const kids = c.children.size > 0;
        return (
          <div key={c.path}>
            <div
              className={`flex cursor-pointer items-center gap-1 px-2 py-0.5 ${sel && c.last && sel.seq === c.last.seq ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
              style={{ paddingLeft: 8 + depth * 14 }}
              onClick={() => (c.last ? onSelect(c.last) : kids && setClosed((s) => (s.delete(c.path) ? new Set(s) : new Set(s).add(c.path))))}
            >
              {kids ? (
                <button
                  className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800"
                  onClick={(e) => {
                    e.stopPropagation();
                    setClosed((s) => (s.delete(c.path) ? new Set(s) : new Set(s).add(c.path)));
                  }}
                >
                  <ChevronRight className={`size-3 transition-transform ${open ? "rotate-90" : ""}`} />
                </button>
              ) : (
                <span className="w-4" />
              )}
              {c.last && <span className="size-1.5 shrink-0 rounded-full" style={{ background: colorOf(c.path) }} />}
              <span className="shrink-0 text-sky-700 dark:text-sky-400">{c.name || "(vuoto)"}</span>
              {c.last?.retain && <span className="shrink-0 rounded bg-zinc-200 px-1 text-[9px] text-zinc-600 dark:bg-zinc-700 dark:text-zinc-300">R</span>}
              {c.last && <span className="min-w-0 truncate text-zinc-600 dark:text-zinc-300">= {c.last.payload.text}</span>}
              <span className="ml-auto shrink-0 pl-2 text-[10px] text-zinc-400" title={kids ? "messaggi in questo ramo" : "messaggi ricevuti"}>
                {c.count}
              </span>
            </div>
            {kids && open && render(c, depth + 1)}
          </div>
        );
      });
  return (
    <div className="py-1 font-mono text-[11px]">
      {render(root, 0)}
      {!stats.size && <p className="p-4 font-sans text-xs text-zinc-500">I topic ricevuti si dispongono ad albero per livelli («/»), con l'ultimo valore e il numero di messaggi. Iscriviti a «#» per vedere tutto il broker, compresi i messaggi retain.</p>}
    </div>
  );
}
