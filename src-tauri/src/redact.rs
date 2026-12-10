//! Masks credentials in SQL text before it is stored (query history, its error messages):
//! `IDENTIFIED BY '…'`, `PASSWORD '…'`, `SET PASSWORD … = '…'`, `SOURCE_PASSWORD = '…'`,
//! `REPLACE '…'` (old password in ALTER USER) and `password=…` inside connection strings.
use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

pub const MASK: &str = "••••";

/// A quoted literal: '…' / "…" (with '' or \' escapes), $$…$$, or a literal cut off at the
/// end of the text (error messages often truncate the statement).
const LIT: &str = r#"(?:'(?:[^'\\]|\\.|'')*'|"(?:[^"\\]|\\.|"")*"|\$\$.*?\$\$|'[^']*$)"#;

fn re(prefix: &str) -> Regex {
    Regex::new(&format!(r"(?is)({prefix})({LIT})")).expect("valid redaction regex")
}

static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        // MySQL: IDENTIFIED BY 'x' · IDENTIFIED WITH plugin BY|AS 'x' · IDENTIFIED BY PASSWORD 'hash'
        re(r#"\bIDENTIFIED\s+(?:WITH\s+[\w'"`]+\s+)?(?:BY|AS)\s+(?:PASSWORD\s+)?"#),
        // MySQL: SET PASSWORD [FOR user] = 'x' | PASSWORD('x')
        re(r"\bSET\s+PASSWORD\b[^;=]*?=\s*(?:PASSWORD\s*\(\s*)?"),
        // Postgres: [ENCRYPTED] PASSWORD 'x' · OPTIONS (password 'x') · password = 'x' · PASSWORD('x')
        re(r"\b(?:(?:UN)?ENCRYPTED\s+)?PASSWORD\s*(?:=\s*)?(?:PASSWORD\s*\(\s*)?"),
        // Replication: SOURCE_PASSWORD = 'x', MASTER_PASSWORD = 'x'
        re(r"\b\w+_PASSWORD\s*=\s*"),
    ]
});
static REPLACE_OLD: LazyLock<Regex> = LazyLock::new(|| re(r"\bREPLACE\s+"));
static IDENTIFIED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bIDENTIFIED\b").expect("valid regex"));
static LITERAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("(?s){LIT}")).expect("valid regex"));
static CONNINFO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(\bpassword\s*=\s*)[^\s'";]+"#).expect("valid regex"));

fn mask_literal(lit: &str) -> String {
    let q = lit.chars().next().unwrap_or('\'');
    match q {
        '\'' | '"' => {
            let closed = lit.len() > 1 && lit.ends_with(q);
            format!("{q}{MASK}{}", if closed { q.to_string() } else { String::new() })
        }
        _ => format!("$${MASK}$$"),
    }
}

/// `text` with credentials replaced by `••••` (borrowed when nothing matched).
pub fn redact_secrets(text: &str) -> Cow<'_, str> {
    if !text.to_ascii_lowercase().contains("password") && !IDENTIFIED.is_match(text) {
        return Cow::Borrowed(text);
    }
    // password=… inside connection strings (dblink, CREATE SERVER …).
    let mut out = LITERAL
        .replace_all(text, |c: &Captures| CONNINFO.replace_all(&c[0], format!("${{1}}{MASK}")).into_owned())
        .into_owned();
    for r in RULES.iter() {
        out = r.replace_all(&out, |c: &Captures| format!("{}{}", &c[1], mask_literal(&c[2]))).into_owned();
    }
    if IDENTIFIED.is_match(&out) {
        out = REPLACE_OLD.replace_all(&out, |c: &Captures| format!("{}{}", &c[1], mask_literal(&c[2]))).into_owned();
    }
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out)
    }
}

#[cfg(test)]
mod tests {
    use super::redact_secrets as r;

