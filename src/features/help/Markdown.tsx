import { AlertTriangle, Info, Lightbulb } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { Highlight } from "../../lib/highlight";
import { countTasks } from "../../lib/noteText";

/**
 * Small Markdown renderer for the user manual (our own trusted files): headings, paragraphs,
 * lists, tables, code, images, links, <kbd> and GitHub-style alerts (> [!NOTE] / [!TIP] /
 * [!WARNING]). Builds React elements, never HTML strings.
 */

export const slug = (s: string) =>
  s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/<[^>]+>/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

export interface MdContext {
  /** Resolves `img/x.jpg` to a bundled URL. */
  image: (src: string) => string | undefined;
  /** Internal link (`#sezione`, `capitolo.md#sezione`) or external URL. */
  link: (href: string) => void;
  /** Term to highlight (from the search). */
  q?: string;
  /** Renders a fenced code block (Assistente: with copy / insert buttons). */
  code?: (body: string, lang: string, key: string) => ReactNode;
  /** Task lists (`- [ ]` / `- [x]`) clickable (Note): `n` is the task's place in the text, from 0
   *  (see lib/noteText `toggleTask`). Without it they are only shown. */
  task?: (n: number, done: boolean) => void;
  /** `[[nome]]` links between notes (Note): whether the note exists and how to open it (or make
   *  it). Without it `[[nome]]` stays text. */
  wiki?: (name: string) => { exists: boolean; open: () => void };
}

function inline(text: string, ctx: MdContext, key = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  // Order matters: escapes and code first (their content is literal), then kbd, links, bold,
  // italic, strikethrough. Underscore emphasis only at word boundaries (snake_case stays).
  const re =
    /(\\[\\`*_{}[\]()#+\-.!|~<>])|(`[^`]+`)|(<kbd>(.*?)<\/kbd>)|(!?\[([^\]]*)\]\(([^)\s]+)\))|(\*\*([^*]+)\*\*)|(\*([^*\s][^*]*)\*)|((?<![\p{L}\p{N}_])__([^_\s](?:[^_]*[^_\s])?)__(?![\p{L}\p{N}_]))|((?<![\p{L}\p{N}_])_([^_\s](?:[^_]*[^_\s])?)_(?![\p{L}\p{N}_]))|(~~([^~\s](?:[^~]*[^~\s])?)~~)|(\[\[([^\][\n]+)\]\])/gu;
  let at = 0;
  let m: RegExpExecArray | null;
  let n = 0;
  const plain = (s: string) => (ctx.q ? <Highlight key={`${key}p${n++}`} text={s} q={ctx.q} /> : s);
  while ((m = re.exec(text))) {
    if (m.index > at) out.push(<Fragment key={`${key}t${n++}`}>{plain(text.slice(at, m.index))}</Fragment>);
    const k = `${key}m${n++}`;
    // Group 1: a backslash escape (the character is shown as is).
    if (m[1]) {
      out.push(<Fragment key={k}>{plain(m[1].slice(1))}</Fragment>);
      at = m.index + m[0].length;
      continue;
    }
    if (m[2]) {
      out.push(
        <code key={k} className="rounded bg-zinc-100 px-1 py-px font-mono text-[0.92em] dark:bg-zinc-800">
          {m[2].slice(1, -1)}
        </code>,
      );
    } else if (m[3]) {
      out.push(
        <kbd key={k} className="rounded border border-zinc-300 bg-zinc-50 px-1 font-sans text-[0.85em] shadow-[0_1px_0] shadow-zinc-300 dark:border-zinc-600 dark:bg-zinc-800 dark:shadow-zinc-700">
          {m[4]}
        </kbd>,
      );
    } else if (m[5]) {
      const [label, href] = [m[6], m[7]];
      if (m[5].startsWith("!")) {
        const url = ctx.image(href);
        out.push(url ? <img key={k} src={url} alt={label} className="inline max-h-5 align-text-bottom" /> : null);
      } else {
        out.push(
          <a
            key={k}
            href={href}
            className="text-sky-600 underline-offset-2 hover:underline dark:text-sky-400"
            onClick={(e) => {
              e.preventDefault();
              ctx.link(href);
            }}
          >
            {inline(label, ctx, k)}
          </a>,
        );
      }
    } else if (m[8]) {
      out.push(<strong key={k}>{inline(m[9], ctx, k)}</strong>);
    } else if (m[10]) {
      out.push(<em key={k}>{inline(m[11], ctx, k)}</em>);
    } else if (m[12]) {
      out.push(<strong key={k}>{inline(m[13], ctx, k)}</strong>);
    } else if (m[14]) {
      out.push(<em key={k}>{inline(m[15], ctx, k)}</em>);
    } else if (m[16]) {
      out.push(<del key={k}>{inline(m[17], ctx, k)}</del>);
    } else if (m[18]) {
      const name = m[19].trim();
      const target = ctx.wiki?.(name);
      out.push(
        target ? (
          <a
            key={k}
            href="#"
            title={target.exists ? `Apri la nota «${name}»` : `Crea la nota «${name}»`}
            className={`text-sky-600 underline-offset-2 dark:text-sky-400 ${target.exists ? "hover:underline" : "underline decoration-dashed opacity-80"}`}
            onClick={(e) => {
              e.preventDefault();
              target.open();
            }}
          >
            {name}
          </a>
        ) : (
          <Fragment key={k}>{plain(m[0])}</Fragment>
        ),
      );
    }
    at = m.index + m[0].length;
  }
  if (at < text.length) out.push(<Fragment key={`${key}e`}>{plain(text.slice(at))}</Fragment>);
  return out;
}

