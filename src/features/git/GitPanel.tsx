/**
 * Git panel on the right of File and Terminale: Changes (stage, diff, commit), History, Branches
 * (with tags and stash); Fetch / Pull / Push on top. Every action that changes the repository
 * shows its exact git command first when it is destructive, on production servers and when the
 * repository belongs to another user (files created would belong to the SSH user).
 */
import { useAiContext } from "../../lib/aiContext";
import { ArrowDown, ArrowUp, ChevronDown, CloudDownload, GitBranch, GitPullRequestArrow, History, ListChecks, Loader2, RefreshCw, ShieldAlert, X } from "lucide-react";
import { useCallback, useState } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { agentsAllowed, type ConnectionConfig } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { navigate } from "../../lib/nav";
import { notify, notifyError } from "../../lib/notify";
import { getSettings, setSetting } from "../../lib/settings";
import { HelpButton } from "../help/HelpButton";
import { gitApi, type GitAction } from "./gitApi";
import { GitBranches } from "./GitBranches";
import { GitChanges } from "./GitChanges";
import { GitHistory } from "./GitHistory";
import { trustKey, type GitRepo } from "./useGitRepo";

export type GitActOpts = {
  /** "always": destructive (red box). Otherwise stage, unstage, commit and fetch ask only on production or a repository of another user; everything else always asks. */
  confirm?: "always" | "prod";
  title?: string;
  /** What happens, above the command. */
  detail?: string;
  label?: string;
  /** Message when done. */
  ok?: string;
};
export type GitAct = (action: GitAction, o?: GitActOpts) => Promise<boolean>;

export interface GitPanelProps {
  conn: ConnectionConfig;
  /** File system of the repository's connection (a reverted block of a diff is saved there). */
  fsId: string;
  git: GitRepo;
  onClose: () => void;
  /** Opens a file (absolute path) in the editor, optionally at a line. */
  onOpenFile: (path: string, line?: number) => void;
  /** Shows a folder (absolute path) in File. */
  onShowDir: (path: string) => void;
}

/** The main action of the «Pull ▾» button: the last one chosen with the arrow. */
type PullMode = "pull" | "rebase" | "fetch";
const PULL_KEY = "connector.git.pullMode";
const loadPullMode = (): PullMode => {
  try {
    const v = localStorage.getItem(PULL_KEY);
    return v === "rebase" || v === "fetch" ? v : "pull";
  } catch {
    return "pull";
  }
};

export const joinPath = (top: string, rel: string) => `${top.replace(/\/$/, "")}/${rel}`;

