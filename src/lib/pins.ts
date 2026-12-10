/** «Fissati» (see features/pins): the list logic, without React (tested in scripts/tests/pins.test.ts). */

export const MAX_PINS = 5;

/** The pins whose target still exists, in their order, at most MAX_PINS. */
export function alivePins(pinned: string[], exists: (id: string) => boolean): string[] {
  return pinned.filter((id, i) => exists(id) && pinned.indexOf(id) === i).slice(0, MAX_PINS);
}

/** Adds `id` at the end (if there is room) or removes it. */
export function togglePin(ids: string[], id: string): string[] {
  if (ids.includes(id)) return ids.filter((x) => x !== id);
  return ids.length >= MAX_PINS ? ids : [...ids, id];
}

/** Moves `id` where `over` is (dragging). */
export function movePin(ids: string[], id: string, over: string): string[] {
  const from = ids.indexOf(id);
  const to = ids.indexOf(over);
  if (from < 0 || to < 0 || from === to) return ids;
  const out = [...ids];
  out.splice(to, 0, out.splice(from, 1)[0]);
  return out;
}
