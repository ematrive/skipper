/**
 * Syntax checks of the remote editor (JSON, JSON Lines, YAML, .env, CSV): pure functions returning problems
 * with character offsets, used both by the CodeMirror linter and before saving.
 */
import type { LintKind } from "./fileTypes";

export interface Problem {
  from: number;
  to: number;
  severity: "error" | "warning";
  message: string;
}

// ---------- JSON (own parser: WebKit's JSON.parse does not say where the error is) ----------

export function checkJson(text: string): Problem[] {
  let i = 0;
  const fail = (msg: string, at = i): never => {
    throw { from: at, to: Math.min(text.length, at + 1), severity: "error", message: msg } satisfies Problem;
  };
  const ws = () => {
    while (i < text.length && " \t\n\r".includes(text[i])) i++;
  };
  const lit = (w: string) => (text.startsWith(w, i) ? (i += w.length) : fail(`valore non valido (atteso ${w}?)`));
  const str = () => {
    i++;
    while (i < text.length && text[i] !== '"') {
      if (text[i] === "\\") {
        i++;
        if (text[i] === "u") {
          if (!/^[0-9a-fA-F]{4}$/.test(text.slice(i + 1, i + 5))) fail("sequenza \\u non valida");
          i += 4;
        } else if (!'"\\/bfnrt'.includes(text[i] ?? "")) fail("sequenza di escape non valida");
      } else if (text.charCodeAt(i) < 0x20) fail("carattere di controllo nella stringa (a capo dentro le virgolette?)");
      i++;
    }
    if (i >= text.length) fail("stringa non chiusa");
    i++;
  };
  const num = () => {
    const m = /^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(text.slice(i));
    if (!m) fail("numero non valido");
    i += m![0].length;
  };
  const value = (depth: number): void => {
    if (depth > 500) fail("annidamento troppo profondo");
    ws();
    const c = text[i];
    if (c === "{") {
      i++;
      ws();
      if (text[i] === "}") return void i++;
      for (;;) {
        ws();
        if (text[i] !== '"') fail(text[i] === "}" ? "virgola di troppo prima di }" : "attesa una chiave tra virgolette");
        str();
        ws();
        if (text[i] !== ":") fail("attesi i due punti «:» dopo la chiave");
        i++;
        value(depth + 1);
        ws();
        if (text[i] === ",") {
          i++;
          continue;
        }
        if (text[i] === "}") return void i++;
        fail("attesa una virgola o }");
      }
    }
    if (c === "[") {
      i++;
      ws();
      if (text[i] === "]") return void i++;
      for (;;) {
        ws();
        if (text[i] === "]") fail("virgola di troppo prima di ]");
        value(depth + 1);
        ws();
        if (text[i] === ",") {
          i++;
          continue;
        }
        if (text[i] === "]") return void i++;
        fail("attesa una virgola o ]");
      }
    }
    if (c === '"') return str();
    if (c === "t") return void lit("true");
    if (c === "f") return void lit("false");
    if (c === "n") return void lit("null");
    if (c === "-" || (c >= "0" && c <= "9")) return num();
    if (c === undefined) fail("file incompleto");
    if (c === "'") fail("in JSON le stringhe vanno tra virgolette doppie");
    if (c === "/") fail("JSON non ammette commenti");
    fail(`carattere inatteso «${c}»`);
  };
  try {
    if (!text.trim()) return [];
    value(0);
    ws();
    if (i < text.length) fail("contenuto dopo la fine del JSON");
    return [];
  } catch (p) {
    return [p as Problem];
  }
}

// ---------- YAML ----------

export async function checkYaml(text: string): Promise<Problem[]> {
  const { parseAllDocuments } = await import("yaml");
  const out: Problem[] = [];
  for (const doc of parseAllDocuments(text, { prettyErrors: false })) {
    if (!("errors" in doc)) continue;
    for (const e of doc.errors) out.push({ from: e.pos[0], to: Math.max(e.pos[1], e.pos[0] + 1), severity: "error", message: e.message.split("\n")[0] });
    for (const w of doc.warnings) out.push({ from: w.pos[0], to: Math.max(w.pos[1], w.pos[0] + 1), severity: "warning", message: w.message.split("\n")[0] });
  }
  return out;
}

