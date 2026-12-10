/**
 * File paths in a line of terminal output, for ⌘clic → editor: absolute (`/var/www/x.php`),
 * home (`~/.bashrc`), relative with a folder (`app/Http/Kernel.php`, `./run.sh`) or a bare name
 * with a known extension (`laravel.log`). Optional line: `x.php:123`, `x.php:12:5`,
 * `x.php(45)` (PHP stack traces), `x.php on line 12`. URLs are left to the web-links addon.
 */
export interface PathMatch {
  /** Index in the line of the first character (0-based) and after the last one. */
  start: number;
  end: number;
  path: string;
  line?: number;
}

const SEG = String.raw`[\w.@%+=,~-]+`;
const EXT = String.raw`(?:php|phtml|js|mjs|cjs|ts|tsx|jsx|vue|json|log|env|conf|cnf|ini|ya?ml|toml|xml|html?|css|scss|sql|sh|bash|py|rb|go|rs|java|md|txt|csv|lock|service|timer|sock|pid|out|err)`;
const PATH = String.raw`(?:~|\.{1,2})?/${SEG}(?:/${SEG})*/?|${SEG}(?:/${SEG})+|[\w@%+=,~-][\w.@%+=,~-]*\.${EXT}`;
const RE = new RegExp(String.raw`(?<![\w./~:-])(${PATH})(?:\((\d+)\)|:(\d+)(?::\d+)?| on line (\d+))?`, "g");

export function findPaths(text: string): PathMatch[] {
  const out: PathMatch[] = [];
  for (const m of text.matchAll(RE)) {
    let path = m[1];
    const start = m.index ?? 0;
    // `http://x/y`: the part after the scheme is not a path.
    if (/[a-z]:$/i.test(text.slice(0, start)) || path.startsWith("//")) continue;
    let lineNo = m[2] ?? m[3] ?? m[4];
    let end = start + m[0].length;
    if (!lineNo) {
      // Punctuation that ends a sentence is not part of the path.
      const trimmed = path.replace(/[.,:;]+$/, "");
      end -= path.length - trimmed.length;
      path = trimmed;
    }
    // Something like a path: a letter in it, not just «/», not a date or a fraction.
    if (!/[A-Za-z]/.test(path) || path === "/" || path === "~" || path === "./" || path === "../") continue;
    out.push({ start, end, path, line: lineNo ? Number(lineNo) : undefined });
  }
  return out;
}

/** The path under a column of the line (0-based), if any. */
export function pathAt(text: string, col: number): PathMatch | undefined {
  return findPaths(text).find((p) => col >= p.start && col < p.end);
}
