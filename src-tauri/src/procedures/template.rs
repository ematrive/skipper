//! Placeholders of the procedure files: `{{ path | filter | filter:arg }}`.
//!
//! - `path`: a param (`email`), a value read by a source or a step (`options.app_url`,
//!   `create.user.id`), `server.name`.
//! - In a command (`Mode::Shell`) every value becomes one quoted word, like `fillParams` of the
//!   «Comandi su più server»: a value can never add options or commands. A list becomes one word
//!   per item.
//! - Anything else between `{{ }}` (`{{.Names}}` of `docker --format`) is plain text.
//! - Filters: `lower`, `upper`, `trim`, `first` (first letter), `nospace`, `ascii` (accents
//!   folded, only letters, digits, `.`, `-`, `_`), `default:X`, `join:SEP`, `json`, and
//!   `arg:--name=`: `--name=<value>` as one word, nothing when the value is empty (a list:
//!   one word per item; a yes/no: `--name` when yes), `url` (escaped for a URL path or query),
//!   `pairs:code,sections` (a `multi` value as `[{"code": …, "sections": […]}]`, for a JSON body),
//!   `or:other.path` (the value at `other.path` when this one is absent or empty; resolved before
//!   the other filters, e.g. `{{env.A|or:env.B|trim}}`).
//! - In a JSON body (`render_value`) a string that is a single `{{…}}` keeps the value's type.
use anyhow::{bail, Result};
use serde_json::Value;

use crate::term::shell_quote;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    /// Values quoted for `sh`.
    Shell,
    /// Values as text (message, stdin, notes).
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Missing {
    Error,
    /// `‹path›` in place of a value not known yet (preview before running).
    Placeholder,
}

struct Expr<'a> {
    path: &'a str,
    filters: Vec<(&'a str, Option<&'a str>)>,
}

/// Splits a template into text and expressions.
fn parse(tpl: &str) -> Result<Vec<Result<&str, Expr<'_>>>> {
    let mut out = Vec::new();
    let mut rest = tpl;
    let mut from = 0;
    while let Some(i) = rest[from..].find("{{") {
        let start = from + i;
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let inner = &after[..end];
        let mut parts = inner.split('|');
        let path = parts.next().unwrap_or("").trim();
        // Only `{{name}}` / `{{a.b|filter}}` is a placeholder: anything else (`{{.Names}}`,
        // `{{json .}}` of docker --format) stays as it is, like in the old Runbook.
        if !is_path(path) {
            from = start + 2;
            continue;
        }
        out.push(Ok(&rest[..start]));
        let mut filters = Vec::new();
        for f in parts {
            let (name, arg) = match f.find(':') {
                Some(i) => (f[..i].trim(), Some(&f[i + 1..])),
                None => (f.trim(), None),
            };
            if !FILTERS.contains(&name) {
                bail!("filtro sconosciuto «{name}» in {{{{{inner}}}}}");
            }
            if matches!(name, "default" | "join" | "arg" | "pairs" | "or") && arg.is_none() {
                bail!("il filtro «{name}» vuole un argomento ({name}:…)");
            }
            let arg = if name == "or" { arg.map(str::trim) } else { arg };
            if name == "or" && !arg.is_some_and(is_path) {
                bail!("il filtro «or» vuole un nome di valore (or:env.CHIAVE) in {{{{{inner}}}}}");
            }
            filters.push((name, arg));
        }
        out.push(Err(Expr { path, filters }));
        rest = &after[end + 2..];
        from = 0;
    }
    out.push(Ok(rest));
    Ok(out)
}

const FILTERS: &[&str] = &["lower", "upper", "trim", "first", "nospace", "ascii", "default", "join", "json", "arg", "url", "pairs", "or"];

/// `name` or `a.b.0.c`: what may stand between `{{ }}` (and after `or:`).
fn is_path(path: &str) -> bool {
    let ident = |s: &str| s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    !path.is_empty() && path.split('.').enumerate().all(|(k, s)| if k == 0 { ident(s) } else { !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') })
}

/// The value of an expression before its filters: its path, or — when that is absent or empty —
/// the path of the first `or:` that has a value.
fn resolve<'a>(e: &Expr, ctx: &'a Value) -> Option<&'a Value> {
    let mut found = lookup(ctx, e.path).filter(|v| !v.is_null());
    for (_, alt) in e.filters.iter().filter(|(n, _)| *n == "or") {
        if found.is_none_or(empty)
            && let Some(v) = alt.and_then(|a| lookup(ctx, a)).filter(|v| !v.is_null())
        {
            found = Some(v);
        }
    }
    found
}

