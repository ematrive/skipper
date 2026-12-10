/** «Branches» of the Git panel: local and remote branches, tags and stash, with their actions. */
import { Archive, GitBranch, Loader2, MoreHorizontal, Plus, Tag } from "lucide-react";
import { useEffect, useState } from "react";
import { toAppError } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { formDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { clipboardWrite } from "../terminal/TerminalPane";
import { gitApi, type GitRef, type GitRepoRef, type GitStash, type GitStatus } from "./gitApi";
import type { GitAct } from "./GitPanel";

const ago = (t: number) => {
  const d = (Date.now() / 1000 - t) / 86400;
  return d < 1 ? "oggi" : d < 2 ? "ieri" : d < 60 ? `${Math.floor(d)} giorni fa` : new Date(t * 1000).toLocaleDateString("it-IT", { month: "short", year: "numeric" });
};

export function GitBranches({ repo, status, act }: { repo: GitRepoRef; status: GitStatus; act: GitAct }) {
  const [refs, setRefs] = useState<GitRef[] | null>(null);
  const [stashes, setStashes] = useState<GitStash[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const key = `${status.head}|${status.branch}|${status.stashes}|${status.ahead}|${status.behind}`;

  useEffect(() => {
    let alive = true;
    Promise.all([gitApi.refs(repo), gitApi.stashes(repo)])
      .then(([r, s]) => alive && (setRefs(r), setStashes(s), setError(null)))
      .catch((e) => alive && setError(toAppError(e).message));
    return () => {
      alive = false;
    };
  }, [repo.connId, repo.top, repo.trusted, key]); // eslint-disable-line react-hooks/exhaustive-deps

  const dirty = status.files.some((f) => !f.untracked);
  const current = status.detached ? null : status.branch;
  const locals = refs?.filter((r) => r.kind === "local") ?? [];
  const remotes = refs?.filter((r) => r.kind === "remote") ?? [];
  const tags = refs?.filter((r) => r.kind === "tag") ?? [];

  const switchTo = (name: string) =>
    act({ type: "checkout", target: name, kind: "branch" }, dirty ? { confirm: "always", title: `Checkout di ${name}?`, detail: "Ci sono modifiche non ancora in un commit: git le porta sul nuovo branch se non vanno in conflitto, altrimenti si ferma senza toccare niente.", label: "Checkout", ok: `Ora sul branch ${name}` } : { title: `Checkout di ${name}?`, label: "Checkout", ok: `Ora sul branch ${name}` });
  const merge = (name: string) =>
    act({ type: "merge", name }, { confirm: "always", title: `Merge di ${name} in ${current ?? "HEAD"}?`, detail: `I commit di ${name} entrano nel branch attuale. Se ci sono conflitti il merge resta in corso: li risolvi nella scheda Changes oppure fai Abort merge.`, label: "Merge", ok: `${name} unito in ${current ?? "HEAD"}` });
  const newBranch = async (start: string | null, from: string) => {
    const v = await formDialog({ title: `New branch da ${from}`, fields: [{ name: "n", label: "Nome del branch", placeholder: "feature/nome" }, { name: "c", label: "Checkout subito del nuovo branch", checkbox: true, value: "1" }], confirmLabel: "Crea" });
    const n = v?.n.trim();
    if (n) await act({ type: "createBranch", name: n, start, checkout: v!.c === "1" }, { title: "New branch", label: "Crea", ok: `Branch ${n} creato` });
  };
  const stashPush = async () => {
    const v = await formDialog({ title: "Stash delle modifiche", body: "Le modifiche escono dalla cartella, che torna all'ultimo commit, e restano nell'elenco Stash per riapplicarle dopo.", fields: [{ name: "m", label: "Descrizione (facoltativa)" }, { name: "u", label: "Anche i file non tracciati", checkbox: true }], confirmLabel: "Stash" });
    if (v) await act({ type: "stashPush", message: v.m || null, untracked: v.u === "1" }, { title: "Stash", label: "Stash", ok: "Modifiche in stash" });
  };

  const localMenu = (r: GitRef, x: number, y: number) =>
    setMenu({
      x,
      y,
      items: [
        ...(!r.current ? [{ label: "Checkout", onClick: () => void switchTo(r.name) }] : []),
        ...(!r.current && current ? [{ label: `Merge in ${current}…`, onClick: () => void merge(r.name) }] : []),
        { label: "New branch da qui…", onClick: () => void newBranch(r.name, r.name) },
        { label: "Copia il nome", onClick: () => void clipboardWrite(r.name).then(() => notify("Nome copiato")) },
        ...(!r.current
          ? [
              "sep" as const,
              { label: "Delete…", onClick: () => void act({ type: "deleteBranch", name: r.name, force: false }, { confirm: "always", title: `Delete del branch ${r.name}?`, detail: "Git lo elimina solo se i suoi commit sono già in un altro branch (git branch -d).", label: "Delete", ok: `Branch ${r.name} eliminato` }) },
              { label: "Force delete…", onClick: () => void act({ type: "deleteBranch", name: r.name, force: true }, { confirm: "always", title: `Force delete di ${r.name}?`, detail: "I commit di questo branch che non sono in nessun altro branch vanno persi (git branch -D). Usalo solo se sei sicuro.", label: "Force delete", ok: `Branch ${r.name} eliminato` }) },
            ]
          : []),
      ],
    });

  const remoteMenu = (r: GitRef, x: number, y: number) => {
    const short = r.name.slice(r.name.indexOf("/") + 1);
    const local = locals.find((l) => l.name === short);
    setMenu({
      x,
      y,
      items: [
        local ? { label: `Checkout di ${short}`, onClick: () => void switchTo(short) } : { label: `Checkout come ${short} (nuovo branch locale)`, onClick: () => void act({ type: "checkout", target: r.name, kind: "remote" }, { title: `Checkout di ${r.name} come ${short}?`, label: "Checkout", ok: `Ora sul branch ${short}` }) },
        ...(current ? [{ label: `Merge in ${current}…`, onClick: () => void merge(r.name) }] : []),
        { label: "New branch da qui…", onClick: () => void newBranch(r.name, r.name) },
      ],
    });
  };

  const tagMenu = (r: GitRef, x: number, y: number) =>
    setMenu({
      x,
      y,
      items: [
        { label: "Checkout…", onClick: () => void act({ type: "checkout", target: r.name, kind: "branch" }, { confirm: "always", title: `Checkout del tag ${r.name}?`, detail: "I file diventano quelli del tag, senza un branch attivo (detached HEAD).", label: "Checkout", ok: `Ora su ${r.name}` }) },
        { label: "New branch da qui…", onClick: () => void newBranch(r.name, r.name) },
        { label: "Copia il nome", onClick: () => void clipboardWrite(r.name).then(() => notify("Nome copiato")) },
      ],
    });

  const stashMenu = (s: GitStash, x: number, y: number) =>
    setMenu({
      x,
      y,
      items: [
        { label: "Apply (resta nell'elenco)", onClick: () => void act({ type: "stashApply", index: s.index }, { title: "Stash apply", label: "Apply", ok: "Stash applicato" }) },
        { label: "Pop (applica ed elimina)", onClick: () => void act({ type: "stashPop", index: s.index }, { title: "Stash pop", label: "Pop", ok: "Stash applicato ed eliminato" }) },
        "sep",
        { label: "Drop…", onClick: () => void act({ type: "stashDrop", index: s.index }, { confirm: "always", title: "Stash drop?", detail: `«${s.message}»: le modifiche salvate vanno perse.`, label: "Drop", ok: "Stash eliminato" }) },
      ],
    });

  const head = (title: string, n: number, extra?: React.ReactNode) => (
    <div className="sticky top-0 z-10 flex items-center gap-2 bg-zinc-100 px-2 py-0.5 text-[11px] font-semibold text-zinc-600 dark:bg-zinc-900 dark:text-zinc-400">
      <span className="min-w-0 flex-1 truncate">
        {title} <span className="font-normal text-zinc-400">{n}</span>
      </span>
      {extra}
    </div>
  );
  const row = (key: string, icon: React.ReactNode, name: React.ReactNode, info: React.ReactNode, onMenu: (x: number, y: number) => void, onDouble?: () => void, title?: string) => (
    <div key={key} className="group flex h-6 cursor-default items-center gap-1.5 px-2 hover:bg-zinc-50 dark:hover:bg-zinc-800/50" onDoubleClick={onDouble} onContextMenu={(e) => (e.preventDefault(), onMenu(e.clientX, e.clientY))} title={title}>
      {icon}
      <span className="min-w-0 truncate">{name}</span>
      <span className="min-w-0 flex-1 truncate text-right text-zinc-400">{info}</span>
      <button className="rounded p-0.5 opacity-0 group-hover:opacity-100 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Azioni" onClick={(e) => onMenu(e.clientX, e.clientY)}>
        <MoreHorizontal className="size-3.5" />
      </button>
    </div>
  );

  return (
    <div className="h-full overflow-auto text-xs">
      {error && <p className="p-2 whitespace-pre-wrap text-red-600 select-text">{error}</p>}
      {!refs && !error && (
        <p className="flex items-center gap-1.5 p-3 text-zinc-500">
          <Loader2 className="size-3.5 animate-spin" /> Carico i branch…
        </p>
      )}
      {refs && (
        <>
          {head(
            "Local branches",
            locals.length,
            <button className="flex items-center gap-0.5 font-normal text-sky-600 hover:underline" onClick={() => void newBranch(null, current ?? status.head ?? "HEAD")}>
              <Plus className="size-3" /> New branch
            </button>,
          )}
          {locals.map((r) =>
            row(
              r.name,
              <GitBranch className={`size-3.5 shrink-0 ${r.current ? "text-sky-600" : "text-zinc-400"}`} />,
              <span className={r.current ? "font-semibold" : ""}>{r.name}</span>,
              <>
                {r.ahead > 0 && <span className="text-sky-600">↑{r.ahead} </span>}
                {r.behind > 0 && <span className="text-amber-600">↓{r.behind} </span>}
                {r.gone ? <span className="text-amber-600">upstream gone</span> : r.upstream ? r.upstream : ""} · {ago(r.time)}
              </>,
              (x, y) => localMenu(r, x, y),
              r.current ? undefined : () => void switchTo(r.name),
              `${r.name} · ${r.commit} · ${r.subject}${r.current ? "\nBranch attuale" : "\nDoppio clic: checkout"}`,
            ),
          )}
          {remotes.length > 0 && head("Remote branches", remotes.length)}
          {remotes.map((r) => row(r.name, <GitBranch className="size-3.5 shrink-0 text-zinc-400" />, r.name, ago(r.time), (x, y) => remoteMenu(r, x, y), undefined, `${r.name} · ${r.commit} · ${r.subject}\nAggiornati all'ultimo Fetch`))}
          {head(
            "Stash",
            stashes.length,
            <button className="flex items-center gap-0.5 font-normal text-sky-600 hover:underline disabled:opacity-50" disabled={!status.files.length} onClick={() => void stashPush()}>
              <Archive className="size-3" /> Stash changes
            </button>,
          )}
          {stashes.map((s) => row(`stash${s.index}`, <Archive className="size-3.5 shrink-0 text-zinc-400" />, s.message, ago(s.time), (x, y) => stashMenu(s, x, y), undefined, `stash@{${s.index}} · ${new Date(s.time * 1000).toLocaleString("it-IT")}`))}
          {!stashes.length && <p className="px-2 py-1 text-zinc-400">Nessuno stash.</p>}
          {tags.length > 0 && head("Tags", tags.length)}
          {tags.map((r) => row(`tag:${r.name}`, <Tag className="size-3.5 shrink-0 text-amber-600" />, r.name, ago(r.time), (x, y) => tagMenu(r, x, y), undefined, `${r.name} · ${r.commit} · ${r.subject}`))}
        </>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
