//! Secrets of a run (passwords generated or typed) masked in everything that leaves the run:
//! live output, history, report, production log, ntfy. Masking is by value, in the forms a
//! value takes in a shell command or in JSON.
use std::borrow::Cow;

use crate::redact::MASK;
use crate::term::shell_quote;

/// Values shorter than this are not masked (they would hide unrelated text).
const MIN_LEN: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Redactor {
    forms: Vec<String>,
}

impl Redactor {
    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a str>) -> Self {
        let mut forms = Vec::new();
        for s in secrets {
            if s.chars().count() < MIN_LEN {
                continue;
            }
            let json = serde_json::to_string(s).unwrap_or_default();
            for f in [shell_quote(s), json.trim_matches('"').to_string(), s.to_string()] {
                if !forms.contains(&f) {
                    forms.push(f);
                }
            }
        }
        // Longest first: the quoted form is replaced as a whole.
        forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
        Self { forms }
    }

    pub fn is_empty(&self) -> bool {
        self.forms.is_empty()
    }

    pub fn mask<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !self.forms.iter().any(|f| text.contains(f.as_str())) {
            return Cow::Borrowed(text);
        }
        let mut out = text.to_string();
        for f in &self.forms {
            if out.contains(f.as_str()) {
                out = out.replace(f.as_str(), MASK);
            }
        }
        Cow::Owned(out)
    }

    /// Masks every string inside a JSON value.
    pub fn mask_json(&self, v: &serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::String(s) => Value::String(self.mask(s).into_owned()),
            Value::Array(a) => Value::Array(a.iter().map(|x| self.mask_json(x)).collect()),
            Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), self.mask_json(x))).collect()),
            other => other.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_every_form() {
        let r = Redactor::new(["pa'ss\"wd", "abc"]);
        assert_eq!(r.mask("x pa'ss\"wd y"), "x •••• y");
        assert_eq!(r.mask(&format!("echo {}", shell_quote("pa'ss\"wd"))), "echo ••••");
        assert_eq!(r.mask(r#"{"p":"pa'ss\"wd"}"#), r#"{"p":"••••"}"#);
        // Too short to mask.
        assert_eq!(r.mask("abc"), "abc");
        assert!(matches!(r.mask("niente"), Cow::Borrowed(_)));
        let j = r.mask_json(&serde_json::json!({"a": ["pa'ss\"wd!"]}));
        assert_eq!(j, serde_json::json!({"a": ["••••!"]}));
    }
}
