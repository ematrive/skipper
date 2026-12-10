/**
 * The PC's pointer shapes (resize arrows on window edges, I-beam, hand on links) drawn by Skipper.
 *
 * IronRDP's web component turns each pointer the PC sends into `cursor: url(data:…) x y, default`
 * on its canvas. WKWebView drops such a declaration when the image or the hotspot is off (the
 * engine scales big pointers, of PCs at 125-150 %, down to 32×32 but not always their hotspot),
 * and the Mac arrow stays; a dropped assignment does not even change the style. So the `cursor`
 * setter of that canvas's style is wrapped: every shape is seen, an image cursor is drawn as an
 * element that follows the mouse, with the hotspot kept inside the image, and the real cursor is
 * hidden over the screen; «default» and «hidden» go back to the CSS cursor.
 */
export interface CursorStats {
  /** Pointer shapes received from the PC since the connection. */
  shapes: number;
  last: string;
}

/** A shape read by the bridge from the RDP stream (the engine does not pass them on). */
export interface BridgeShape {
  seq: number;
  kind: "default" | "hidden" | "bitmap";
  width: number;
  height: number;
  hotX: number;
  hotY: number;
  /** Non-premultiplied RGBA, base64. */
  rgba: string;
}

/** A bridge shape as the CSS value the engine would have set. */
function shapeCss(s: BridgeShape): string {
  if (s.kind === "default") return "default";
  if (s.kind === "hidden") return "none";
  if (!s.width || !s.height) return "none";
  const bytes = Uint8ClampedArray.from(atob(s.rgba), (c) => c.charCodeAt(0));
  const k = document.createElement("canvas");
  k.width = s.width;
  k.height = s.height;
  const data = new ImageData(s.width, s.height);
  data.data.set(bytes.subarray(0, data.data.length));
  k.getContext("2d")?.putImageData(data, 0, 0);
  return `url(${k.toDataURL()}) ${s.hotX} ${s.hotY}, default`;
}

export interface RemoteCursor {
  stop: () => void;
  /** A shape from the bridge. */
  show: (s: BridgeShape) => void;
}

export function drawRemoteCursor(screen: HTMLElement, layer: HTMLElement, onStats?: (s: CursorStats) => void): RemoteCursor {
  const el = screen.querySelector("iron-remote-desktop");
  const canvas = el?.shadowRoot?.querySelector("canvas");
  if (!canvas) return { stop: () => {}, show: () => {} };
  const img = document.createElement("img");
  img.alt = "";
  img.draggable = false;
  img.style.cssText = "position:absolute;left:0;top:0;pointer-events:none;display:none;z-index:5;image-rendering:auto;";
  layer.appendChild(img);
  // Hides the real cursor over the screen while the PC's shape is drawn (beats the inline style
  // the engine keeps writing, which is what is watched).
  const hide = document.createElement("style");
  hide.textContent = "canvas { cursor: none !important; }";
  el!.shadowRoot!.appendChild(hide);
  hide.disabled = true;
  let hot = { x: 0, y: 0 };
  let shape = false;
  let inside = false;
  let seen = "";
  const stats: CursorStats = { shapes: 0, last: "" };

  const place = (e: MouseEvent) => {
    const r = layer.getBoundingClientRect();
    img.style.transform = `translate(${e.clientX - r.left - hot.x}px, ${e.clientY - r.top - hot.y}px)`;
  };
  const show = () => {
    img.style.display = shape && inside ? "block" : "none";
    hide.disabled = !shape;
  };
  const onMove = (e: MouseEvent) => {
    inside = true;
    place(e);
    show();
  };
  const onLeave = () => {
    inside = false;
    show();
  };
  canvas.addEventListener("mousemove", onMove);
  canvas.addEventListener("mouseenter", onMove);
  canvas.addEventListener("mouseleave", onLeave);

  const apply = (css: string) => {
    if (css === seen) return;
    seen = css;
    const m = /url\("?(data:image\/[^")]+)"?\)\s*(-?\d+)?\s*(-?\d+)?/.exec(css);
    if (!m) {
      // «default» or «none» (hidden): the CSS cursor as it is.
      shape = false;
      show();
      stats.last = css || "default";
      onStats?.({ ...stats });
      return;
    }
    stats.shapes++;
    const src = m[1];
    const hx = Number(m[2] ?? 0);
    const hy = Number(m[3] ?? 0);
    const probe = new Image();
    probe.onload = () => {
      // The hotspot inside the image (a bigger pointer scaled down keeps its old hotspot).
      const w = probe.naturalWidth || 32;
      const h = probe.naturalHeight || 32;
      hot = { x: Math.min(Math.max(hx, 0), w - 1), y: Math.min(Math.max(hy, 0), h - 1) };
      img.src = src;
      img.style.width = `${w}px`;
      img.style.height = `${h}px`;
      // A newer shape may have come meanwhile.
      if (seen !== css) return;
      shape = true;
      stats.last = `${w}×${h}, punto attivo ${hot.x},${hot.y}`;
      onStats?.({ ...stats });
      show();
    };
    probe.onerror = () => {
      shape = false;
      stats.last = "immagine del cursore non valida";
      onStats?.({ ...stats });
    };
    probe.src = src;
  };
  // Every `canvas.style.cursor = …` of the engine goes through here (also the ones WebKit drops).
  const style = canvas.style as CSSStyleDeclaration & { cursor: string };
  let proto: object | null = style;
  let desc: PropertyDescriptor | undefined;
  while (proto && !(desc = Object.getOwnPropertyDescriptor(proto, "cursor"))) proto = Object.getPrototypeOf(proto);
  Object.defineProperty(style, "cursor", {
    configurable: true,
    get: () => (desc?.get ? desc.get.call(style) : style.getPropertyValue("cursor")),
    set: (v: string) => {
      apply(String(v));
      if (desc?.set) desc.set.call(style, v);
      else style.setProperty("cursor", v);
    },
  });
  apply(style.getPropertyValue("cursor"));

  const stop = () => {
    delete (style as unknown as Record<string, unknown>).cursor;
    canvas.removeEventListener("mousemove", onMove);
    canvas.removeEventListener("mouseenter", onMove);
    canvas.removeEventListener("mouseleave", onLeave);
    img.remove();
    hide.remove();
  };
  return {
    stop,
    show: (s) => {
      const css = shapeCss(s);
      // «default»/«none» go to the canvas as they are (the PC's arrow is the Mac arrow).
      if (css === "default" || css === "none") {
        apply(css);
        if (desc?.set) desc.set.call(style, css);
        else style.setProperty("cursor", css);
      } else apply(css);
    },
  };
}
