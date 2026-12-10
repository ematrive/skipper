/**
 * Images, volumes and networks of a server's Docker, and the cleanup (prune). Docker itself refuses
 * to remove what is in use (no force here); deleting volumes on production needs the server's name.
 */
import { Brush, Calculator, Loader2, Trash2 } from "lucide-react";
import { useState } from "react";
import { dockerApi, toAppError, type ConnectionConfig, type DockerImage, type DockerNetwork, type DockerPrune, type DockerResources, type DockerVolume } from "../../lib/api";
import { useTableColumns } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd, confirmTyped } from "../../lib/prodConfirm";

type Msg = { ok: boolean; text: string };
export type ResourceKind = "images" | "volumes" | "networks";

/** Volumes hold data (databases…): on production, deleting them needs the server's name typed. */
async function confirmVolumes(conn: ConnectionConfig, ask: { title: string; body: string; action: string; detail: string }) {
  if (!conn.production) return confirmDialog({ title: ask.title, body: ask.body, confirmLabel: "Elimina", danger: true });
  return confirmTyped({ action: ask.action, target: conn.name, detail: ask.detail, name: conn.name, what: "il nome del server", button: "Elimina" });
}

const users = (u: string[]) => (u.length ? <span title={u.join(", ")}>{u.join(", ")}</span> : <span className="text-zinc-400">nessuno</span>);

