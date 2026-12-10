/**
 * Which servers have Docker (for the «Docker» tab, the sidebar menu and the server overview).
 * The backend remembers it in its settings, updated by the Host overview, the monitor and the
 * probe below; the UI refreshes on DOCKER_DETECTED.
 */
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { dockerApi, type DockerDetected } from "./api";

export const DOCKER_DETECTED = "connector:docker-detected";

let cache: Record<string, DockerDetected> | null = null;
let loading: Promise<Record<string, DockerDetected>> | null = null;

async function load(force = false) {
  if (cache && !force) return cache;
  if (!loading || force) {
    loading = dockerApi
      .detected()
      .catch(() => ({}) as Record<string, DockerDetected>)
      .then((m) => {
        cache = m;
        loading = null;
        return m;
      });
  }
  return loading;
}

/** Re-reads the map (after a probe or a Host overview) and tells the components. */
export async function refreshDocker() {
  const before = JSON.stringify(Object.entries(cache ?? {}).map(([k, v]) => [k, v.installed]));
  const m = await load(true);
  if (JSON.stringify(Object.entries(m).map(([k, v]) => [k, v.installed])) !== before) window.dispatchEvent(new Event(DOCKER_DETECTED));
}

// The monitor records Docker on the servers it checks: re-read after each round.
try {
  void listen("monitor:update", () => void refreshDocker()).catch(() => {});
} catch {
  /* outside Tauri (tests) */
}

/** Server id → what is known about Docker there. */
export function useDockerDetected() {
  const [m, setM] = useState<Record<string, DockerDetected>>(cache ?? {});
  useEffect(() => {
    let alive = true;
    const read = () => void load().then((v) => alive && setM(v));
    read();
    window.addEventListener(DOCKER_DETECTED, read);
    return () => {
      alive = false;
      window.removeEventListener(DOCKER_DETECTED, read);
    };
  }, []);
  return m;
}

/** Probes a server once per app session when it is unknown, or «no Docker» checked over a day ago. */
const probed = new Set<string>();
export async function probeDockerOnce(serverId: string) {
  if (probed.has(serverId)) return;
  probed.add(serverId);
  const m = await load();
  const d = m[serverId];
  if (d && (d.installed || Date.now() / 1000 - d.at < 86400)) return;
  try {
    await dockerApi.probe(serverId);
    await refreshDocker();
  } catch {
    probed.delete(serverId);
  }
}
