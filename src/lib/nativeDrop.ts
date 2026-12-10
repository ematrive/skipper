import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { appZoom } from "./gestures";

/*
 * Position of a file dragged from the Finder (Tauri's onDragDropEvent) → element of the page.
 *
 * Tauri calls the position "physical", but on macOS it is in points and on Windows really
 * physical; with the app zoomed (pinch) a CSS pixel is points / zoom. Since the web pages (more
 * webviews in the window) Skipper's webview covers the title bar too and its content starts
 * below it, while the drop's y is measured from the top of the webview: that gap is taken off
 * first (as web_show does in Rust for the pages).
 *
 * On macOS the scale is known (points / zoom) and only that one is used: trying the others per
 * caller let a second pane «find» the drop too (x / devicePixelRatio falls into the left pane of
 * «Affianca» on a Retina screen) and the file was uploaded twice. Elsewhere the old fallback stays.
 */

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

let gap = 0;

async function measure() {
  try {
    const [size, scale] = await Promise.all([getCurrentWebview().size(), getCurrentWindow().scaleFactor()]);
    const h = size.height / scale;
    gap = Math.min(80, Math.max(0, h - window.innerHeight * appZoom()));
  } catch {
    gap = 0; // not running inside Tauri
  }
}

if (typeof window !== "undefined") {
  void measure();
  window.addEventListener("resize", () => void measure());
}

/** Element under a native drop position, if it is inside `root` (else null). */
export function elementAtDrop(x: number, y: number, root: Element | null | undefined): Element | null {
  if (!root) return null;
  void measure(); // zoom or title bar may have changed: ready for the next event
  if (isMac) {
    const r = appZoom();
    const el = document.elementFromPoint(x / r, (y - gap) / r);
    return el && root.contains(el) ? el : null;
  }
  for (const r of [...new Set([appZoom(), 1, window.devicePixelRatio || 1])]) {
    const el = document.elementFromPoint(x / r, (y - gap) / r);
    if (el && root.contains(el)) return el;
  }
  return null;
}