// ---------- .env (rules of vlucas/phpdotenv, used by Laravel) ----------

export function checkEnv(text: string): Problem[] {
  const out: Problem[] = [];
  const seen = new Map<string, number>();
  const lines = text.split("\n");
  const starts: number[] = [];
  let pos = 0;
  for (const l of lines) {
    starts.push(pos);
    pos += l.length + 1;
  }
  for (let n = 0; n < lines.length; n++) {
    const line = lines[n];
    const start = starts[n];
    const t = line.trim();
    if (!t || t.startsWith("#")) continue;
    const m = /^(\s*(?:export\s+)?)([^=\s]*)(\s*)=(.*)$/.exec(line);
    const err = (from: number, to: number, message: string, severity: Problem["severity"] = "error") => out.push({ from: start + from, to: start + Math.max(to, from + 1), severity, message });
    if (!m) {
      err(0, line.length, "riga senza «=»: atteso CHIAVE=valore");
      continue;
    }
    const [, pre, key, sp, raw] = m;
    if (!/^[A-Za-z_][A-Za-z0-9_.]*$/.test(key)) err(pre.length, pre.length + key.length, `nome di variabile non valido: «${key}»`);
    if (sp) err(pre.length + key.length, pre.length + key.length + sp.length, "spazi prima di «=»", "warning");
    const prev = seen.get(key);
    if (prev !== undefined) err(pre.length, pre.length + key.length, `${key} è già definita alla riga ${prev + 1}: vale l'ultima`, "warning");
    seen.set(key, n);
    const vStart = pre.length + key.length + sp.length + 1;
    const value = raw.trimStart();
    const vOff = vStart + (raw.length - value.length);
    if (value.startsWith('"') || value.startsWith("'")) {
      const q = value[0];
      let j = 1;
      while (j < value.length && value[j] !== q) j += value[j] === "\\" && q === '"' ? 2 : 1;
      if (j >= value.length) {
        // Double-quoted values continue on the next lines up to the closing quote (phpdotenv):
        // those lines are part of the value, not variables.
        const end = q === '"' ? lines.findIndex((l, k) => k > n && /(^|[^\\])"/.test(l)) : -1;
        if (end > 0) {
          err(vOff, line.length, `il valore continua fino alla riga ${end + 1} (virgolette doppie chiuse lì): è voluto?`, "warning");
          n = end;
          continue;
        }
        err(vOff, line.length, `virgolette ${q === '"' ? "doppie" : "singole"} non chiuse`);
        continue;
      }
      const rest = value.slice(j + 1).trim();
      if (rest && !rest.startsWith("#")) err(vOff + j + 1, line.length, "testo dopo le virgolette di chiusura");
    } else {
      const v = value.replace(/\s+#.*$/, "").trimEnd();
      if (/\s/.test(v)) err(vOff, vOff + v.length, "spazi in un valore senza virgolette: Laravel non legge il file (metti il valore tra virgolette)");
    }
  }
  return out;
}

/** Problems of a text (php is checked on the server, separately). */
export async function checkText(kind: LintKind | undefined, text: string): Promise<Problem[]> {
  if (kind === "json") return checkJson(text);
  if (kind === "yaml") return checkYaml(text);
  if (kind === "env") return checkEnv(text);
  if (kind === "jsonl") return checkJsonLines(text);
  if (kind === "csv") return (await import("./csv")).checkCsv(text);
  if (kind === "caddy") return (await import("./caddy")).checkCaddy(text);
  return [];
}

/** JSON Lines: one JSON value per non-empty line. */
export function checkJsonLines(text: string): Problem[] {
  const out: Problem[] = [];
  let at = 0;
  for (const line of text.split("\n")) {
    if (line.trim() && out.length < 100) for (const p of checkJson(line)) out.push({ ...p, from: p.from + at, to: p.to + at });
    at += line.length + 1;
  }
  return out;
}

/** 1-based line of an offset. */
export function lineOf(text: string, offset: number): number {
  let n = 1;
  for (let i = 0; i < offset && i < text.length; i++) if (text.charCodeAt(i) === 10) n++;
  return n;
}
