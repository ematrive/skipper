/**
 * What the Assistente's «Chiedi a Claude» (palette) can send about the screen in front: views
 * publish a label and how to read their text while they are visible; the one touched last wins.
 */
import { useEffect, useRef } from "react";
import { useActive } from "./active";

interface Entry {
  label: string;
  get: () => Promise<string> | string;
  /** Last pointer or focus inside the view. */
  at: number;
}

const entries = new Map<number, Entry>();
let seq = 0;

/** The context of the view used last, if any is visible. */
export function currentAiContext(): { label: string; get: () => Promise<string> } | null {
  let best: Entry | null = null;
  for (const e of entries.values()) if (!best || e.at > best.at) best = e;
  return best ? { label: best.label, get: async () => await best!.get() } : null;
}

/**
 * Publishes the view's context while it is visible (`enabled`, and its connection selected).
 * Spread the returned handlers on the view's root: touching it makes it the current one.
 */
export function useAiContext(label: string, get: () => Promise<string> | string, enabled = true) {
  const active = useActive();
  const id = useRef(0);
  id.current ||= ++seq;
  const latest = useRef({ label, get });
  latest.current = { label, get };
  const on = active && enabled;
  useEffect(() => {
    if (!on) return;
    const k = id.current;
    entries.set(k, { label: latest.current.label, get: () => latest.current.get(), at: Date.now() });
    return () => void entries.delete(k);
  }, [on]);
  useEffect(() => {
    const e = entries.get(id.current);
    if (e) e.label = label;
  }, [label]);
  const touch = () => {
    const e = entries.get(id.current);
    if (e) e.at = Date.now();
  };
  return { onPointerDownCapture: touch, onFocusCapture: touch };
}
