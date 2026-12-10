/**
 * «Tunnel» tool of a server: the ports of the customer's devices reachable from the server
 * (RDP, Node-RED, Shelly, web panels), each switched on only when needed and opened in the
 * browser or inside Skipper. Like socat's tunnels.conf, without anything on the server.
 */
import { useEffect, useRef, useState } from "react";
import { AppWindow, ArrowRight, Copy, CopyPlus, ExternalLink, GripVertical, Loader2, MonitorPlay, Pencil, Plus, Power, PowerOff, Search, Trash2, Waypoints } from "lucide-react";
import { toAppError, type ServerConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { syncTeam } from "../team/team";
import { HelpButton } from "../help/HelpButton";
import {
  addressOf,
  bytes,
  copyAddress,
  DEFAULT_PORT,
  ensureOn,
  guessKind,
  isOn,
  isWeb,
  KIND_LABEL,
  openInBrowser,
  openInSkipper,
  tunnelApi,
  useActiveTunnels,
  type ActiveTunnel,
  type TunnelDef,
  type TunnelKind,
} from "../../lib/tunnels";

const blank = (): TunnelDef => ({ id: "", label: "", remoteHost: "", remotePort: DEFAULT_PORT.http, localPort: 0, kind: "http" });

/** A remote desktop behind a «Altro» tunnel (3389 RDP, 5900-5909 VNC): it can become a «Desktop remoto» resource. */
const desktopKind = (t: TunnelDef): "rdp" | "vnc" | null => (t.kind !== "tcp" ? null : t.remotePort === 3389 ? "rdp" : t.remotePort >= 5900 && t.remotePort <= 5909 ? "vnc" : null);

export function TunnelsView({ server, onChanged, onNewDesktop }: { server: ServerConfig; onChanged: () => void; onNewDesktop?: (t: TunnelDef, kind: "rdp" | "vnc") => void }) {
  const list = server.tunnels ?? [];
  const active = useActiveTunnels();
  const mine = active.filter((t) => t.serverId === server.id);
  /** Row being edited (an existing id), or a new tunnel: empty («Aggiungi tunnel», at the top) or a copy (`after`: under the tunnel copied). */
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ t: TunnelDef; after: string | null } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const formOpen = editing !== null || draft !== null;
  const edit = (id: string | null) => (setDraft(null), setEditing(id));
  const newDraft = (d: { t: TunnelDef; after: string | null } | null) => (setEditing(null), setDraft(d));
  /** Order just dropped, shown until the saved list comes back (or the save fails). */
  const [pendingOrder, setPendingOrder] = useState<string[] | null>(null);
  useEffect(() => setPendingOrder(null), [server.tunnels]);
  const shown = pendingOrder ? pendingOrder.map((id) => list.find((t) => t.id === id)).filter((t): t is TunnelDef => !!t) : list;
  const drag = useRowDrag((from, before) => {
    const ids = shown.map((t) => t.id).filter((id) => id !== from);
    const at = before ? ids.indexOf(before) : ids.length;
    ids.splice(at < 0 ? ids.length : at, 0, from);
    if (ids.join() === shown.map((t) => t.id).join()) return;
    setPendingOrder(ids);
    void save(ids.map((id) => list.find((t) => t.id === id)!)).then((ok) => !ok && setPendingOrder(null));
  });

  const save = async (next: TunnelDef[]): Promise<boolean> => {
    const baseRev = server.share?.remoteRev ?? "";
    try {
      try {
        await tunnelApi.save(server.id, next, baseRev);
      } catch (e) {
        const err = toAppError(e);
        if (err.kind !== "teamConflict") throw e;
        const overwrite = await confirmDialog({
          title: "Modificato da un collega",
          body: `${err.message}\n\nSovrascrivere con la tua versione dei tunnel? Altrimenti si carica quella del team e le tue modifiche vanno rifatte.`,
          confirmLabel: "Sovrascrivi",
          danger: true,
        });
        if (!overwrite) {
          await syncTeam();
          onChanged();
          return false;
        }
        await tunnelApi.save(server.id, next, baseRev, true);
      }
      onChanged();
      return true;
    } catch (e) {
      notify(toAppError(e).message, "err");
      return false;
    }
  };

  const toggle = async (t: TunnelDef) => {
    setBusy(t.id);
    try {
      if (isOn(active, server.id, t.id)) await tunnelApi.stop(server.id, t.id);
      else if (await ensureOn(server.id, t)) notify(`Tunnel acceso: ${t.label || t.remoteHost} su ${addressOf(t)}`, "ok", { key: `tunnel-${t.id}` });
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  /** «Apri», «In Skipper»: the tunnel may take a while to come on (a slow device, the first SSH connection). */
  const run = async (t: TunnelDef, f: () => Promise<unknown>) => {
    setBusy(t.id);
    try {
      await f();
    } finally {
      setBusy(null);
    }
  };

  const remove = async (t: TunnelDef) => {
    const ok = await confirmDialog({
      title: "Togli il tunnel",
      body: `Togliere «${t.label || addressOf(t)}» (${t.remoteHost}:${t.remotePort})?${server.share ? " Sparisce anche per i colleghi del team." : ""}`,
      confirmLabel: "Togli",
      danger: true,
    });
    if (ok) await save(list.filter((x) => x.id !== t.id));
  };

  return (
    <div className="flex h-full flex-col">
      <div className="bar flex shrink-0 items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <Waypoints className="size-4 text-zinc-400" />
        <span className="min-w-0 text-sm text-zinc-500">
          Device nella rete del cliente raggiunti tramite <b className="font-medium text-zinc-700 dark:text-zinc-300">{server.name}</b>: si accendono solo quando servono.
        </span>
        <div className="flex-1" />
        {mine.length > 0 && (
          <button className="btn" onClick={() => void tunnelApi.stopAll(server.id)} title="Spegne i tunnel accesi di questo server">
            <PowerOff className="size-4" /> Spegni {mine.length === 1 ? "il tunnel" : `tutti (${mine.length})`}
          </button>
        )}
        <button className="btn btn-primary" onClick={() => newDraft({ t: blank(), after: null })} disabled={draft?.after === null}>
          <Plus className="size-4" /> Aggiungi tunnel
        </button>
        <HelpButton topic="tunnel" />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-5xl flex-col gap-3 p-6">
          {draft?.after === null && (
            <TunnelForm
              initial={draft.t}
              others={list}
              onCancel={() => setDraft(null)}
              onSave={async (t) => {
                if (await save([...list, t])) setDraft(null);
              }}
            />
          )}
          {list.length === 0 && !draft ? (
            <div className="rounded-lg border border-dashed border-zinc-300 p-6 text-center text-zinc-500 dark:border-zinc-700">
              <p>Nessun tunnel su questo server.</p>
              <p className="mt-1 text-xs">
                Aggiungi i device della rete del cliente che il server raggiunge (desktop remoto, Node-RED, pannelli web): Skipper apre la porta su questo computer e inoltra il traffico tramite SSH. Sul server non serve installare niente.
              </p>
              <button className="btn btn-primary mt-3" onClick={() => newDraft({ t: blank(), after: null })}>
                <Plus className="size-4" /> Aggiungi tunnel
              </button>
            </div>
          ) : (
            list.length > 0 && (
              <ul className="divide-y divide-zinc-200 overflow-hidden rounded-lg border border-zinc-200 bg-white dark:divide-zinc-800 dark:border-zinc-800 dark:bg-zinc-900/40">
                {shown.map((t) => [
                  editing === t.id ? (
                    <li key={t.id} className="p-3">
                      <TunnelForm
                        initial={t}
                        others={list.filter((x) => x.id !== t.id)}
                        onCancel={() => setEditing(null)}
                        onSave={async (n) => {
                          if (await save(list.map((x) => (x.id === t.id ? n : x)))) setEditing(null);
                        }}
                      />
                    </li>
                  ) : (
                    <TunnelRow
                      key={t.id}
                      t={t}
                      on={isOn(active, server.id, t.id)}
                      busy={busy === t.id}
                      onToggle={() => void toggle(t)}
                      onBrowser={() => void run(t, () => openInBrowser(server.id, t))}
                      onSkipper={() => void run(t, () => openInSkipper(server, t))}
                      onEdit={() => edit(t.id)}
                      onDuplicate={() => newDraft({ t: { ...t, id: "", label: t.label ? `${t.label} (copia)` : "", localPort: 0 }, after: t.id })}
                      onRemove={() => void remove(t)}
                      onDesktop={onNewDesktop && desktopKind(t) ? () => onNewDesktop(t, desktopKind(t)!) : undefined}
                      onGrab={formOpen || list.length < 2 ? undefined : (e) => drag.start(e, t.id)}
                      dragging={drag.dragging === t.id}
                      mark={drag.mark?.id === t.id ? drag.mark.pos : undefined}
                    />
                  ),
                  draft?.after === t.id && (
                    <li key={`${t.id}-copy`} className="p-3">
                      <TunnelForm
                        initial={draft.t}
                        others={list}
                        suggestFrom={t.localPort + 1}
                        onCancel={() => setDraft(null)}
                        onSave={async (n) => {
                          const i = list.findIndex((x) => x.id === t.id);
                          if (await save([...list.slice(0, i + 1), n, ...list.slice(i + 1)])) setDraft(null);
                        }}
                      />
                    </li>
                  ),
                ])}
              </ul>
            )
          )}
          {list.length > 0 && (
            <p className="text-xs text-zinc-500">
              I tunnel ascoltano solo su questo computer (127.0.0.1) e si spengono quando esci da Skipper (chiudere la finestra non basta). Quelli accesi sono anche nel menu dell'icona di Skipper nella barra dei menu.
              {server.share ? " L'elenco è condiviso con il team; accenderli resta una scelta di ognuno." : ""}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * Rows reordered by dragging their grip, with pointer events (HTML drag and drop is unreliable
 * in the webview, see lib/dnd.tsx). `drop(id, before)`: `before` null means at the end.
 */
function useRowDrag(drop: (id: string, before: string | null) => void) {
  const [dragging, setDragging] = useState<string | null>(null);
  const [mark, setMark] = useState<{ id: string; pos: "before" | "after" } | null>(null);
  const dropRef = useRef(drop);
  dropRef.current = drop;
  const start = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const y0 = e.clientY;
    let moved = false;
    let target: { id: string; pos: "before" | "after" } | null = null;
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientY - y0) < 5) return;
      if (!moved) {
        moved = true;
        window.getSelection()?.removeAllRanges();
        setDragging(id);
      }
      const row = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-tunnel-row]");
      const over = row?.dataset.tunnelRow;
      if (row && over) {
        const r = row.getBoundingClientRect();
        target = { id: over, pos: ev.clientY > r.top + r.height / 2 ? "after" : "before" };
      }
      setMark((cur) => (cur?.id === target?.id && cur?.pos === target?.pos ? cur : target));
    };
    const end = (apply: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", esc, true);
      window.removeEventListener("selectstart", noSelect, true);
      setDragging(null);
      setMark(null);
      if (!apply || !moved || !target || target.id === id) return;
      const rows = [...document.querySelectorAll<HTMLElement>("[data-tunnel-row]")].map((el) => el.dataset.tunnelRow!);
      const before = target.pos === "before" ? target.id : (rows[rows.indexOf(target.id) + 1] ?? null);
      if (before !== id) dropRef.current(id, before);
    };
    const up = () => end(true);
    const cancel = () => end(false);
    const esc = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape" || !moved) return;
      ev.preventDefault();
      ev.stopPropagation();
      end(false);
    };
    const noSelect = (ev: Event) => ev.preventDefault();
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", esc, true);
    window.addEventListener("selectstart", noSelect, true);
  };
  return { start, dragging, mark };
}