export function ResourcesView({
  conn,
  kind,
  data,
  filter,
  reload,
  onMsg,
}: {
  conn: ConnectionConfig;
  kind: ResourceKind;
  data: DockerResources;
  /** The quick filter of the Docker header. */
  filter: string;
  reload: () => void;
  onMsg: (m: Msg) => void;
}) {
  const f = filter.trim().toLowerCase();
  const match = (...vals: (string | null)[]) => !f || vals.some((v) => v?.toLowerCase().includes(f));
  const [busy, setBusy] = useState<string | null>(null);
  const [onlyUnused, setOnlyUnused] = useState(false);
  const [sizes, setSizes] = useState<Record<string, string> | null>(null);
  const [sizing, setSizing] = useState(false);

  const remove = async (k: "image" | "volume" | "network", name: string, label: string) => {
    const what = { image: "l'immagine", volume: "il volume", network: "la rete" }[k];
    const action = `Eliminare ${what} ${label}`;
    const extra = k === "volume" ? "\n\nI dati del volume si perdono per sempre." : k === "image" ? "\n\nSi potrà scaricare di nuovo (o ricostruire) se serve." : "";
    const ask = { title: `${action}?`, body: `docker ${k} rm su «${conn.name}».${extra}`, action, detail: `docker ${k} rm.${extra}` };
    const ok =
      k === "volume"
        ? await confirmVolumes(conn, ask)
        : conn.production
          ? await confirmProd({ action, target: conn.name, detail: ask.detail, button: "Elimina" })
          : await confirmDialog({ title: ask.title, body: ask.body, confirmLabel: "Elimina", danger: false });
    if (!ok) return;
    setBusy(name);
    try {
      await dockerApi.remove(conn.id, k, [name]);
      onMsg({ ok: true, text: `${label} eliminato` });
      reload();
    } catch (e) {
      onMsg({ ok: false, text: `${label}: ${toAppError(e).message}` });
    } finally {
      setBusy(null);
    }
  };

  const del = (k: "image" | "volume" | "network", name: string, label: string, why: string | null) => (
    <button className="rounded p-1 text-zinc-400 hover:bg-red-100 hover:text-red-700 disabled:opacity-30 dark:hover:bg-red-950" disabled={!!why || !!busy} title={why ?? "Elimina"} onClick={() => void remove(k, name, label)}>
      {busy === name ? <Loader2 className="size-3.5 animate-spin" /> : <Trash2 className="size-3.5" />}
    </button>
  );

  const filterBar = (count: number, unused: number, extra?: React.ReactNode) => (
    <div className="mb-2 flex items-center gap-3 text-xs text-zinc-500">
      <span>
        {count} in totale, {unused} non usati
      </span>
      <label className="flex items-center gap-1">
        <input type="checkbox" checked={onlyUnused} onChange={(e) => setOnlyUnused(e.target.checked)} /> solo non usati
      </label>
      {extra}
      <span className="ml-auto">eliminare è possibile solo per quello che nessun container usa (anche fermo)</span>
    </div>
  );

  if (kind === "images") {
    const list = data.images.filter((i) => (!onlyUnused || !i.usedBy.length) && match(i.repository, i.tag, i.id, ...i.usedBy));
    return (
      <>
        {filterBar(data.images.length, data.images.filter((i) => !i.usedBy.length).length)}
        <Table heads={["Immagine", "Id", "Dimensione", "Creata", "Usata da", ""]} widths={[320, 120, 100, 120, 320, 40]} storage="dockerImages">
          {list.map((i: DockerImage) => (
            <tr key={i.id} className="border-b border-zinc-100 dark:border-zinc-800">
              <td className="truncate px-2 py-1 font-mono" title={`${i.repository}:${i.tag}`}>
                {i.dangling ? <span className="text-zinc-500">senza tag</span> : `${i.repository}:${i.tag}`}
              </td>
              <td className="px-2 py-1 font-mono text-zinc-500">{i.id.replace(/^sha256:/, "").slice(0, 12)}</td>
              <td className="px-2 py-1 text-right font-mono">{i.size}</td>
              <td className="px-2 py-1 text-zinc-500">{i.created}</td>
              <td className="truncate px-2 py-1">{users(i.usedBy)}</td>
              <td className="px-1 py-0.5 text-center">{del("image", i.id, i.dangling ? i.id.replace(/^sha256:/, "").slice(0, 12) : `${i.repository}:${i.tag}`, i.usedBy.length ? "Usata da un container: elimina prima il container" : null)}</td>
            </tr>
          ))}
        </Table>
      </>
    );
  }

  if (kind === "volumes") {
    const list = data.volumes.filter((v) => (!onlyUnused || !v.usedBy.length) && match(v.name, v.project, ...v.usedBy));
    const calc = async () => {
      setSizing(true);
      try {
        setSizes(await dockerApi.volumeSizes(conn.id));
      } catch (e) {
        onMsg({ ok: false, text: `Dimensioni dei volumi: ${toAppError(e).message}` });
      } finally {
        setSizing(false);
      }
    };
    return (
      <>
        {filterBar(
          data.volumes.length,
          data.volumes.filter((v) => !v.usedBy.length).length,
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void calc()} disabled={sizing} title="docker system df -v: Docker misura ogni volume, può richiedere qualche decina di secondi">
            {sizing ? <Loader2 className="size-3.5 animate-spin" /> : <Calculator className="size-3.5" />} Calcola le dimensioni
          </button>,
        )}
        <Table heads={["Volume", "Progetto", "Dimensione", "Usato da", "Percorso", ""]} widths={[280, 120, 100, 260, 360, 40]} storage="dockerVolumes">
          {list.map((v: DockerVolume) => (
            <tr key={v.name} className="border-b border-zinc-100 dark:border-zinc-800">
              <td className="truncate px-2 py-1 font-mono" title={v.name}>
                {v.anonymous ? (
                  <>
                    <span className="text-zinc-500">anonimo</span> {v.name.slice(0, 12)}
                  </>
                ) : (
                  v.name
                )}
              </td>
              <td className="truncate px-2 py-1">{v.project ?? ""}</td>
              <td className="px-2 py-1 text-right font-mono">{sizes?.[v.name] ?? ""}</td>
              <td className="truncate px-2 py-1">{users(v.usedBy)}</td>
              <td className="truncate px-2 py-1 font-mono text-zinc-500" title={v.mountpoint}>
                {v.mountpoint}
              </td>
              <td className="px-1 py-0.5 text-center">{del("volume", v.name, v.anonymous ? v.name.slice(0, 12) : v.name, v.usedBy.length ? "Usato da un container: elimina prima il container" : null)}</td>
            </tr>
          ))}
        </Table>
      </>
    );
  }

  const list = data.networks.filter((n) => (!onlyUnused || (!n.usedBy.length && !n.builtin)) && match(n.name, n.driver, ...n.usedBy));
  return (
    <>
      {filterBar(data.networks.length, data.networks.filter((n) => !n.usedBy.length && !n.builtin).length)}
      <Table heads={["Rete", "Driver", "Usata da", ""]} widths={[300, 100, 420, 40]} storage="dockerNetworks">
        {list.map((n: DockerNetwork) => (
          <tr key={n.id} className="border-b border-zinc-100 dark:border-zinc-800">
            <td className="truncate px-2 py-1 font-mono">
              {n.name}
              {n.builtin && <span className="ml-1.5 font-sans text-[10px] text-zinc-500">di Docker</span>}
              {n.internal && <span className="ml-1.5 font-sans text-[10px] text-zinc-500">interna</span>}
            </td>
            <td className="px-2 py-1 text-zinc-500">{n.driver}</td>
            <td className="truncate px-2 py-1">{users(n.usedBy)}</td>
            <td className="px-1 py-0.5 text-center">{del("network", n.name, n.name, n.builtin ? "Rete di Docker: non si elimina" : n.usedBy.length ? "Usata da un container" : null)}</td>
          </tr>
        ))}
      </Table>
    </>
  );
}

