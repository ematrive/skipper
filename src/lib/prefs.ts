/** Small user preferences kept in localStorage (best effort), shared across components. */
import { useSyncExternalStore } from "react";

const AUTO_COUNT = "connector:autoCountMB";
const listeners = new Set<() => void>();

function readMB(): number {
  try {
    const v = localStorage.getItem(AUTO_COUNT);
    return v === null ? 50 : Math.max(0, Number(v) || 0);
  } catch {
    return 50;
  }
}
let mb = readMB();

/** Tables up to this many MB (data + indexes) are counted automatically; 0 = never. */
export function useAutoCountMB(): [number, (v: number) => void] {
  const v = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => mb,
  );
  return [v, setAutoCountMB];
}

export function setAutoCountMB(v: number) {
  mb = Math.max(0, Math.round(v));
  try {
    localStorage.setItem(AUTO_COUNT, String(mb));
  } catch {
    /* not persisted */
  }
  listeners.forEach((l) => l());
}
