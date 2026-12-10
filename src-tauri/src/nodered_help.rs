//! What a Node-RED node type is, read from the HTML the editor loads for its set
//! (`GET /nodes/<module>/<set>`, `Accept: text/html`): the help shown in the Help sidebar
//! (`<script type="text/html|text/markdown" data-help-name="TYPE">`) as plain text, and the
//! definition passed to `RED.nodes.registerType('TYPE', {…})` (properties with their defaults,
//! inputs, outputs, credentials). The definition is JavaScript, not JSON: it is read by
//! matching brackets, skipping strings, comments and regular expressions, and what cannot be
//! read is left out, never guessed.
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use crate::drivers::nodered::NodeRedHandle;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Prop {
    pub name: String,
    /// The default as written in the JavaScript (`""`, `false`, `[{p:"payload"}]`…), shortened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// The property is the id of a config node of this type (a broker, a server…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TypeInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// `config` nodes are shared by the others (no `z`, no wires).
    pub config: bool,
    /// As written: a number, or an expression when it depends on the node.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<String>,
    pub props: Vec<Prop>,
    /// Credential fields: set in the editor, never in proposals.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<String>,
    /// A module made of a subflow (its properties are the subflow's env).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subflow_module: bool,
}

impl TypeInfo {
    /// The fixed number of outputs, when it does not depend on the node.
    pub fn fixed_outputs(&self) -> Option<usize> {
        if self.props.iter().any(|p| p.name == "outputs") {
            return None;
        }
        self.outputs.as_deref().map_or(Some(0), |o| o.trim().parse().ok())
    }
}

/// Where a node type comes from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRef {
    /// `module/set`, as `GET /nodes/<set>` wants it.
    pub set: String,
    pub module: String,
    pub version: String,
}

/// The types this Node-RED has, and the definitions of the ones asked for.
#[derive(Debug, Default)]
pub struct Catalog {
    pub known: HashSet<String>,
    pub sets: HashMap<String, SetRef>,
    pub info: HashMap<String, TypeInfo>,
}

/// The installed types (enabled sets) and the definitions of `wanted` (each set read once and
/// kept by the handle; a set that cannot be read leaves its types without a definition).
pub async fn catalog(h: &NodeRedHandle, wanted: &HashSet<String>) -> Result<Catalog> {
    let mut c = Catalog::default();
    for s in h.sets().await? {
        if s.get("enabled") == Some(&Value::Bool(false)) {
            continue;
        }
        let r = SetRef { set: s["id"].as_str().unwrap_or("").to_string(), module: s["module"].as_str().unwrap_or("").to_string(), version: s["version"].as_str().unwrap_or("").to_string() };
        for t in s["types"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
            c.known.insert(t.to_string());
            c.sets.insert(t.to_string(), r.clone());
        }
    }
    let mut sets: Vec<&str> = wanted.iter().filter_map(|t| c.sets.get(t)).map(|r| r.set.as_str()).collect();
    sets.sort();
    sets.dedup();
    let mut html = HashMap::new();
    for s in sets {
        match h.node_html(s).await {
            Ok(t) => {
                html.insert(s.to_string(), t);
            }
            Err(e) => log::warn!("Node-RED: HTML del set {s} non letto: {e:#}"),
        }
    }
    for t in wanted {
        if let Some(i) = c.sets.get(t).and_then(|r| html.get(&r.set)).and_then(|h| register_info(h, t)) {
            c.info.insert(t.clone(), i);
        }
    }
    Ok(c)
}

// ------------------------------------------------------------------------ JavaScript scanning

