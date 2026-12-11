/**
 * «Assistente»: one-shot answers of the Claude Code installed on this Mac (backend `ai.rs`).
 * Claude has no tools: it gets the context on stdin and answers; what it answers is shown or
 * inserted, never executed. Text helpers here have tests (scripts/tests/ai.test.ts).
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { toAppError, agentApi, type ConnectionConfig } from "./api";
import { confirmDialog } from "./dialog";
import { getSettings, setSetting } from "./settings";

export type AiTask =
  | "commitMessage"
  | "reviewDiff"
  | "explainCommit"
  | "resolveConflict"
  | "sqlGenerate"
  | "sqlFix"
  | "sqlPlan"
  | "shellCommand"
  | "shellExplain"
  | "logAnalysis"
  | "procedureFailure"
  | "newsDigest"
  | "newsArticle"
  | "newsRank"
  | "promptHints"
  | "promptInterview"
  | "promptRewrite"
  | "promptAnalyze"
  | "ask";

type AiEvent = { event: "delta"; text: string } | { event: "done"; text: string; costUsd: number | null; ms: number } | { event: "failed"; message: string };

export interface AiRun {
  /** The whole answer; rejects on error or cancel (message «annullato»). */
  done: Promise<string>;
  cancel: () => void;
}

export interface AiAskOptions {
  question?: string;
  /** Whoever built the context already cut it. */
  truncated?: boolean;
  /** The answer so far, at every new piece. */
  onText?: (text: string) => void;
  /** Instead of the model of Impostazioni → Assistente (the suggestions of «Prompt»: always `haiku`). */
  model?: "haiku" | "sonnet" | "opus";
}

/** Asks Claude Code; the first time it explains what is sent where. */
export function aiAsk(task: AiTask, context: string, opts: AiAskOptions = {}): AiRun {
  const jobId = crypto.randomUUID();
  let cancelled = false;
  const done = (async () => {
    if (!(await aiConsent())) throw new Error("annullato");
    if (cancelled) throw new Error("annullato");
    const s = getSettings();
    return new Promise<string>((resolve, reject) => {
      let text = "";
      const channel = new Channel<AiEvent>();
      channel.onmessage = (e) => {
        if (e.event === "delta") {
          text += e.text;
          opts.onText?.(text);
        } else if (e.event === "done") {
          const t = e.text || text;
          opts.onText?.(t);
          resolve(t);
        } else reject(new Error(e.message));
      };
      invoke("ai_ask", { jobId, request: { task, context, question: opts.question ?? null, model: opts.model ?? s.aiModel, mask: s.aiMask, truncated: !!opts.truncated }, channel }).catch((e) => reject(new Error(toAppError(e).message)));
    });
  })();
  return {
    done,
    cancel: () => {
      cancelled = true;
      void invoke("job_cancel", { jobId });
    },
  };
}

export const isCancel = (e: unknown) => e instanceof Error && /annullat/.test(e.message);

export async function aiConsent(): Promise<boolean> {
  if (getSettings().aiConsent) return true;
  const ok = await confirmDialog({
    title: "Usare l'Assistente (Claude Code del Mac)?",
    body:
      "I pulsanti ✨ e ⌘I mandano a Claude Code del Mac, e quindi ad Anthropic con il tuo account, solo il testo mostrato (diff, query e schema, righe di log o del terminale): qui Claude non ha strumenti e non esegue niente, comandi e query proposti li lanci tu.\n\n" +
      "La chat (⌘J) invece legge con gli strumenti di Skipper i server con l'accesso degli agenti acceso, e ogni modifica o comando aspetta la tua approvazione.\n\n" +
      "I file con segreti (.env, chiavi…) non vengono mai mandati; e-mail, telefoni, codici fiscali e IBAN vengono mascherati (Impostazioni → Assistente).",
    confirmLabel: "Usa l'Assistente",
  });
  if (ok) setSetting("aiConsent", true);
  return ok;
}

// ---------- availability ----------

let version: string | null | undefined;
let probing: Promise<void> | null = null;
const listeners = new Set<() => void>();

function probe() {
  probing ??= agentApi
    .detectLocal()
    .catch(() => null)
    .then((v) => {
      version = v;
      listeners.forEach((l) => l());
    });
}

/** Looks for Claude Code again (after installing it). */
export function aiRedetect() {
  probing = null;
  version = undefined;
  probe();
}

/** Claude Code's version on this Mac: undefined while looking, null when missing. */
export function useAiVersion(): string | null | undefined {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      probe();
      return () => listeners.delete(l);
    },
    () => version,
  );
}

/** Why the Assistente can't be used here (null: it can). */
export function aiBlocked(v: string | null | undefined, enabled: boolean, conn?: Pick<ConnectionConfig, "agent"> | null): string | null {
  if (!enabled) return "Assistente spento (Impostazioni → Assistente)";
  if (conn?.agent && conn.agent.enabled === false) return "Agenti e Assistente disattivati per questa connessione";
  if (v === undefined) return "Cerco Claude Code su questo Mac…";
  if (v === null) return "Claude Code non trovato su questo Mac: installalo (claude.ai/code) e riapri Skipper";
  return null;
}

export { firstFence, sanitizeForPty, stripFence } from "./aiText";