/// The paths a template reads.
pub fn refs(tpl: &str) -> Result<Vec<String>> {
    Ok(parse(tpl)?
        .into_iter()
        .filter_map(|p| p.err())
        .flat_map(|e| std::iter::once(e.path.to_string()).chain(e.filters.iter().filter(|(n, _)| *n == "or").filter_map(|(_, a)| a.map(String::from))).collect::<Vec<_>>())
        .collect())
}

/// The value at `path` (`a.b.0.c`).
pub fn lookup<'a>(ctx: &'a Value, path: &str) -> Option<&'a Value> {
    let mut v = ctx;
    for seg in path.split('.') {
        v = match v {
            Value::Object(m) => m.get(seg)?,
            Value::Array(a) => a.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(v)
}

/// An item of a list as text: a string, or `value[:sub1,sub2]` of an object with value (or code)
/// and sub (or sections).
pub fn item_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(m) => {
            let value = m.get("value").or_else(|| m.get("code")).map(scalar).unwrap_or_default();
            let subs: Vec<String> = m.get("sub").or_else(|| m.get("sections")).and_then(|s| s.as_array()).map(|a| a.iter().map(scalar).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
            if subs.is_empty() {
                value
            } else {
                format!("{value}:{}", subs.join(","))
            }
        }
        other => scalar(other),
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "sì" } else { "no" }.into(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

enum Val {
    Text(String),
    List(Vec<String>),
    Bool(bool),
    /// Already shell words (from `arg`).
    Words(String),
    /// A JSON value (from `pairs`), for a body.
    Json(Value),
}

fn to_val(v: &Value) -> Val {
    match v {
        Value::Array(a) => Val::List(a.iter().map(item_text).collect()),
        Value::Bool(b) => Val::Bool(*b),
        Value::Object(m) if m.contains_key("value") || m.contains_key("code") => Val::Text(item_text(v)),
        Value::Object(_) => Val::Text(v.to_string()),
        other => Val::Text(scalar(other)),
    }
}

pub fn ascii(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            let c = match c {
                'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
                'À' | 'Á' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
                'è' | 'é' | 'ê' | 'ë' => 'e',
                'È' | 'É' | 'Ê' | 'Ë' => 'E',
                'ì' | 'í' | 'î' | 'ï' => 'i',
                'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
                'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
                'Ò' | 'Ó' | 'Ô' | 'Ö' | 'Õ' => 'O',
                'ù' | 'ú' | 'û' | 'ü' => 'u',
                'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
                'ç' => 'c',
                'Ç' => 'C',
                'ñ' => 'n',
                'Ñ' => 'N',
                c => c,
            };
            (c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).then_some(c)
        })
        .collect()
}

/// Percent-encoding of everything but the unreserved characters (RFC 3986).
pub fn url_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `[{"value": "RSX", "sub": ["A"]}]` → `[{"code": "RSX", "sections": ["A"]}]` (names from the arg).
fn pairs(original: Option<&Value>, arg: &str) -> Value {
    let (k, sub) = arg.split_once(',').map(|(a, b)| (a.trim(), b.trim())).unwrap_or((arg.trim(), "sub"));
    let items = original.and_then(|v| v.as_array()).cloned().unwrap_or_default();
    Value::Array(
        items
            .iter()
            .map(|it| {
                let (value, subs) = match it {
                    Value::Object(m) => (
                        m.get("value").or_else(|| m.get("code")).map(scalar).unwrap_or_default(),
                        m.get("sub").or_else(|| m.get("sections")).and_then(|s| s.as_array()).map(|a| a.iter().map(scalar).filter(|s| !s.is_empty()).collect::<Vec<_>>()).unwrap_or_default(),
                    ),
                    other => (scalar(other), vec![]),
                };
                let mut o = serde_json::Map::new();
                o.insert(k.to_string(), Value::String(value));
                o.insert(sub.to_string(), Value::Array(subs.into_iter().map(Value::String).collect()));
                Value::Object(o)
            })
            .collect(),
    )
}

