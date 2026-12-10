/**
 * Log di diagnostica (Impostazioni › Diagnostica): the backend writes the file; from here go the
 * interface's errors (uncaught exceptions, rejected promises, «err» messages), at most 20 a minute.
 * The backend drops them while the logs are off.
 */
import { invoke } from "@tauri-apps/api/core";

export interface DiagState {
  on: boolean;
  path: string;
  size: number;
}

export const diagApi = {
  get: () => invoke<DiagState>("diag_log_get"),
  set: (on: boolean) => invoke<DiagState>("diag_log_set", { on }),
  export: () => invoke<string>("diag_log_export"),
  clear: () => invoke<DiagState>("diag_log_clear"),
};

let sent: number[] = [];

export function diagLog(level: "error" | "warn" | "info", msg: string) {
  const now = Date.now();
  sent = sent.filter((t) => now - t < 60_000);
  if (sent.length >= 20) return;
  sent.push(now);
  invoke("diag_log_write", { level, msg }).catch(() => {});
}

const text = (e: unknown) => (e instanceof Error ? `${e.message}${e.stack ? `\n${e.stack.split("\n").slice(0, 6).join("\n")}` : ""}` : typeof e === "string" ? e : JSON.stringify(e) ?? String(e));

if (typeof window !== "undefined") window.addEventListener("error", (e) => diagLog("error", `errore dell'interfaccia: ${text(e.error ?? e.message)}`));
if (typeof window !== "undefined") window.addEventListener("unhandledrejection", (e) => diagLog("error", `promessa rifiutata: ${text(e.reason)}`));
