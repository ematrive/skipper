/**
 * `{{nome}}` placeholders of a shell command: the values are asked when it runs and passed as one quoted word each.
 * Shared by Comandi rapidi and Comandi su più server; Procedure use the same syntax (and more: filters, typed
 * params) in src-tauri/src/procedures/template.rs. `{app}` is separate (the Laravel path, see `expandCommand`).
 * Only identifiers count: `{{.Names}}` or `{{json .}}` (docker --format) are left alone. Pure (tested by
 * scripts/tests/cmdParams.test.ts); the dialog that asks the values is `askParams` in askParams.ts.
 */
const PLACEHOLDER = /\{\{\s*([A-Za-z_][\w]*)\s*\}\}/g;

/** `{{name}}` placeholders, in order of appearance. */
export function params(cmd: string): string[] {
  return [...new Set([...cmd.matchAll(PLACEHOLDER)].map((m) => m[1]))];
}

/** Single-quoted for sh: the value is passed as one word, whatever it contains. */
export const shQuote = (v: string) => `'${v.replace(/'/g, `'\\''`)}'`;

export function fillParams(cmd: string, values: Record<string, string>): string {
  return cmd.replace(PLACEHOLDER, (_, k: string) => shQuote(values[k] ?? ""));
}
