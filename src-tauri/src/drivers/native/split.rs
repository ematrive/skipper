//! Script splitting for drivers that run one batch / statement per call.

/// SQL Server: batches are separated by a line holding only `GO` (optionally `GO n`, the
/// count is ignored). `GO` inside strings or comments is not a separator.
pub fn mssql_batches(script: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_block_comment = false;
    let mut in_string = false;
    for line in script.split_inclusive('\n') {
        if !in_block_comment && !in_string && is_go_line(line) {
            push_batch(&mut out, &mut cur);
            continue;
        }
        cur.push_str(line);
        scan_state(line, &mut in_string, &mut in_block_comment);
    }
    push_batch(&mut out, &mut cur);
    out
}

fn is_go_line(line: &str) -> bool {
    let t = line.trim();
    let Some(rest) = t.get(..2).filter(|g| g.eq_ignore_ascii_case("go")).map(|_| &t[2..]) else {
        return false;
    };
    let rest = rest.trim();
    rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit())
}

/// Tracks whether a line ends inside a '…' string or a /* … */ comment.
fn scan_state(line: &str, in_string: &mut bool, in_block_comment: &mut bool) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if *in_block_comment {
            if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                *in_block_comment = false;
                i += 1;
            }
        } else if *in_string {
            if b[i] == b'\'' {
                // '' is an escaped quote: stays inside.
                if b.get(i + 1) == Some(&b'\'') {
                    i += 1;
                } else {
                    *in_string = false;
                }
            }
        } else {
            match b[i] {
                b'\'' => *in_string = true,
                b'-' if b.get(i + 1) == Some(&b'-') => return,
                b'/' if b.get(i + 1) == Some(&b'*') => {
                    *in_block_comment = true;
                    i += 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
}

fn push_batch(out: &mut Vec<String>, cur: &mut String) {
    let b = std::mem::take(cur);
    if has_code(&b) {
        out.push(b.trim().to_string());
    }
}

/// False for whitespace/comment-only text.
fn has_code(s: &str) -> bool {
    let mut in_block = false;
    for line in s.lines() {
        let mut rest = line;
        loop {
            if in_block {
                match rest.find("*/") {
                    Some(p) => {
                        in_block = false;
                        rest = &rest[p + 2..];
                    }
                    None => break,
                }
            } else {
                let t = rest.trim_start();
                if t.is_empty() || t.starts_with("--") {
                    break;
                }
                if let Some(r) = t.strip_prefix("/*") {
                    in_block = true;
                    rest = r;
                } else {
                    return true;
                }
            }
        }
    }
    false
}

/// Oracle: one statement per call. Plain SQL ends at `;` (dropped: Oracle rejects it with
/// ORA-00933/00911); PL/SQL (BEGIN, DECLARE, CREATE PROCEDURE/FUNCTION/PACKAGE/TRIGGER/TYPE)
/// keeps its semicolons and ends at a line holding only `/`, or at the end of the script.
pub fn oracle_statements(script: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut st = Lex::default();
    for line in script.split_inclusive('\n') {
        if st.is_plain() && line.trim() == "/" {
            push_stmt(&mut out, &mut cur);
            continue;
        }
        let mut chars = line.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if st.is_plain() && ch == ';' && !is_plsql(&cur) {
                push_stmt(&mut out, &mut cur);
                continue;
            }
            cur.push(ch);
            st.step(ch, &line[i + ch.len_utf8()..], &mut chars, &mut cur);
        }
        st.line_comment = false;
    }
    push_stmt(&mut out, &mut cur);
    out
}

#[derive(Default)]
struct Lex {
    string: bool,
    /// Closing delimiter of a q'X…X' literal.
    q_close: Option<char>,
    ident: bool,
    line_comment: bool,
    block_comment: bool,
}

impl Lex {
    fn is_plain(&self) -> bool {
        !(self.string || self.q_close.is_some() || self.ident || self.line_comment || self.block_comment)
    }

    /// Updates the state after `ch` (already pushed); may consume following chars.
    fn step(&mut self, ch: char, rest: &str, chars: &mut std::iter::Peekable<std::str::CharIndices>, cur: &mut String) {
        let next = rest.chars().next();
        if self.line_comment {
            return;
        }
        if self.block_comment {
            if ch == '*' && next == Some('/') {
                cur.push('/');
                chars.next();
                self.block_comment = false;
            }
        } else if let Some(close) = self.q_close {
            if ch == close && next == Some('\'') {
                cur.push('\'');
                chars.next();
                self.q_close = None;
            }
        } else if self.string {
            if ch == '\'' {
                if next == Some('\'') {
                    cur.push('\'');
                    chars.next();
                } else {
                    self.string = false;
                }
            }
        } else if self.ident {
            if ch == '"' {
                self.ident = false;
            }
        } else {
            match ch {
                '\'' => {
                    // q'[...]', Q'{...}', nq'<...>'
                    let prev = cur[..cur.len() - 1].chars().last();
                    let delim = next.filter(|_| matches!(prev, Some('q' | 'Q')));
                    if let Some(d) = delim.filter(|d| !d.is_whitespace()) {
                        self.q_close = Some(match d {
                            '[' => ']',
                            '{' => '}',
                            '(' => ')',
                            '<' => '>',
                            c => c,
                        });
                        cur.push(d);
                        chars.next();
                    } else {
                        self.string = true;
                    }
                }
                '"' => self.ident = true,
                '-' if next == Some('-') => self.line_comment = true,
                '/' if next == Some('*') => {
                    cur.push('*');
                    chars.next();
                    self.block_comment = true;
                }
                _ => {}
            }
        }
    }
}

/// Leading keywords of the statement (comments skipped), upper case.
fn leading_words(s: &str, n: usize) -> Vec<String> {
    let mut words = vec![];
    let mut rest = s;
    while words.len() < n {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map_or("", |x| x.1);
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map_or("", |x| x.1);
        } else {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            if end == 0 {
                break;
            }
            words.push(rest[..end].to_ascii_uppercase());
            rest = &rest[end..];
        }
    }
    words
}

