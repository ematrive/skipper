/** Fuzzy search of the palette (⌘K) and of «Affianca»: higher score = better, null = no match. */
/** Subsequence match: every typed character in order; contiguous and word-start hits score more. */
export function fuzzy(text: string, q: string): number | null {
  if (!q) return 0;
  const t = text.toLowerCase();
  let score = 0;
  let ti = 0;
  let prev = -2;
  for (const ch of q.toLowerCase()) {
    if (ch === " ") continue;
    const i = t.indexOf(ch, ti);
    if (i < 0) return null;
    score += i === prev + 1 ? 3 : 1;
    if (i === 0 || /[\s_./\-]/.test(t[i - 1])) score += 2;
    prev = i;
    ti = i + 1;
  }
  return score - t.length * 0.01;
}
