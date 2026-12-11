/**
 * «Prompt» (Multitasking): the checks made on this Mac while a prompt for an AI agent is written,
 * without Claude and without waiting. What is missing goes in the column beside the editor, the
 * precise cases are underlined in the text. No dependencies: tested by scripts/tests/promptCheck.test.ts.
 */

export type CheckId = "verify" | "refs" | "goal" | "vague" | "negation" | "pronoun";

export const CHECKS: Record<CheckId, { label: string; hint: string }> = {
  verify: { label: "Come si verifica", hint: "Di' come capire che il lavoro è fatto: test da far passare, comando da lanciare, cosa controllare a mano." },
  refs: { label: "File o punti del codice", hint: "Nomina file, schermate o funzioni coinvolte (scrivi @ per i file del progetto): l'agente non deve cercarli a caso." },
  goal: { label: "Obiettivo in apertura", hint: "Apri con una frase sull'obiettivo e il risultato atteso: il resto si legge alla sua luce." },
  vague: { label: "Parole vaghe", hint: "Sostituiscile con il comportamento atteso: «migliora» o «ecc.» lasciano l'agente a indovinare." },
  negation: { label: "Divieti senza alternativa", hint: "Di' anche cosa fare al suo posto: un divieto da solo lascia l'agente a indovinare." },
  pronoun: { label: "Riferimenti vaghi", hint: "Ogni punto viene letto da solo: nomina la cosa invece di «questo» o «quello»." },
};

export const CHECK_IDS = Object.keys(CHECKS) as CheckId[];

/** Something missing in the whole prompt (the column). */
export interface Missing {
  id: CheckId;
  label: string;
  hint: string;
  /** The words found (vague words). */
  found?: string[];
}

/** A precise case in the text (underlined): offsets in the text. */
export interface Mark {
  id: CheckId;
  from: number;
  to: number;
  message: string;
}

/** Below this many words the prompt is still being started: nothing is said missing. */
const MIN_WORDS = 15;
/** From this many words a prompt should open with its goal. */
const GOAL_WORDS = 80;