/// For each byte: whether it is code (not inside a string, comment or regular expression).
fn code_mask(s: &str) -> Vec<bool> {
    let b = s.as_bytes();
    let mut mask = vec![true; b.len()];
    let mut i = 0;
    // Last significant code byte, to tell a regex from a division.
    let mut prev: Option<u8> = None;
    let mut prev_word = String::new();
    while i < b.len() {
        let c = b[i];
        match c {
            b'"' | b'\'' | b'`' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != c {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                let end = (i + 1).min(b.len());
                mask[start..end].iter_mut().for_each(|m| *m = false);
                i = end;
                prev = Some(c);
                prev_word.clear();
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let start = i;
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                mask[start..i].iter_mut().for_each(|m| *m = false);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let start = i;
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                let end = (i + 2).min(b.len());
                mask[start..end].iter_mut().for_each(|m| *m = false);
                i = end;
                continue;
            }
            b'/' if prev.is_none_or(|p| b"(,=:[!&|?{};+-*%<>~^".contains(&p)) || matches!(prev_word.as_str(), "return" | "typeof" | "case") => {
                let start = i;
                i += 1;
                let mut class = false;
                while i < b.len() && b[i] != b'\n' {
                    match b[i] {
                        b'\\' => i += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        b'/' if !class => break,
                        _ => {}
                    }
                    i += 1;
                }
                i += 1;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let end = i.min(b.len());
                mask[start..end].iter_mut().for_each(|m| *m = false);
                i = end;
                prev = Some(b'/');
                prev_word.clear();
                continue;
            }
            _ => {}
        }
        if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' {
            if prev.is_some_and(|p| !(p.is_ascii_alphanumeric() || p == b'_' || p == b'$')) {
                prev_word.clear();
            }
            prev_word.push(c as char);
            prev = Some(c);
        } else if !c.is_ascii_whitespace() {
            prev = Some(c);
            prev_word.clear();
        }
        i += 1;
    }
    mask
}

