/** Text helpers of the Assistente (no Tauri imports: tested by scripts/tests/ai.test.ts). */

/** The body of an answer that is all one fenced block (```sql … ```), else the answer trimmed. */
export function stripFence(s: string): string {
  const t = s.trim();
  const m = /^```[^\n]*\n([\s\S]*?)\n?```$/.exec(t);
  return (m ? m[1] : t).trim();
}

/** The first fenced block of an answer (a resolved file), or null. Keeps the content as it is. */
export function firstFence(s: string): string | null {
  const m = /```[^\n]*\n([\s\S]*?)\n```/.exec(s);
  return m ? m[1] : null;
}

/**
 * A proposed command made safe to type into a terminal without running it: no code fences, no
 * control characters (an ESC could end a bracketed paste, a CR would press Enter), no newline
 * at the end. Inner newlines stay (several commands, pasted).
 */
export function sanitizeForPty(s: string): string {
  return stripFence(s)
    .replace(/\r\n?/g, "\n")
    .replace(/[\x00-\x09\x0b-\x1f\x7f-\x9f]/g, "")
    .replace(/\n+$/, "")
    .replace(/^\n+/, "");
}
