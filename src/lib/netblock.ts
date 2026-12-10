/**
 * «Blocchi» of Questo Mac → Connessioni: rules that block hosts, networks or incoming ports for the
 * whole Mac with pf, and incoming connections to one app with macOS's application firewall
 * (src-tauri/src/netblock.rs). Applied with the administrator password, never kept.
 */
import { invoke } from "@tauri-apps/api/core";

export type BlockDir = "out" | "in" | "both";
export type BlockProto = "tcp" | "udp" | "any";

export type BlockTarget = { type: "host"; name: string } | { type: "net"; net: string } | { type: "any" } | { type: "app"; path: string };

export interface BlockRule {
  id: string;
  enabled: boolean;
  target: BlockTarget;
  dir: BlockDir;
  proto: BlockProto;
  /** The far end's port going out, this Mac's coming in; null: every port. */
  ports: { from: number; to: number } | null;
  note: string;
  created: number;
  /** Slows the target down instead of blocking it: kbit/s, shared by all its addresses. */
  limit: { down: number | null; up: number | null } | null;
}

export interface BlockApplied {
  at: number;
  boot: number;
  rules: BlockRule[];
  /** [rule id, addresses blocked]. */
  addrs: [string, string[]][];
  apps: string[];
  alfWasOff: boolean;
  daemon: boolean;
}

/** off: nothing blocked; pending: rules changed since «Applica»; rebooted: pf forgot them. */
export type BlockStatus = "off" | "active" | "pending" | "rebooted";

export interface BlockState {
  rules: BlockRule[];
  /** What «Applica» couldn't do without failing (an app the firewall didn't take). */
  warnings: string[];
  applied: BlockApplied | null;
  status: BlockStatus;
  available: boolean;
}

export const netblockApi = {
  state: () => invoke<BlockState>("netblock_state"),
  save: (rules: BlockRule[]) => invoke<BlockState>("netblock_save", { rules }),
  /** [rule id, {Ok: addresses} | {Err: why}] for the enabled rules, names resolved now. */
  preview: () => invoke<[string, { Ok: string[] } | { Err: string }][]>("netblock_preview"),
  apply: (password: string, daemon: boolean) => invoke<BlockState>("netblock_apply", { password, daemon }),
  disable: (password: string) => invoke<BlockState>("netblock_disable", { password }),
  remove: (password: string) => invoke<BlockState>("netblock_remove", { password }),
  verify: (password: string) => invoke<string>("netblock_verify", { password }),
};

/** «Blocchi» changed elsewhere (a rule added from a connection): the view reloads. */
export const NETBLOCK_CHANGED = "connector:netblock-changed";

export function newRule(target: BlockTarget, dir: BlockDir, proto: BlockProto = "any", port: number | null = null, note = ""): BlockRule {
  return { id: crypto.randomUUID(), enabled: true, target, dir, proto, ports: port ? { from: port, to: port } : null, note, created: Math.floor(Date.now() / 1000), limit: null };
}

/** `2 Mbit/s`, `500 kbit/s`. */
export function kbitText(k: number): string {
  return k >= 1000 ? `${(k / 1000).toLocaleString("it-IT", { maximumFractionDigits: 2 })} Mbit/s` : `${k} kbit/s`;
}

/** Mbit/s as typed (`2`, `0,5`) → kbit/s; empty: null; invalid: "bad". */
export function parseMbit(s: string | undefined): number | null | "bad" {
  const t = (s ?? "").trim().replace(",", ".");
  if (!t) return null;
  const v = Number(t);
  if (!Number.isFinite(v) || v <= 0) return "bad";
  const k = Math.round(v * 1000);
  return k >= 8 && k <= 10_000_000 ? k : "bad";
}

/** Asks the speeds of a limit (Mbit/s). Null when cancelled or invalid (told). */
export async function askLimit(title: string, body: string, ask: (o: { title: string; body: string; fields: { name: string; label: string; placeholder?: string }[]; confirmLabel: string }) => Promise<Record<string, string> | null>, notifyErr: (m: string) => void): Promise<BlockRule["limit"]> {
  const v = await ask({
    title,
    body,
    fields: [
      { name: "down", label: "Download massimo (Mbit/s; vuoto: senza limite)", placeholder: "2" },
      { name: "up", label: "Upload massimo (Mbit/s; vuoto: senza limite)", placeholder: "1" },
    ],
    confirmLabel: "Aggiungi",
  });
  if (!v) return null;
  const down = parseMbit(v.down);
  const up = parseMbit(v.up);
  if (down === "bad" || up === "bad") {
    notifyErr("Velocità non valida: un numero di Mbit/s fra 0,008 e 10000");
    return null;
  }
  if (down === null && up === null) {
    notifyErr("Indica almeno il download o l'upload");
    return null;
  }
  return { down, up };
}

/** Adds a rule (saved, to apply): from the connections' menu. */
export async function addRule(rule: BlockRule): Promise<BlockState> {
  const st = await netblockApi.state();
  const next = await netblockApi.save([...st.rules, rule]);
  window.dispatchEvent(new Event(NETBLOCK_CHANGED));
  return next;
}

export function targetText(t: BlockTarget): string {
  switch (t.type) {
    case "host":
      return t.name;
    case "net":
      return t.net;
    case "any":
      return "qualsiasi indirizzo";
    case "app":
      return t.path.split("/").pop()?.replace(/\.app$/, "") ?? t.path;
  }
}