export function GitPanel({ conn, fsId, git, onClose, onOpenFile, onShowDir }: GitPanelProps) {
  const { size, handle } = usePaneSize("git:panel", { axis: "x", def: 440, min: 300, max: 1100, edge: "start" });
  const [tab, setTab] = useState<"changes" | "history" | "branches">("changes");
  /** History of one file (from the file's menu in Changes). */
  const [historyPath, setHistoryPath] = useState<string | undefined>(undefined);
  const [busy, setBusy] = useState<string | null>(null);
  const [pullMode, setPullMode] = useState<PullMode>(loadPullMode);
  const [pullMenu, setPullMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const s = git.status;
  const repo = git.repo;
  const connId = git.connId ?? "local";
  const aiCtx = useAiContext(`stato git di ${s?.top ?? "repository"} (${conn.name})`, () =>
    s?.kind === "repo"
      ? `Repository git ${s.top} su ${conn.name}${conn.production ? " (PRODUZIONE)" : ""}\nBranch: ${s.branch ?? "detached"}${s.upstream ? ` → ${s.upstream} (avanti ${s.ahead}, indietro ${s.behind})` : ""}${s.operation ? `\nOperazione in corso: ${s.operation}` : ""}\nFile cambiati (${s.files.length}):\n${s.files.slice(0, 200).map((f) => `${f.conflict ? "U" : f.untracked ? "?" : `${f.x}${f.y}`} ${f.path}`).join("\n")}`
      : "",
    agentsAllowed(conn),
  );

  const typeInTerminal = useCallback((command: string) => navigate({ type: "terminal", connId, command, typeOnly: true }), [connId]);

  const act: GitAct = useCallback(
    async (action, o = {}) => {
      if (!repo || !s) return false;
      let cmd: string;
      try {
        cmd = await gitApi.preview(action);
      } catch (e) {
        notifyError(e);
        return false;
      }
      const otherOwner = !!s.owner && !!s.sshUser && s.owner !== s.sshUser;
      // Without the box only outside production: stage, unstage, commit, fetch (local, undone easily).
      const quiet = ["stage", "unstage", "commit", "fetch"].includes(action.type) && o.confirm !== "always";
      const need = !quiet || conn.production || otherOwner;
      if (need) {
        const body = [
          o.detail,
          `$ ${cmd}`,
          `in ${s.top}`,
          otherOwner ? `⚠ Il repository è di «${s.owner}», i comandi girano come «${s.sshUser}»: i file creati o riscritti apparterranno a ${s.sshUser}.` : "",
        ]
          .filter(Boolean)
          .join("\n\n");
        const ok = conn.production
          ? await confirmProd({ action: (o.title ?? "Git").replace(/\?$/, ""), target: conn.name, detail: body, button: o.label ?? "Esegui" })
          : await confirmDialog({ title: o.title ?? "Git", body, confirmLabel: o.label ?? "Esegui", danger: o.confirm === "always" });
        if (!ok) return false;
      }
      setBusy(action.type);
      try {
        const r = await gitApi.run(repo, action);
        if (r.ok) {
          notify(o.ok ?? (r.output.split("\n").filter(Boolean).pop() || "Fatto"), "ok", { key: "git" });
          return true;
        }
        if (r.needsTerminal) {
          const go = await confirmDialog({
            title: "Il remote chiede l'accesso",
            body: `${r.output}\n\nServe una password, una passphrase o la conferma della chiave del server: il pannello non può chiederle. Apri il terminale con il comando già scritto (non viene eseguito):\n\n${r.command}${connId !== "local" ? "\n\nPer usare la chiave del tuo Mac senza passare dal terminale, attiva (se non lo è) «Inoltra l'agente SSH di questo Mac» nella scheda del server, solo sui server di cui ti fidi, e riprova." : ""}`,
            confirmLabel: "Apri nel terminale",
          });
          if (go) typeInTerminal(r.command);
        } else if (r.noIdentity) {
          const go = await confirmDialog({
            title: "Chi firma il commit?",
            body: `Su questo ${connId === "local" ? "Mac" : "server"} git non sa nome ed email dell'autore.\n\nApri il terminale con il comando da completare (vale solo per questo repository):\n\ncd ${s.top} && git config user.name "Nome Cognome" && git config user.email "nome@esempio.it"`,
            confirmLabel: "Apri nel terminale",
          });
          if (go) typeInTerminal(`cd '${s.top.replace(/'/g, "'\\''")}' && git config user.name "Nome Cognome" && git config user.email "nome@esempio.it"`);
        } else notify(`git: ${r.output || "comando non riuscito"}`, "err");
        return false;
      } catch (e) {
        notifyError(e, "git");
        return false;
      } finally {
        setBusy(null);
        git.reload();
      }
    },
    [repo, s, conn.production, conn.name, connId, git, typeInTerminal],
  );

  const pullDef = (m: PullMode) => {
    const up = s?.upstream;
    const remote = s?.remote;
    switch (m) {
      case "rebase":
        return { label: "Rebase", menu: "Pull con rebase", icon: <GitPullRequestArrow className="size-3.5" />, enabled: !!up, title: up ? `Porta i commit di ${up} e rimette sopra i tuoi commit non inviati (git pull --rebase)` : "Il branch non ha un upstream" };
      case "fetch":
        return { label: "Fetch", menu: "Fetch", icon: <CloudDownload className="size-3.5" />, enabled: !!remote, title: remote ? `Scarica le novità da ${remote} senza toccare i file (git fetch --prune)` : "Nessun remote configurato" };
      default:
        return { label: "Pull", menu: "Pull (solo fast-forward)", icon: <ArrowDown className="size-3.5" />, enabled: !!up, title: up ? `Pull da ${up} solo se non serve un merge (git pull --ff-only)` : "Il branch non ha un upstream" };
    }
  };
  const runPull = (m: PullMode) =>
    m === "fetch"
      ? act({ type: "fetch" }, { title: "Fetch", ok: "Fetch completato" })
      : m === "rebase"
        ? act(
            { type: "pullRebase" },
            {
              title: "Pull con rebase?",
              detail: `Porta i commit di ${s?.upstream ?? "upstream"} e rimette sopra i tuoi commit non ancora inviati: quei commit cambiano hash. Con modifiche non committate git si ferma senza toccare niente; se ci sono conflitti, una barra gialla permette di continuare o annullare il rebase.`,
              label: "Pull con rebase",
              ok: "Pull con rebase completato",
            },
          )
        : act({ type: "pull" }, { title: "Pull", ok: "Pull completato" });

  /** An operation that stops on conflicts and goes on with --continue. */
  const seq = !!s?.operation && ["rebase", "cherry-pick", "revert"].includes(s.operation);

  const trust = async () => {
    if (!s || s.kind !== "foreign") return;
    const ok = await confirmDialog({
      title: "Repository di un altro utente",
      body: `${s.top} appartiene a «${s.owner || "un altro utente"}», mentre Skipper lavora come «${s.sshUser}».\n\nGit lo blocca perché la configurazione del repository (.git/config) può far eseguire comandi a chi lo legge: aprendolo, quei comandi girerebbero come ${s.sshUser}${conn.production ? " sul server di PRODUZIONE" : ""}.\n\nConsentilo solo se ti fidi di chi gestisce il repository. La scelta vale per questa connessione e questa cartella e si toglie in Impostazioni → Avvio e comportamento.`,
      confirmLabel: "Consenti per questo repo",
      danger: true,
    });
    if (ok) setSetting("gitTrusted", { ...getSettings().gitTrusted, [trustKey(connId, s.top)]: true });
  };

  const head = (
    // @container: in a narrow panel Pull/Rebase/Fetch and Push show only their icon, so the ✕ stays inside.
    <div className="@container flex min-w-0 items-center gap-1 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
      <GitBranch className="size-3.5 shrink-0 text-zinc-500" />
      <span className="min-w-[4ch] shrink truncate font-mono font-semibold" title={s?.top}>
        {s?.kind === "repo" ? (s.detached ? `(${s.head})` : s.branch) : "Git"}
      </span>
      {s?.kind === "repo" && (
        <span className="flex min-w-0 shrink-[3] text-zinc-500" title={s.upstream ? `Upstream ${s.upstream}` : "Il branch non ha un upstream: Push lo crea"}>
          <span className="min-w-0 truncate">{s.upstream ? `→ ${s.upstream}` : "· senza upstream"}</span>
          {s.ahead > 0 && <span className="ml-1 shrink-0 text-sky-600">↑{s.ahead}</span>}
          {s.behind > 0 && <span className="ml-1 shrink-0 text-amber-600">↓{s.behind}</span>}
        </span>
      )}
      <span className="min-w-0 flex-1" />
      {busy && <Loader2 className="size-3.5 shrink-0 animate-spin text-zinc-400" />}
      {s?.kind === "repo" && (
        <>
          <span className="flex shrink-0">
            <button
              className="btn flex items-center gap-1 rounded-r-none px-1.5 py-0.5 text-xs"
              disabled={!!busy || !pullDef(pullMode).enabled}
              title={pullDef(pullMode).title}
              onClick={() => void runPull(pullMode)}
            >
              {pullDef(pullMode).icon} <span className="hidden @sm:inline">{pullDef(pullMode).label}</span>
            </button>
            <button
              className="btn -ml-px rounded-l-none px-0.5 py-0.5 text-xs"
              disabled={!!busy}
              title="Scegli: Pull, Pull con rebase o Fetch"
              onClick={(e) => {
                const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                setPullMenu({
                  x: r.left - 160,
                  y: r.bottom + 2,
                  items: (["pull", "rebase", "fetch"] as const).map((m) => ({
                    key: m,
                    label: (
                      <span className="flex items-center gap-1.5">
                        {pullDef(m).icon} {pullDef(m).menu}
                        {m === pullMode && <span className="text-[11px] opacity-60">· ultimo</span>}
                      </span>
                    ),
                    hint: pullDef(m).title,
                    disabled: !pullDef(m).enabled,
                    onClick: () => {
                      setPullMode(m);
                      try {
                        localStorage.setItem(PULL_KEY, m);
                      } catch {
                        /* not remembered */
                      }
                      void runPull(m);
                    },
                  })),
                });
              }}
            >
              <ChevronDown className="size-3.5" />
            </button>
          </span>
          <button
            className="btn flex shrink-0 items-center gap-1 px-1.5 py-0.5 text-xs"
            disabled={!!busy || !s.remote || s.detached}
            title={s.upstream ? `Push su ${s.upstream}` : `Push del branch su ${s.remote ?? "origin"} (crea l'upstream)`}
            onClick={() => void act({ type: "push", remote: s.upstream ? null : s.remote, branch: s.upstream ? null : s.branch }, { title: "Push", ok: "Push completato" })}
          >
            <ArrowUp className="size-3.5" /> <span className="hidden @sm:inline">Push</span>
          </button>
        </>
      )}
      <button className="btn shrink-0 px-1.5 py-0.5 text-xs" title="Aggiorna" onClick={git.reload}>
        <RefreshCw className={`size-3.5 ${git.loading ? "animate-spin" : ""}`} />
      </button>
      <HelpButton topic="git" />
      <button className="shrink-0 rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi il pannello Git" onClick={onClose}>
        <X className="size-3.5" />
      </button>
    </div>
  );

  const tabBtn = (id: typeof tab, label: string, Icon: typeof History, extra?: string) => (
    <button title={label} className={`flex shrink-0 items-center gap-1 rounded px-2 py-0.5 whitespace-nowrap ${tab === id ? "bg-zinc-200 font-medium dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800/60"}`} onClick={() => setTab(id)}>
      <Icon className="size-3.5 shrink-0" /> {label}
      {/* «· N stash» only when there is room; the count of Changes always. */}
      {extra && <span className={`text-zinc-400 ${extra.startsWith("·") ? "hidden @xs:inline" : ""}`}>{extra}</span>}
    </button>
  );

  return (
    <div data-git-panel tabIndex={-1} className="relative flex h-full min-h-0 shrink-0 flex-col overflow-y-clip border-l border-zinc-200 bg-white outline-none dark:border-zinc-800 dark:bg-zinc-950" style={{ width: size }} {...aiCtx}>
      {handle}
      {head}
      {git.error && <p className="bg-red-50 px-3 py-1.5 text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{git.error}</p>}
      {pullMenu && <ContextMenu x={Math.max(8, pullMenu.x)} y={pullMenu.y} items={pullMenu.items} onClose={() => setPullMenu(null)} />}
      {s?.kind === "foreign" ? (
        <div className="space-y-2 p-3 text-xs">
          <p className="flex items-start gap-1.5 text-amber-700 dark:text-amber-400">
            <ShieldAlert className="mt-0.5 size-4 shrink-0" />
            <span>
              {s.top || "Questa cartella"} è un repository di <b>{s.owner || "un altro utente"}</b>; Skipper lavora come <b>{s.sshUser}</b>. Git non lo apre finché non lo consenti: la sua configurazione potrebbe eseguire comandi.
            </span>
          </p>
          {s.top ? (
            <button className="btn btn-danger px-2 py-1 text-xs" onClick={() => void trust()}>
              Consenti per questo repo…
            </button>
          ) : (
            <p className="text-zinc-500">Percorso del repository non riconosciuto: usa il terminale.</p>
          )}
        </div>
      ) : s?.kind === "repo" && repo ? (
        <>
          {s.operation && (
            <div className="flex items-center gap-2 bg-amber-50 px-3 py-1.5 text-xs text-amber-900 dark:bg-amber-950 dark:text-amber-200">
              <span className="flex-1">
                {s.operation === "merge" ? "Merge in corso" : `${s.operation} in corso`}
                {seq
                  ? s.files.some((f) => f.conflict)
                    ? `: risolvi i conflitti, poi «Mark as resolved» e Continua ${s.operation}.`
                    : `: Continua ${s.operation} per andare avanti.`
                  : s.files.some((f) => f.conflict)
                    ? ": risolvi i conflitti, poi «Mark as resolved» e Commit."
                    : ": fai Commit per concluderlo."}
              </span>
              {seq && s.operation && (
                <>
                  <button className="btn px-1.5 py-0.5 text-xs" disabled={!!busy || s.files.some((f) => f.conflict)} onClick={() => void act({ type: "opContinue", op: s.operation! }, { title: `Continua ${s.operation}`, label: "Continua", ok: `${s.operation}: continuato` })}>
                    Continua {s.operation}
                  </button>
                  <button
                    className="btn px-1.5 py-0.5 text-xs"
                    disabled={!!busy}
                    onClick={() =>
                      void act(
                        { type: "opAbort", op: s.operation! },
                        { confirm: "always", title: `Abort ${s.operation}?`, detail: `Il branch torna com'era prima di ${s.operation === "rebase" ? "pull con rebase" : s.operation}; le risoluzioni dei conflitti fatte finora vanno perse.`, label: `Abort ${s.operation}`, ok: `${s.operation} annullato` },
                      )
                    }
                  >
                    Abort {s.operation}
                  </button>
                </>
              )}
              {s.operation === "merge" && (
                <button className="btn px-1.5 py-0.5 text-xs" onClick={() => void act({ type: "mergeAbort" }, { confirm: "always", title: "Abort merge?", detail: "I file tornano com'erano prima del merge; le modifiche del merge vanno perse.", label: "Abort merge", ok: "Merge annullato" })}>
                  Abort merge
                </button>
              )}
            </div>
          )}
          <div className="@container flex min-w-0 items-center gap-0.5 overflow-hidden border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
            {tabBtn("changes", "Changes", ListChecks, s.files.length ? String(s.files.length) : undefined)}
            {tabBtn("history", "History", History)}
            {tabBtn("branches", "Branches", GitBranch, s.stashes ? `· ${s.stashes} stash` : undefined)}
          </div>
          <div className="min-h-0 flex-1">
            {/* Kept mounted: message, ticks and the open diff survive History and Branches. */}
            <div className={tab === "changes" ? "h-full" : "hidden"}>
              <GitChanges conn={conn} draftKey={`${connId}|${s.top}`} fsId={fsId} production={!!conn.production} onReload={git.reload} onFileHistory={(p) => (setHistoryPath(p), setTab("history"))} status={s} repo={repo} act={act} busy={!!busy} onOpenFile={(p, line) => onOpenFile(joinPath(s.top, p), line)} onShowDir={(p) => onShowDir(joinPath(s.top, p))} />
            </div>
            {tab === "history" && <GitHistory conn={conn} repo={repo} status={s} act={act} path={historyPath} onClearPath={() => setHistoryPath(undefined)} />}
            {tab === "branches" && <GitBranches repo={repo} status={s} act={act} />}
          </div>
        </>
      ) : (
        <p className="p-3 text-xs text-zinc-500">{s?.kind === "nogit" ? "git non è installato qui." : git.loading ? "Lettura del repository…" : "Questa cartella non è in un repository git."}</p>
      )}
    </div>
  );
}
