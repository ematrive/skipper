/**
 * «Prompt» (Multitasking): what goes to Claude for the suggestions and the Intervista, how its
 * JSON answers are read, how answers and suggestions join the prompt, and what is sent to the
 * project's Claude Code. No runtime dependencies: tested by scripts/tests/promptAi.test.ts.
 */
import { stripFence } from "./aiText.ts";

/** Git state and CLAUDE.md of the project (backend `projects_brief`). */
export interface Brief {
  branch: string;
  status: string;
  log: string;
  claudeMd: string;
}

export type HintKind = "domanda" | "mancanza" | "rischio" | "contraddizione";
export interface Hint {
  tipo: HintKind;
  testo: string;
  /** A line ready to add to the prompt (may hold a <placeholder>). */
  aggiunta?: string;
}

export interface Question {
  domanda: string;
  perche: string;
  opzioni: string[];
}

export interface Answered {
  domanda: string;
  risposta: string;
}

const KINDS: HintKind[] = ["domanda", "mancanza", "rischio", "contraddizione"];
const str = (v: unknown) => (typeof v === "string" ? v.trim() : "");

/** The JSON object of an answer: the whole answer (fences removed), else its first {…}. */
function jsonOf(answer: string): Record<string, unknown> | null {
  const t = stripFence(answer);
  for (const s of [t, t.slice(t.indexOf("{"), t.lastIndexOf("}") + 1)]) {
    try {
      const v = JSON.parse(s);
      if (v && typeof v === "object" && !Array.isArray(v)) return v as Record<string, unknown>;
    } catch {
      /* next */
    }
  }
  return null;
}

/** The suggestions of an answer of `promptHints` (at most 4); throws when it is not the JSON asked. */
export function parseHints(answer: string): Hint[] {
  const o = jsonOf(answer);
  if (!o || !Array.isArray(o.suggerimenti)) throw new Error("risposta di Claude non leggibile");
  return o.suggerimenti
    .map((x): Hint | null => {
      const r = (x ?? {}) as Record<string, unknown>;
      const testo = str(r.testo);
      if (!testo) return null;
      const tipo = KINDS.includes(r.tipo as HintKind) ? (r.tipo as HintKind) : "mancanza";
      const aggiunta = str(r.aggiunta);
      return aggiunta ? { tipo, testo, aggiunta } : { tipo, testo };
    })
    .filter((h): h is Hint => !!h)
    .slice(0, 4);
}

/** The questions of an answer of `promptInterview` (at most 5); throws when it is not the JSON asked. */
export function parseQuestions(answer: string): Question[] {
  const o = jsonOf(answer);
  if (!o || !Array.isArray(o.domande)) throw new Error("risposta di Claude non leggibile");
  return o.domande
    .map((x): Question | null => {
      const r = (x ?? {}) as Record<string, unknown>;
      const domanda = str(r.domanda);
      if (!domanda) return null;
      const opzioni = Array.isArray(r.opzioni) ? r.opzioni.map(str).filter(Boolean).slice(0, 4) : [];
      return { domanda, perche: str(r.perche), opzioni };
    })
    .filter((q): q is Question => !!q)
    .slice(0, 5);
}

export type Severity = "alta" | "media" | "bassa";
export interface Issue {
  gravita: Severity;
  problema: string;
  /** The piece of the draft it is about ("" = the whole prompt). */
  citazione: string;
  proposta?: string;
}

const SEVERITIES: Severity[] = ["alta", "media", "bassa"];

/** The problems of an answer of `promptAnalyze` (at most 8, most serious first); throws when it is not the JSON asked. */
export function parseIssues(answer: string): Issue[] {
  const o = jsonOf(answer);
  if (!o || !Array.isArray(o.problemi)) throw new Error("risposta di Claude non leggibile");
  return o.problemi
    .map((x): Issue | null => {
      const r = (x ?? {}) as Record<string, unknown>;
      const problema = str(r.problema);
      if (!problema) return null;
      const gravita = SEVERITIES.includes(r.gravita as Severity) ? (r.gravita as Severity) : "media";
      const proposta = str(r.proposta);
      return { gravita, problema, citazione: str(r.citazione), ...(proposta ? { proposta } : {}) };
    })
    .filter((i): i is Issue => !!i)
    .sort((a, b) => SEVERITIES.indexOf(a.gravita) - SEVERITIES.indexOf(b.gravita))
    .slice(0, 8);
}

/** Where `quote` is in `text` (case ignored, spaces as they come), or null. */
export function findQuote(text: string, quote: string): { from: number; to: number } | null {
  const q = quote.trim();
  if (!q) return null;
  const at = text.toLowerCase().indexOf(q.toLowerCase());
  if (at >= 0) return { from: at, to: at + q.length };
  // Claude may have joined lines or spaces: the same words with any spacing between them.
  const words = q.split(/\s+/).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const m = new RegExp(words.join("\\s+"), "i").exec(text);
  return m ? { from: m.index, to: m.index + m[0].length } : null;
}

/** Context of `promptRewrite` and `promptAnalyze`: the draft and the project. */
export function draftContext(draft: string, brief: string): string {
  return brief ? `<bozza>\n${draft}\n</bozza>\n\n<progetto>\n${brief}\n</progetto>` : `<bozza>\n${draft}\n</bozza>`;
}

/** The project as context for Claude (nothing when unknown). */
export function briefText(b: Brief | null, project?: string): string {
  if (!b) return "";
  const parts: string[] = [];
  if (project) parts.push(`Progetto: ${project}`);
  if (b.branch) parts.push(`Branch: ${b.branch}`);
  if (b.status) parts.push(`File modificati (git status --short):\n${b.status}`);
  if (b.log) parts.push(`Ultimi commit:\n${b.log}`);
  if (b.claudeMd) parts.push(`CLAUDE.md del progetto (l'agente lo legge già da solo):\n${b.claudeMd}`);
  return parts.join("\n\n");
}

