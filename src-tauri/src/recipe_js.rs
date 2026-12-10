//! The JavaScript of the boxes run in the background (avvisi delle dashboard personali,
//! `mcp::board_alerts`): the recipe's transformation and the alert's condition, in a QuickJS of
//! their own for each run, and for the interface (`recipe_transform`): the body of a
//! function of `results` (and `value` for the condition), whose value goes through JSON. No I/O at
//! all (no std module: no fetch, files or timers), a memory limit and a deadline.
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context as _, Result};
use rquickjs::{CaughtError, Context, Runtime};
use serde_json::Value;

const MEMORY: usize = 32 << 20;
const STACK: usize = 1 << 20;
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// Runs `code` as `new Function(...params, code)(...args)`; its value as JSON (`undefined` → null).
fn run(params: &[&str], code: &str, args: &[&Value], what: &str) -> Result<Value> {
    let rt = Runtime::new().context("motore JavaScript")?;
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(STACK);
    let deadline = Instant::now() + TIMEOUT;
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    let ctx = Context::full(&rt).context("motore JavaScript")?;
    let input = serde_json::to_string(args)?;
    let out: Result<Option<String>, String> = ctx.with(|ctx| {
        let g = ctx.globals();
        let set = |k: &str, v: String| g.set(k, v).map_err(|e| e.to_string());
        set("__c", code.to_string())?;
        set("__a", input)?;
        set("__p", serde_json::to_string(params).unwrap_or_default())?;
        // As in the Worker, a console that writes nowhere.
        let r = ctx.eval::<Option<String>, _>("globalThis.console = { log() {}, info() {}, warn() {}, error() {}, debug() {} }; (() => { const v = new Function(...JSON.parse(__p), __c)(...JSON.parse(__a)); return JSON.stringify(v === undefined ? null : v); })()");
        CaughtError::catch(&ctx, r).map_err(|e| e.to_string())
    });
    match out {
        Ok(s) => Ok(s.map(|s| serde_json::from_str(&s)).transpose()?.unwrap_or(Value::Null)),
        Err(_) if Instant::now() > deadline => Err(anyhow!("{what} non ha finito in {} s", TIMEOUT.as_secs())),
        // "nel" + "la trasformazione": «errore nella trasformazione».
        Err(e) => Err(anyhow!("errore nel{what}: {}", e.trim().trim_start_matches("Error:").trim())),
    }
}

/// The recipe's transformation of the calls' results (empty: the first result).
pub fn transform(code: &str, results: &Value) -> Result<Value> {
    transform_vars(code, results, &Value::Object(Default::default()))
}

/// The same, with the dashboard's variables as `vars` (their default values, in the background).
pub fn transform_vars(code: &str, results: &Value, vars: &Value) -> Result<Value> {
    let code = if code.trim().is_empty() { "return results[0]" } else { code };
    run(&["results", "vars"], code, &[results, vars], "la trasformazione")
}

/// The alert's condition on the box's value: `Some(message)` when it holds (a string; `true`
/// gives an empty message, the alert's own text is used), `None` when all is well.
pub fn check(code: &str, value: &Value, results: &Value) -> Result<Option<String>> {
    let v = run(&["value", "results"], code, &[value, results], "la condizione dell'avviso")?;
    Ok(match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().chars().take(300).collect()),
        Value::Bool(true) => Some(String::new()),
        Value::Number(n) if n.as_f64().is_some_and(|x| x != 0.0) => Some(String::new()),
        Value::Array(_) | Value::Object(_) => Some(String::new()),
        _ => None,
    })
}

/// `transform` off the async threads (QuickJS blocks while it runs).
pub async fn transform_async(code: String, results: Value, vars: Value) -> Result<Value> {
    tokio::task::spawn_blocking(move || transform_vars(&code, &results, &vars)).await?
}

/// The recipe's transformation for the interface (`src/lib/recipe.ts`): the page has no
/// `unsafe-eval` in its CSP, so it runs here, in the same sandbox as the background.
#[tauri::command]
pub async fn recipe_transform(code: String, results: Value, vars: Option<Value>) -> crate::error::CmdResult<Value> {
    Ok(transform_async(code, results, vars.unwrap_or_else(|| Value::Object(Default::default()))).await?)
}

