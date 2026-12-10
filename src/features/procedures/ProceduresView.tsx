/** Procedure: standard operations on the servers, from the git repository (and local drafts), run step by step. */
import CodeMirror from "@uiw/react-codemirror";
import type { Extension } from "@codemirror/state";
import { AlertTriangle, Copy, FileWarning, ListChecks, Loader2, Play, Plus, RefreshCw, Save, Settings, Trash2, Upload } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, type ConnectionConfig } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { navigate } from "../../lib/nav";
import { useTheme } from "../../lib/theme";
import { FILE_TYPES } from "../files/fileTypes";
import { GitBadge } from "../git/GitBadge";
import { GitPanel } from "../git/GitPanel";
import { useGitRepo } from "../git/useGitRepo";
import { HelpButton } from "../help/HelpButton";
import { LOCAL_CONN, LOCAL_ID } from "../local/LocalWorkspace";
import { aiErrorsOn, confirmDropMessage, ProcedureRun, setAiErrorsOn, RUN_LABEL, STATUS_ICON, type RunState } from "./ProcedureRun";
import { allFolders, ProcedureTree } from "./ProcedureTree";
import { PROCEDURES_EVENT, procApi, takePendingProcedure, type ProcedureInfo, type ProcedureText, type RepoStatus, type RunRow, type Source } from "./procApi";

const TEMPLATE = (id: string) => `format = 1
id = "${id}"
version = "1.0.0"
title = "Nuova procedura"
description = "A cosa serve, quando usarla."

[[params]]
name = "nome"
label = "Nome"

[[steps]]
title = "Primo passo"
command = "echo {{nome}}"
`;

const KIND: Record<string, string> = { command: "comando", sudo: "sudo", artisan: "artisan", confirm: "conferma", api: "api", env: "env" };

type Tab = "steps" | "edit" | "history";