function TunnelRow(p: {
  t: TunnelDef;
  on: ActiveTunnel | undefined;
  busy: boolean;
  onToggle: () => void;
  onBrowser: () => void;
  onSkipper: () => void;
  onEdit: () => void;
  onDuplicate: () => void;
  onRemove: () => void;
  onDesktop?: () => void;
  /** Grip pressed (none while a form is open). */
  onGrab?: (e: React.PointerEvent) => void;
  dragging: boolean;
  /** Where the dragged row would go, relative to this one. */
  mark?: "before" | "after";
}) {
  const { t, on } = p;
  const web = isWeb(t.kind);
  return (
    <li
      data-tunnel-row={t.id}
      className={`group relative flex items-center gap-3 py-2.5 pr-3 pl-1 hover:bg-zinc-50 dark:hover:bg-zinc-800/40 ${p.dragging ? "opacity-50" : ""}`}
      onDoubleClick={() => (web ? p.onBrowser() : void copyAddress(t))}
    >
      {p.mark && <div className={`pointer-events-none absolute inset-x-0 z-10 h-0.5 bg-sky-500 ${p.mark === "before" ? "-top-px" : "-bottom-px"}`} />}
      <span
        className={`-mr-2 flex h-8 w-4 shrink-0 items-center justify-center text-zinc-400 ${p.onGrab ? "cursor-grab opacity-0 group-hover:opacity-100 hover:text-zinc-700 active:cursor-grabbing dark:hover:text-zinc-200" : "invisible"}`}
        title="Trascina per riordinare"
        aria-label="Trascina per riordinare"
        onPointerDown={p.onGrab}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <GripVertical className="size-4" />
      </span>
      <button
        className={`flex size-8 shrink-0 items-center justify-center rounded-full border ${on ? "border-emerald-500 bg-emerald-500 text-white hover:bg-emerald-600" : "border-zinc-300 text-zinc-400 hover:border-emerald-500 hover:text-emerald-600 dark:border-zinc-700"}`}
        onClick={p.onToggle}
        disabled={p.busy}
        title={on ? "Acceso: clic per spegnerlo" : "Spento: clic per accenderlo"}
        aria-pressed={!!on}
      >
        {p.busy ? <Loader2 className="size-4 animate-spin" /> : <Power className="size-4" />}
      </button>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-medium">{t.label || `${t.remoteHost}:${t.remotePort}`}</span>
          <span className="rounded bg-zinc-200 px-1 text-[10px] font-semibold text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">{t.kind === "tcp" ? "TCP" : t.kind.toUpperCase()}</span>
          {on && (
            <span className="flex items-center gap-1 text-xs text-emerald-600" title={`Da ${new Date(on.startedAt * 1000).toLocaleTimeString("it")} · ${on.total} connessioni · inviati ${bytes(on.sent)}, ricevuti ${bytes(on.received)}`}>
              <span className="size-1.5 rounded-full bg-emerald-500" /> acceso{on.connections > 0 ? ` · ${on.connections} ${on.connections === 1 ? "connessione" : "connessioni"}` : ""}
            </span>
          )}
        </div>
        <div className="flex items-center gap-1 truncate text-xs text-zinc-500 select-text">
          <span>
            {t.remoteHost}:{t.remotePort}
          </span>
          <ArrowRight className="size-3 shrink-0" />
          <span className={on ? "font-medium text-zinc-700 dark:text-zinc-300" : ""}>{addressOf(t)}</span>
        </div>
        {on?.lastError && <div className="truncate text-xs text-amber-600 select-text" title={on.lastError}>Ultima connessione non riuscita: {on.lastError}</div>}
      </div>
      <button className="rounded p-1 text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-zinc-700 dark:hover:text-zinc-200" title={`Copia ${web ? "l'indirizzo" : addressOf(t)}`} onClick={() => void copyAddress(t)}>
        <Copy className="size-4" />
      </button>
      <button className="rounded p-1 text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-zinc-700 dark:hover:text-zinc-200" title="Duplica: un nuovo tunnel con gli stessi dati, da cambiare prima di salvare" onClick={p.onDuplicate}>
        <CopyPlus className="size-4" />
      </button>
      <button className="rounded p-1 text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-zinc-700 dark:hover:text-zinc-200" title="Modifica il tunnel" onClick={p.onEdit}>
        <Pencil className="size-4" />
      </button>
      <button className="rounded p-1 text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-red-600" title="Togli il tunnel" onClick={p.onRemove}>
        <Trash2 className="size-4" />
      </button>
      {p.onDesktop && (
        <button className="btn shrink-0" onClick={p.onDesktop} title="Crea una risorsa «Desktop remoto» per questo device: lo schermo si apre da lì, con il suo inoltro, senza accendere il tunnel">
          <MonitorPlay className="size-4" /> Crea risorsa desktop
        </button>
      )}
      {web && (
        <>
          <button className="btn shrink-0" onClick={p.onSkipper} disabled={p.busy} title="Apre la pagina dentro Skipper (tra le Pagine web, affiancabile); accende il tunnel se è spento">
            <AppWindow className="size-4" /> In Skipper
          </button>
          <button className="btn btn-primary shrink-0" onClick={p.onBrowser} disabled={p.busy} title="Apre la pagina nel browser; accende il tunnel se è spento">
            <ExternalLink className="size-4" /> Apri
          </button>
        </>
      )}
    </li>
  );
}