pub async fn check_async(code: String, value: Value, results: Value) -> Result<Option<String>> {
    tokio::task::spawn_blocking(move || check(&code, &value, &results)).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn same_contract_as_the_worker() {
        let r = json!([{ "items": [{ "n": 2 }, { "n": 5 }] }, "testo"]);
        assert_eq!(transform("", &r).unwrap(), r[0]);
        assert_eq!(transform("return { value: results[0].items.reduce((a, x) => a + x.n, 0), label: 'Totale' }", &r).unwrap(), json!({ "value": 7, "label": "Totale" }));
        assert_eq!(transform("return results[1].toUpperCase()", &r).unwrap(), json!("TESTO"));
        assert_eq!(transform("const d = new Date(2026, 0, 2); return { d: d.getDate(), u: undefined }", &r).unwrap(), json!({ "d": 2 }));
        assert_eq!(transform("return undefined", &r).unwrap(), Value::Null);
        assert_eq!(transform_vars("return vars.periodo + ':' + results[1]", &r, &json!({ "periodo": "settimana" })).unwrap(), json!("settimana:testo"));
        assert_eq!(transform("return Object.keys(vars).length", &r).unwrap(), json!(0), "no variables: an empty object");
    }

    #[test]
    fn conditions() {
        let v = json!({ "value": 7 });
        assert_eq!(check("if (value.value < 10) return `Solo ${value.value} ordini`", &v, &json!([])).unwrap().as_deref(), Some("Solo 7 ordini"));
        assert_eq!(check("if (value.value > 10) return 'troppi'", &v, &json!([])).unwrap(), None);
        assert_eq!(check("return value.value > 5", &v, &json!([])).unwrap().as_deref(), Some(""));
        assert_eq!(check("return ''", &v, &json!([])).unwrap(), None);
        assert_eq!(check("return results.length", &v, &json!([1])).unwrap().as_deref(), Some(""));
    }

    #[test]
    fn errors_limits_and_no_io() {
        let e = transform("return results[0].x.y", &json!([{}])).unwrap_err().to_string();
        assert!(e.starts_with("errore nella trasformazione"), "{e}");
        assert!(transform("return (", &json!([])).unwrap_err().to_string().starts_with("errore nella trasformazione"));
        let t0 = Instant::now();
        let e = transform("while (true) {}", &json!([])).unwrap_err().to_string();
        assert!(e.contains("non ha finito"), "{e}");
        assert!(t0.elapsed() < Duration::from_secs(10));
        // A catch does not keep it running.
        assert!(transform("for (;;) { try { while (true) {} } catch (e) {} }", &json!([])).unwrap_err().to_string().contains("non ha finito"));
        assert!(transform("const a = []; for (;;) a.push('x'.repeat(1 << 20)); ", &json!([])).is_err());
        assert!(transform("function f() { return f() } return f()", &json!([])).is_err());
        for g in ["fetch", "XMLHttpRequest", "require", "process", "std", "os", "setTimeout", "WebSocket"] {
            assert_eq!(transform(&format!("return typeof {g}"), &json!([])).unwrap(), json!("undefined"), "{g}");
        }
        assert!(check("throw new Error('no')", &json!(1), &json!([])).unwrap_err().to_string().contains("condizione dell'avviso"));
        // A catastrophic regular expression stops too.
        let t0 = Instant::now();
        assert!(transform("return /^(a+)+$/.test('a'.repeat(40) + 'b')", &json!([])).is_err());
        assert!(t0.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn like_the_browser() {
        assert_eq!(transform("console.log('x'); return 1", &json!([])).unwrap(), json!(1));
        assert_eq!(transform("return [3, 1, 2].sort((a, b) => a - b).map(String)", &json!([])).unwrap(), json!(["1", "2", "3"]));
        assert_eq!(transform("return Object.entries({ a: 1 }).flat().concat([...new Set([1, 1])])", &json!([])).unwrap(), json!(["a", 1, 1]));
        assert_eq!(transform("return (1234.5).toFixed(1) + ' ' + new Date('2026-11-25T10:00:00Z').toISOString().slice(0, 10)", &json!([])).unwrap(), json!("1234.5 2026-11-25"));
    }
}