fn map_text(v: Val, f: impl Fn(&str) -> String) -> Val {
    match v {
        Val::Text(s) => Val::Text(f(&s)),
        Val::List(l) => Val::List(l.iter().map(|s| f(s)).collect()),
        other => other,
    }
}

fn apply(v: Val, name: &str, arg: Option<&str>, original: Option<&Value>) -> Val {
    match name {
        "lower" => map_text(v, |s| s.to_lowercase()),
        "upper" => map_text(v, |s| s.to_uppercase()),
        "trim" => map_text(v, |s| s.trim().to_string()),
        "first" => map_text(v, |s| s.trim().chars().next().map(String::from).unwrap_or_default()),
        "nospace" => map_text(v, |s| s.chars().filter(|c| !c.is_whitespace()).collect()),
        "ascii" => map_text(v, ascii),
        "default" => match v {
            Val::Text(s) if s.trim().is_empty() => Val::Text(arg.unwrap_or("").to_string()),
            Val::List(l) if l.is_empty() => Val::Text(arg.unwrap_or("").to_string()),
            other => other,
        },
        "join" => match v {
            Val::List(l) => Val::Text(l.join(arg.unwrap_or(","))),
            other => other,
        },
        "json" => Val::Text(original.map(|o| o.to_string()).unwrap_or_else(|| "null".into())),
        "url" => map_text(v, url_escape),
        "pairs" => Val::Json(pairs(original, arg.unwrap_or(""))),
        "arg" => {
            let p = arg.unwrap_or("");
            Val::Words(match v {
                Val::Text(s) if s.is_empty() => String::new(),
                Val::Text(s) => shell_quote(&format!("{p}{s}")),
                Val::List(l) => l.iter().filter(|s| !s.is_empty()).map(|s| shell_quote(&format!("{p}{s}"))).collect::<Vec<_>>().join(" "),
                Val::Bool(true) => shell_quote(p),
                Val::Bool(false) => String::new(),
                Val::Words(w) => w,
                Val::Json(j) => shell_quote(&format!("{p}{j}")),
            })
        }
        _ => v,
    }
}

fn finish(v: Val, mode: Mode) -> String {
    match (v, mode) {
        (Val::Words(w), _) => w,
        (Val::Text(s), Mode::Shell) => shell_quote(&s),
        (Val::Text(s), Mode::Raw) => s,
        (Val::List(l), Mode::Shell) => l.iter().map(|s| shell_quote(s)).collect::<Vec<_>>().join(" "),
        (Val::List(l), Mode::Raw) => l.join(", "),
        (Val::Bool(b), Mode::Shell) => shell_quote(if b { "true" } else { "false" }),
        (Val::Bool(b), Mode::Raw) => if b { "sì" } else { "no" }.into(),
        (Val::Json(j), Mode::Shell) => shell_quote(&j.to_string()),
        (Val::Json(j), Mode::Raw) => j.to_string(),
    }
}

/// A string of a JSON body: a single `{{…}}` keeps the value's type (text, yes/no, list of
/// texts, the JSON of `pairs`); anything else is text. An absent value is `null`.
fn render_string(tpl: &str, ctx: &Value, missing: Missing) -> Result<Value> {
    let parts = parse(tpl)?;
    let single = parts.len() == 3 && matches!(parts[0], Ok(t) if t.trim().is_empty()) && matches!(parts[2], Ok(t) if t.trim().is_empty());
    if !single {
        return Ok(Value::String(render(tpl, ctx, Mode::Raw, missing)?));
    }
    let Err(e) = &parts[1] else { unreachable!() };
    let found = resolve(e, ctx);
    let val = match found {
        Some(v) => to_val(v),
        None if e.filters.iter().any(|(n, _)| *n == "default" || *n == "pairs") => Val::Text(String::new()),
        None if missing == Missing::Placeholder => return Ok(Value::String(format!("‹{}›", e.path))),
        None if e.filters.is_empty() => return Ok(Value::Null),
        None => bail!("valore mancante: {}", e.path),
    };
    let v = e.filters.iter().fold(val, |v, (n, a)| apply(v, n, *a, found));
    Ok(match v {
        Val::Text(s) | Val::Words(s) => Value::String(s),
        Val::List(l) => Value::Array(l.into_iter().map(Value::String).collect()),
        Val::Bool(b) => Value::Bool(b),
        Val::Json(j) => j,
    })
}

fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

/// A JSON body with its strings rendered; keys whose value comes out empty are left out (an
/// optional field not filled in is not sent).
pub fn render_value(v: &Value, ctx: &Value, missing: Missing) -> Result<Value> {
    Ok(match v {
        Value::String(s) => render_string(s, ctx, missing)?,
        Value::Array(a) => Value::Array(a.iter().map(|x| render_value(x, ctx, missing)).collect::<Result<_>>()?),
        Value::Object(m) => {
            let mut out = serde_json::Map::new();
            for (k, x) in m {
                let r = render_value(x, ctx, missing)?;
                if !empty(&r) || matches!(x, Value::Array(_)) {
                    out.insert(k.clone(), r);
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

pub fn render(tpl: &str, ctx: &Value, mode: Mode, missing: Missing) -> Result<String> {
    let mut out = String::with_capacity(tpl.len());
    for part in parse(tpl)? {
        match part {
            Ok(text) => out.push_str(text),
            Err(e) => {
                let found = resolve(&e, ctx);
                let val = match found {
                    Some(v) => to_val(v),
                    None if e.filters.iter().any(|(n, _)| *n == "default" || *n == "arg") => Val::Text(String::new()),
                    None if missing == Missing::Placeholder => {
                        out.push_str(&format!("‹{}›", e.path));
                        continue;
                    }
                    None => bail!("valore mancante: {}", e.path),
                };
                let v = e.filters.iter().fold(val, |v, (n, a)| apply(v, n, *a, found));
                out.push_str(&finish(v, mode));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> Value {
        json!({
            "nome": "Zoë D'Angelo",
            "email": "z@x.it",
            "vuoto": "",
            "flag": true,
            "off": false,
            "profili": [{"value": "OPX", "sub": ["A", "B"]}, {"value": "ARO", "sub": []}],
            "options": {"auth_mode": "standalone", "lingue": [{"value": "it"}]},
        })
    }

    #[test]
    fn shell_quoting_like_fill_params() {
        let r = render("echo {{nome}}", &ctx(), Mode::Shell, Missing::Error).unwrap();
        assert_eq!(r, "echo 'Zoë D'\\''Angelo'");
        assert_eq!(render("{{ email }}", &ctx(), Mode::Raw, Missing::Error).unwrap(), "z@x.it");
    }

    #[test]
    fn filters() {
        let c = ctx();
        let r = |t: &str| render(t, &c, Mode::Raw, Missing::Error).unwrap();
        assert_eq!(r("{{nome|first|lower}}.{{nome|ascii|lower}}"), "z.zoedangelo");
        assert_eq!(r("{{vuoto|default:it}}"), "it");
        assert_eq!(r("{{manca|default:x}}"), "x");
        assert_eq!(r("{{profili}}"), "OPX:A,B, ARO");
        assert_eq!(r("{{profili|join:;}}"), "OPX:A,B;ARO");
        assert_eq!(r("{{options.lingue.0.value}}"), "it");
        assert_eq!(r("{{flag}}"), "sì");
        assert_eq!(r("{{options|json}}"), c["options"].to_string());
    }

    #[test]
    fn arg_filter() {
        let c = ctx();
        let r = |t: &str| render(t, &c, Mode::Shell, Missing::Error).unwrap();
        assert_eq!(r("x {{profili|arg:--profilo=}}"), "x '--profilo=OPX:A,B' '--profilo=ARO'");
        assert_eq!(r("x {{vuoto|arg:--pin=}}"), "x ");
        assert_eq!(r("x {{manca|arg:--pin=}}"), "x ");
        assert_eq!(r("x {{email|arg:--email=}}"), "x '--email=z@x.it'");
        assert_eq!(r("x {{flag|arg:--op}} {{off|arg:--no}}"), "x '--op' ");
    }

    #[test]
    fn url_and_body() {
        let c = ctx();
        assert_eq!(render("/u/{{nome|url}}", &c, Mode::Raw, Missing::Error).unwrap(), "/u/Zo%C3%AB%20D%27Angelo");
        let body = json!({
            "email": "{{email}}", "op": "{{flag}}", "pin": "{{vuoto}}", "manca": "{{manca}}", "testo": "Ciao {{nome}}",
            "profili": "{{profili|pairs:code,sections}}", "n": 3, "lista": [], "x": {"y": "{{options.auth_mode}}"},
        });
        let r = render_value(&body, &c, Missing::Error).unwrap();
        assert_eq!(
            r,
            json!({
                "email": "z@x.it", "op": true, "testo": "Ciao Zoë D'Angelo", "n": 3, "lista": [], "x": {"y": "standalone"},
                "profili": [{"code": "OPX", "sections": ["A", "B"]}, {"code": "ARO", "sections": []}],
            })
        );
        assert!(render_value(&json!({"a": "{{manca|lower}}"}), &c, Missing::Error).is_err());
        assert_eq!(render_value(&json!({"a": "{{manca|lower}}"}), &c, Missing::Placeholder).unwrap(), json!({"a": "‹manca›"}));
    }

    #[test]
    fn missing_and_errors() {
        assert!(render("{{manca}}", &ctx(), Mode::Raw, Missing::Error).unwrap_err().to_string().contains("manca"));
        assert_eq!(render("a {{passo.id}}", &ctx(), Mode::Shell, Missing::Placeholder).unwrap(), "a ‹passo.id›");
        assert!(render("{{x|boh}}", &ctx(), Mode::Raw, Missing::Error).is_err());
        // Not placeholders: left as they are (docker --format templates).
        assert_eq!(render("docker ps --format '{{.Names}} {{json .}}' {{x", &ctx(), Mode::Shell, Missing::Error).unwrap(), "docker ps --format '{{.Names}} {{json .}}' {{x");
        assert_eq!(render("{{.Names}} {{email}}", &ctx(), Mode::Raw, Missing::Error).unwrap(), "{{.Names}} z@x.it");
        assert_eq!(refs("a {{b.c|lower}} {{d}}").unwrap(), vec!["b.c", "d"]);
        // A value is never rendered again: a «{{» inside it stays as it is.
        assert_eq!(render("{{v}}", &json!({"v": "{{email}}"}), Mode::Raw, Missing::Error).unwrap(), "{{email}}");
    }

    #[test]
    fn or_filter() {
        let c = ctx();
        let r = |t: &str, m| render(t, &c, Mode::Raw, m);
        assert_eq!(r("{{email|or:nome}}", Missing::Error).unwrap(), "z@x.it");
        assert_eq!(r("{{vuoto|or:email}}", Missing::Error).unwrap(), "z@x.it");
        assert_eq!(r("{{manca|or:email|upper}}", Missing::Error).unwrap(), "Z@X.IT");
        assert_eq!(r("{{manca|or:altro|or:options.auth_mode}}", Missing::Error).unwrap(), "standalone");
        // Both empty: the empty value; both absent: missing.
        assert_eq!(r("[{{vuoto|or:manca}}]", Missing::Error).unwrap(), "[]");
        assert!(r("{{manca|or:altro}}", Missing::Error).unwrap_err().to_string().contains("manca"));
        assert_eq!(r("{{manca|or:altro}}", Missing::Placeholder).unwrap(), "‹manca›");
        assert_eq!(r("{{manca|or:altro|default:x}}", Missing::Error).unwrap(), "x");
        assert_eq!(render_value(&json!({"a": "{{manca|or:flag}}"}), &c, Missing::Error).unwrap(), json!({"a": true}));
        assert!(r("{{email|or}}", Missing::Error).is_err());
        assert!(r("{{email|or:a b}}", Missing::Error).is_err());
        assert_eq!(refs("{{env.A|or:env.B|trim}} {{d}}").unwrap(), vec!["env.A", "env.B", "d"]);
    }
}
