/** Opens «Comandi su più server» with a command already written (from Comandi rapidi). Kept out of the lazy view. */
export const MULTICMD_EVENT = "connector:multicmd";
let pending: string | null = null;

export function openMultiCommand(command: string) {
  pending = command;
  window.dispatchEvent(new CustomEvent(MULTICMD_EVENT));
}

/** The command waiting for the view (once). */
export function takeMultiCommand(): string | null {
  const c = pending;
  pending = null;
  return c;
}