const VERIFY = /\b(verific\w*|test\w*|prova\w*|provar\w*|controll\w*|assicurat\w*|criteri\w*|accettazion\w*|e2e|pnpm|npm|cargo|pytest|phpunit|artisan|deve passare|fatto quando|fatto se|done)\b/i;
const REF = /(@[\w./-]+|`[^`\n]+`|\b[\w.-]+\/[\w./-]+|\b[\w-]+\.(?:tsx?|jsx?|rs|php|py|go|rb|java|kt|swift|vue|svelte|md|json|ya?ml|toml|sql|css|scss|html|sh)\b)/;
const GOAL = /\b(obiettivo|scopo|voglio|vorrei|serve|servirebbe|bisogna|devi|aggiungi|crea|implementa|correggi|sistema|risolvi|trasforma|scrivi|rifai|sposta|togli|rimuovi|elimina|cambia|migra|aggiorna|fai|rendi|bug|errore|problema)\b/i;

/** Vague wording: [regexp, how it is shown]. `sistema` only as a verb opening a point. */
const VAGUE: [RegExp, string][] = [
  [/\bmiglior(a|are|alo|ala|ali|ale|ate)\b/gi, "migliora"],
  [/\bcome prima\b/gi, "come prima"],
  [/\bcome al solito\b/gi, "come al solito"],
  [/\bquella cosa\b/gi, "quella cosa"],
  [/\bqualcosa del genere\b/gi, "qualcosa del genere"],
  [/\bcose del genere\b/gi, "cose del genere"],
  [/\bin qualche modo\b/gi, "in qualche modo"],
  [/\bpiù o meno\b/gi, "più o meno"],
  [/\be così via\b/gi, "e così via"],
  [/\becc\b\.?/gi, "ecc."],
  [/\betc\b\.?/gi, "etc."],
  [/^\s*(?:[-*+]|\d+[.)])?\s*sistem(a|are)\b/gim, "sistema"],
];

/** A point opening with a word that points elsewhere. */
const PRONOUN = /^(\s*(?:[-*+]|\d+[.)])\s+|\s*)(questo|questa|questi|queste|quello|quella|quelli|quelle|lo stesso|la stessa|anche lì|anche qui|idem)(?![\p{L}\d])/gimu;
/** A ban on a way of doing something; fine when the same line says what to do instead. */
const NEGATION = /\b(non (?:usare|fare|farlo|farla|scrivere|mettere|mostrare|aggiungere|creare))\b/gi;
const ALTERNATIVE = /(?<![\p{L}\d])(ma|invece|piuttosto|al posto|bensì|usa|metti|scrivi|lascia|tieni|preferisci)(?![\p{L}\d])/iu;

/** Text with fenced code blocks blanked (same length): code is not prose to check. */
function withoutCode(text: string): string {
  return text.replace(/```[\s\S]*?(```|$)/g, (m) => m.replace(/[^\n]/g, " "));
}

const words = (s: string) => s.split(/\s+/).filter(Boolean).length;

/** The checks of `text`, leaving out the ones turned off. */
export function checkPrompt(text: string, off: readonly CheckId[] = []): { missing: Missing[]; marks: Mark[] } {
  const on = (id: CheckId) => !off.includes(id);
  const prose = withoutCode(text);
  const n = words(text);
  const missing: Missing[] = [];
  const marks: Mark[] = [];
  const add = (id: CheckId, found?: string[]) => missing.push({ id, ...CHECKS[id], ...(found ? { found } : {}) });

  if (n >= MIN_WORDS) {
    if (on("verify") && !VERIFY.test(text)) add("verify");
    if (on("refs") && !REF.test(text)) add("refs");
    if (on("goal") && n >= GOAL_WORDS) {
      const head = prose
        .split("\n")
        .map((l) => l.trim())
        .filter(Boolean)
        .slice(0, 2)
        .join(" ");
      if (!/^#/.test(head) && !GOAL.test(head)) add("goal");
    }
  }
  if (on("vague")) {
    const found: string[] = [];
    for (const [re, label] of VAGUE) {
      re.lastIndex = 0;
      if (re.test(prose) && !found.includes(label)) found.push(label);
    }
    if (found.length) add("vague", found);
  }
  if (on("pronoun")) {
    PRONOUN.lastIndex = 0;
    for (let m = PRONOUN.exec(prose); m; m = PRONOUN.exec(prose)) {
      const from = m.index + m[1].length;
      marks.push({ id: "pronoun", from, to: from + m[2].length, message: CHECKS.pronoun.hint });
    }
  }
  if (on("negation")) {
    NEGATION.lastIndex = 0;
    for (let m = NEGATION.exec(prose); m; m = NEGATION.exec(prose)) {
      const start = prose.lastIndexOf("\n", m.index) + 1;
      const endNl = prose.indexOf("\n", m.index);
      const line = prose.slice(start, endNl < 0 ? prose.length : endNl);
      if (!ALTERNATIVE.test(line.replace(m[1], ""))) marks.push({ id: "negation", from: m.index, to: m.index + m[1].length, message: CHECKS.negation.hint });
    }
  }
  if (marks.some((m) => m.id === "pronoun")) add("pronoun");
  if (marks.some((m) => m.id === "negation")) add("negation");
  marks.sort((a, b) => a.from - b.from);
  return { missing, marks };
}

// ---------- rules repeated across prompts (they belong in CLAUDE.md) ----------

/** A line said in several prompts of a project. */
export interface RepeatedRule {
  /** The line as written the last time (list mark removed). */
  text: string;
  /** Normalized, the key for «Ignora». */
  key: string;
  /** How many prompts say it. */
  count: number;
}

/** A line in its comparable form: lower case, no list or task mark, no final dot, spaces collapsed. */
export function normRule(line: string): string {
  return line
    .replace(/^\s*(?:>\s*)*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/, "")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/[.;:,!]+$/, "")
    .toLowerCase();
}

/** Minimum prompts a line must be in. */
const RULE_PROMPTS = 3;
const RULE_WORDS = 4;

/**
 * Lines (outside code blocks and headings) found in at least 3 of `bodies`, with at least 4 words,
 * not already in `claudeMd` and not ignored: the most repeated first.
 */
export function repeatedRules(bodies: string[], claudeMd: string, ignored: readonly string[] = []): RepeatedRule[] {
  const md = claudeMd.split("\n").map(normRule).join("\n");
  const seen = new Map<string, { text: string; count: number }>();
  for (const body of bodies) {
    const here = new Set<string>();
    for (const raw of withoutCode(body).split("\n")) {
      if (/^\s*#/.test(raw)) continue;
      const key = normRule(raw);
      if (key.split(" ").filter(Boolean).length < RULE_WORDS || here.has(key)) continue;
      here.add(key);
      const text = raw.replace(/^\s*(?:>\s*)*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/, "").trim();
      const cur = seen.get(key);
      seen.set(key, { text, count: (cur?.count ?? 0) + 1 });
    }
  }
  return [...seen.entries()]
    .filter(([key, v]) => v.count >= RULE_PROMPTS && !ignored.includes(key) && !md.includes(key))
    .map(([key, v]) => ({ key, text: v.text, count: v.count }))
    .sort((a, b) => b.count - a.count || a.text.localeCompare(b.text));
}
