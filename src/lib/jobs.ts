import { Channel, invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { toAppError } from "./api";
import { notifyLong } from "./monitor";

export type JobEvent =
  | { event: "progress"; bytes: number; rows: number; total: number | null; elapsedMs: number; message: string | null }
  | { event: "done"; bytes: number; rows: number; elapsedMs: number; path: string | null; warnings: string }
  | { event: "failed"; message: string };

export interface Job {
  id: string;
  title: string;
  /** What `total` and the main counter measure. */
  unit: "bytes" | "rows";
  status: "running" | "done" | "failed" | "cancelled";
  bytes: number;
  rows: number;
  total: number | null;
  elapsedMs: number;
  path?: string | null;
  warnings?: string;
  error?: string;
}

let jobs: Job[] = [];
const listeners = new Set<() => void>();

function update(id: string, patch: Partial<Job>) {
  jobs = jobs.map((j) => (j.id === id ? { ...j, ...patch } : j));
  listeners.forEach((l) => l());
}

export function useJobs(): Job[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => jobs,
  );
}

export function dismissJob(id: string) {
  jobs = jobs.filter((j) => j.id !== id);
  listeners.forEach((l) => l());
}

export const cancelJob = (id: string) => invoke<boolean>("job_cancel", { jobId: id });

/** Starts a backend job (`dump_start`, `restore_start`, `export_start`, `copy_start`). */
export async function startJob(command: string, title: string, unit: Job["unit"], args: Record<string, unknown>): Promise<string> {
  const id = crypto.randomUUID();
  const job: Job = { id, title, unit, status: "running", bytes: 0, rows: 0, total: null, elapsedMs: 0 };
  jobs = [job, ...jobs].slice(0, 20);
  listeners.forEach((l) => l());
  const channel = new Channel<JobEvent>();
  const startedAt = Date.now();
  channel.onmessage = (e) => {
    if (e.event === "progress") update(id, { bytes: e.bytes, rows: e.rows, total: e.total, elapsedMs: e.elapsedMs });
    else if (e.event === "done") {
      update(id, { status: "done", bytes: e.bytes, rows: e.rows, elapsedMs: e.elapsedMs, path: e.path, warnings: e.warnings });
      notifyLong(startedAt, `✅ ${title}`, e.warnings ? `Completato con avvisi: ${e.warnings.split("\n")[0]}` : "Completato.");
    } else {
      const cancelled = /annullat/.test(e.message);
      update(id, { status: cancelled ? "cancelled" : "failed", error: e.message });
      if (!cancelled) notifyLong(startedAt, `❌ ${title}`, e.message);
    }
  };
  try {
    await invoke(command, { ...args, jobId: id, channel });
  } catch (e) {
    update(id, { status: "failed", error: toAppError(e).message });
  }
  return id;
}

export function fmtSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

/** Default file name: connection_schema_YYYYMMDD-HHMM.ext */
export function defaultFileName(parts: string[], ext: string): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  const stamp = `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
  const slug = parts
    .filter(Boolean)
    .map((s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/[^A-Za-z0-9._-]+/g, "-"))
    .join("_");
  return `${slug}_${stamp}.${ext}`;
}

/** Resolves when the job leaves the "running" state (null if it was dismissed). */
export function whenJobEnds(id: string): Promise<Job | null> {
  return new Promise((resolve) => {
    const check = () => {
      const j = jobs.find((x) => x.id === id) ?? null;
      if (j?.status === "running") return false;
      listeners.delete(check);
      resolve(j);
      return true;
    };
    if (!check()) listeners.add(check);
  });
}
