/**
 * Caddyfile: highlighting (site addresses, directives, matchers, placeholders, heredocs),
 * «Formatta» like `caddy fmt` (blocks indented with tabs, at most one blank line, no blank
 * lines just inside a block) and the check of the braces.
 */
import type { StreamParser } from "@codemirror/language";
import type { Problem } from "./checks";

/** The line closing a heredoc: the marker, maybe followed by arguments («HTML 200»). */
const heredocEnd = (line: string, marker: string) => {
  const t = line.trim();
  return t === marker || t.startsWith(marker + " ");
};

interface State {
  depth: number;
  heredoc: string | null;
  first: boolean;
}

export const caddyMode: StreamParser<State> = {
  name: "caddyfile",
  startState: () => ({ depth: 0, heredoc: null, first: true }),
  token(stream, state) {
    if (stream.sol()) state.first = true;
    if (state.heredoc) {
      const end = heredocEnd(stream.string, state.heredoc);
      stream.skipToEnd();
      if (end) state.heredoc = null;
      return end ? "meta" : "string";
    }
    if (stream.eatSpace()) return null;
    const first = state.first;
    state.first = false;
    if (stream.peek() === "#") {
      stream.skipToEnd();
      return "comment";
    }
    const here = stream.match(/^<<([A-Za-z_][\w-]*)/) as RegExpMatchArray | null;
    if (here) {
      state.heredoc = here[1];
      return "meta";
    }
    if (stream.match(/^"(?:[^"\\]|\\.)*"?/) || stream.match(/^`[^`]*`?/)) return "string";
    // Placeholders: {$ENV}, {env.X}, {http.request.host}, {path}…
    if (stream.match(/^\{[$a-zA-Z_.][^}\s]*\}/)) return "variableName";
    if (stream.eat("{")) {
      state.depth++;
      return "bracket";
    }
    if (stream.eat("}")) {
      state.depth = Math.max(0, state.depth - 1);
      return "bracket";
    }
    if (stream.match(/^@[\w-]*/)) return "atom";
    if (stream.match(/^\(\s*[\w-]+\s*\)/)) return "def";
    if (stream.match(/^\d+(?:\.\d+)?(?:ms|s|m|h|d|[kKmMgG][bB]?)?(?=\s|$)/)) return "number";
    stream.match(/^[^\s{}"`#]+/) || stream.next();
    if (!first) return null;
    // First word of a line: a site address at the top level, a directive inside a block.
    return state.depth === 0 ? "def" : "keyword";
  },
};

/** Lines with what they do to the blocks: opens one (ends with «{»), closes one (starts with «}»). */
function scan(text: string) {
  const out: { line: string; trimmed: string; open: boolean; close: boolean; raw: boolean; from: number }[] = [];
  let heredoc: string | null = null;
  let from = 0;
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (heredoc) {
      const end = heredocEnd(line, heredoc);
      out.push({ line, trimmed, open: false, close: false, raw: !end, from });
      if (end) heredoc = null;
    } else {
      // Without comments, strings and placeholders.
      const code = trimmed.replace(/"(?:[^"\\]|\\.)*"|`[^`]*`|\{[$a-zA-Z_.][^}\s]*\}/g, "x").replace(/(^|\s)#.*$/, "");
      const h = /<<([A-Za-z_][\w-]*)\s*$/.exec(code);
      if (h) heredoc = h[1];
      out.push({ line, trimmed, open: /\{$/.test(code), close: /^\}/.test(code), raw: false, from });
    }
    from += line.length + 1;
  }
  return out;
}

/** «Formatta» like `caddy fmt`: tabs, one blank line at most, none just inside a block. */
export function formatCaddy(text: string): string {
  const out: string[] = [];
  let depth = 0;
  for (const l of scan(text)) {
    if (l.raw) {
      out.push(l.line);
      continue;
    }
    if (!l.trimmed) {
      const prev = out[out.length - 1];
      if (prev !== undefined && prev.trim() && !prev.trimEnd().endsWith("{")) out.push("");
      continue;
    }
    if (l.close) {
      depth = Math.max(0, depth - 1);
      while (out.length && !out[out.length - 1].trim()) out.pop();
    }
    out.push("\t".repeat(depth) + (l.open ? l.trimmed.replace(/\s*\{$/, " {").replace(/^ \{$/, "{") : l.trimmed));
    if (l.open) depth++;
  }
  while (out.length && !out[out.length - 1].trim()) out.pop();
  return out.join("\n") + "\n";
}

/** Braces never closed, or closed once too often. */
export function checkCaddy(text: string): Problem[] {
  const open: number[] = [];
  const out: Problem[] = [];
  for (const l of scan(text)) {
    if (l.raw) continue;
    const at = l.from + (l.line.length - l.line.trimStart().length);
    if (l.close) {
      if (open.length) open.pop();
      else out.push({ from: at, to: at + 1, severity: "error", message: "«}» senza un blocco aperto" });
    }
    if (l.open) open.push(l.from + l.line.trimEnd().length - 1);
  }
  for (const at of open) out.push({ from: at, to: at + 1, severity: "error", message: "blocco aperto qui e mai chiuso con «}»" });
  return out;
}
