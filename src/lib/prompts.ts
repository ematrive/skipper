/**
 * «Prompt»: prompts are notes of kind `prompt` (src-tauri/src/notes.rs) written in one place only,
 * never in the editor of «Note»: two editors saving the same note by themselves would overwrite each
 * other. A prompt of a project (`project` set) is written in the «Prompt» sub-tab of that project in
 * «Multitasking»; a free one in the «Prompt» page. Opening one from «Note», ⌘K or a reminder brings
 * that place in front, through a pending request + event (as `openNotes`).
 */
import type { NoteItem } from "./noteText";
import { notify } from "./notify";
import { getSettings } from "./settings";

export const PROMPT_EVENT = "connector:prompt";
export type PromptRequest = { project: string; select?: string };
let request: PromptRequest | null = null;

/** Shows «Multitasking» on the «Prompt» sub-tab of `project`, on prompt `select` if given. */
export function openPromptsOf(project: string, select?: string) {
  request = { project, select };
  window.dispatchEvent(new CustomEvent(PROMPT_EVENT, { detail: request }));
}

export const FREE_PROMPT_EVENT = "connector:free-prompt";
/** `select`: a prompt to show; `fresh`: start a new one. */
export type FreePromptRequest = { select?: string; fresh?: boolean };
let freeRequest: FreePromptRequest | null = null;

/** Shows the «Prompt» page, on the free prompt `select` or with a new one. */
export function openFreePrompts(r: FreePromptRequest = {}) {
  freeRequest = r;
  window.dispatchEvent(new CustomEvent(FREE_PROMPT_EVENT, { detail: r }));
}

/** The «Prompt» page takes the pending request, if any. */
export function takeFreePromptRequest(): FreePromptRequest | null {
  const r = freeRequest;
  freeRequest = null;
  return r;
}

/** A prompt opened from elsewhere: in its project, or in the «Prompt» page when free. */
export function openPrompt(n: Pick<NoteItem, "id" | "project">) {
  if (!n.project) return openFreePrompts({ select: n.id });
  if (!getSettings().projectsView) return notify("Questo prompt è di un progetto di Multitasking: accendi Multitasking in Impostazioni per aprirlo", "warn");
  openPromptsOf(n.project, n.id);
}

/** «Multitasking» takes the pending request, if any. */
export function takePromptRequest(): PromptRequest | null {
  const r = request;
  request = null;
  return r;
}
