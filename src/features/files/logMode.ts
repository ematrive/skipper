/** Highlighting of log files (Laravel, nginx, syslog): levels, dates, stack traces. */
import type { StreamParser } from "@codemirror/language";

const ERROR = /^(?:emergency|alert|critical|crit|error|err|fatal|exception|failed)\b/i;
const WARN = /^(?:warning|warn|notice)\b/i;
const INFO = /^(?:info|debug|trace)\b/i;

export const logMode: StreamParser<{ level: string | null }> = {
  name: "log",
  startState: () => ({ level: null }),
  token(stream, state) {
    if (stream.sol()) {
      state.level = null;
      // Laravel stack trace lines: "#12 /var/www/... " and "[stacktrace]".
      if (stream.match(/^#\d+ /)) return "comment";
      if (stream.match(/^\[(?:stacktrace|previous exception)\]/)) return "comment";
    }
    // [2026-11-07 10:00:00] or 2026-11-07T10:00:00.000Z or "Nov  7 10:00:00".
    if (stream.match(/^\[?\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:Z|[+-]\d{2}:?\d{2})?\]?/)) return "comment";
    if (stream.sol() && stream.match(/^[A-Z][a-z]{2}\s+\d{1,2} \d{2}:\d{2}:\d{2}/)) return "comment";
    // "production.ERROR:" / "local.WARNING:"
    const env = stream.match(/^[a-z]+\.(?=[A-Z]+:)/);
    if (env) return "meta";
    if (stream.match(ERROR)) {
      state.level = "error";
      return "invalid";
    }
    if (stream.match(WARN)) {
      state.level = "warn";
      return "keyword";
    }
    if (stream.match(INFO)) return "atom";
    if (stream.match(/^"(?:[^"\\]|\\.)*"/)) return "string";
    if (stream.match(/^\d+(?:\.\d+)?\b/)) return "number";
    stream.next();
    return null;
  },
};