    #[test]
    fn mysql() {
        assert_eq!(r("CREATE USER 'a'@'%' IDENTIFIED BY 'S3cr3t!'"), "CREATE USER 'a'@'%' IDENTIFIED BY '••••'");
        assert_eq!(r("alter user a identified with caching_sha2_password by \"x y\""), "alter user a identified with caching_sha2_password by \"••••\"");
        assert_eq!(r("ALTER USER a IDENTIFIED BY 'new' REPLACE 'old'"), "ALTER USER a IDENTIFIED BY '••••' REPLACE '••••'");
        assert_eq!(r("ALTER USER a IDENTIFIED WITH mysql_native_password AS '*2470C0C06DEE'"), "ALTER USER a IDENTIFIED WITH mysql_native_password AS '••••'");
        assert_eq!(r("GRANT ALL ON *.* TO a IDENTIFIED BY PASSWORD '*ABC'"), "GRANT ALL ON *.* TO a IDENTIFIED BY PASSWORD '••••'");
        assert_eq!(r("SET PASSWORD FOR 'u'@'h' = 'it''s'"), "SET PASSWORD FOR 'u'@'h' = '••••'");
        assert_eq!(r("SET PASSWORD = PASSWORD('x')"), "SET PASSWORD = PASSWORD('••••')");
        assert_eq!(r("CHANGE REPLICATION SOURCE TO SOURCE_USER='r', SOURCE_PASSWORD='p'"), "CHANGE REPLICATION SOURCE TO SOURCE_USER='r', SOURCE_PASSWORD='••••'");
        assert_eq!(r("ALTER USER a IDENTIFIED BY RANDOM PASSWORD"), "ALTER USER a IDENTIFIED BY RANDOM PASSWORD");
        assert_eq!(r("UPDATE users SET password = '$2y$10$abc' WHERE id = 1"), "UPDATE users SET password = '••••' WHERE id = 1");
        // Escaped quote inside the literal.
        assert_eq!(r(r"CREATE USER a IDENTIFIED BY 'a\'b' ; SELECT 1"), "CREATE USER a IDENTIFIED BY '••••' ; SELECT 1");
    }

    #[test]
    fn postgres() {
        assert_eq!(r("CREATE ROLE app LOGIN PASSWORD 'pw'"), "CREATE ROLE app LOGIN PASSWORD '••••'");
        assert_eq!(r("alter role app with encrypted password 'pw' valid until 'infinity'"), "alter role app with encrypted password '••••' valid until 'infinity'");
        assert_eq!(r("ALTER ROLE app PASSWORD $$p'w$$"), "ALTER ROLE app PASSWORD $$••••$$");
        assert_eq!(r("CREATE USER MAPPING FOR u SERVER s OPTIONS (user 'x', password 'pw')"), "CREATE USER MAPPING FOR u SERVER s OPTIONS (user 'x', password '••••')");
        assert_eq!(
            r("SELECT * FROM dblink('host=10.0.0.1 user=x password=topsecret dbname=d', 'select 1')"),
            "SELECT * FROM dblink('host=10.0.0.1 user=x password=•••• dbname=d', 'select 1')"
        );
        assert_eq!(r("ALTER ROLE app PASSWORD NULL"), "ALTER ROLE app PASSWORD NULL");
    }

    #[test]
    fn errors_and_untouched() {
        // MySQL syntax errors quote the statement and may cut it.
        assert_eq!(r("You have an error in your SQL syntax; near 'IDENTIFIED BY 'secret"), "You have an error in your SQL syntax; near 'IDENTIFIED BY '••••");
        for s in ["SELECT * FROM users WHERE id = 1", "SELECT password_reset_at FROM users", "SELECT 'identified' AS x"] {
            assert!(matches!(r(s), std::borrow::Cow::Borrowed(_)), "{s}");
        }
        assert_eq!(r("SELECT 'IDENTIFIED BY' AS label"), "SELECT 'IDENTIFIED BY' AS label");
    }
}
