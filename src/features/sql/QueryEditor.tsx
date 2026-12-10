import { MSSQL, MySQL, PLSQL, PostgreSQL, SQLite, sql as sqlLang } from "@codemirror/lang-sql";
import { useAiContext } from "../../lib/aiContext";
import { EditorView, keymap } from "@codemirror/view";
import { useSettings } from "../../lib/settings";
import { Prec } from "@codemirror/state";
import CodeMirror, { type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { BarChart3, ChevronDown, FileDown, History, ListTree, Loader2, Play, Sparkles, Square, Star, Table2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { agentsAllowed, errMsg, sqlApi, type ConnectionConfig, type QueryOutput } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";
import { useTheme } from "../../lib/theme";
import { ResultGrid } from "./ResultGrid";
import { ExportDialog } from "../tools/ExportCopy";
import { QueryLibrary } from "./QueryLibrary";
import { formDialog } from "../../lib/dialog";
import { toolsApi } from "../../lib/api";
import { dangerous } from "../../lib/dangerous";
import { notifyLong } from "../../lib/monitor";
import { ResultChart, chartable } from "./ResultChart";
import { PlanView } from "./PlanView";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { usePaneSize } from "../../lib/colwidths";
import { analyzable, explainable, explainSql, parsePlan, allWarnings, type Plan, type PlanNode } from "./explain";
import { aiAsk, isCancel, stripFence, type AiRun } from "../../lib/ai";
import { useAiBlocked } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";
import { notify } from "../../lib/notify";

interface Props {
  conn: ConnectionConfig;
  sessionId: string;
  schemas: string[];
  initialSchema: string | null;
  /** table -> columns, for autocomplete. */
  completion: Record<string, string[]>;
  initialSql?: string;
  onSqlChange?: (sql: string) => void;
  /** Oracle: the tab holds changes waiting for COMMIT. */
  onPendingChange?: (pending: boolean) => void;
  /** A query started or ended («In corso» in the Home and ⌘K). */
  onRunningChange?: (running: boolean) => void;
}


export function QueryEditor({ conn, sessionId, schemas, initialSchema, completion, initialSql, onSqlChange, onPendingChange, onRunningChange }: Props) {
  const colorTheme = useTheme().resolved;
  const [sql, setSql] = useState(initialSql ?? "");
  const editorPane = usePaneSize("sqlEditor", { axis: "y", def: 260, min: 96, max: 1400, reserve: 200 });
  const [schema, setSchema] = useState(initialSchema ?? "");
  const [limit, setLimit] = useState(1000);
  const [exportSql, setExportSql] = useState<string | null>(null);
  const [running, setRunning] = useState<string | null>(null);
  const isRunning = !!running;
  useEffect(() => onRunningChange?.(isRunning), [isRunning]); // eslint-disable-line react-hooks/exhaustive-deps
  const [out, setOut] = useState<QueryOutput | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [resIdx, setResIdx] = useState(0);
  const cm = useRef<ReactCodeMirrorRef>(null);
  const runRef = useRef<() => void>(() => {});
  const saveRef = useRef<() => void>(() => {});
  const [showLib, setShowLib] = useState(false);
  const [libVersion, setLibVersion] = useState(0);
  // Result shown as a grid or a chart; «Spiega»: execution plan in its own result tab (index -1).
  const [asChart, setAsChart] = useState(false);
  const [plan, setPlan] = useState<{ plan: Plan; analyze: boolean } | null>(null);
  const [planMenu, setPlanMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  // Assistente: «Chiedi a Claude» bar (⌘I), «Correggi» on errors, «Perché è lenta?» on plans.
  const aiBlocked = useAiBlocked(conn);
  const { aiEnabled } = useSettings();
  const aiOn = aiEnabled && !aiBlocked;
  const [ask, setAsk] = useState<string | null>(null);
  const [aiRun, setAiRun] = useState<{ run: AiRun; what: "ask" | "fix" } | null>(null);
  const aiRef = useRef<() => void>(() => {});
  /** The text last run (Correggi replaces it) and the one last explained. */
  const lastRun = useRef<string | null>(null);
  const planSql = useRef("");
  const aiCtx = useAiContext(`query e schema di ${conn.name}`, () => {
    const err = failure ?? out?.error;
    return `${schemaContext()}\nQuery nell'editor:\n${sql}${err ? `\n\nUltimo errore:\n${err}` : ""}`;
  }, agentsAllowed(conn));

  useEffect(() => {
    setSchema((s) => s || initialSchema || "");
  }, [initialSchema]);

  const dialect = conn.kind === "postgres" ? PostgreSQL : conn.kind === "sqlite" ? SQLite : conn.kind === "mssql" ? MSSQL : conn.kind === "oracle" ? PLSQL : MySQL;
  // Oracle: per-tab autocommit and changes waiting for COMMIT.
  const [autocommit, setAutocommit] = useState(true);
  const [pending, setPending] = useState(false);
  const [txBusy, setTxBusy] = useState(false);
  useEffect(() => onPendingChange?.(pending), [pending, onPendingChange]);
  const toggleAutocommit = async (on: boolean) => {
    try {
      await sqlApi.setAutocommit(conn.id, sessionId, on);
      setAutocommit(on);
    } catch (e) {
      lastRun.current = null;
      setFailure(errMsg(e));
    }
  };
  const endTx = async (commit: boolean) => {
    setTxBusy(true);
    try {
      await sqlApi.endTransaction(conn.id, sessionId, commit);
      setPending(false);
    } catch (e) {
      lastRun.current = null;
      setFailure(errMsg(e));
    } finally {
      setTxBusy(false);
    }
  };
  const wrap = useSettings().editorWrap;
  const extensions = useMemo(
    () => [
      sqlLang({ dialect, schema: completion, upperCaseKeywords: true }),
      Prec.highest(
        keymap.of([
          {
            key: "Mod-Enter",
            run: () => {
              runRef.current();
              return true;
            },
          },
          {
            key: "Mod-i",
            preventDefault: true,
            run: () => {
              aiRef.current();
              return true;
            },
          },
          {
            key: "Mod-s",
            preventDefault: true,
            run: () => {
              saveRef.current();
              return true;
            },
          },
        ]),
      ),
      ...(wrap ? [EditorView.lineWrapping] : []),
    ],
    [dialect, completion, wrap],
  );

  const run = async (override?: string) => {
    if (running) return;
    const view = cm.current?.view;
    const sel = view?.state.selection.main;
    const text = override ?? (sel && !sel.empty ? view!.state.sliceDoc(sel.from, sel.to) : sql);
    if (!text.trim()) return;
    if (conn.production) {
      const d = dangerous(text, conn.kind);
      if (d) {
        const ok = await confirmProd({
          action: "Eseguire un comando distruttivo",
          target: conn.name,
          detail: d.slice(0, 400),
          button: "Esegui comunque",
        });
        if (!ok) return;
      }
    }
    const qid = crypto.randomUUID();
    setRunning(qid);
    setFailure(null);
    lastRun.current = text;
    const startedAt = Date.now();
    const what = text.replace(/\s+/g, " ").slice(0, 80);
    try {
      const o = await sqlApi.runQuery(conn.id, sessionId, schema || null, text, limit, qid);
      setOut(o);
      if (o.pending != null) setPending(o.pending);
      setResIdx(Math.max(0, o.results.length - 1));
      setPlan(null);
      notifyLong(startedAt, o.error ? `❌ Query su ${conn.name}` : `✅ Query su ${conn.name} terminata`, o.error ?? what, 30_000);
    } catch (e) {
      setFailure(errMsg(e));
      setOut(null);
      notifyLong(startedAt, `❌ Query su ${conn.name}`, errMsg(e), 30_000);
    } finally {
      setRunning(null);
      setLibVersion((v) => v + 1);
    }
  };
  runRef.current = () => run();

  const save = async () => {
    const view = cm.current?.view;
    const sel = view?.state.selection.main;
    const text = (sel && !sel.empty ? view!.state.sliceDoc(sel.from, sel.to) : sql).trim();
    if (!text) return;
    const f = await formDialog({
      title: "Salva query",
      body: text.length > 300 ? text.slice(0, 300) + "…" : text,
      fields: [
        { name: "name", label: "Nome" },
        {
          name: "scope",
          label: "Disponibile su",
          options: [
            { value: "conn", label: `solo ${conn.name}` },
            {
              value: "all",
              label: "tutte le connessioni (anche query multi-server)",
            },
          ],
        },
      ],
      confirmLabel: "Salva",
    });
    if (!f?.name.trim()) return;
    try {
      await toolsApi.savedUpsert({
        id: "",
        connId: f.scope === "all" ? null : conn.id,
        name: f.name.trim(),
        sql: text,
      });
      setShowLib(true);
      setLibVersion((v) => v + 1);
    } catch (e) {
      setFailure(errMsg(e));
    }
  };
  saveRef.current = save;

  const results = out?.results ?? [];
  const showPlan = resIdx === -1 && !!plan;
  const current = showPlan ? undefined : results[resIdx];
  const canChart = !!current && chartable(current);

  const explain = async (analyze: boolean) => {
    if (running) return;
    const view = cm.current?.view;
    const sel = view?.state.selection.main;
    const text = (sel && !sel.empty ? view!.state.sliceDoc(sel.from, sel.to) : sql).trim();
    if (!text) return;
    planSql.current = text;
    lastRun.current = text;
    let stmt: string;
    try {
      stmt = explainSql(conn.kind, text, analyze);
    } catch (e) {
      setFailure(errMsg(e));
      return;
    }
    if (analyze && conn.production) {
      const ok = await confirmProd({
        action: "Eseguire EXPLAIN ANALYZE",
        target: conn.name,
        detail: "ANALYZE esegue davvero la query per misurarne i tempi (i risultati non vengono mostrati). Su una query pesante carica il server.",
        button: "Esegui ANALYZE",
      });
      if (!ok) return;
    }
    const qid = crypto.randomUUID();
    setRunning(qid);
    setFailure(null);
    try {
      const o = await sqlApi.runQuery(conn.id, sessionId, schema || null, stmt, 10000, qid);
      if (o.error) throw new Error(o.error);
      const rs = o.results[o.results.length - 1];
      setPlan({ plan: parsePlan(conn.kind, rs, analyze), analyze });
      setOut((prev) => prev ?? { results: [], error: null, elapsedMs: o.elapsedMs });
      setResIdx(-1);
    } catch (e) {
      setFailure(errMsg(e));
    } finally {
      setRunning(null);
    }
  };

  /** Dialect, schema and its tables with their columns (at most ~60 KB). */
  const schemaContext = () => {
    let tables = "";
    for (const [t, cols] of Object.entries(completion)) {
      const line = `${t}(${cols.join(", ")})\n`;
      if (tables.length + line.length > 60_000) {
        tables += "… (altre tabelle omesse)\n";
        break;
      }
      tables += line;
    }
    return `Database: ${conn.kind}${schema ? `, schema ${schema}` : ""}\nTabelle (colonne):\n${tables || "(schema non caricato)\n"}`;
  };
  /** Puts `text` in the editor in place of `target` (if it is there once), else of the selection,
   * else at the cursor; undoable with ⌘Z. */
  const putSql = (text: string, target?: string) => {
    const view = cm.current?.view;
    if (!view) return;
    const doc = view.state.doc.toString();
    const sel = view.state.selection.main;
    const at = target ? doc.indexOf(target) : -1;
    let from: number, to: number;
    if (target && at >= 0 && at === doc.lastIndexOf(target)) [from, to] = [at, at + target.length];
    else if (!sel.empty) [from, to] = [sel.from, sel.to];
    else if (!doc.trim()) [from, to] = [0, doc.length];
    else {
      from = to = doc.length;
      text = `${doc.endsWith("\n") ? "" : "\n"}\n${text}`;
    }
    view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from, head: from + text.length } });
    view.focus();
  };
  const startAi = (what: "ask" | "fix", task: "sqlGenerate" | "sqlFix", context: string, done: (sql: string) => void, question?: string) => {
    const run = aiAsk(task, context, { question });
    setAiRun({ run, what });
    run.done
      .then((t) => done(stripFence(t)))
      .catch((e) => !isCancel(e) && notify(e instanceof Error ? e.message : String(e), "err"))
      .finally(() => setAiRun(null));
  };
  aiRef.current = () => {
    if (!aiOn) return void (aiBlocked && notify(aiBlocked, "err"));
    setAsk((a) => (a === null ? "" : a));
  };
  const askAi = (question: string) => {
    const view = cm.current?.view;
    const sel = view?.state.selection.main;
    const current = sel && !sel.empty ? view!.state.sliceDoc(sel.from, sel.to) : sql;
    startAi("ask", "sqlGenerate", `${schemaContext()}${current.trim() ? `\n${sel && !sel.empty ? "Query selezionata" : "Query attuale nell'editor"}:\n${current}` : ""}`, (q) => (putSql(q), setAsk(null)), question);
  };
  const fixAi = () => {
    const q = lastRun.current;
    const err = failure ?? out?.error;
    if (!q || !err) return;
    startAi("fix", "sqlFix", `${schemaContext()}\nQuery:\n${q}\n\nErrore:\n${err}`, (fixed) => putSql(fixed, q));
  };
  /** Tables of the plan; aliases (`jobs j`) resolved through the FROM / JOIN of the query. */
  const planTables = (n: PlanNode, acc = new Set<string>()) => {
    const clean = (t: string) => t.replace(/^.*\./, "").replace(/[`"[\]]/g, "");
    const alias = new Map<string, string>();
    for (const m of planSql.current.matchAll(/\b(?:from|join)\s+([\w.`"[\]]+)(?:\s+(?:as\s+)?([a-z_]\w*))?/gi)) {
      const t = clean(m[1]);
      alias.set(t.toLowerCase(), t);
      if (m[2] && !/^(where|on|join|left|right|inner|outer|cross|group|order|limit|using|natural|straight_join|union|having)$/i.test(m[2])) alias.set(m[2].toLowerCase(), t);
    }
    const walk = (x: PlanNode) => {
      if (x.table) acc.add(alias.get(clean(x.table).toLowerCase()) ?? clean(x.table));
      x.children.forEach(walk);
    };
    walk(n);
    return acc;
  };
  const planAi = (p: Plan) =>
    openAiPanel({
      title: "Perché è lenta?",
      task: "sqlPlan",
      contextLabel: `query, piano e indici (${conn.name})`,
      context: async () => {
        const tables = [...planTables(p.root)].filter((t) => t in completion || !Object.keys(completion).length).slice(0, 5);
        const idx = await Promise.all(
          tables.map(async (t) => {
            try {
              const info = await sqlApi.describeTable(conn.id, schema, t);
              const rows = info.indexes.rows.map((r) => r.map((c) => c ?? "NULL").join("\t")).join("\n");
              return `Indici di ${t}:\n${info.indexes.columns.map((c) => c.name).join("\t")}\n${rows || "(nessuno)"}`;
            } catch {
              return `Indici di ${t}: non letti`;
            }
          }),
        );
        const w = allWarnings(p.root);
        return { text: `Database: ${conn.kind}\nQuery:\n${planSql.current}\n\nPiano${plan?.analyze ? " (ANALYZE)" : ""}:\n${(p.text ?? p.raw).slice(0, 50_000)}\n${w.length ? `\nAvvisi di Skipper:\n- ${w.join("\n- ")}\n` : ""}\n${idx.join("\n\n")}` };
      },
    });

  return (
    <div className="flex h-full" {...aiCtx}>
      <div className="flex h-full min-w-0 flex-1 flex-col">
        <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-2 py-1.5 dark:border-zinc-800">
          {running ? (
            <button
              className="btn btn-danger px-2 py-1 text-xs"
              onClick={() => sqlApi.cancelQuery(conn.id, running)}
              title={
                conn.kind === "mssql"
                  ? "Chiude la sessione di questa scheda: il server interrompe la query e annulla le modifiche non confermate (le impostazioni della sessione si perdono)"
                  : conn.kind === "oracle"
                    ? "Chiude la sessione di questa scheda (le modifiche non confermate vengono annullate). Senza il permesso ALTER SYSTEM il server ferma il comando solo quando termina."
                    : undefined
              }
            >
              <Square className="size-3.5" /> Interrompi
            </button>
          ) : (
            <button className="btn btn-primary px-2 py-1 text-xs" onClick={() => run()} title="Esegui (⌘/Ctrl+Invio). Se c'è una selezione esegue solo quella.">
              <Play className="size-3.5" /> Esegui
            </button>
          )}
          {running && <Loader2 className="size-4 animate-spin text-zinc-500" />}
          {conn.kind === "oracle" && (
            <label
              className={`flex items-center gap-1 text-xs ${pending ? "opacity-50" : ""}`}
              title={
                pending
                  ? "Conferma o annulla le modifiche in sospeso prima di riattivare l'autocommit"
                  : "Attivo: ogni istruzione riuscita viene confermata subito. Spento: le modifiche restano in sospeso fino a Commit o Rollback."
              }
            >
              <input type="checkbox" checked={autocommit} disabled={pending || !!running} onChange={(e) => toggleAutocommit(e.target.checked)} />
              Autocommit
            </label>
          )}
          {conn.kind === "oracle" && pending && (
            <span className="flex items-center gap-1">
              <span className="rounded bg-amber-500 px-1.5 py-0.5 text-[11px] font-semibold text-white" title="Le modifiche di questa scheda non sono ancora visibili agli altri e tengono bloccate le righe toccate">
                Transazione aperta
              </span>
              <button className="btn px-2 py-1 text-xs" disabled={txBusy || !!running} onClick={() => endTx(true)}>
                Commit
              </button>
              <button className="btn px-2 py-1 text-xs" disabled={txBusy || !!running} onClick={() => endTx(false)}>
                Rollback
              </button>
            </span>
          )}
          {conn.kind !== "sqlite" && (
            <select className="field w-auto py-1 text-xs" value={schema} onChange={(e) => setSchema(e.target.value)} title="Schema / database della sessione">
              <option value="">(nessuno)</option>
              {schemas.map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          )}
          <select className="field w-auto py-1 text-xs" value={limit} onChange={(e) => setLimit(Number(e.target.value))} title="Massimo righe restituite">
            {[100, 1000, 10000, 100000].map((n) => (
              <option key={n} value={n}>
                max {n.toLocaleString("it")}
              </option>
            ))}
          </select>
          <button
            className="btn px-2 py-1 text-xs"
            title="Esporta tutte le righe della query (o della selezione) in un file"
            onClick={() => {
              const view = cm.current?.view;
              const sel = view?.state.selection.main;
              const text = sel && !sel.empty ? view!.state.sliceDoc(sel.from, sel.to) : sql;
              if (text.trim()) setExportSql(text.trim());
            }}
          >
            <FileDown className="size-3.5" /> Esporta
          </button>
          {explainable(conn.kind) && (
            <div className="flex">
              <button
                className={`btn px-2 py-1 text-xs ${conn.kind !== "sqlite" ? "rounded-r-none" : ""}`}
                disabled={!!running}
                onClick={() => explain(false)}
                title="Piano di esecuzione della query (o della selezione), senza eseguirla"
              >
                <ListTree className="size-3.5" /> Spiega
              </button>
              {conn.kind !== "sqlite" && (
                <button
                  className="btn rounded-l-none border-l-0 px-1 py-1 text-xs"
                  disabled={!!running}
                  title="Altre opzioni"
                  onClick={(e) => {
                    const ok = analyzable(conn.kind, cm.current?.view?.state.sliceDoc(cm.current.view.state.selection.main.from, cm.current.view.state.selection.main.to) || sql);
                    setPlanMenu({
                      x: e.clientX,
                      y: e.clientY + 8,
                      items: [
                        {
                          label: "Spiega con ANALYZE",
                          hint: ok ? "Esegue davvero la query e misura righe e tempi reali" : "Solo per le SELECT: ANALYZE esegue la query",
                          disabled: !ok,
                          onClick: () => explain(true),
                        },
                      ],
                    });
                  }}
                >
                  <ChevronDown className="size-3.5" />
                </button>
              )}
              {planMenu && <ContextMenu {...planMenu} onClose={() => setPlanMenu(null)} />}
            </div>
          )}
          {exportSql && <ExportDialog conn={conn} schema={schema || null} sql={exportSql} name="query" onClose={() => setExportSql(null)} />}
          <button className="btn px-2 py-1 text-xs" onClick={save} title="Salva la query (⌘/Ctrl+S)">
            <Star className="size-3.5" /> Salva
          </button>
          <button
            className={`btn px-2 py-1 text-xs ${showLib ? "border-sky-500" : ""}`}
            onClick={() => setShowLib(!showLib)}
            title="Cronologia e query salvate"
          >
            <History className="size-3.5" /> Cronologia
          </button>
          {aiEnabled && (
            <button className="btn px-2 py-1 text-xs text-violet-700 dark:text-violet-300" disabled={!aiOn} title={aiBlocked ?? "Scrivi la query descrivendo cosa ti serve, con l'Assistente (⌘I)"} onClick={() => aiRef.current()}>
              <Sparkles className="size-3.5" /> Chiedi
            </button>
          )}
          <span className="truncate text-xs text-zinc-500">⌘/Ctrl+Invio esegue · sessione dedicata (SET, USE e transazioni persistono)</span>
        </div>
        {ask !== null && (
          <div className="flex items-center gap-2 border-b border-violet-200 bg-violet-50 px-2 py-1 dark:border-violet-900 dark:bg-violet-950/30">
            {aiRun?.what === "ask" ? <Loader2 className="size-3.5 shrink-0 animate-spin text-violet-600" /> : <Sparkles className="size-3.5 shrink-0 text-violet-600" />}
            <input
              autoFocus
              className="field min-w-0 flex-1 py-0.5 text-xs"
              placeholder="Cosa ti serve? Es. «ordini dell'ultima settimana con il nome del cliente» · con una selezione, la modifica · ↩ scrive la query (non la esegue)"
              value={ask}
              disabled={!!aiRun}
              onChange={(e) => setAsk(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && ask.trim()) askAi(ask.trim());
                if (e.key === "Escape") (aiRun ? aiRun.run.cancel() : setAsk(null), cm.current?.view?.focus());
              }}
            />
            {aiRun?.what === "ask" ? (
              <button className="btn px-2 py-0.5 text-xs" onClick={() => aiRun.run.cancel()}>
                Annulla
              </button>
            ) : (
              <button className="rounded p-0.5 hover:bg-violet-100 dark:hover:bg-violet-900/40" title="Chiudi (Esc)" onClick={() => setAsk(null)}>
                <X className="size-3.5" />
              </button>
            )}
          </div>
        )}
        <div className="relative shrink-0 border-b border-zinc-200 dark:border-zinc-800" style={{ height: editorPane.size }}>
          {editorPane.handle}
          <div className="h-full overflow-hidden">
            <CodeMirror
              ref={cm}
              value={sql}
              height="100%"
              className="h-full text-[13px]"
              theme={colorTheme}
              extensions={extensions}
              onChange={(v) => {
                setSql(v);
                onSqlChange?.(v);
              }}
              basicSetup={{ foldGutter: false }}
            />
          </div>
        </div>
        <div className="flex min-h-0 flex-1 flex-col">
          {(out || failure || plan) && (
            <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
              {plan && (
                <button
                  className={`flex items-center gap-1 rounded px-2 py-0.5 ${showPlan ? "bg-zinc-200 font-semibold dark:bg-zinc-800" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
                  onClick={() => setResIdx(-1)}
                >
                  <ListTree className="size-3.5" /> Piano{plan.analyze ? " (ANALYZE)" : ""}
                </button>
              )}
              {results.map((r, i) => (
                <button
                  key={i}
                  className={`rounded px-2 py-0.5 ${i === resIdx ? "bg-zinc-200 font-semibold dark:bg-zinc-800" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
                  onClick={() => setResIdx(i)}
                >
                  {r.columns.length ? `Risultato ${i + 1} (${r.rows.length}${r.truncated ? "+" : ""})` : `Stmt ${i + 1}: ${r.rowsAffected} righe modificate`}
                </button>
              ))}
              <div className="flex-1" />
              {canChart && (
                <div className="flex overflow-hidden rounded border border-zinc-200 dark:border-zinc-700">
                  <button className={`flex items-center gap-1 px-2 py-0.5 ${!asChart ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setAsChart(false)}>
                    <Table2 className="size-3.5" /> Tabella
                  </button>
                  <button className={`flex items-center gap-1 px-2 py-0.5 ${asChart ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setAsChart(true)}>
                    <BarChart3 className="size-3.5" /> Grafico
                  </button>
                </div>
              )}
              {showPlan && aiOn && (
                <button className="flex items-center gap-1 rounded px-2 py-0.5 text-violet-700 hover:bg-violet-100 dark:text-violet-300 dark:hover:bg-violet-900/40" title="Analisi del piano con l'Assistente: passi costosi, indici da aggiungere" onClick={() => planAi(plan.plan)}>
                  <Sparkles className="size-3.5" /> Perché è lenta?
                </button>
              )}
              {out && !showPlan && <span className="text-zinc-500">{out.elapsedMs} ms</span>}
            </div>
          )}
          {(failure || out?.error) && (
            <div className="flex items-start gap-2 bg-red-50 px-3 py-2 text-xs text-red-800 dark:bg-red-950 dark:text-red-300">
              <div className="min-w-0 flex-1 font-mono whitespace-pre-wrap select-text">{failure ?? out?.error}</div>
              {aiOn && lastRun.current && (
                <button
                  className="btn shrink-0 px-2 py-0.5 text-xs text-violet-700 dark:text-violet-300"
                  title={aiRun?.what === "fix" ? "Clic per annullare" : "Correggi la query con l'Assistente: la versione corretta prende il posto di quella eseguita (⌘Z per tornare indietro), senza eseguirla"}
                  onClick={() => (aiRun?.what === "fix" ? aiRun.run.cancel() : fixAi())}
                  disabled={!!aiRun && aiRun.what !== "fix"}
                >
                  {aiRun?.what === "fix" ? <Loader2 className="size-3.5 animate-spin" /> : <Sparkles className="size-3.5" />} Correggi
                </button>
              )}
            </div>
          )}
          {showPlan && (
            <div className="min-h-0 flex-1">
              <PlanView plan={plan.plan} analyze={plan.analyze} />
            </div>
          )}
          {current && current.columns.length > 0 && (
            <div className="min-h-0 flex-1">{asChart && canChart ? <ResultChart result={current} /> : <ResultGrid result={current} toolbar />}</div>
          )}
          {current && current.columns.length === 0 && (
            <div className="p-4 text-zinc-600 dark:text-zinc-400">Eseguito: {current.rowsAffected} righe interessate.</div>
          )}
        </div>
      </div>
      {showLib && (
        <QueryLibrary
          connId={conn.id}
          version={libVersion}
          onInsert={(t) => setSql(t)}
          onRun={(t) => {
            setSql(t);
            run(t);
          }}
          onClose={() => setShowLib(false)}
        />
      )}
    </div>
  );
}
