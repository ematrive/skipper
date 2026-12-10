/**
 * Text-level JSON re-indentation: never goes through JSON.parse → stringify, so big
 * integers, "10.50", "1e3" and duplicate keys are kept exactly as written.
 */

export function isJson(text: string): boolean {
  const t = text.trim();
  if (!(t.startsWith("{") || t.startsWith("["))) return false;
  try {
    JSON.parse(t);
    return true;
  } catch {
    return false;
  }
}

/** Re-indents valid JSON text (indent = "" → compact). Returns null if not JSON. */
export function formatJson(text: string, indent = "  "): string | null {
  if (!isJson(text)) return null;
  const t = text.trim();
  let out = "";
  let depth = 0;
  let inStr = false;
  let esc = false;
  const nl = () => (indent ? "\n" + indent.repeat(depth) : "");
  for (let i = 0; i < t.length; i++) {
    const c = t[i];
    if (inStr) {
      out += c;
      if (esc) esc = false;
      else if (c === "\\") esc = true;
      else if (c === '"') inStr = false;
      continue;
    }
    if (c === " " || c === "\t" || c === "\n" || c === "\r") continue;
    if (c === '"') {
      inStr = true;
      out += c;
    } else if (c === "{" || c === "[") {
      // Keep empty containers on one line.
      let j = i + 1;
      while (j < t.length && /\s/.test(t[j])) j++;
      if (t[j] === (c === "{" ? "}" : "]")) {
        out += c + t[j];
        i = j;
        continue;
      }
      depth++;
      out += c + nl();
    } else if (c === "}" || c === "]") {
      depth--;
      out += nl() + c;
    } else if (c === ",") {
      out += "," + nl();
    } else if (c === ":") {
      out += indent ? ": " : ":";
    } else {
      out += c;
    }
  }
  return out;
}