/** Context of `promptHints`: the draft, the project, the suggestions already turned down. */
export function hintsContext(draft: string, brief: string, dismissed: string[]): string {
  const out = [`<bozza>\n${draft}\n</bozza>`];
  if (brief) out.push(`<progetto>\n${brief}\n</progetto>`);
  if (dismissed.length) out.push(`<scartati>\n${dismissed.map((d) => `- ${d}`).join("\n")}\n</scartati>`);
  return out.join("\n\n");
}

/** Context of `promptInterview`: the draft, the project, the questions already answered. */
export function interviewContext(draft: string, brief: string, answered: Answered[]): string {
  const out = [`<bozza>\n${draft}\n</bozza>`];
  if (brief) out.push(`<progetto>\n${brief}\n</progetto>`);
  if (answered.length) out.push(`<domande_fatte>\n${answered.map((a) => `- ${a.domanda}\n  Risposta: ${a.risposta || "(saltata)"}`).join("\n")}\n</domande_fatte>`);
  return out.join("\n\n");
}

/** Words of a text, for telling a real change from a typo fixed. */
const wordsOf = (s: string) => s.toLowerCase().split(/[^\p{L}\d_@./-]+/u).filter(Boolean);

/** Whether `now` differs from `before` by at least `min` words (added, removed or changed). */
export function changedEnough(before: string, now: string, min = 3): boolean {
  const a = wordsOf(before);
  const b = wordsOf(now);
  const count = new Map<string, number>();
  for (const w of a) count.set(w, (count.get(w) ?? 0) + 1);
  let diff = 0;
  for (const w of b) {
    const c = count.get(w) ?? 0;
    if (c > 0) count.set(w, c - 1);
    else diff++;
  }
  for (const c of count.values()) diff += c;
  return diff >= min;
}

const CLARIFY = "## Chiarimenti";

/** The prompt with `line` added at the end: as a point when the text ends with a list. */
export function appendLine(body: string, line: string): string {
  const t = body.replace(/\s+$/, "");
  const l = line.trim();
  if (!l) return body;
  if (!t) return `${l}\n`;
  const last = t.slice(t.lastIndexOf("\n") + 1);
  const bullet = /^\s*[-*+]\s/.test(last);
  return bullet ? `${t}\n- ${l.replace(/^[-*+]\s+/, "")}\n` : `${t}\n\n${l}\n`;
}

/** The prompt with an answer of the Intervista added under «Chiarimenti» (made at the end if missing). */
export function appendAnswer(body: string, a: Answered): string {
  const r = a.risposta.trim();
  if (!r) return body;
  const item = `- ${a.domanda.trim()} ${r}`;
  const t = body.replace(/\s+$/, "");
  const at = t.lastIndexOf(`\n${CLARIFY}\n`) >= 0 ? t.lastIndexOf(`\n${CLARIFY}\n`) + 1 : t.startsWith(`${CLARIFY}\n`) ? 0 : -1;
  if (at < 0) return `${t ? `${t}\n\n` : ""}${CLARIFY}\n\n${item}\n`;
  // The section ends at the next heading of the same or a higher level.
  const after = t.slice(at + CLARIFY.length);
  const next = after.search(/\n#{1,2} /);
  if (next < 0) return `${t}\n${item}\n`;
  const end = at + CLARIFY.length + next;
  return `${t.slice(0, end).replace(/\s+$/, "")}\n${item}\n${t.slice(end)}\n`;
}

/** The git state as a block of the prompt sent («Includi stato git»). */
export function gitBlock(b: Brief): string {
  const lines = ["## Stato del repository"];
  if (b.branch) lines.push(`Branch: \`${b.branch}\``);
  if (b.status) lines.push("", "File modificati:", "```", b.status, "```");
  if (b.log) lines.push("", "Ultimi commit:", "```", b.log, "```");
  return lines.join("\n");
}

/**
 * What is pasted into Claude Code: the prompt, plus the git state when asked. No trailing newline.
 * A space before a leading `!` or `/`: pasted first, `!` turns Claude Code's input into shell
 * mode (Enter would run the prompt as a command) and `/` makes it a slash command.
 */
export function textToSend(body: string, brief: Brief | null, withGit: boolean): string {
  const t = body.trim().replace(/^[!/]/, (c) => ` ${c}`);
  return withGit && brief && (brief.branch || brief.status || brief.log) ? `${t}\n\n${gitBlock(brief)}` : t;
}

/**
 * Whether a tmux pane is running Claude Code in front (`pane_current_command`): `claude`, or the
 * version number Claude Code's native binary shows as its name (`2.1.337`).
 */
export function isClaudePane(command: string): boolean {
  const c = command.trim();
  return c === "claude" || /^\d+\.\d+\.\d+$/.test(c);
}

/** The `@` word being typed before the cursor in `line` (the text before it), or null. */
export function atQuery(before: string): string | null {
  const m = /(?:^|\s)@([\w./-]*)$/.exec(before);
  return m ? m[1] : null;
}

/**
 * Where prompt `n` is written: free (no project: the «Prompt» page), in its project, or nowhere for
 * now (its project is not among `projectIds`, read just now: deleted, or not loaded yet). Never
 * guessed «free» from an unknown project: a list read before the project was made would open the
 * same prompt in two editors.
 */
export function promptPlace(n: { project?: string | null }, projectIds: ReadonlySet<string> | null): "free" | "project" | "orphan" {
  if (!n.project) return "free";
  return projectIds && !projectIds.has(n.project) ? "orphan" : "project";
}
