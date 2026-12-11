/**
 * «Prompt» (Multitasking): prompts are notes of kind `prompt` (src-tauri/src/notes.rs) written only
 * in the «Prompt» sub-tab of their project, never in the editor of «Note»: two editors saving the
 * same note by themselves would overwrite each other. Opening one from «Note», ⌘K or a reminder
 * brings its project's tab in front, through a pending request + event (as `openNotes`).
 */
import type { NoteItem } from "./noteText";
import { notify } from "./notify";

export const PROMPT_EVENT = "connector:prompt";
export type PromptRequest = { project: string; select?: string };
let request: PromptRequest | null = null;

/** Shows «Multitasking» on the «Prompt» sub-tab of `project`, on prompt `select` if given. */
export function openPromptsOf(project: string, select?: string) {
  request = { project, select };
  window.dispatchEvent(new CustomEvent(PROMPT_EVENT, { detail: request }));
}

/** A prompt opened from elsewhere: in its project. */
export function openPrompt(n: Pick<NoteItem, "id" | "project">) {
  if (!n.project) return notify("Questo prompt non è legato a nessun progetto di Multitasking", "warn");
  openPromptsOf(n.project, n.id);
}

/** «Multitasking» takes the pending request, if any. */
export function takePromptRequest(): PromptRequest | null {
  const r = request;
  request = null;
  return r;
}
