/** Asks the `{{nome}}` values of a command (see cmdParams.ts) before it runs. */
import { formDialog } from "./dialog";
import { fillParams, params } from "./cmdParams";

/** The command with its `{{nome}}` filled from a dialog (unchanged without placeholders); null when cancelled or left empty. */
export async function askParams(cmd: string, title = "Valori del comando"): Promise<string | null> {
  const names = params(cmd);
  if (!names.length) return cmd;
  const v = await formDialog({
    title,
    body: `${cmd}\n\nOgni valore viene passato come una sola parola, tra apici.`,
    fields: names.map((n) => ({ name: n, label: n })),
    confirmLabel: "Continua",
  });
  if (!v || names.some((n) => !(v[n] ?? "").trim())) return null;
  return fillParams(cmd, v);
}