const ALERTS = {
  NOTE: { icon: Info, label: "Nota", cls: "border-sky-400 bg-sky-50 dark:border-sky-700 dark:bg-sky-950/40" },
  TIP: { icon: Lightbulb, label: "Suggerimento", cls: "border-emerald-400 bg-emerald-50 dark:border-emerald-700 dark:bg-emerald-950/40" },
  WARNING: { icon: AlertTriangle, label: "Attenzione", cls: "border-amber-400 bg-amber-50 dark:border-amber-700 dark:bg-amber-950/40" },
} as const;

const isTableSep = (l: string) => /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/.test(l);
// `\|` is a pipe inside a cell (a shell command in a report), also inside `code`.
const cells = (l: string) =>
  l
    .trim()
    .replace(/^\||(?<!\\)\|$/g, "")
    .split(/(?<!\\)\|/)
    .map((c) => c.trim().replace(/\\\|/g, "|"));

export function Markdown({
  source,
  ctx,
  start = 0,
  lineMarks,
}: {
  source: string;
  ctx: MdContext;
  /** Place of the first task of this block in the whole text (nested blocks). */
  start?: number;
  /** Each block in a `<div data-line>` with its first line (0-based): editor and preview scroll together. */
  lineMarks?: boolean;
}) {
  // Tasks numbered here, in the order of the text: a nested block starts after the tasks before it.
  let task = start;
  const nested = (src: string) => {
    const at = task;
    task += countTasks(src);
    return at;
  };
  const lines = source.replace(/\r\n/g, "\n").split("\n");
  const blocks: ReactNode[] = [];
  /** First line of each block (each turn of the loop past the blank lines adds one block). */
  const starts: number[] = [];
  let i = 0;
  let b = 0;
  while (i < lines.length) {
    const line = lines[i];
    const k = `b${b++}`;
    if (!line.trim()) {
      i++;
      continue;
    }
    starts[blocks.length] = i;
    // Fenced code.
    if (line.startsWith("```")) {
      const body: string[] = [];
      const lang = line.slice(3).trim();
      i++;
      while (i < lines.length && !lines[i].startsWith("```")) body.push(lines[i++]);
      i++;
      if (ctx.code) {
        blocks.push(ctx.code(body.join("\n"), lang, k));
        continue;
      }
      blocks.push(
        <pre key={k} className="my-3 overflow-auto rounded-md bg-zinc-100 p-3 font-mono text-xs select-text dark:bg-zinc-900">
          {body.join("\n")}
        </pre>,
      );
      continue;
    }
    // Headings (h1 is the chapter title, rendered by the viewer).
    const h = /^(#{1,4})\s+(.*)$/.exec(line);
    if (h) {
      const level = h[1].length;
      const text = h[2].trim();
      const cls = ["", "mb-4 text-2xl font-bold", "mt-8 mb-2 border-b border-zinc-200 pb-1 text-lg font-semibold dark:border-zinc-800", "mt-5 mb-1.5 font-semibold", "mt-4 mb-1 text-sm font-semibold text-zinc-600 dark:text-zinc-300"][level];
      const Tag = `h${level}` as "h1";
      blocks.push(
        <Tag key={k} id={slug(text)} className={`scroll-mt-4 ${cls}`}>
          {inline(text, ctx, k)}
        </Tag>,
      );
      i++;
      continue;
    }
    // Table.
    if (line.includes("|") && i + 1 < lines.length && isTableSep(lines[i + 1])) {
      const head = cells(line);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].includes("|") && lines[i].trim()) rows.push(cells(lines[i++]));
      blocks.push(
        <div key={k} className="my-3 overflow-auto">
          <table className="w-full border-collapse text-left text-[13px]">
            <thead>
              <tr>
                {head.map((c, j) => (
                  <th key={j} className="border-b border-zinc-300 px-2 py-1 font-semibold dark:border-zinc-700">
                    {inline(c, ctx, `${k}h${j}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((r, ri) => (
                <tr key={ri} className="border-b border-zinc-100 align-top dark:border-zinc-800">
                  {r.map((c, j) => (
                    <td key={j} className="px-2 py-1">
                      {inline(c, ctx, `${k}r${ri}c${j}`)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>,
      );
      continue;
    }
    // Blockquote / alert.
    if (line.startsWith(">")) {
      const body: string[] = [];
      while (i < lines.length && lines[i].startsWith(">")) body.push(lines[i++].replace(/^>\s?/, ""));
      const alert = /^\[!(NOTE|TIP|WARNING)\]\s*$/.exec(body[0] ?? "");
      if (alert) {
        const a = ALERTS[alert[1] as keyof typeof ALERTS];
        blocks.push(
          <div key={k} className={`my-3 rounded-md border-l-4 px-3 py-2 ${a.cls}`}>
            <div className="mb-0.5 flex items-center gap-1.5 text-xs font-semibold tracking-wide uppercase">
              <a.icon className="size-3.5" /> {a.label}
            </div>
            <Markdown source={body.slice(1).join("\n")} ctx={ctx} start={nested(body.slice(1).join("\n"))} />
          </div>,
        );
      } else {
        blocks.push(
          <blockquote key={k} className="my-3 border-l-4 border-zinc-300 pl-3 text-zinc-600 dark:border-zinc-700 dark:text-zinc-400">
            <Markdown source={body.join("\n")} ctx={ctx} start={nested(body.join("\n"))} />
          </blockquote>,
        );
      }
      continue;
    }
    // Lists (one level of nesting by indentation).
    const li = /^(\s*)([-*]|\d+\.)\s+(.*)$/.exec(line);
    if (li) {
      const ordered = /\d/.test(li[2]);
      // A numbered list interrupted by a table or an image continues from its first number.
      const start = ordered ? Number.parseInt(li[2], 10) : 1;
      const items: { text: string; sub: string[] }[] = [];
      while (i < lines.length) {
        const m = /^(\s*)([-*]|\d+\.)\s+(.*)$/.exec(lines[i]);
        // A list starting indented (its parent deleted) starts at that item.
        if (m && (m[1].length < 2 || !items.length)) items.push({ text: m[3], sub: [] });
        else if (m && items.length) items[items.length - 1].sub.push(lines[i].replace(/^\s{2,4}/, ""));
        else if (lines[i].startsWith("  ") && lines[i].trim() && items.length) items[items.length - 1].text += " " + lines[i].trim();
        else break;
        i++;
      }
      const L = ordered ? "ol" : "ul";
      blocks.push(
        <L key={k} start={ordered && start !== 1 ? start : undefined} className={`my-2 space-y-1 pl-5 ${ordered ? "list-decimal" : "list-disc"}`}>
          {items.map((it, j) => {
            const t = /^\[( |x|X)\](?:\s+(.*))?$/.exec(it.text);
            const sub = it.sub.join("\n");
            if (!t)
              return (
                <li key={j}>
                  {inline(it.text, ctx, `${k}l${j}`)}
                  {it.sub.length > 0 && <Markdown source={sub} ctx={ctx} start={nested(sub)} />}
                </li>
              );
            const n = task++;
            const done = t[1] !== " ";
            return (
              <li key={j} className="-ml-5 list-none">
                <label className={`flex items-start gap-2 ${ctx.task ? "cursor-pointer" : ""}`}>
                  <input type="checkbox" className="mt-1 shrink-0 accent-sky-600" checked={done} disabled={!ctx.task} onChange={() => ctx.task?.(n, !done)} />
                  <span className={done ? "text-zinc-400 line-through" : ""}>{inline(t[2] ?? "", ctx, `${k}l${j}`)}</span>
                </label>
                {it.sub.length > 0 && (
                  <div className="pl-5">
                    <Markdown source={sub} ctx={ctx} start={nested(sub)} />
                  </div>
                )}
              </li>
            );
          })}
        </L>,
      );
      continue;
    }
    // Image on its own line: figure with caption.
    const img = /^!\[([^\]]*)\]\(([^)\s]+)\)\s*$/.exec(line.trim());
    if (img) {
      const url = ctx.image(img[2]);
      blocks.push(
        <figure key={k} className="my-4">
          {url ? (
            <img src={url} alt={img[1]} loading="lazy" className="rounded-md border border-zinc-200 shadow-sm dark:border-zinc-800" />
          ) : (
            <div className="rounded-md border border-dashed border-zinc-300 p-4 text-center text-xs text-zinc-500">immagine mancante: {img[2]}</div>
          )}
          {img[1] && <figcaption className="mt-1 text-center text-xs text-zinc-500">{img[1]}</figcaption>}
        </figure>,
      );
      i++;
      continue;
    }
    // Paragraph: until a blank line or another block.
    const para: string[] = [];
    while (i < lines.length && lines[i].trim() && !/^(#{1,4}\s|```|>|\s*([-*]|\d+\.)\s)/.test(lines[i])) para.push(lines[i++].trim());
    if (!para.length) {
      para.push(lines[i++].trim());
    }
    blocks.push(
      <p key={k} className="my-2 leading-relaxed">
        {inline(para.join(" "), ctx, k)}
      </p>,
    );
  }
  // No padding or border on the wrapper: the blocks' margins stay as they are.
  if (lineMarks)
    return (
      <>
        {blocks.map((el, j) => (
          <div key={j} data-line={starts[j]}>
            {el}
          </div>
        ))}
      </>
    );
  return <>{blocks}</>;
}