function TunnelForm(p: {
  initial: TunnelDef;
  others: TunnelDef[];
  /** A copy: the local port proposed is the first free one from here (the copied tunnel's + 1). */
  suggestFrom?: number;
  onCancel: () => void;
  onSave: (t: TunnelDef) => Promise<void>;
}) {
  const [t, setT] = useState<TunnelDef>(p.initial);
  const [local, setLocal] = useState(p.initial.localPort ? String(p.initial.localPort) : "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (patch: Partial<TunnelDef>) => setT((x) => ({ ...x, ...patch }));
  const taken = p.others.map((o) => o.localPort);

  /** A free port near `from` (the device's port when it is ≥ 1024, as in tunnels.conf). */
  const findFree = async (from: number) => {
    try {
      let n = (await tunnelApi.freePort(from)) ?? 0;
      while (n && taken.includes(n)) n = (await tunnelApi.freePort(n + 1)) ?? 0;
      if (n) setLocal(String(n));
    } catch (e) {
      setError(toAppError(e).message);
    }
  };

  useEffect(() => {
    if (p.suggestFrom) void findFree(p.suggestFrom);
    // Once, when the form opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const submit = async () => {
    setError(null);
    let localPort = Number(local);
    if (!local.trim()) {
      const from = t.remotePort >= 1024 ? t.remotePort : 8000 + t.remotePort;
      localPort = (await tunnelApi.freePort(from).catch(() => null)) ?? 0;
      while (localPort && taken.includes(localPort)) localPort = (await tunnelApi.freePort(localPort + 1).catch(() => null)) ?? 0;
    }
    if (!t.remoteHost.trim()) return setError("Scrivi l'indirizzo del device (es. 192.168.1.69).");
    if (!Number.isInteger(t.remotePort) || t.remotePort < 1 || t.remotePort > 65535) return setError("Porta del device non valida.");
    if (!Number.isInteger(localPort) || localPort < 1 || localPort > 65535) return setError("Porta su questo computer non valida.");
    const clash = p.others.find((o) => o.localPort === localPort);
    if (clash) return setError(`La porta ${localPort} è già del tunnel «${clash.label || clash.remoteHost}».`);
    setSaving(true);
    try {
      await p.onSave({ ...t, localPort });
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      className="flex flex-col gap-3 rounded-lg border border-sky-300 bg-sky-50/40 p-3 dark:border-sky-800 dark:bg-sky-950/20"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <div className="grid gap-3 sm:grid-cols-[2fr_2fr_1fr]">
        <label>
          <span className="label">Nome</span>
          <input className="field" value={t.label} placeholder="Node-RED reparto" onChange={(e) => set({ label: e.target.value })} autoFocus />
        </label>
        <label>
          <span className="label">Device (indirizzo nella rete del cliente)</span>
          <input className="field font-mono" value={t.remoteHost} placeholder="192.168.1.69" onChange={(e) => set({ remoteHost: e.target.value })} />
        </label>
        <label>
          <span className="label">Porta del device</span>
          <input
            className="field font-mono"
            inputMode="numeric"
            value={t.remotePort || ""}
            placeholder="1880"
            onChange={(e) => {
              const n = Number(e.target.value.replace(/\D/g, "")) || 0;
              // A new empty tunnel guesses the kind from the port (1880 web, 3389 desktop remoto…); a copy keeps its kind.
              set(p.initial.id || p.initial.remoteHost ? { remotePort: n } : { remotePort: n, kind: guessKind(n) });
            }}
          />
        </label>
      </div>
      <div className="grid gap-3 sm:grid-cols-[2fr_2fr_1fr]">
        <label>
          <span className="label">Tipo</span>
          <select className="field" value={t.kind} onChange={(e) => set({ kind: e.target.value as TunnelKind })}>
            {(Object.keys(KIND_LABEL) as TunnelKind[]).map((k) => (
              <option key={k} value={k}>
                {KIND_LABEL[k]}
              </option>
            ))}
          </select>
        </label>
        <div>
          <span className="label">Porta su questo computer</span>
          <div className="flex gap-2">
            <input className="field font-mono" inputMode="numeric" value={local} placeholder="automatica" onChange={(e) => setLocal(e.target.value.replace(/\D/g, ""))} />
            <button type="button" className="btn shrink-0" onClick={() => void findFree(Number(local) || (t.remotePort >= 1024 ? t.remotePort : 8000 + t.remotePort))} title="Cerca la prima porta libera da quella scritta in su">
              <Search className="size-4" /> Libera
            </button>
          </div>
        </div>
        <div className="flex items-end justify-end gap-2">
          <button type="button" className="btn" onClick={p.onCancel}>
            Annulla
          </button>
          <button type="submit" className="btn btn-primary" disabled={saving}>
            {saving && <Loader2 className="size-4 animate-spin" />} Salva
          </button>
        </div>
      </div>
      <p className="text-xs text-zinc-500">
        {t.kind === "tcp"
          ? "Per il desktop remoto: in Windows App aggiungi un PC con indirizzo 127.0.0.1:porta (la porta su questo computer)."
          : "La pagina si apre su http(s)://127.0.0.1:porta, nel browser o dentro Skipper."}{" "}
        Lascia vuota la porta su questo computer per sceglierne una libera.
      </p>
      {error && <p className="rounded-md bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
    </form>
  );
}
