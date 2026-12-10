/** Button of the Assistente (✨): runs a request inline, a second click cancels it. */
import { Loader2, Sparkles } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { aiAsk, aiBlocked, isCancel, useAiVersion, type AiRun, type AiTask } from "../../lib/ai";
import type { ConnectionConfig } from "../../lib/api";
import { notify } from "../../lib/notify";
import { useSettings } from "../../lib/settings";
import type { AiContextText } from "./AiPanel";

/** Why the Assistente can't be used (null: it can), for a connection if given. */
export function useAiBlocked(conn?: Pick<ConnectionConfig, "agent"> | null): string | null {
  const v = useAiVersion();
  const { aiEnabled } = useSettings();
  return aiBlocked(v, aiEnabled, conn);
}

/** Hidden when the Assistente is switched off in Impostazioni; otherwise disabled with the reason. */
export function AiButton({
  task,
  context,
  onPanel,
  question,
  onText,
  onDone,
  conn,
  title,
  disabled,
  className,
  children,
}: {
  task?: AiTask;
  context?: () => Promise<AiContextText>;
  /** Opens the answer in the side panel instead (openAiPanel) and does nothing else. */
  onPanel?: () => void;
  question?: string;
  onText?: (text: string) => void;
  onDone?: (text: string) => void;
  conn?: Pick<ConnectionConfig, "agent"> | null;
  title: string;
  disabled?: string | null;
  className?: string;
  children?: ReactNode;
}) {
  const blocked = useAiBlocked(conn);
  const { aiEnabled } = useSettings();
  const [run, setRun] = useState<AiRun | null>(null);
  const [preparing, setPreparing] = useState(false);
  const cancelled = useRef(false);
  const live = useRef<AiRun | null>(null);
  live.current = run;
  useEffect(() => () => live.current?.cancel(), []);
  if (!aiEnabled) return null;
  const busy = preparing || !!run;
  const why = blocked ?? disabled ?? null;

  const start = async () => {
    if (busy) {
      cancelled.current = true;
      run?.cancel();
      return;
    }
    if (onPanel || !task || !context) return onPanel?.();
    cancelled.current = false;
    setPreparing(true);
    try {
      const c = await context();
      if (cancelled.current) return;
      const r = aiAsk(task, c.text, { question, truncated: c.truncated, onText });
      setRun(r);
      setPreparing(false);
      const text = await r.done;
      onDone?.(text);
    } catch (e) {
      if (!isCancel(e)) notify(e instanceof Error ? e.message : String(e), "err");
    } finally {
      setPreparing(false);
      setRun(null);
    }
  };

  return (
    <button
      className={className ?? "inline-flex items-center gap-1 rounded p-0.5 text-violet-600 hover:bg-violet-100 disabled:opacity-40 dark:text-violet-400 dark:hover:bg-violet-900/40"}
      disabled={!busy && !!why}
      title={busy ? "L'Assistente sta scrivendo… (clic per annullare)" : (why ?? title)}
      onClick={() => void start()}
    >
      {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Sparkles className="size-3.5" />}
      {children}
    </button>
  );
}
