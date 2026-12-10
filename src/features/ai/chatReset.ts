/**
 * «Nuova chat» and «Riassumi e ricomincia» of the chats (the Assistente ⌘J, chatStore.ts, and the
 * chats beside a dashboard, pageChat.ts): the texts, shared and pure (scripts/tests/ai.test.ts).
 * The old chat stays alive for `UNDO_MS` after a new one starts, so «Annulla» brings it back
 * with all its context (Claude Code runs with --no-session-persistence: once ended it is gone).
 */
import type { ChatItem } from "./chatStore";

export const UNDO_MS = 15_000;

/** Questions asked in a chat (what a new chat would lose). */
export const questions = (items: ChatItem[]) => items.filter((i) => i.kind === "user").length;

/** The body of «Iniziare una nuova chat?». */
export function confirmBody(o: { busy: boolean; granted?: string[] }): string {
  const lines = ["La conversazione attuale si chiude e Claude riparte da zero."];
  if (o.busy) lines.push("La risposta in corso si ferma.");
  if (o.granted?.length) lines.push(`Si chiudono gli accessi concessi a ${o.granted.join(", ")}.`);
  lines.push("", `Per ${UNDO_MS / 1000} secondi puoi annullare dal messaggio in basso. Per non perdere il filo c'è anche «Riassumi e ricomincia».`);
  return lines.join("\n");
}

/** What the chat is asked for the summary (not shown as a question). */
export const SUMMARY_ASK =
  "Scrivi un riassunto di questa conversazione per continuarla in una chat nuova: obiettivo, cosa è stato fatto (box, richieste, decisioni), nomi e dati importanti, cosa resta da fare. Solo il riassunto, in italiano, al massimo 25 righe.";

/** The last answer of the chat (the summary, once the turn is done). */
export function lastAnswer(items: ChatItem[]): string {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "user") break;
    if (it.kind === "assistant" && it.text.trim()) return it.text.trim();
  }
  return "";
}

/** The first message of a chat started from a summary: the summary, then the message. */
export const withCarry = (carry: string | null | undefined, text: string) => (carry ? `Contesto, riassunto della chat precedente:\n\n${carry}\n\n---\n\n${text}` : text);

/** The new chat's start: a note, then the summary. */
export const carriedItems = (summary: string): ChatItem[] => [
  { kind: "note", text: "Questa chat riparte dal riassunto della precedente: Claude lo riceve con il tuo primo messaggio.", tone: "info" },
  { kind: "assistant", text: summary },
];
