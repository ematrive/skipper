//! Masks personal data before it reaches an agent (and so the LLM provider). By column / JSON key
//! name, plus e-mail addresses anywhere in text. Aliases (`SELECT email AS x`) escape the name
//! rule: this prevents accidents, it is not a barrier against the agent.
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::drivers::sql::ResultSet;
use crate::model::AgentOptions;

const DOT: &str = "•••";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Secret,
    Email,
    Phone,
    TaxCode,
    Iban,
    Address,
    /// Chosen by hand: no shape.
    Other,
}

/// Words of a name: `codiceFiscale`, `codice_fiscale`, `CodiceFiscale` → codice, fiscale.
fn words(name: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        cur.extend(ch.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Always masked, whatever the settings.
fn secret(w: &[String]) -> bool {
    let joined = w.join("_");
    ["password", "passwd", "pwd", "secret", "token", "apikey", "api_key", "private_key", "otp", "pin"].iter().any(|k| joined == *k || joined.ends_with(&format!("_{k}")) || joined.starts_with(&format!("{k}_")))
        || w.iter().any(|x| matches!(x.as_str(), "password" | "passwd" | "secret" | "token"))
}

/// Kind of personal data a name suggests (automatic rules).
pub fn auto_kind(name: &str) -> Option<Kind> {
    let w = words(name);
    let has = |k: &str| w.iter().any(|x| x == k);
    if secret(&w) {
        return Some(Kind::Secret);
    }
    if has("email") || has("mail") || has("pec") {
        return Some(Kind::Email);
    }
    // Not «cell» (a work cell) nor «mobile» (furniture, in Italian).
    if has("phone") || has("telefono") || has("tel") || has("cellulare") || has("fax") || has("cellphone") || has("smartphone") {
        return Some(Kind::Phone);
    }
    if (has("codice") && has("fiscale")) || has("codicefiscale") || has("cf") || (has("fiscal") && has("code")) || (has("tax") && has("code")) || has("ssn") {
        return Some(Kind::TaxCode);
    }
    if has("iban") {
        return Some(Kind::Iban);
    }
    if (has("address") || has("indirizzo") || has("via") || has("street")) && !has("ip") && !has("mac") && !has("email") {
        return Some(Kind::Address);
    }
    None
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());

static PHONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:(?:\+|00)\d{2}[\s.-]?)?\b(?:3\d{2}|0\d{1,3})[\s.-]?\d{3,4}[\s.-]?\d{3,4}\b").unwrap());
static TAX_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[A-Z]{6}\d{2}[A-Z]\d{2}[A-Z]\d{3}[A-Z]\b").unwrap());
static IBAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[A-Z]{2}\d{2}(?:\s?[A-Z0-9]{4}){3,7}(?:\s?[A-Z0-9]{1,4})?\b").unwrap());

/// Free text written by people (a customer's e-mail): e-mail addresses, phones, tax codes, IBANs.
pub fn free_text(s: &str) -> String {
    let s = EMAIL.replace_all(s, |c: &regex::Captures| mask_email(&c[0]));
    let s = IBAN.replace_all(&s, |c: &regex::Captures| mask_value(Kind::Iban, &c[0]));
    let s = TAX_CODE.replace_all(&s, |c: &regex::Captures| mask_value(Kind::TaxCode, &c[0]));
    PHONE.replace_all(&s, |c: &regex::Captures| mask_value(Kind::Phone, &c[0])).into_owned()
}

/// The masked form of a value: the kind stays recognisable, the data does not.
pub fn mask_value(kind: Kind, v: &str) -> String {
    let v = v.trim();
    if v.is_empty() {
        return String::new();
    }
    let first = |s: &str| s.chars().next().map(|c| c.to_string()).unwrap_or_default();
    match kind {
        Kind::Secret => "••••".into(),
        Kind::Email => EMAIL.replace_all(v, |c: &regex::Captures| mask_email(&c[0])).into_owned(),
        Kind::Phone => {
            let digits: Vec<char> = v.chars().filter(|c| c.is_ascii_digit()).collect();
            let last: String = digits.iter().rev().take(2).rev().collect();
            format!("{}{DOT} {DOT} ••{last}", if v.starts_with('+') { "+" } else { "" })
        }
        Kind::TaxCode | Kind::Iban => {
            let chars: Vec<char> = v.chars().filter(|c| !c.is_whitespace()).collect();
            if chars.len() < 6 {
                return format!("{}{DOT}", first(v));
            }
            let head: String = chars[..3].iter().collect();
            format!("{head}{}{}", "•".repeat(chars.len() - 4), chars[chars.len() - 1])
        }
        Kind::Address => format!("{} {DOT}", v.split_whitespace().next().unwrap_or("")),
        Kind::Other => format!("{}{DOT}", first(v)),
    }
}

fn mask_email(e: &str) -> String {
    let (user, domain) = e.split_once('@').unwrap_or((e, ""));
    let tld = domain.rsplit_once('.').map(|(_, t)| t).unwrap_or("");
    format!("{}{DOT}@{}{DOT}.{tld}", user.chars().next().unwrap_or('•'), domain.chars().next().unwrap_or('•'))
}

/// The rules of a resource.
#[derive(Debug, Clone, Default)]
pub struct Masker {
    auto: bool,
    /// Lowercase `column` or `table.column`.
    columns: Vec<String>,
}

impl Masker {
    pub fn new(o: Option<&AgentOptions>) -> Self {
        let d = AgentOptions::default();
        let o = o.unwrap_or(&d);
        Masker { auto: o.mask_auto, columns: o.mask_columns.iter().map(|c| c.trim().to_lowercase()).filter(|c| !c.is_empty()).collect() }
    }

    /// What to do with a column / key (`table` when known).
    pub fn kind(&self, table: Option<&str>, name: &str) -> Option<Kind> {
        let n = name.to_lowercase();
        let chosen = self.columns.iter().any(|c| match c.split_once('.') {
            Some((t, col)) => col == n && table.is_none_or(|x| x.eq_ignore_ascii_case(t)),
            None => *c == n,
        });
        match auto_kind(name) {
            Some(Kind::Secret) => Some(Kind::Secret),
            Some(k) if self.auto || chosen => Some(k),
            _ if chosen => Some(Kind::Other),
            _ => None,
        }
    }

    /// Free text: e-mail addresses (automatic rules only).
    pub fn text(&self, s: &str) -> String {
        if self.auto && s.contains('@') {
            EMAIL.replace_all(s, |c: &regex::Captures| mask_email(&c[0])).into_owned()
        } else {
            s.to_string()
        }
    }

    pub fn result(&self, table: Option<&str>, rs: &mut ResultSet) {
        let kinds: Vec<Option<Kind>> = rs.columns.iter().map(|c| self.kind(table, &c.name)).collect();
        for row in &mut rs.rows {
            for (i, cell) in row.iter_mut().enumerate() {
                if let Some(v) = cell.as_mut() {
                    *v = match kinds.get(i).copied().flatten() {
                        Some(k) => mask_value(k, v),
                        None => self.json_text(v),
                    };
                }
            }
        }
    }

    /// A string that may hold JSON (payloads): masked by key when it parses, else as text.
    pub fn json_text(&self, s: &str) -> String {
        let t = s.trim_start();
        if (t.starts_with('{') || t.starts_with('[')) && s.len() < 2_000_000
            && let Ok(mut v) = serde_json::from_str::<Value>(s)
        {
            self.json(&mut v);
            return v.to_string();
        }
        self.text(s)
    }

    pub fn json(&self, v: &mut Value) {
        match v {
            Value::Object(m) => {
                for (k, x) in m.iter_mut() {
                    match self.kind(None, k) {
                        Some(kind) if !x.is_object() && !x.is_array() => {
                            let s = match &*x {
                                Value::String(s) => s.clone(),
                                Value::Null => continue,
                                other => other.to_string(),
                            };
                            *x = Value::String(mask_value(kind, &s));
                        }
                        _ => self.json(x),
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.json(x)),
            Value::String(s) => *s = self.json_text(s),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn customer_text() {
        let t = free_text("Buongiorno, sono Mario (mario.rossi@cliente.it, cell. 333 123 4567, tel +39 02 1234567), CF RSSMRA80A01F205X, IBAN IT60 X054 2811 1010 0000 0123 456. L'ordine ORD-2026-1182 del 08/11/2026 16:42 è fermo, macchina M2, errore 500.");
        for gone in ["mario.rossi", "123 4567", "1234567", "RSSMRA80A01F205X", "0000 0123"] {
            assert!(!t.contains(gone), "{gone} in {t}");
        }
        for kept in ["ORD-2026-1182", "08/11/2026 16:42", "M2", "errore 500", "Mario"] {
            assert!(t.contains(kept), "{kept} lost: {t}");
        }
    }
    use crate::drivers::sql::ColumnMeta;

    #[test]
    fn names() {
        assert_eq!(auto_kind("email"), Some(Kind::Email));
        assert_eq!(auto_kind("customerEmail"), Some(Kind::Email));
        assert_eq!(auto_kind("codice_fiscale"), Some(Kind::TaxCode));
        assert_eq!(auto_kind("CodiceFiscale"), Some(Kind::TaxCode));
        assert_eq!(auto_kind("telefono_2"), Some(Kind::Phone));
        assert_eq!(auto_kind("password"), Some(Kind::Secret));
        assert_eq!(auto_kind("remember_token"), Some(Kind::Secret));
        assert_eq!(auto_kind("iban"), Some(Kind::Iban));
        assert_eq!(auto_kind("indirizzo"), Some(Kind::Address));
        assert_eq!(auto_kind("ip_address"), None);
        assert_eq!(auto_kind("email_verified_at"), Some(Kind::Email));
        assert_eq!(auto_kind("name"), None);
        assert_eq!(auto_kind("macchina"), None);
        assert_eq!(auto_kind("cell_id"), None);
        assert_eq!(auto_kind("mobile_phone"), Some(Kind::Phone));
        assert_eq!(auto_kind("tokens_count"), None);
        assert_eq!(auto_kind("access_token"), Some(Kind::Secret));
    }

    #[test]
    fn values() {
        assert_eq!(mask_value(Kind::Email, "mario.rossi@example.it"), "m•••@e•••.it");
        assert_eq!(mask_value(Kind::Phone, "+39 333 1234512"), "+••• ••• ••12");
        assert_eq!(mask_value(Kind::TaxCode, "RSSMRA80A01H501Z"), "RSS••••••••••••Z");
        assert_eq!(mask_value(Kind::Iban, "IT60 X054 2811 1010 0000 0123 456"), "IT6•••••••••••••••••••••••6");
        assert_eq!(mask_value(Kind::Secret, "hunter2"), "••••");
        assert_eq!(mask_value(Kind::Address, "Via Roma 1"), "Via •••");
    }

    #[test]
    fn results_and_json() {
        let m = Masker::new(Some(&AgentOptions { enabled: true, mask_auto: true, mask_columns: vec!["clienti.nome".into()] }));
        let mut rs = ResultSet {
            columns: ["id", "nome", "email", "note", "payload"].iter().map(|n| ColumnMeta { name: n.to_string(), type_name: "TEXT".into() }).collect(),
            rows: vec![vec![Some("1".into()), Some("Mario".into()), Some("m.r@x.it".into()), Some("scrivere a a.b@c.com".into()), Some(r#"{"user":{"email":"a@b.it","password":"x"},"n":1}"#.into())]],
            ..Default::default()
        };
        m.result(Some("clienti"), &mut rs);
        let r = &rs.rows[0];
        assert_eq!(r[0].as_deref(), Some("1"));
        assert_eq!(r[1].as_deref(), Some("M•••"));
        assert_eq!(r[2].as_deref(), Some("m•••@x•••.it"));
        assert_eq!(r[3].as_deref(), Some("scrivere a a•••@c•••.com"));
        assert_eq!(r[4].as_deref(), Some(r#"{"n":1,"user":{"email":"a•••@b•••.it","password":"••••"}}"#));
        // Another table: the table.column rule does not apply.
        let mut rs2 = ResultSet { columns: vec![ColumnMeta { name: "nome".into(), type_name: "TEXT".into() }], rows: vec![vec![Some("Mario".into())]], ..Default::default() };
        m.result(Some("prodotti"), &mut rs2);
        assert_eq!(rs2.rows[0][0].as_deref(), Some("Mario"));
        // Automatic rules off: only secrets and the chosen columns.
        let off = Masker::new(Some(&AgentOptions { enabled: true, mask_auto: false, mask_columns: vec![] }));
        assert_eq!(off.kind(None, "email"), None);
        assert_eq!(off.kind(None, "password"), Some(Kind::Secret));
    }
}
