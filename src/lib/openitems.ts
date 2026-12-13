/** «In corso»: React side of the store in openstore.ts (publishing from a workspace, reading). */
import { useEffect, useId, useRef, useSyncExternalStore } from "react";
import { useActive, usePane } from "./active";
import { openKey, openSnapshot, publishOpen, removeOpen, subscribeOpen, touchOpen, type OpenDraft, type OpenItem } from "./openstore";

export * from "./openstore";

/** Brings an open item (an `OpenItem`, as `detail`) in front, from anywhere: handled by App. */
export const GO_OPEN_EVENT = "connector:go-open";

export function useOpenItems() {
  return useSyncExternalStore(subscribeOpen, openSnapshot);
}

/**
 * Publishes the tabs of a section of the current pane (or of `pane`) while mounted. `activeTab`:
 * the tab in front (or, for section rows, the section in front), recorded as the latest used
 * whenever it is on screen.
 */
export function usePublishOpen(section: string, items: OpenDraft[], activeTab?: string | null) {
  const owner = useId();
  const ctxPane = usePane();
  const shown = useActive();
  const ref = useRef(items);
  ref.current = items;
  // Callbacks read through the ref: always the latest closures, even when nothing else changed.
  const full: OpenItem[] = items.map((d) => {
    const pane = d.pane ?? ctxPane;
    const sec = d.section ?? section;
    const key = openKey(pane, sec, d.tab);
    return {
      ...d,
      key,
      pane,
      section: sec,
      lastActive: 0,
      focus: d.focus && (() => ref.current.find((x) => openKey(x.pane ?? ctxPane, x.section ?? section, x.tab) === key)?.focus?.()),
      close: d.close && (() => ref.current.find((x) => openKey(x.pane ?? ctxPane, x.section ?? section, x.tab) === key)?.close?.()),
    };
  });
  useEffect(() => publishOpen(owner, full));
  useEffect(() => () => removeOpen(owner), [owner]);
  // The item in front: a tab by its id, a section row (no tab) by its section.
  const activeKey = activeTab == null ? null : (full.find((it) => (it.tab !== undefined ? it.tab === activeTab : it.section === activeTab))?.key ?? null);
  useEffect(() => {
    if (shown && activeKey) touchOpen(activeKey);
  }, [shown, activeKey]);
}