fn is_plsql(stmt: &str) -> bool {
    let w = leading_words(stmt, 6);
    match w.first().map(String::as_str) {
        Some("BEGIN" | "DECLARE") => true,
        Some("CREATE") => w[1..]
            .iter()
            .find(|x| !matches!(x.as_str(), "OR" | "REPLACE" | "EDITIONABLE" | "NONEDITIONABLE"))
            .is_some_and(|x| matches!(x.as_str(), "PROCEDURE" | "FUNCTION" | "PACKAGE" | "TRIGGER" | "TYPE")),
        _ => false,
    }
}

fn push_stmt(out: &mut Vec<String>, cur: &mut String) {
    let s = std::mem::take(cur);
    if has_code(&s) {
        out.push(s.trim().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_separates_batches() {
        let s = "SELECT 1\nGO\nSELECT 2;\n  go 3 \nSELECT 'GO'\n";
        assert_eq!(mssql_batches(s), vec!["SELECT 1", "SELECT 2;", "SELECT 'GO'"]);
    }

    #[test]
    fn go_inside_strings_and_comments_is_kept() {
        let s = "SELECT 'a\nGO\nb'\n/* x\nGO\n*/ SELECT 2\n-- GO\nGO\n";
        let b = mssql_batches(s);
        assert_eq!(b.len(), 1, "{b:?}");
        assert!(b[0].contains("a\nGO\nb") && b[0].contains("SELECT 2"));
    }

    #[test]
    fn escaped_quotes_and_empty_batches() {
        let s = "SELECT 'it''s'\nGO\n\n-- only a comment\nGO\nGOTO_label:\n";
        assert_eq!(mssql_batches(s), vec!["SELECT 'it''s'", "GOTO_label:"]);
        assert!(mssql_batches("  \n/* nothing */\n").is_empty());
    }
    #[test]
    fn oracle_plain_statements() {
        let s = "SELECT 1 FROM dual;\nINSERT INTO t VALUES ('a;b', q'[x;'y]');  -- c;\nUPDATE t SET \"a;b\" = 1 /* ; */\n";
        assert_eq!(
            oracle_statements(s),
            vec!["SELECT 1 FROM dual", "INSERT INTO t VALUES ('a;b', q'[x;'y]')", "-- c;\nUPDATE t SET \"a;b\" = 1 /* ; */"]
        );
        assert_eq!(oracle_statements("SELECT 1 FROM dual\n/\nSELECT 2 FROM dual"), vec!["SELECT 1 FROM dual", "SELECT 2 FROM dual"]);
        assert!(oracle_statements(" ;\n-- nothing\n;").is_empty());
    }

    #[test]
    fn oracle_plsql_blocks() {
        let s = "BEGIN\n  NULL;\n  x := 'a;/';\nEND;\n/\nCREATE OR REPLACE EDITIONABLE PROCEDURE p AS\nBEGIN\n  NULL;\nEND;\n/\nSELECT 1 FROM dual;\ndeclare v number; begin v := 1; end;";
        assert_eq!(
            oracle_statements(s),
            vec![
                "BEGIN\n  NULL;\n  x := 'a;/';\nEND;",
                "CREATE OR REPLACE EDITIONABLE PROCEDURE p AS\nBEGIN\n  NULL;\nEND;",
                "SELECT 1 FROM dual",
                "declare v number; begin v := 1; end;",
            ]
        );
        // CREATE TABLE is plain SQL.
        assert_eq!(oracle_statements("CREATE TABLE t (a int);\nCREATE INDEX i ON t(a);").len(), 2);
    }
}
