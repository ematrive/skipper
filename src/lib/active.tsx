import { createContext, useContext } from "react";

/**
 * false while the subtree is kept mounted but hidden (a connection that is open but not
 * selected): periodic refreshes pause, state stays.
 */
export const ActiveContext = createContext(true);
export const useActive = () => useContext(ActiveContext);

/**
 * Id of the workspace pane (the connection id, or `<id>~2` for the second pane of the same
 * connection side by side): drag & drop tells the two panes apart with it.
 */
export const PaneContext = createContext("");
export const usePane = () => useContext(PaneContext);

/**
 * false inside the side of «Affianca» that is not the active one (no blue line on top); true
 * without the side-by-side view. `useActive()` is true on both visible sides, this tells them apart.
 */
export const SideContext = createContext(true);
export const useActiveSide = () => useContext(SideContext);

/**
 * For shortcuts listened on the whole window: true when `el` (on screen) should take the key.
 * The focus inside it wins; the focus in a pane of the side-by-side view (data-pane-box) keeps the
 * key to that pane; otherwise (nothing focused, the sidebar…) the active side takes it.
 */
export function ownsKeys(el: Element | null | undefined, activeSide: boolean): boolean {
  if (!el || !el.getClientRects().length) return false;
  const a = document.activeElement;
  if (a && el.contains(a)) return true;
  const pane = a?.closest("[data-pane-box]");
  if (pane) return pane.contains(el);
  return activeSide;
}
