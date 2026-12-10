/** Statements that deserve a confirmation on production connections. */
import type { DbKind } from "./api";

const RISKY = /^(DROP|TRUNCATE|ALTER|RENAME|GRANT|REVOKE)\b/i;
const WRITE = /^(DELETE|UPDATE)\b/i;

/** The first risky statement of `sql`, or null. SQL Server and Oracle scripts are also cut at
 *  GO and / lines and before every risky keyword: T-SQL needs no ';' between statements, and
 *  PL/SQL blocks hide DML behind BEGIN. A false positive only costs one more confirmation. */
export function dangerous(sql: string, kind: DbKind): string | null {
  const s = sql.replace(/--.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
  let parts = s.split(";");
  if (kind === "mssql" || kind === "oracle") {
    parts = parts
      .flatMap((p) => p.split(/^\s*(?:GO(?:\s+\d+)?|\/)\s*$/gim))
      .flatMap((p) => p.split(/(?=\b(?:DELETE|UPDATE|DROP|TRUNCATE|ALTER|RENAME|GRANT|REVOKE)\b)/i));
  }
  for (const stmt of parts) {
    const t = stmt.trim().replace(/\s+/g, " ");
    if (RISKY.test(t)) return t;
    if (WRITE.test(t) && !/\bWHERE\b/i.test(t)) return t;
  }
  return null;
}
