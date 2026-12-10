//! Read-only check of the SQL an agent sends. A convenience and a trace, not a barrier: the agent
//! has a shell on the server. MySQL / Postgres also run it in a READ ONLY transaction.
use anyhow::{bail, Result};

/// The text without comments and with string / quoted identifier contents blanked, so that
/// keywords and `;` inside them do not count.
pub fn code_only(sql: &str) -> String {
    let b = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'-' && b.get(i + 1) == Some(&b'-') || c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push(' ');
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i += 2;
            out.push(' ');
        } else if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            out.push(q as char);
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' && q != b'`' {
                    i += 2;
                    continue;
                }
                if b[i] == q {
                    if b.get(i + 1) == Some(&q) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.push(q as char);
            i += 1;
        } else {
            // Multi-byte UTF-8 outside strings: copied as is.
            let ch = sql[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Accepts one statement that reads: SELECT, WITH, SHOW, DESCRIBE, EXPLAIN, VALUES, TABLE.
/// Returns the statement without the final `;`.
pub fn check(sql: &str) -> Result<String> {
    let trimmed = sql.trim().trim_end_matches(|c: char| c == ';' || c.is_whitespace()).to_string();
    let code = code_only(&trimmed);
    if code.contains(';') {
        bail!("una sola istruzione per volta");
    }
    let up = code.to_ascii_uppercase();
    let words: Vec<&str> = up.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
    let first = words.first().copied().unwrap_or("");
    if !matches!(first, "SELECT" | "WITH" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "VALUES" | "TABLE") {
        bail!("sono ammesse solo query di lettura (SELECT, WITH, SHOW, DESCRIBE, EXPLAIN): «{first}» non lo è. Le modifiche non si fanno da qui.");
    }
    let has = |seq: &[&str]| words.windows(seq.len()).any(|w| w == seq);
    if has(&["INTO", "OUTFILE"]) || has(&["INTO", "DUMPFILE"]) {
        bail!("INTO OUTFILE / DUMPFILE non è ammesso");
    }
    if has(&["FOR", "UPDATE"]) || has(&["LOCK", "IN", "SHARE", "MODE"]) || has(&["FOR", "SHARE"]) {
        bail!("le letture con blocco (FOR UPDATE, LOCK IN SHARE MODE) non sono ammesse in produzione");
    }
    for f in ["GET_LOCK", "RELEASE_LOCK", "SLEEP", "BENCHMARK", "PG_SLEEP", "LOAD_FILE", "PG_READ_FILE", "PG_TERMINATE_BACKEND", "PG_CANCEL_BACKEND", "NEXTVAL", "SETVAL"] {
        if words.contains(&f) {
            bail!("la funzione {f} non è ammessa");
        }
    }
    // A WITH may end in a data-modifying statement (Postgres), EXPLAIN ANALYZE runs it.
    for w in ["INSERT", "UPDATE", "DELETE", "MERGE", "REPLACE", "TRUNCATE", "DROP", "ALTER", "CREATE", "GRANT", "REVOKE", "CALL", "EXEC", "EXECUTE", "DO", "HANDLER", "LOAD", "SET"] {
        if (first == "WITH" || first == "EXPLAIN") && words.contains(&w) && !(w == "SET" && has(&["CHARACTER", "SET"])) {
            bail!("{w} non è ammesso in una query di lettura");
        }
    }
    Ok(trimmed)
}

/// Same byte length as `sql`, with comments and the contents of strings / quoted identifiers
/// turned into spaces: keyword and `;` positions found here are valid in the original.
pub fn blank(sql: &str) -> String {
    blank_with(sql, false)
}

/// `blank`, keeping the contents of `…` and "…" (identifiers) when `idents`.
fn blank_with(sql: &str, idents: bool) -> String {
    let b = sql.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    let space = |out: &mut Vec<u8>, from: usize, to: usize| out[from..to.min(b.len())].iter_mut().for_each(|c| *c = b' ');
    while i < b.len() {
        let c = b[i];
        if c == b'-' && b.get(i + 1) == Some(&b'-') || c == b'#' {
            let s = i;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            space(&mut out, s, i);
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let s = i;
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i = (i + 2).min(b.len());
            space(&mut out, s, i);
        } else if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            i += 1;
            let s = i;
            while i < b.len() {
                if b[i] == b'\\' && q != b'`' {
                    i += 2;
                    continue;
                }
                if b[i] == q {
                    if b.get(i + 1) == Some(&q) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            if !(idents && q != b'\'') {
                space(&mut out, s, i);
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    // Only ASCII spaces were written over whole runs: still valid UTF-8 except where a run
    // cut a multi-byte char, which cannot happen (runs end at ASCII delimiters or the end).
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// The statements of a script (split on `;` outside strings and comments), trimmed, non-empty.
pub fn split(sql: &str) -> Vec<String> {
    let bl = blank(sql);
    let mut out = vec![];
    let mut start = 0;
    for (i, c) in bl.char_indices() {
        if c == ';' {
            out.push(sql[start..i].to_string());
            start = i + 1;
        }
    }
    out.push(sql[start..].to_string());
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !blank(s).trim().is_empty()).collect()
}

/// A statement the agent may propose: INSERT, UPDATE or DELETE (REPLACE on MySQL); UPDATE and
/// DELETE only with a WHERE. Never DDL, grants, procedures or file access.
pub fn check_write(stmt: &str) -> Result<()> {
    let up = blank(stmt).to_ascii_uppercase();
    let words: Vec<&str> = up.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
    let first = words.first().copied().unwrap_or("");
    if !matches!(first, "INSERT" | "UPDATE" | "DELETE" | "REPLACE") {
        bail!("«{first}» non si può proporre: solo INSERT, UPDATE e DELETE (niente DROP, ALTER, TRUNCATE, CREATE…)");
    }
    if matches!(first, "UPDATE" | "DELETE") && !words.contains(&"WHERE") {
        bail!("{first} senza WHERE non è ammesso: limita le righe con una condizione");
    }
    for w in ["DROP", "ALTER", "TRUNCATE", "CREATE", "GRANT", "REVOKE", "CALL", "EXEC", "EXECUTE", "OUTFILE", "DUMPFILE", "LOAD_FILE", "SLEEP", "BENCHMARK"] {
        if words.contains(&w) {
            bail!("{w} non è ammesso in una modifica proposta");
        }
    }
    Ok(())
}

/// `UPDATE t SET … WHERE w` / `DELETE FROM t WHERE w` on one table: (table, where) for a preview
/// with SELECTs. None for joins, subqueries in the target, ORDER BY / LIMIT and other shapes.
pub fn target(stmt: &str) -> Option<(String, String)> {
    let bl = blank_with(stmt, true);
    let up = bl.to_ascii_uppercase();
    let toks: Vec<(usize, &str)> = up.split_whitespace().map(|t| (t.as_ptr() as usize - up.as_ptr() as usize, t)).collect();
    let (table_at, after_table) = match toks.first()?.1 {
        "UPDATE" => (1, "SET"),
        "DELETE" if toks.get(1)?.1 == "FROM" => (2, "WHERE"),
        _ => return None,
    };
    let (tpos, ttok) = *toks.get(table_at)?;
    if toks.get(table_at + 1)?.1 != after_table || ttok.contains(',') || ttok.contains('(') {
        return None;
    }
    // JOIN, a subquery (second FROM), ORDER BY / LIMIT: too complex to mirror with a SELECT.
    let rest = &up[tpos..].replace(['\n', '\t', '\r'], " ");
    if [" JOIN ", " FROM ", " ORDER BY ", " LIMIT ", "SELECT "].iter().any(|k| rest.contains(k)) {
        return None;
    }
    let w = up.find(" WHERE ")? + 7;
    let table = stmt[tpos..tpos + ttok.len()].to_string();
    Some((table, stmt[w..].trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed() {
        for q in [
            "SELECT * FROM users WHERE id = 1",
            "select 1;",
            "  -- commento\nSELECT 'a;b' AS x",
            "SELECT \"update\" FROM t /* drop */",
            "WITH x AS (SELECT 1) SELECT * FROM x",
            "SHOW TABLES",
            "DESCRIBE users",
            "EXPLAIN SELECT * FROM orders WHERE note = 'delete me'",
            "SELECT CAST(x AS CHAR CHARACTER SET utf8mb4) FROM t",
            "SELECT 'perché' FROM t",
        ] {
            assert!(check(q).is_ok(), "{q}: {:?}", check(q).err());
        }
        assert_eq!(check("SELECT 1 ;  ").unwrap(), "SELECT 1");
    }

    #[test]
    fn writes() {
        assert_eq!(split("UPDATE t SET a = ';' WHERE id = 1; -- x;\nDELETE FROM u WHERE id = 2;"), vec!["UPDATE t SET a = ';' WHERE id = 1", "-- x;\nDELETE FROM u WHERE id = 2"]);
        assert!(check_write("UPDATE ordini SET stato = 'evaso' WHERE id = 1182").is_ok());
        assert!(check_write("INSERT INTO log (msg) VALUES ('drop table')").is_ok());
        assert!(check_write("DELETE FROM jobs").is_err());
        assert!(check_write("UPDATE t SET a = 1").is_err());
        assert!(check_write("DROP TABLE t").is_err());
        assert!(check_write("TRUNCATE jobs").is_err());
        assert!(check_write("SELECT 1").is_err());
        assert_eq!(target("UPDATE ordini SET stato = 'x where' WHERE id = 1182"), Some(("ordini".into(), "id = 1182".into())));
        assert_eq!(target("DELETE FROM `jobs` WHERE queue = 'a' AND attempts > 3"), Some(("`jobs`".into(), "queue = 'a' AND attempts > 3".into())));
        assert_eq!(target("UPDATE a JOIN b ON a.id = b.id SET a.x = 1 WHERE b.y = 2"), None);
        assert_eq!(target("DELETE FROM t WHERE id IN (SELECT id FROM u)"), None);
        assert_eq!(target("UPDATE t SET a = 1 WHERE id > 3 ORDER BY id LIMIT 10"), None);
        assert_eq!(target("INSERT INTO t VALUES (1)"), None);
        assert_eq!(blank("a 'b;c' d").len(), "a 'b;c' d".len());
    }

    #[test]
    fn refused() {
        for q in [
            "UPDATE users SET name = 'x'",
            "DELETE FROM jobs",
            "SELECT 1; DROP TABLE users",
            "SELECT * FROM t INTO OUTFILE '/tmp/x'",
            "SELECT * FROM t FOR UPDATE",
            "SELECT * FROM t LOCK IN SHARE MODE",
            "SELECT SLEEP(100)",
            "SELECT GET_LOCK('a', 10)",
            "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
            "EXPLAIN ANALYZE DELETE FROM t",
            "CALL proc()",
            "SET @a = 1",
            "/* SELECT */ INSERT INTO t VALUES (1)",
            "SELECT nextval('seq')",
        ] {
            assert!(check(q).is_err(), "{q} should be refused");
        }
    }
}
