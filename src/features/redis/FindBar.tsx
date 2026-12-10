import { CaseSensitive, ChevronDown, ChevronUp, Loader2, Search, X } from "lucide-react";
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { findAll, MARK, MARK_CURRENT, MAX_HITS } from "../../lib/highlight";

/** Search field with case toggle, «n di m» and previous/next. */
export function FindBar({
  q,
  onQ,
  cs,
  onCs,
  count,
  current,
  onStep,
  onEnter,
  onClear,
  inputRef,
  placeholder = "Cerca nel valore…",
  busy,
  extra,
}: {
  q: string;
  onQ: (q: string) => void;
  cs: boolean;
  onCs: (cs: boolean) => void;
  /** null = no count to show (e.g. search not run yet). */
  count: number | null;
  current?: number;
  onStep?: (dir: 1 | -1) => void;
  onEnter?: () => void;
  onClear?: () => void;
  inputRef?: RefObject<HTMLInputElement | null>;
  placeholder?: string;
  busy?: boolean;
  extra?: ReactNode;
}) {
  const key = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      if (onEnter) onEnter();
      else onStep?.(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape" && q) {
      e.preventDefault();
      e.stopPropagation();
      onQ("");
      onClear?.();
    }
  };
  return (
    <div className="flex min-w-0 items-center gap-1">
      <div className="relative min-w-0 flex-1">
        <Search className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-zinc-400" />
        <input
          ref={inputRef}
          className="field w-full py-1 pr-7 pl-7 font-mono text-xs"
          placeholder={placeholder}
          value={q}
          onChange={(e) => onQ(e.target.value)}
          onKeyDown={key}
          spellCheck={false}
        />
        {q && (
          <button
            className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded p-0.5 text-zinc-400 hover:text-zinc-700"
            title="Cancella ricerca (Esc)"
            onClick={() => (onQ(""), onClear?.())}
          >
            <X className="size-3" />
          </button>
        )}
      </div>
      <button
        className={`rounded-md border p-1 ${cs ? "border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-950 dark:text-sky-300" : "border-zinc-300 text-zinc-500 dark:border-zinc-700"}`}
        title="Maiuscole/minuscole"
        onClick={() => onCs(!cs)}
      >
        <CaseSensitive className="size-3.5" />
      </button>
      {busy && <Loader2 className="size-3.5 animate-spin text-zinc-400" />}
      {!busy && q && count !== null && (
        <span className={`text-xs whitespace-nowrap tabular-nums ${count ? "text-zinc-500" : "text-amber-600"}`}>
          {count ? (current !== undefined ? `${current + 1} di ${count >= MAX_HITS ? `${MAX_HITS}+` : count}` : count === 1 ? "1 risultato" : `${count >= MAX_HITS ? `${MAX_HITS}+` : count} risultati`) : "nessun risultato"}
        </span>
      )}
      {onStep && (
        <>
          <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 disabled:opacity-40 dark:hover:bg-zinc-800" disabled={!count} title="Precedente (⇧↵)" onClick={() => onStep(-1)}>
            <ChevronUp className="size-3.5" />
          </button>
          <button className="rounded p-1 text-zinc-500 hover:bg-zinc-200 disabled:opacity-40 dark:hover:bg-zinc-800" disabled={!count} title="Successivo (↵)" onClick={() => onStep(1)}>
            <ChevronDown className="size-3.5" />
          </button>
        </>
      )}
      {extra}
    </div>
  );
}

/**
 * Textarea with every occurrence of `q` highlighted: a backdrop with the same font,
 * padding and wrapping sits behind a transparent textarea and follows its scroll.
 */
export function HighlightTextarea({
  value,
  onChange,
  readOnly,
  q,
  cs,
  current,
  onKeyDown,
}: {
  value: string;
  onChange: (v: string) => void;
  readOnly: boolean;
  q: string;
  cs: boolean;
  current: number;
  onKeyDown?: (e: KeyboardEvent<HTMLTextAreaElement>) => void;
}) {
  const ta = useRef<HTMLTextAreaElement>(null);
  const back = useRef<HTMLDivElement>(null);
  const hits = useMemo(() => findAll(value, q, cs), [value, q, cs]);
  const box = "p-3 font-mono text-xs leading-[1.5] whitespace-pre-wrap [overflow-wrap:anywhere] [scrollbar-gutter:stable]";

  useLayoutEffect(() => {
    if (back.current && ta.current) back.current.scrollTop = ta.current.scrollTop;
  });
  useEffect(() => {
    const t = ta.current;
    const mark = back.current?.querySelector<HTMLElement>("mark[data-current]");
    if (!t || !mark) return;
    const top = mark.offsetTop;
    if (top < t.scrollTop + 8 || top > t.scrollTop + t.clientHeight - 24) t.scrollTop = Math.max(0, top - t.clientHeight / 3);
    if (back.current) back.current.scrollTop = t.scrollTop;
  }, [current, q, cs, hits.length]);

  const parts: ReactNode[] = [];
  if (hits.length) {
    let at = 0;
    hits.forEach((h, i) => {
      parts.push(<Fragment key={`t${i}`}>{value.slice(at, h)}</Fragment>);
      parts.push(
        <mark key={`m${i}`} data-current={i === current ? "" : undefined} className={`text-transparent ${i === current ? MARK_CURRENT : MARK}`}>
          {value.slice(h, h + q.length)}
        </mark>,
      );
      at = h + q.length;
    });
    parts.push(<Fragment key="end">{value.slice(at)}</Fragment>);
    parts.push("\n");
  }

  return (
    <div className="relative min-h-0 flex-1 border-t border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-950">
      {hits.length > 0 && (
        <div ref={back} aria-hidden className={`pointer-events-none absolute inset-0 overflow-hidden text-transparent ${box}`}>
          {parts}
        </div>
      )}
      <textarea
        ref={ta}
        className={`absolute inset-0 h-full w-full resize-none overflow-auto bg-transparent outline-none ${box}`}
        spellCheck={false}
        readOnly={readOnly}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onScroll={(e) => back.current && (back.current.scrollTop = e.currentTarget.scrollTop)}
        onKeyDown={onKeyDown}
      />
    </div>
  );
}
