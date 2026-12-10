/**
 * Trackpad gestures: two-finger horizontal swipe = back / forward (like Safari), pinch = zoom of the whole app.
 * Both arrive as wheel events in the webview: horizontal deltas for the swipe, `ctrlKey` + deltaY for the pinch.
 */
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, type RefObject } from "react";

/** True when an element between `target` and `root` can still scroll horizontally in `dir` (+1 right, -1 left):
 * then the swipe belongs to it (grids, editors), not to the navigation. */
export function canScrollX(target: Element | null, root: Element, dir: number): boolean {
  for (let el = target; el && el !== root.parentElement; el = el.parentElement) {
    if (el.scrollWidth <= el.clientWidth + 1) continue;
    const ox = getComputedStyle(el).overflowX;
    if (ox !== "auto" && ox !== "scroll") continue;
    if (dir > 0 ? el.scrollLeft + el.clientWidth < el.scrollWidth - 1 : el.scrollLeft > 0) return true;
  }
  return false;
}

const SWIPE_PX = 140;
const IDLE_MS = 350;

/** Swipe left/right on `ref` calls `back` / `forward`; one step per gesture (momentum included). */
export function useSwipeNav(ref: RefObject<HTMLElement | null>, back: () => void, forward: () => void) {
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    let acc = 0;
    let last = 0;
    let fired = false;
    let owned = false;
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey) return;
      const now = e.timeStamp;
      if (now - last > IDLE_MS) {
        // A new gesture: it is ours only if it starts mostly horizontal and nothing under it scrolls that way.
        acc = 0;
        fired = false;
        owned = Math.abs(e.deltaX) > Math.abs(e.deltaY) * 1.5 && !canScrollX(e.target as Element, root, Math.sign(e.deltaX));
      }
      last = now;
      if (!owned || fired) return;
      acc += e.deltaX;
      if (Math.abs(acc) >= SWIPE_PX) {
        fired = true;
        // Fingers moving right (content follows) = negative deltaX = back.
        if (acc < 0) back();
        else forward();
      }
    };
    root.addEventListener("wheel", onWheel, { passive: true });
    return () => root.removeEventListener("wheel", onWheel);
  }, [ref, back, forward]);
}

// ---------- App zoom (pinch) ----------

const ZOOM_KEY = "connector:zoom";
export const ZOOM_MIN = 0.7;
export const ZOOM_MAX = 1.6;
let zoom = 1;

async function apply(z: number) {
  try {
    await getCurrentWebview().setZoom(z);
  } catch {
    /* outside Tauri (tests) */
  }
}

function persist() {
  try {
    if (Math.abs(zoom - 1) < 0.01) localStorage.removeItem(ZOOM_KEY);
    else localStorage.setItem(ZOOM_KEY, zoom.toFixed(2));
  } catch {
    /* not persisted */
  }
}

export const appZoom = () => zoom;

export function setAppZoom(z: number) {
  zoom = Math.round(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z)) * 100) / 100;
  void apply(zoom);
  persist();
}

/** Restores the saved zoom and listens for pinches anywhere in the window. Returns the cleanup. */
export function installPinchZoom(): () => void {
  try {
    zoom = Number(localStorage.getItem(ZOOM_KEY)) || 1;
  } catch {
    zoom = 1;
  }
  if (zoom !== 1) void apply(zoom);
  let frame = 0;
  let saveTimer: number | undefined;
  const onWheel = (e: WheelEvent) => {
    if (!e.ctrlKey || e.defaultPrevented) return;
    e.preventDefault();
    zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, zoom * Math.exp(-e.deltaY / 150)));
    if (!frame)
      frame = requestAnimationFrame(() => {
        frame = 0;
        void apply(zoom);
      });
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      zoom = Math.round(zoom * 100) / 100;
      void apply(zoom); // the rounded value is the one in use (web pages and drops measure with it)
      persist();
    }, 400);
  };
  // WebKit (the macOS webview) reports the pinch as gesture events with a cumulative `scale`.
  let base = zoom;
  type GestureEv = Event & { scale?: number };
  const onGestureStart = (e: Event) => {
    e.preventDefault();
    base = zoom;
  };
  const onGestureChange = (e: Event) => {
    e.preventDefault();
    const scale = (e as GestureEv).scale ?? 1;
    zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, base * scale));
    if (!frame)
      frame = requestAnimationFrame(() => {
        frame = 0;
        void apply(zoom);
      });
  };
  const onGestureEnd = (e: Event) => {
    e.preventDefault();
    zoom = Math.round(zoom * 100) / 100;
    void apply(zoom);
    persist();
  };
  window.addEventListener("wheel", onWheel, { passive: false });
  window.addEventListener("gesturestart", onGestureStart, { passive: false } as AddEventListenerOptions);
  window.addEventListener("gesturechange", onGestureChange, { passive: false } as AddEventListenerOptions);
  window.addEventListener("gestureend", onGestureEnd, { passive: false } as AddEventListenerOptions);
  return () => {
    window.removeEventListener("wheel", onWheel);
    window.removeEventListener("gesturestart", onGestureStart);
    window.removeEventListener("gesturechange", onGestureChange);
    window.removeEventListener("gestureend", onGestureEnd);
  };
}