/** `active`: the view is shown (it stays mounted hidden): the repository is pulled each time it opens. */
export function ProceduresView({ connections, active }: { connections: ConnectionConfig[]; active: boolean }) {
  const [list, setList] = useState<ProcedureInfo[]>([]);
  const [repo, setRepo] = useState<RepoStatus | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [sel, setSel] = useState<{ source: Source; id: string } | null>(null);
  const [doc, setDoc] = useState<ProcedureText | null>(null);
  const [text, setText] = useState("");
  const [check, setCheck] = useState<ProcedureText | null>(null);
  const [tab, setTab] = useState<Tab>("steps");
  const [error, setError] = useState<string | null>(null);
  const [runOpen, setRunOpen] = useState<{ serverId?: string } | null>(null);
  const [runs, setRuns] = useState<RunRow[]>([]);
  const [openRun, setOpenRun] = useState<string | null>(null);
  const [gitShown, setGitShown] = useState(false);
  const [toml, setToml] = useState<Extension | null>(null);
  const { resolved: theme } = useTheme();
  const left = usePaneSize("procedures", { def: 260, min: 220, max: 480 });
  const right = usePaneSize("procedure-run", { axis: "x", def: 420, min: 320, max: 900, edge: "start" });
  const git = useGitRepo(LOCAL_ID, repo?.cloned ? repo.dir : null, gitShown);

  const info = list.find((p) => sel && p.id === sel.id && p.source === sel.source) ?? null;
  const dirty = !!doc && text !== doc.text;

  const load = useCallback(async () => {
    try {
      const [l, st] = await Promise.all([procApi.list(), procApi.status()]);
      setList(l);
      setRepo(st);
    } catch (e) {
      setError(errMsg(e));
    }
  }, []);

  const sync = useCallback(async () => {
    setSyncing(true);
    try {
      const st = await procApi.sync();
      setRepo(st);
      setList(await procApi.list());
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setSyncing(false);
    }
  }, []);

  // Each time the view opens: list, then pull the repository (clone on first use).
  useEffect(() => {
    if (!active) return;
    void load().then(() => void sync());
  }, [active, load, sync]);
  useEffect(() => {
    void FILE_TYPES.find((t) => t.id === "toml")
      ?.load()
      .then((e) => setToml(() => e))
      .catch(() => {});
  }, []);

  /** What the run panel holds (see guardRun). */
  const runState = useRef<RunState>("idle");
  const onRunState = useCallback((s: RunState) => {
    runState.current = s;
  }, []);
  /** Whether the run panel may go: never mid-run; with the customer's message, after a confirmation. */
  const guardRun = async () => {
    if (runState.current === "running") {
      setError("Una procedura è in corso: aspetta che finisca o premi Ferma.");
      return false;
    }
    return runState.current !== "message" || (await confirmDropMessage());
  };

  // «Procedure…» from a server's home: that server is proposed in the next run (at once if a procedure is open).
  const [pendingServer, setPendingServer] = useState<string | undefined>(undefined);
  useEffect(() => {
    const on = (e: Event) => {
      openPending();
      const serverId = (e as CustomEvent<{ serverId?: string }>).detail?.serverId;
      if (!serverId) return;
      if (sel && runState.current === "idle") setRunOpen({ serverId });
      else setPendingServer(serverId);
    };
    window.addEventListener(PROCEDURES_EVENT, on);
    return () => window.removeEventListener(PROCEDURES_EVENT, on);
  }, [sel]);

  const loadRuns = useCallback(async (id: string | null) => {
    try {
      setRuns(await procApi.runs(id, null, 100));
    } catch (e) {
      setError(errMsg(e));
    }
  }, []);

  const choose = async (p: { source: Source; id: string } | null) => {
    if (runOpen && !(await guardRun())) return;
    if (dirty && !(await confirmDialog({ title: "Modifiche non salvate", body: `Le modifiche a «${doc?.procedure?.title ?? sel?.id}» andranno perse.`, confirmLabel: "Continua" }))) return;
    setSel(p);
    setRunOpen(null);
    setOpenRun(null);
    setError(null);
    if (!p) {
      setDoc(null);
      setText("");
      return;
    }
    try {
      const d = await procApi.get(p.source, p.id);
      setDoc(d);
      setText(d.text);
      setCheck(d);
      setTab(d.error ? "edit" : "steps");
      void loadRuns(p.id);
    } catch (e) {
      setError(errMsg(e));
    }
  };

  // A procedure asked from elsewhere (a draft from Comandi su più server): opened in «Modifica».
  const openPending = () => {
    const p = takePendingProcedure();
    if (!p) return;
    void load()
      .then(() => choose(p))
      .then(() => setTab("edit"));
  };
  useEffect(() => openPending(), []); // eslint-disable-line react-hooks/exhaustive-deps

  // Live validation of the editor.
  useEffect(() => {
    if (!doc) return;
    const t = setTimeout(() => void procApi.validate(text).then(setCheck, () => {}), 300);
    return () => clearTimeout(t);
  }, [text, doc]);

  const save = async () => {
    if (!sel) return;
    setError(null);
    try {
      const saved = await procApi.write(sel.source, sel.id, text);
      await load();
      setSel({ source: saved.source, id: saved.id });
      const d = await procApi.get(saved.source, saved.id);
      setDoc(d);
      setText(d.text);
    } catch (e) {
      setError(errMsg(e));
    }
  };

  /** The folder proposed for a new procedure: the one asked for, else the selected procedure's. */
  const folderHint = () => list.find((p) => p.source === "repo" && sel?.source === "repo" && p.id === sel.id)?.folder ?? "";
  const folderField = (value: string) => ({
    name: "folder",
    label: "Cartella (vuota = in cima; livelli con /)",
    value,
    placeholder: allFolders(list.filter((p) => p.source === "repo"))[0] ?? "app-v2",
  });

  const create = async (source: Source, body?: string, folder?: string) => {
    const v = await formDialog({
      title: source === "repo" ? "Nuova procedura condivisa" : "Nuova bozza",
      body: source === "repo" ? `L'id è anche il nome del file: minuscole, cifre e trattini.\nCartelle esistenti: ${allFolders(list.filter((p) => p.source === "repo")).join(", ") || "nessuna"}` : "L'id è anche il nome del file: minuscole, cifre e trattini.",
      fields: [{ name: "id", label: "Id", placeholder: "macchina-nuova" }, ...(source === "repo" ? [folderField(folder ?? folderHint())] : [])],
      confirmLabel: "Crea",
    });
    const id = v?.id?.trim();
    if (!id) return;
    try {
      const t = body ? body.replace(/^id = ".*"$/m, `id = "${id}"`) : TEMPLATE(id);
      const saved = await procApi.write(source, null, t, source === "repo" ? (v?.folder ?? "").trim() : undefined);
      await load();
      await choose({ source: saved.source, id: saved.id });
      setTab("edit");
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const remove = async () => {
    if (!sel || !info) return;
    const where = sel.source === "repo" ? "Il file viene tolto dalla copia del repository: la cancellazione arriva agli altri quando la pubblichi." : "La bozza viene eliminata da questo Mac.";
    if (!(await confirmDialog({ title: `Eliminare «${info.title}»?`, body: where, confirmLabel: "Elimina", danger: true }))) return;
    try {
      await procApi.remove(sel.source, sel.id);
      setDoc(null);
      setText("");
      setSel(null);
      await load();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const publishDraft = async () => {
    if (!sel || sel.source !== "draft") return;
    if (dirty) return setError("Salva prima le modifiche");
    const v = await formDialog({
      title: "Bozza nelle procedure condivise",
      body: `In quale cartella va? Cartelle esistenti: ${allFolders(list.filter((p) => p.source === "repo")).join(", ") || "nessuna"}`,
      fields: [folderField("")],
      confirmLabel: "Sposta",
    });
    if (!v) return;
    try {
      const p = await procApi.publishDraft(sel.id, (v.folder ?? "").trim());
      await load();
      await choose({ source: "repo", id: p.id });
      setGitShown(true);
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const editSettings = async () => {
    try {
      const { settings, dir } = await procApi.settings();
      const v = await formDialog({
        title: "Impostazioni delle procedure",
        body: `Le procedure sono file TOML in una cartella di un repository git, scaricato su questo Mac.\nCopia attuale: ${dir}`,
        fields: [
          { name: "url", label: "Indirizzo del repository", value: settings.url, placeholder: "git@example.com:team/procedure.git" },
          { name: "branch", label: "Branch", value: settings.branch },
          { name: "subdir", label: "Cartella delle procedure", value: settings.subdir },
          { name: "dir", label: "Copia locale (vuoto = nella cartella di Skipper)", value: settings.dir ?? "", placeholder: "~/projects/procedure" },
          { name: "aiErrors", label: "Analizza gli errori con l'Assistente (quando un'esecuzione fallisce)", checkbox: true, value: aiErrorsOn() ? "1" : "" },
        ],
        confirmLabel: "Salva",
      });
      if (!v) return;
      setAiErrorsOn(v.aiErrors === "1");
      await procApi.saveSettings({ url: v.url.trim(), branch: v.branch.trim() || "main", subdir: v.subdir.trim(), dir: v.dir.trim() || null });
      await load();
      await sync();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const moveTo = async (id: string, folder: string) => {
    setError(null);
    try {
      await procApi.move(id, folder);
      await load();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const moveToNew = async (p: ProcedureInfo) => {
    const v = await formDialog({
      title: `Sposta «${p.title}» in una nuova cartella`,
      body: "Minuscole, cifre, - e _; i livelli si separano con / (es. app-v2/macchine). Una cartella esiste finché contiene almeno una procedura.",
      fields: [folderField(p.folder ? `${p.folder}/` : "")],
      confirmLabel: "Sposta",
    });
    if (v) await moveTo(p.id, (v.folder ?? "").trim());
  };

  const proc = doc?.procedure ?? null;
  const shared = useMemo(() => list.filter((p) => p.source === "repo"), [list]);
  const drafts = useMemo(() => list.filter((p) => p.source === "draft"), [list]);
  const startRun = async (serverId?: string) => {
    if (dirty) return setError("Salva prima le modifiche: si esegue la versione salvata");
    if (runOpen && !(await guardRun())) return;
    setRunOpen(null);
    // The latest version from the repository.
    if (sel?.source === "repo") {
      await sync();
      try {
        const d = await procApi.get(sel.source, sel.id);
        setDoc(d);
        setText(d.text);
        if (!d.procedure) return setError(d.error);
      } catch (e) {
        return setError(errMsg(e));
      }
    }
    setRunOpen({ serverId: serverId ?? pendingServer });
    setPendingServer(undefined);
  };

  return (
    <div className="flex h-full min-h-0 overflow-hidden">
      <aside className="relative flex min-w-[220px] shrink flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: left.size }}>
        <div className="bar flex min-w-0 items-center gap-1 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
          <ListChecks className="size-4 shrink-0 text-sky-600" />
          <span className="shrink-0 font-semibold">Procedure</span>
          <span className="shrink-0">
            <HelpButton topic="procedure" />
          </span>
          <div className="min-w-1 flex-1" />
          <button className="btn shrink-0 px-1.5" onClick={() => void sync()} disabled={syncing} title="Aggiorna dal repository (git pull)">
            <RefreshCw className={`size-3.5 ${syncing ? "animate-spin" : ""}`} />
          </button>
          <button className="btn shrink-0 px-1.5" onClick={() => void editSettings()} title="Impostazioni delle procedure (repository, analisi degli errori)">
            <Settings className="size-3.5" />
          </button>
        </div>
        {repo && (
          <div className="border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
            {repo.cloned ? (
              // The branch on a line of its own: a long name shortens («…») instead of pushing the buttons out.
              <div className="bar flex min-w-0 items-center gap-2" title={`${repo.folder}\nBranch ${repo.branch ?? "?"} · commit ${repo.sha ?? "?"}`}>
                <GitBadge git={git} open={gitShown} onClick={() => setGitShown((g) => !g)} fill />
                {(repo.changed.length > 0 || repo.ahead > 0) && (
                  <button className="shrink-0 text-amber-600 underline" onClick={() => setGitShown(true)}>
                    {repo.changed.length > 0 ? `${repo.changed.length} da pubblicare` : `${repo.ahead} commit da inviare`}
                  </button>
                )}
              </div>
            ) : (
              <span className="text-zinc-500">Procedure condivise non ancora scaricate.</span>
            )}
            {repo.error && (
              <div className="mt-1 rounded bg-amber-50 p-1.5 whitespace-pre-wrap text-amber-900 select-text dark:bg-amber-950 dark:text-amber-200">
                {repo.error}
                {repo.needsTerminal && repo.command && (
                  <button className="mt-1 block text-sky-700 underline" onClick={() => navigate({ type: "terminal", connId: LOCAL_ID, command: repo.command!, typeOnly: true })}>
                    Apri nel terminale
                  </button>
                )}
              </div>
            )}
          </div>
        )}
        <div className="min-h-0 flex-1 overflow-auto p-1">
          <ProcedureTree
            title="Condivise"
            items={shared}
            selected={sel?.source === "repo" ? sel.id : null}
            disabled={!repo?.cloned}
            empty={repo?.cloned ? "Nessuna procedura nella cartella." : "—"}
            onChoose={(p) => void choose({ source: p.source, id: p.id })}
            onMove={(id, folder) => void moveTo(id, folder)}
            onNewIn={(folder) => void create("repo", undefined, folder)}
            onMoveToNew={(p) => void moveToNew(p)}
          />
          <div className="mb-2">
            <div className="flex items-center px-2 pt-1 text-[11px] font-semibold text-zinc-500 uppercase">
              <span className="flex-1">Bozze su questo Mac</span>
              <button className="rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => void create("draft")} title="Nuova">
                <Plus className="size-3.5" />
              </button>
            </div>
            {drafts.map((p) => {
              const active = sel?.id === p.id && sel.source === p.source;
              return (
                <button key={`${p.source}:${p.id}`} className={`flex w-full items-center gap-1 rounded px-2 py-1.5 text-left text-sm ${active ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => void choose({ source: p.source, id: p.id })} title={p.error ?? p.description}>
                  {p.error && <FileWarning className={`size-3.5 shrink-0 ${active ? "" : "text-red-600"}`} />}
                  <span className="flex-1 truncate">{p.title}</span>
                </button>
              );
            })}
            {!drafts.length && <p className="px-2 py-1 text-xs text-zinc-400">Nessuna bozza.</p>}
          </div>
        </div>
        {left.handle}
      </aside>

      <div className="flex min-h-0 min-w-[260px] flex-1 flex-col overflow-hidden">
        {error && <p className="m-3 rounded bg-red-50 p-2 text-sm whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!sel && (
          <div className="m-auto max-w-md p-6 text-center text-sm text-zinc-500">
            <ListChecks className="mx-auto mb-2 size-8 text-zinc-300" />
            Scegli una procedura a sinistra. Le procedure condivise stanno nel repository del team, organizzate in cartelle; le bozze restano su questo Mac finché non le pubblichi.
          </div>
        )}
        {sel && info && (
          <>
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
              <span className="min-w-0 flex-1 basis-40 truncate text-lg font-semibold" title={proc?.title ?? info.title}>
                {proc?.title ?? info.title}
              </span>
              {info.version && <span className="shrink-0 text-xs text-zinc-500">v{info.version}</span>}
              <span className={`max-w-[12rem] shrink-0 truncate rounded px-1.5 text-[10px] font-semibold whitespace-nowrap uppercase ${sel.source === "draft" ? "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300" : "bg-zinc-100 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300"}`}>{sel.source === "draft" ? "bozza" : info.folder ? `condivisa · ${info.folder}` : "condivisa"}</span>
              <div className="ml-auto flex shrink-0 gap-2">
              <button className="btn btn-primary" onClick={() => void startRun()} disabled={!proc || syncing}>
                <Play className="size-4" /> Esegui…
              </button>
              {sel.source === "draft" && (
                <button className="btn" onClick={() => void publishDraft()} disabled={!repo?.cloned || !proc} title="Sposta la bozza tra le procedure condivise (scegli la cartella), poi commit e push dal pannello Git">
                  <Upload className="size-4" /> Condividi
                </button>
              )}
              <button className="btn" onClick={() => void create("draft", text)} title="Duplica come bozza">
                <Copy className="size-4" />
              </button>
              <button className="btn btn-danger" onClick={() => void remove()} title="Elimina">
                <Trash2 className="size-4" />
              </button>
              </div>
            </div>
            <div className="flex gap-1 border-b border-zinc-200 px-4 dark:border-zinc-800">
              {(
                [
                  ["steps", "Passi"],
                  ["edit", dirty ? "Modifica •" : "Modifica"],
                  ["history", `Storico${runs.length ? ` (${runs.length})` : ""}`],
                ] as const
              ).map(([k, l]) => (
                <button key={k} className={`border-b-2 px-3 py-1.5 text-sm ${tab === k ? "border-sky-600 font-medium" : "border-transparent text-zinc-500"}`} onClick={() => setTab(k)}>
                  {l}
                </button>
              ))}
            </div>
            <div className="min-h-0 flex-1 overflow-auto">
              {tab === "steps" &&
                (proc ? (
                  <div className="mx-auto max-w-3xl space-y-4 p-4 text-sm">
                    {proc.description && <p className="whitespace-pre-wrap text-zinc-700 dark:text-zinc-300">{proc.description}</p>}
                    <div className="flex flex-wrap gap-2 text-xs text-zinc-500">
                      {proc.requires_app && <span className="rounded bg-zinc-100 px-1.5 dark:bg-zinc-800">serve il percorso dell'app</span>}
                      {proc.production === "forbid" && <span className="rounded bg-red-100 px-1.5 text-red-800 dark:bg-red-950 dark:text-red-300">mai in produzione</span>}
                      {info.multiServer && <span className="rounded bg-zinc-100 px-1.5 dark:bg-zinc-800">anche su più server</span>}
                      {proc.tags?.map((t) => (
                        <span key={t} className="rounded bg-sky-50 px-1.5 text-sky-700 dark:bg-sky-950 dark:text-sky-300">
                          {t}
                        </span>
                      ))}
                    </div>
                    {(proc.params?.length ?? 0) > 0 && (
                      <section>
                        <h3 className="mb-1 font-semibold">Dati richiesti</h3>
                        <ul className="list-disc pl-5 text-zinc-700 dark:text-zinc-300">
                          {proc.params!.map((p) => (
                            <li key={p.name}>
                              {p.label || p.name}
                              <span className="text-zinc-500">
                                {" "}
                                · {p.type ?? "string"}
                                {p.type === "password" && p.generate ? " generata" : ""}
                                {p.required === false ? " · facoltativo" : ""}
                              </span>
                            </li>
                          ))}
                        </ul>
                      </section>
                    )}
                    {(proc.preconditions?.length ?? 0) > 0 && (
                      <section>
                        <h3 className="mb-1 font-semibold">Controlli prima di partire</h3>
                        <ul className="list-disc pl-5 text-zinc-700 dark:text-zinc-300">
                          {proc.preconditions!.map((c) => (
                            <li key={c.title}>{c.title}</li>
                          ))}
                        </ul>
                      </section>
                    )}
                    <section>
                      <h3 className="mb-1 font-semibold">Passi</h3>
                      <ol className="space-y-2">
                        {proc.steps.map((s, i) => (
                          <li key={i} className="rounded-lg border border-zinc-200 p-2.5 dark:border-zinc-800">
                            <div className="flex items-center gap-2">
                              <span className="w-5 text-right font-mono text-xs text-zinc-500">{i + 1}</span>
                              <span className="rounded bg-zinc-100 px-1.5 text-[10px] uppercase dark:bg-zinc-800">{KIND[s.kind ?? "command"]}</span>
                              <span className="font-medium">{s.title || (s.kind === "confirm" ? "Conferma" : "")}</span>
                              {s.read_only && <span className="text-xs text-zinc-500">solo lettura</span>}
                              {s.always && <span className="text-xs text-zinc-500" title="Gira anche dopo un errore, una conferma annullata o Ferma">sempre</span>}
                            </div>
                            {s.command && <pre className="mt-1.5 ml-7 overflow-auto rounded bg-zinc-100 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{s.command}</pre>}
                            {s.kind === "api" && (
                              <pre className="mt-1.5 ml-7 overflow-auto rounded bg-zinc-100 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{`${(s.method ?? "").toUpperCase()} ${s.path ?? ""}${s.body ? `\n${JSON.stringify(s.body, null, 2)}` : ""}`}</pre>
                            )}
                            {s.note && <p className="mt-1.5 ml-7 text-xs whitespace-pre-wrap text-zinc-600 dark:text-zinc-400">{s.note}</p>}
                            {s.stdin && <p className="mt-1 ml-7 text-xs text-zinc-500">stdin: {s.stdin}</p>}
                          </li>
                        ))}
                      </ol>
                    </section>
                    {proc.message && (
                      <section>
                        <h3 className="mb-1 font-semibold">{proc.message.title || "Messaggio finale"}</h3>
                        <pre className="rounded bg-zinc-100 p-2 text-xs whitespace-pre-wrap dark:bg-zinc-900">{proc.message.body}</pre>
                      </section>
                    )}
                  </div>
                ) : (
                  <p className="m-4 flex items-start gap-2 rounded bg-red-50 p-3 text-sm whitespace-pre-wrap text-red-800 dark:bg-red-950 dark:text-red-300">
                    <AlertTriangle className="size-4 shrink-0" /> {doc?.error}
                  </p>
                ))}
              {tab === "edit" && (
                <div className="flex h-full min-h-0 flex-col">
                  <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
                    {check?.error ? <span className="flex-1 truncate text-red-600" title={check.error}>{check.error}</span> : <span className="flex-1 text-emerald-600">File valido</span>}
                    <button className="btn btn-primary py-1 text-xs" onClick={() => void save()} disabled={!dirty || !!check?.error}>
                      <Save className="size-3.5" /> Salva
                    </button>
                  </div>
                  <CodeMirror className="min-h-0 flex-1 overflow-auto text-sm" value={text} height="100%" theme={theme === "dark" ? "dark" : "light"} extensions={toml ? [toml] : []} onChange={setText} basicSetup={{ foldGutter: false }} />
                </div>
              )}
              {tab === "history" && (
                <div className="mx-auto max-w-3xl p-4">
                  {!runs.length && <p className="text-sm text-zinc-500">Ancora nessuna esecuzione su questo Mac.</p>}
                  <ul className="divide-y divide-zinc-100 rounded-lg border border-zinc-200 dark:divide-zinc-800 dark:border-zinc-800">
                    {runs.map((r) => (
                      <li key={r.id} className="px-3 py-2 text-sm">
                        <button className="flex w-full items-center gap-2 text-left" onClick={() => setOpenRun(openRun === r.id ? null : r.id)}>
                          {r.status === "ok" ? STATUS_ICON.ok : r.status === "running" ? STATUS_ICON.running : STATUS_ICON.failed}
                          <span className="flex-1 truncate">
                            {r.serverName}
                            {r.production && <span className="ml-1 rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
                          </span>
                          <span className="text-xs text-zinc-500">{RUN_LABEL[r.status] ?? r.status}</span>
                          <span className="text-xs text-zinc-500 tabular-nums">{new Date(r.startedAt).toLocaleString("it")}</span>
                        </button>
                        {openRun === r.id && (
                          <div className="mt-2 space-y-2">
                            <p className="text-xs text-zinc-500">
                              versione {r.procedureVersion || "?"} · {r.data.source === "draft" ? "bozza" : `repository ${r.repoSha ?? "?"}${r.dirty ? " con modifiche non pubblicate" : ""}`}
                            </p>
                            {r.data.report && <pre className="max-h-96 overflow-auto rounded bg-zinc-100 p-2 text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{r.data.report}</pre>}
                            {r.data.report && (
                              <button className="btn text-xs" onClick={() => void navigator.clipboard.writeText(r.data.report!)}>
                                <Copy className="size-3.5" /> Copia il rapporto
                              </button>
                            )}
                          </div>
                        )}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          </>
        )}
        {sel && !info && (
          <p className="m-4 flex items-center gap-2 text-sm text-zinc-500">
            <Loader2 className="size-4 animate-spin" /> …
          </p>
        )}
      </div>

      {runOpen && proc && info && (
        <aside className="relative min-w-[320px] shrink border-l border-zinc-200 dark:border-zinc-800" style={{ width: right.size }}>
          {right.handle}
          <ProcedureRun key={`${info.source}:${info.id}:${runOpen.serverId ?? ""}`} info={info} proc={proc} connections={connections} serverId={runOpen.serverId} onClose={() => void guardRun().then((ok) => ok && setRunOpen(null))} onFinished={() => void loadRuns(info.id)} onState={onRunState} />
        </aside>
      )}
      {gitShown && repo?.cloned && <GitPanel conn={LOCAL_CONN} fsId={LOCAL_ID} git={git} onClose={() => (setGitShown(false), void load())} onOpenFile={() => {}} onShowDir={(d) => navigate({ type: "files", connId: LOCAL_ID, path: d })} />}
    </div>
  );
}