/// Index of the bracket closing the one at `open` (code only).
fn closing(s: &str, mask: &[bool], open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    for i in open..b.len() {
        if !mask[i] {
            continue;
        }
        match b[i] {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `key: value` entries of an object literal (`body` without its braces), values as text.
/// Methods (`label() {…}`) and spreads are skipped.
fn entries(body: &str) -> Vec<(String, String)> {
    let mask = code_mask(body);
    let b = body.as_bytes();
    let mut parts = vec![];
    let (mut depth, mut start) = (0i32, 0usize);
    for i in 0..b.len() {
        if !mask[i] {
            continue;
        }
        match b[i] {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth -= 1,
            b',' if depth == 0 => {
                parts.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push((start, b.len()));
    let mut out = vec![];
    for (s, e) in parts {
        let part = &body[s..e];
        let pmask = &mask[s..e];
        // The first top-level ':' in code.
        let mut d = 0i32;
        let colon = part.bytes().enumerate().find(|&(i, c)| {
            if !pmask[i] {
                return false;
            }
            match c {
                b'{' | b'[' | b'(' => d += 1,
                b'}' | b']' | b')' => d -= 1,
                _ => {}
            }
            c == b':' && d == 0
        });
        let Some((ci, _)) = colon else { continue };
        let key = part[..ci].trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || "_$- ".contains(c)) {
            continue;
        }
        out.push((key, part[ci + 1..].trim().to_string()));
    }
    out
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && (v.starts_with('"') && v.ends_with('"') || v.starts_with('\'') && v.ends_with('\'')) { v[1..v.len() - 1].to_string() } else { v.to_string() }
}

fn short(s: &str, max: usize) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

/// The body of the object passed to `registerType('TYPE', {…})`.
fn register_body<'a>(html: &'a str, ty: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(p) = html[from..].find("registerType(") {
        let at = from + p + "registerType(".len();
        from = at;
        let rest = html[at..].trim_start();
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            continue;
        }
        let Some(end) = rest[1..].find(q) else { continue };
        if rest[1..1 + end] != *ty {
            continue;
        }
        let after = &rest[1 + end + 1..];
        let brace = after.find('{')?;
        if !after[..brace].trim().trim_start_matches(',').trim().is_empty() {
            continue;
        }
        let abs = html.len() - after.len() + brace;
        let mask = code_mask(&html[abs..]);
        let close = closing(&html[abs..], &mask, 0)?;
        return Some(&html[abs + 1..abs + close]);
    }
    None
}

/// The definition of `ty` in the HTML of its set, if it is there and readable.
pub fn register_info(html: &str, ty: &str) -> Option<TypeInfo> {
    let body = register_body(html, ty)?;
    let mut info = TypeInfo::default();
    for (k, v) in entries(body) {
        match k.as_str() {
            "category" => {
                let c = unquote(&v);
                info.config = c == "config";
                info.category = Some(c);
            }
            "inputs" => info.inputs = Some(short(&v, 80)),
            "outputs" => info.outputs = Some(short(&v, 80)),
            "subflowModule" => info.subflow_module = v.trim() == "true",
            "defaults" | "credentials" if v.starts_with('{') && v.ends_with('}') => {
                for (name, def) in entries(&v[1..v.len() - 1]) {
                    if k == "credentials" {
                        info.credentials.push(name);
                        continue;
                    }
                    let mut p = Prop { name, default: None, required: false, config_type: None };
                    if def.starts_with('{') && def.ends_with('}') {
                        for (dk, dv) in entries(&def[1..def.len() - 1]) {
                            match dk.as_str() {
                                "value" => p.default = Some(short(&dv, 200)),
                                "required" => p.required = dv.trim() == "true",
                                "type" => p.config_type = Some(unquote(&dv)),
                                _ => {}
                            }
                        }
                    }
                    info.props.push(p);
                }
            }
            _ => {}
        }
    }
    Some(info)
}

// ------------------------------------------------------------------------------- help as text

/// The help of `ty` as plain text (markdown help is returned as it is).
pub fn help_text(html: &str, ty: &str) -> Option<String> {
    let mut from = 0;
    while let Some(p) = html[from..].find("data-help-name=") {
        let at = from + p;
        from = at + 15;
        let rest = &html[at + 15..];
        let q = rest.chars().next()?;
        let name_end = rest[1..].find(q)?;
        if rest[1..1 + name_end] != *ty {
            continue;
        }
        // The opening tag, to know the kind.
        let tag_start = html[..at].rfind("<script")?;
        let tag_end = at + html[at..].find('>')?;
        let markdown = html[tag_start..tag_end].contains("text/markdown");
        let body_end = tag_end + 1 + html[tag_end + 1..].find("</script>")?;
        let body = &html[tag_end + 1..body_end];
        let text = if markdown { body.trim().to_string() } else { html_to_text(body) };
        return Some(text);
    }
    None
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let tail = &rest[p..];
        let semi = tail.find(';').filter(|&i| i <= 10);
        let decoded = semi.and_then(|i| {
            let ent = &tail[1..i];
            let c = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, i))
        });
        match decoded {
            Some((c, i)) => {
                out.push(c);
                rest = &tail[i + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// HTML help to readable text: headings, paragraphs, lists and definition lists on their own
/// lines, `code` kept, the rest of the markup dropped.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut pre = false;
    let push_text = |out: &mut String, t: &str, pre: bool| {
        let t = decode_entities(t);
        if pre {
            out.push_str(&t);
            return;
        }
        let mut words = t.split_whitespace().peekable();
        if t.starts_with(char::is_whitespace) && !out.ends_with([' ', '\n', '(']) && words.peek().is_some() {
            out.push(' ');
        }
        let mut first = true;
        for w in words {
            if !first {
                out.push(' ');
            }
            out.push_str(w);
            first = false;
        }
        if t.ends_with(char::is_whitespace) && !first {
            out.push(' ');
        }
    };
    let newline = |out: &mut String, n: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        let have = out.chars().rev().take_while(|c| *c == '\n').count();
        if !out.is_empty() {
            for _ in have..n {
                out.push('\n');
            }
        }
    };
    while let Some(lt) = rest.find('<') {
        push_text(&mut out, &rest[..lt], pre);
        let Some(gt) = rest[lt..].find('>') else {
            rest = &rest[lt..];
            break;
        };
        let tag = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        match (name.as_str(), closing) {
            ("h1" | "h2" | "h3" | "h4" | "h5", false) => {
                newline(&mut out, 2);
                out.push_str("## ");
            }
            ("h1" | "h2" | "h3" | "h4" | "h5", true) => newline(&mut out, 1),
            ("p" | "div" | "dl" | "ul" | "ol" | "table", _) => newline(&mut out, if closing { 1 } else { 2 }),
            ("br" | "tr", _) => newline(&mut out, 1),
            ("li", false) => {
                newline(&mut out, 1);
                out.push_str("- ");
            }
            ("dt", false) => {
                newline(&mut out, 1);
                out.push_str("- ");
            }
            ("dd", false) => {
                newline(&mut out, 1);
                out.push_str("    ");
            }
            ("code", _) if !pre => out.push('`'),
            ("pre", false) => {
                newline(&mut out, 1);
                out.push_str("```\n");
                pre = true;
            }
            ("pre", true) => {
                pre = false;
                newline(&mut out, 1);
                out.push_str("```\n");
            }
            ("span", false) if tag.contains("property-type") => out.push_str(" ("),
            ("span", true) if out.ends_with(|c: char| c != ' ') && out.rfind(" (").is_some_and(|i| !out[i..].contains(')')) => out.push(')'),
            ("td" | "th", false) => out.push_str(" | "),
            _ => {}
        }
    }
    push_text(&mut out, rest, pre);
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    let mut text = String::new();
    let mut blank = 0;
    for l in lines {
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        text.push_str(l);
        text.push('\n');
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INJECT: &str = include_str!("../tests/fixtures/nodered/inject.html");
    const MQTT: &str = include_str!("../tests/fixtures/nodered/mqtt.html");

    #[test]
    fn inject_definition() {
        let i = register_info(INJECT, "inject").unwrap();
        assert_eq!(i.category.as_deref(), Some("common"));
        assert_eq!((i.inputs.as_deref(), i.outputs.as_deref()), (Some("0"), Some("1")));
        let names: Vec<&str> = i.props.iter().map(|p| p.name.as_str()).collect();
        for n in ["name", "props", "repeat", "crontab", "once", "onceDelay", "topic"] {
            assert!(names.contains(&n), "{n} in {names:?}");
        }
        // The validate function with a regex full of braces did not break the reading.
        assert_eq!(i.props.iter().find(|p| p.name == "props").unwrap().default.as_deref(), Some(r#"[{p:"payload"},{p:"topic",vt:"str"}]"#));
        assert_eq!(i.fixed_outputs(), Some(1));
        assert!(!i.config);
    }

    #[test]
    fn mqtt_nodes_and_their_broker() {
        let i = register_info(MQTT, "mqtt in").unwrap();
        let broker = i.props.iter().find(|p| p.name == "broker").unwrap();
        assert_eq!((broker.config_type.as_deref(), broker.required), (Some("mqtt-broker"), true));
        assert_eq!(i.props.iter().find(|p| p.name == "datatype").unwrap().default.as_deref(), Some(r#""auto-detect""#));
        let b = register_info(MQTT, "mqtt-broker").unwrap();
        assert!(b.config);
        assert!(b.credentials.contains(&"password".to_string()));
        assert!(register_info(MQTT, "mqtt out").is_some());
        assert!(register_info(MQTT, "mqtt").is_none());
    }

    #[test]
    fn help_as_text() {
        let h = help_text(INJECT, "inject").unwrap();
        assert!(h.starts_with("Injects a message into a flow"), "{h}");
        assert!(h.contains("## Outputs"), "{h}");
        assert!(h.contains("- payload (various)"), "{h}");
        assert!(!h.contains('<'), "{h}");
        assert!(help_text(MQTT, "mqtt out").unwrap().contains("## Inputs"));
        assert!(help_text(INJECT, "nessuno").is_none());
    }

    #[test]
    fn subflow_module_with_markdown_help() {
        let html = r##"<script type="text/javascript">
    RED.nodes.registerType("macchina",{
        subflowModule: true,
        category: "sinlog",
        defaults: {"name":{"value":""},"machineCode":{"value":"","ui":{"type":"input"}},"period":{"value":10}},
        credentials: {},
        inputs:1,
        outputs:3,
        label: function() { return this.name||"Macchina"; },
        oneditsave() { var a = 1 / 2; }
    });
</script>
<script type="text/markdown" data-help-name="macchina"># Funzionamento
Legge la *macchina*.</script>"##;
        let i = register_info(html, "macchina").unwrap();
        assert!(i.subflow_module);
        assert_eq!(i.props.iter().map(|p| (p.name.as_str(), p.default.as_deref().unwrap_or(""))).collect::<Vec<_>>(), vec![("name", r#""""#), ("machineCode", r#""""#), ("period", "10")]);
        assert_eq!(i.fixed_outputs(), Some(3));
        assert_eq!(help_text(html, "macchina").unwrap(), "# Funzionamento\nLegge la *macchina*.");
    }

    #[test]
    fn javascript_scanning() {
        let e = entries(r#"a: "x,y", b: /[{,]/g.test(v), c: function(){ return {d:1, e:2} }, f() { }, 'g': [1,2]"#);
        assert_eq!(e.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c", "g"]);
        assert_eq!(e[3].1, "[1,2]");
        // A division is not a regex.
        let e = entries("a: x / 2, b: 3");
        assert_eq!(e.len(), 2);
        assert_eq!(decode_entities("a &lt;b&gt; &amp; &#39;c&#x27; &foo"), "a <b> & 'c' &foo");
    }
}
