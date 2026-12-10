/**
 * Zoom of a remote screen (RDP and VNC): «Adatta» shows the whole desktop keeping its
 * proportions, with bands of the theme's colour around it; a percentage shows it at that size,
 * with scrollbars when it is bigger than the tab. The desktop is never stretched. Remembered per
 * resource.
 */
import { useCallback, useEffect, useState } from "react";
import { ChevronDown, ZoomIn } from "lucide-react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";

/** "fit" or a factor (1 = real pixels). */
export type Zoom = "fit" | number;
export const ZOOMS = [0.5, 0.75, 1, 1.25, 1.5, 2];

export const zoomLabel = (z: Zoom) => (z === "fit" ? "Adatta" : `${Math.round(z * 100)}%`);

const key = (connId: string) => `skipper:desktop-zoom:${connId}`;

export function useZoom(connId: string): [Zoom, (z: Zoom) => void] {
  const [zoom, setZoom] = useState<Zoom>(() => {
    try {
      const v = localStorage.getItem(key(connId));
      return v && v !== "fit" && ZOOMS.includes(Number(v)) ? Number(v) : "fit";
    } catch {
      return "fit";
    }
  });
  const set = useCallback(
    (z: Zoom) => {
      setZoom(z);
      try {
        localStorage.setItem(key(connId), String(z));
      } catch {
        /* not remembered */
      }
    },
    [connId],
  );
  return [zoom, set];
}

/** The next zoom step from `z` (in or out); from «Adatta» the step nearest to `fitScale`. */
export function stepZoom(z: Zoom, dir: 1 | -1, fitScale: number): Zoom {
  const cur = z === "fit" ? fitScale : z;
  const next = dir > 0 ? ZOOMS.find((s) => s > cur + 0.001) : [...ZOOMS].reverse().find((s) => s < cur - 0.001);
  return next ?? (dir > 0 ? ZOOMS[ZOOMS.length - 1] : ZOOMS[0]);
}

/** The zoom button of the bar and its menu; `extra` adds items at the end (RDP: the PC's resolution). */
export function ZoomMenu({ zoom, onZoom, extra }: { zoom: Zoom; onZoom: (z: Zoom) => void; extra?: MenuItem[] }) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const items: MenuItem[] = [
    { header: "Zoom (senza deformare)" },
    { label: `${zoom === "fit" ? "✓ " : ""}Adatta alla scheda`, hint: "⌘0", onClick: () => onZoom("fit") },
    ...ZOOMS.map((s) => ({ label: `${zoom === s ? "✓ " : ""}${Math.round(s * 100)}%${s === 1 ? " (pixel reali)" : ""}`, onClick: () => onZoom(s) })),
    ...(extra?.length ? (["sep", ...extra] as MenuItem[]) : []),
  ];
  return (
    <>
      <button
        className="btn px-2 py-0.5 text-xs"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.left, y: r.bottom + 2 });
        }}
        title="Zoom dello schermo: Adatta mostra tutto il desktop con le sue proporzioni, le percentuali lo ingrandiscono con lo scorrimento (⌘+ ⌘− ⌘0 sullo schermo)"
      >
        <ZoomIn className="size-3.5" /> {zoomLabel(zoom)} <ChevronDown className="size-3" />
      </button>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={items} onClose={() => setMenu(null)} />}
    </>
  );
}

/** ⌘+ / ⌘− / ⌘0 while focus is inside `root` (the screen). */
export function useZoomKeys(root: React.RefObject<HTMLElement | null>, zoom: Zoom, onZoom: (z: Zoom) => void, fitScale: () => number) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || !root.current?.contains(document.activeElement)) return;
      if (e.key === "+" || e.key === "=") onZoom(stepZoom(zoom, 1, fitScale()));
      else if (e.key === "-") onZoom(stepZoom(zoom, -1, fitScale()));
      else if (e.key === "0") onZoom("fit");
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [root, zoom, onZoom, fitScale]);
}
