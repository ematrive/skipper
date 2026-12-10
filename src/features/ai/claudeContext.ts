/**
 * Answers of the main window to «Accesso da Claude Code» (`mcp/uiquery.rs`), when «Vede cosa
 * hai aperto» is on: what is in front, the open things, the terminals' last lines, the Testi.
 * The backend masks personal data and secrets before Claude Code sees them.
 */
import { invoke } from "@tauri-apps/api/core";
import { currentAiContext } from "../../lib/aiContext";
import { openSnapshot, recentOpen } from "../../lib/openstore";
import { terminalRead, terminalsList } from "../terminal/openTerminals";
import { textForClaude, textsForClaude } from "../texts/textsShown";

async function answer(kind: string, args: Record<string, unknown>): Promise<unknown> {
  switch (kind) {
    case "current_context": {
      const ctx = currentAiContext();
      const { items, panes } = openSnapshot();
      const open = recentOpen(items, panes)
        .slice(0, 40)
        .map(({ it, where }) => ({ title: it.title, where, detail: it.detail, status: it.statusText }));
      return { front: ctx ? `${ctx.label}\n\n${await ctx.get()}` : null, open };
    }
    case "terminals_list":
      return { terminals: terminalsList() };
    case "terminal_read": {
      const t = terminalsList().find((x) => x.id === args.id);
      const text = terminalRead(String(args.id ?? ""), Number(args.lines ?? 100));
      return t && text !== null ? { server: t.server, title: t.title, text } : { error: "terminale non aperto: vedi `terminals_list`" };
    }
    case "texts_list":
      return { texts: await textsForClaude() };
    case "text_read":
      return (await textForClaude(String(args.id ?? ""))) ?? { error: "testo inesistente: vedi `texts_list`" };
    default:
      return { error: `domanda sconosciuta: ${kind}` };
  }
}

/** Answers one question of the backend; an error becomes `{error}`, so Claude Code reads why. */
export async function answerUiQuery(id: string, kind: string, args: Record<string, unknown>) {
  let value: unknown;
  try {
    value = await answer(kind, args ?? {});
  } catch (e) {
    value = { error: e instanceof Error ? e.message : String((e as { message?: string })?.message ?? e) };
  }
  await invoke("ui_answer", { id, value }).catch(() => {});
}
