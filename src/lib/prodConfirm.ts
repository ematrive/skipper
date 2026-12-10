/**
 * Confirmations of actions on production servers and resources, the same everywhere: title «PRODUZIONE — …?»,
 * the target named in the text, red button. *When* to ask stays with each screen (always, only for dangerous
 * statements, once per session…); this only decides *how*. See docs/manuale/12-sicurezza.md.
 */
import { confirmDialog, formDialog } from "./dialog";

/** «PRODUZIONE — Riavvia nginx?» with the details, then «su «Initech» (produzione)». */
export function confirmProd({ action, target, detail, button }: { action: string; target: string; detail?: string; button: string }): Promise<boolean> {
  return confirmDialog({
    title: `PRODUZIONE — ${action}?`,
    body: `${detail ? `${detail}\n\n` : ""}Su «${target}», di produzione.`,
    confirmLabel: button,
    danger: true,
  });
}

/**
 * Confirmation by typing a name (the resource acted on, or the table / user for ALTER, import with truncate, users).
 * One dialog; spaces around are ignored on both sides; a different name says so and does nothing.
 * `production` adds the «PRODUZIONE — » title and the target line.
 */
export async function confirmTyped({ action, target, detail, name, what, button, production = true }: { action: string; target: string; detail?: string; name: string; what: string; button: string; production?: boolean }): Promise<boolean> {
  const v = await formDialog({
    title: `${production ? "PRODUZIONE — " : ""}${action}?`,
    body: `${detail ? `${detail}\n\n` : ""}${production ? `Su «${target}», di produzione. ` : ""}Per confermare scrivi ${what}: ${name}`,
    fields: [{ name: "typed", label: what.charAt(0).toUpperCase() + what.slice(1) }],
    confirmLabel: button,
    danger: true,
  });
  if (!v) return false;
  const typed = (v.typed ?? "").trim();
  if (typed === name.trim()) return true;
  await confirmDialog({ title: "Nome diverso", body: `Hai scritto «${typed}» invece di «${name.trim()}»: non ho fatto nulla.`, confirmLabel: "OK" });
  return false;
}

/** The line for dialogs that ask anyway (deletions, copies) when the target is production. */
export const prodNote = (target: string) => `Attenzione: «${target}» è di PRODUZIONE.`;
