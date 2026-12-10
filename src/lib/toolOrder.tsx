/**
 * Order of the tool tabs (File, Terminale, Host…), chosen by dragging and shared by every server
 * and by Questo Mac: each bar shows its own tools in that order.
 */
import { useRef, useState } from "react";
import { ContextMenu } from "./ContextMenu";
import { getSettings, setSetting, useSettings } from "./settings";

/** Every tool of the servers and of Questo Mac, in the default order. */
export const ALL_TOOLS = ["files", "terminal", "texts", "host", "laravel", "connections", "logs", "docker", "timeline", "api", "tunnels", "serial"] as const;

/** Tools in the order chosen by dragging; ids not in it at the end, in their own order. */
export function orderTools<T extends { id: string }>(tools: T[], order: string[]): T[] {
  const at = (id: string) => {
    const i = order.indexOf(id);
    return i < 0 ? order.length + tools.findIndex((t) => t.id === id) : i;
  };
  return [...tools].sort((a, b) => at(a.id) - at(b.id));
}

/**
 * Dragging of the tool tabs (pointer events: HTML drag and drop is unreliable in the webview).
 * Each tab spreads `props(id)`; `clicked()` is false for the click that ends a drag.
 */
export function useToolOrder<T extends { id: string }>(tools: T[]) {
  const { serverToolOrder } = useSettings();
  const ordered = orderTools(tools, serverToolOrder);
  const drag = useRef<{ id: string; x0: number; moved: boolean } | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);

  const onPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0) return;
    drag.current = { id, x0: e.clientX, moved: false };
    const move = (ev: PointerEvent) => {
      const d = drag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientX - d.x0) < 5) return;
      d.moved = true;
      setDragging(d.id);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-tool-id]")?.dataset.toolId;
      if (!over || over === d.id) return;
      // The whole order (also tools missing from this bar), so it holds everywhere.
      const all: string[] = orderTools(
        ALL_TOOLS.map((x) => ({ id: x })),
        getSettings().serverToolOrder,
      ).map((t) => t.id);
      const from = all.indexOf(d.id);
      const to = all.indexOf(over);
      if (from < 0 || to < 0) return;
      all.splice(to, 0, all.splice(from, 1)[0]);
      setSetting("serverToolOrder", all);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragging(null);
      // The click that ends a drag does not open the tool.
      if (drag.current?.moved) setTimeout(() => (drag.current = null), 0);
      else drag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  return {
    tools: ordered,
    dragging,
    clicked: () => !drag.current?.moved,
    props: (id: string) => ({
      "data-tool-id": id,
      onPointerDown: (e: React.PointerEvent) => onPointerDown(e, id),
      onContextMenu: (e: React.MouseEvent) => (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY })),
    }),
    menu: menu && (
      <ContextMenu
        x={menu.x}
        y={menu.y}
        items={[{ header: "Ordine delle schede (server e Questo Mac)" }, { label: "Ripristina l'ordine predefinito", disabled: !serverToolOrder.length, onClick: () => setSetting("serverToolOrder", []) }]}
        onClose={() => setMenu(null)}
      />
    ),
  };
}
