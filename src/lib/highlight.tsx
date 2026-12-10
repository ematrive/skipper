import { Fragment, type ReactNode } from "react";

export const MAX_HITS = 10_000;

/** Start offsets of every occurrence of `q` in `text` (case-insensitive unless `cs`). */
export function findAll(text: string, q: string, cs = false, max = MAX_HITS): number[] {
  if (!q) return [];
  const hay = cs ? text : text.toLowerCase();
  const needle = cs ? q : q.toLowerCase();
  const out: number[] = [];
  for (let i = hay.indexOf(needle); i !== -1 && out.length < max; i = hay.indexOf(needle, i + needle.length)) out.push(i);
  return out;
}

export function matches(text: string, q: string, cs = false): boolean {
  if (!q) return false;
  return cs ? text.includes(q) : text.toLowerCase().includes(q.toLowerCase());
}

export const MARK = "rounded-sm bg-yellow-300/70 text-inherit dark:bg-yellow-500/50";
export const MARK_CURRENT = "rounded-sm bg-orange-400 text-inherit dark:bg-orange-500";

/** `text` with every occurrence of `q` wrapped in <mark>. */
export function Highlight({ text, q, cs = false }: { text: string; q: string; cs?: boolean }): ReactNode {
  const hits = findAll(text, q, cs, 500);
  if (!hits.length) return text;
  const parts: ReactNode[] = [];
  let at = 0;
  hits.forEach((h, i) => {
    parts.push(<Fragment key={`t${i}`}>{text.slice(at, h)}</Fragment>);
    parts.push(
      <mark key={`m${i}`} className={MARK}>
        {text.slice(h, h + q.length)}
      </mark>,
    );
    at = h + q.length;
  });
  parts.push(<Fragment key="end">{text.slice(at)}</Fragment>);
  return parts;
}

/** A window of `text` (≤ `max` chars) that contains the first match, with ellipses. */
export function snippet(text: string, q: string, cs = false, max = 300): string {
  if (text.length <= max) return text;
  const i = q ? findAll(text, q, cs, 1)[0] : undefined;
  if (i === undefined || i + q.length <= max - 1) return text.slice(0, max) + "…";
  const start = Math.max(0, i - Math.floor(max / 3));
  const end = Math.min(text.length, start + max);
  return (start > 0 ? "…" : "") + text.slice(start, end) + (end < text.length ? "…" : "");
}