function Table({ heads, widths, storage, children }: { heads: string[]; widths: number[]; storage: string; children: React.ReactNode }) {
  const cols = useTableColumns(
    heads.map((h, i) => h || `c${i}`),
    widths,
    storage,
  );
  return (
    <table ref={cols.tableRef} style={cols.tableStyle} className="rtable text-left text-xs">
      <colgroup>{cols.cols}</colgroup>
      <thead className="bg-zinc-100 dark:bg-zinc-900">
        <tr>
          {heads.map((h, i) => (
            <th key={h || i} className="px-2 py-1">
              {h}
              {cols.handle(i)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>{children}</tbody>
    </table>
  );
}

const PRUNES: { what: DockerPrune; all?: boolean; title: string; body: string; df?: string }[] = [
  { what: "container", title: "Container fermi", body: "Elimina tutti i container fermi. I volumi con nome restano.", df: "Containers" },
  { what: "image", title: "Immagini senza tag", body: "Elimina le immagini rimaste senza nome dopo build o pull più recenti (dangling).", df: "Images" },
  { what: "image", all: true, title: "Immagini non usate", body: "Elimina tutte le immagini che nessun container usa, anche quelle con un nome: andranno riscaricate o ricostruite al prossimo avvio." },
  { what: "volume", title: "Volumi anonimi non usati", body: "Elimina i volumi anonimi che nessun container usa. I volumi con nome (database, upload…) restano: Docker 23 e successivi non li tocca.", df: "Local Volumes" },
  { what: "network", title: "Reti non usate", body: "Elimina le reti create da compose o a mano che nessun container usa." },
  { what: "builder", title: "Cache di build", body: "Elimina la cache dei docker build: le prossime build saranno più lente.", df: "Build Cache" },
];

export function CleanupView({
  conn,
  data,
  version,
  reload,
  onMsg,
}: {
  conn: ConnectionConfig;
  data: DockerResources;
  /** Daemon version: before 23 `volume prune` also deletes named volumes. */
  version: string | null;
  reload: () => void;
  onMsg: (m: Msg) => void;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const major = Number((version ?? "").split(".")[0]);
  const oldVolumePrune = !major || major < 23;
  const run = async (p: (typeof PRUNES)[number]) => {
    const cmd = `docker ${p.what} prune${p.all ? " -a" : ""}`;
    const ask = { title: `${p.title}: pulire?`, body: `${cmd} su «${conn.name}».\n\n${p.body}`, action: `Pulire: ${p.title.toLowerCase()}`, detail: `${cmd}.\n\n${p.body}` };
    let ok: boolean;
    if (p.what === "volume") ok = await confirmVolumes(conn, ask);
    else if (conn.production) ok = await confirmProd({ action: ask.action, target: conn.name, detail: ask.detail, button: "Pulisci" });
    else ok = await confirmDialog({ title: ask.title, body: ask.body, confirmLabel: "Pulisci", danger: !!p.all });
    if (ok && p.all) ok = await confirmDialog({ title: "Sicuro?", body: "Anche le immagini con un nome, non usate in questo momento, verranno eliminate.", confirmLabel: "Sì, elimina", danger: true });
    if (!ok) return;
    setBusy(cmd);
    try {
      const freed = await dockerApi.prune(conn.id, p.what, !!p.all);
      onMsg({ ok: true, text: `${p.title}: fatto${freed ? `, liberati ${freed}` : ""}` });
      reload();
    } catch (e) {
      onMsg({ ok: false, text: `${p.title}: ${toAppError(e).message}` });
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="grid max-w-4xl gap-2 sm:grid-cols-2">
      {PRUNES.map((p) => {
        const df = data.df.find((d) => d.kind === p.df);
        const cmd = `docker ${p.what} prune${p.all ? " -a" : ""}`;
        const blocked = p.what === "volume" && oldVolumePrune;
        return (
          <div key={cmd} className="flex flex-col gap-1 rounded-lg border border-zinc-200 bg-white p-3 text-xs dark:border-zinc-800 dark:bg-zinc-900">
            <div className="flex items-center gap-2">
              <span className="font-semibold">{p.title}</span>
              {df && <span className="text-zinc-500">{df.size} in totale · recuperabili {df.reclaimable || "0B"}</span>}
            </div>
            <p className="text-zinc-500">{p.body}</p>
            {blocked && (
              <p className="text-amber-700 dark:text-amber-400">
                {version ? `Su Docker ${version}` : "Con questa versione di Docker"} «volume prune» eliminerebbe anche i volumi con nome: disponibile da Docker 23. Elimina i volumi anonimi uno per uno dalla scheda Volumi.
              </p>
            )}
            <div className="mt-1 flex items-center gap-2">
              <code className="text-[11px] text-zinc-500">{cmd}</code>
              <button className={`btn ml-auto px-2 py-0.5 text-xs ${p.all || p.what === "volume" ? "border-red-300 text-red-700 dark:border-red-900 dark:text-red-400" : ""}`} disabled={!!busy || blocked} onClick={() => void run(p)}>
                {busy === cmd ? <Loader2 className="size-3.5 animate-spin" /> : <Brush className="size-3.5" />} Pulisci
              </button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
