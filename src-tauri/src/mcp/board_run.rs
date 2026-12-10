//! A box of a personal dashboard run in Rust, without the window (the alerts, `board_alerts`):
//! the same steps as `RecipeBox` in `src/features/boards/BoxGrid.tsx` — the calls in order, each
//! result as `callValue`, then the transformation (`recipe_js`). Only what runs on its own there
//! runs here (`autoOk` of `src/lib/recipeRun.ts`): Skipper's hours, GETs of the personal API
//! collection, and tools of http MCP servers that only read and are allowed «Sempre».
use std::collections::HashMap;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::servers::{self, McpServer, SavedCall};
use crate::manager::AppState;

/// The tools of the MCP servers met in a round (server id → tools/list).
#[derive(Default)]
pub struct ToolCache(HashMap<String, Vec<Value>>);

impl ToolCache {
    async fn read_only(&mut self, s: &McpServer, tool: &str) -> Result<bool> {
        if !self.0.contains_key(&s.id) {
            let cfg = servers::config(&s.id).await?;
            let list = super::client::tools(&s.id, &cfg).await.map_err(|e| anyhow!("«{}» non risponde: {e:#}", s.name))?;
            self.0.insert(s.id.clone(), list);
        }
        let t = self.0[&s.id].iter().find(|t| t["name"] == tool).ok_or_else(|| anyhow!("lo strumento {tool} non c'è più in «{}»", s.name))?;
        Ok(t["annotations"]["readOnlyHint"].as_bool() == Some(true))
    }
}

/// What a call gives to the transformation: structured content, else the text as JSON, else the text.
pub fn call_value(structured: Option<Value>, text: &str) -> Value {
    structured.filter(|v| !v.is_null()).unwrap_or_else(|| serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string())))
}

fn server_of<'a>(all: &'a [McpServer], id: &str) -> Result<&'a McpServer> {
    let s = all.iter().find(|s| s.id == id || s.name == id).ok_or_else(|| anyhow!("server MCP non trovato ({id})"))?;
    if !s.enabled {
        bail!("il server MCP «{}» è spento", s.name);
    }
    if s.kind != "http" {
        bail!("«{}» non si chiama dai box (solo server http)", s.name);
    }
    Ok(s)
}

/// Why the box cannot run without the user (a tool that is not a read, or not allowed «Sempre»).
pub async fn can_run_alone(state: &AppState, b: &SavedCall, cache: &mut ToolCache) -> Result<()> {
    let r = b.recipe.as_ref().ok_or_else(|| anyhow!("il box non è una ricetta"))?;
    if b.board.is_empty() {
        bail!("gli avvisi sono solo per i box delle dashboard personali");
    }
    let all = servers::list(&state.store).await;
    for c in &r.calls {
        if c.api.is_some() || c.server == "skipper" {
            continue;
        }
        let s = server_of(&all, &c.server)?;
        match s.perm(&c.tool) {
            "allow" => {}
            "deny" => bail!("lo strumento {} di «{}» è vietato (Servizi MCP → Strumenti → permessi)", c.tool, s.name),
            _ => bail!("lo strumento {} di «{}» è su «Chiedi»: per farlo girare da solo mettilo su «Sempre» (Servizi MCP → Strumenti → permessi)", c.tool, s.name),
        }
        if !cache.read_only(s, &c.tool).await? {
            bail!("lo strumento {} di «{}» non è dichiarato di sola lettura: non può girare da solo", c.tool, s.name);
        }
    }
    Ok(())
}

/// Runs the box: (the calls' results, the transformation's value).
pub async fn run_box(state: &AppState, b: &SavedCall, cache: &mut ToolCache) -> Result<(Value, Value)> {
    can_run_alone(state, b, cache).await?;
    let r = b.recipe.as_ref().expect("checked");
    let all = servers::list(&state.store).await;
    let today = chrono::Local::now().date_naive();
    // In the background the dashboard's variables have their default values.
    let vals = super::boards::list(&state.store).await.iter().find(|x| x.id == b.board).map(|x| super::boards::var_values(x, None)).unwrap_or_default();
    let mut results = vec![];
    for c in &r.calls {
        if let Some(a) = &c.api {
            let (query, path_params) = super::boards::api_with_vars(a, &vals)?;
            let sent = crate::api::strict::run(state, &a.request, a.environment.as_deref(), &query, &path_params).await?;
            results.push(crate::api::strict::box_value(&sent)?);
            continue;
        }
        let args = if c.args.is_null() { json!({}) } else { super::boards::resolve_vars(&crate::api::strict::resolve_dates(&c.args, today), &vals)? };
        if c.server == "skipper" {
            let out = servers::skipper_box_call(state, &c.tool, &args).await?;
            results.push(call_value(None, &out));
            continue;
        }
        let s = server_of(&all, &c.server)?;
        let cfg = servers::config(&s.id).await?;
        let t0 = std::time::Instant::now();
        let out = super::client::call(&s.id, &cfg, &c.tool, args.clone()).await;
        let ms = Some(t0.elapsed().as_millis() as i64);
        match &out {
            Ok(o) => servers::record(&state.store, &s.id, &c.tool, "avviso", &args, !o.is_error, o.is_error.then_some(o.text.as_str()), ms, (!o.is_error).then_some(o.text.as_str())).await,
            Err(e) => servers::record(&state.store, &s.id, &c.tool, "avviso", &args, false, Some(&format!("{e:#}")), ms, None).await,
        }
        let o = out?;
        if o.is_error {
            let t: String = o.text.chars().take(300).collect();
            bail!("{}: {}", c.tool, if t.is_empty() { "errore dello strumento".into() } else { t });
        }
        results.push(call_value(o.structured, &o.text));
    }
    let results = Value::Array(results);
    let value = crate::recipe_js::transform_async(r.transform.clone(), results.clone(), json!(vals)).await?;
    Ok((results, value))
}

/// The box run and its alert's condition: `Some(message)` when it holds (the alert's text when
/// the condition gave no message of its own).
pub async fn run_alert(state: &AppState, b: &SavedCall, cache: &mut ToolCache) -> Result<(Value, Option<String>)> {
    let al = b.alert.as_ref().ok_or_else(|| anyhow!("il box non ha un avviso"))?;
    let (results, value) = run_box(state, b, cache).await?;
    let hit = crate::recipe_js::check_async(al.check.clone(), value.clone(), results).await?;
    Ok((value, hit.map(|m| if m.is_empty() { al.text.clone() } else { m })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_values() {
        assert_eq!(call_value(Some(json!({ "a": 1 })), "x"), json!({ "a": 1 }));
        assert_eq!(call_value(None, "[1,2]"), json!([1, 2]));
        assert_eq!(call_value(Some(Value::Null), "ciao"), json!("ciao"));
    }

    #[tokio::test]
    async fn a_box_runs_without_the_window() {
        use crate::api::{save_items, strict, ApiItem};
        let dir = std::env::temp_dir().join(format!("connector-board-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let state = AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask));
        let port = strict::tests::local_server().await;
        let item = |kind: &str, data: Value| ApiItem { id: String::new(), server_id: strict::COLLECTION.into(), kind: kind.into(), data, updated_at: String::new() };
        let env = save_items(&state.store, vec![item("env", json!({ "name": "Locale", "vars": [{ "key": "base_url", "value": format!("http://127.0.0.1:{port}"), "enabled": true }] }))]).await.unwrap()[0].id.clone();
        let req = save_items(&state.store, vec![item("request", json!({ "name": "echo", "method": "GET", "url": "{{base_url}}/echo", "auth": { "type": "bearer", "token": "{{token}}" } }))]).await.unwrap();
        let req = req.iter().find(|i| i.kind == "request").unwrap().id.clone();
        strict::bind_secret(&state, &env, "token", "127.0.0.1", Some("s3gr3t0-lungo")).await.unwrap();
        let board = super::super::boards::create(&state.store, "Prove").await.unwrap();
        let mk = |calls: Value, check: &str| -> SavedCall {
            serde_json::from_value(json!({ "id": "", "board": board.id, "title": "Eco", "tool": "x", "recipe": { "calls": calls, "transform": "return { value: results[0].got.includes('Bearer') ? 1 : 0, secret: results[0].got }", "render": "kpi" }, "alert": { "text": "Avvisa se risponde", "check": check } })).unwrap()
        };
        let api = json!([{ "api": { "request": req, "environment": env } }]);
        let b = mk(api.clone(), "if (value.value === 1) return 'Risponde'");
        let mut cache = ToolCache::default();
        let (value, hit) = run_alert(&state, &b, &mut cache).await.unwrap();
        assert_eq!(value["value"], 1);
        assert!(!value.to_string().contains("s3gr3t0"), "scrubbed before the transformation: {value}");
        assert_eq!(hit.as_deref(), Some("Risponde"));
        // `true` as the condition: the alert's own text.
        assert_eq!(run_alert(&state, &mk(api.clone(), "return value.value > 0"), &mut cache).await.unwrap().1.as_deref(), Some("Avvisa se risponde"));
        assert_eq!(run_alert(&state, &mk(api, "if (value.value > 5) return 'no'"), &mut cache).await.unwrap().1, None);
        // An MCP server that is not there, or not a board box: not on its own.
        let e = can_run_alone(&state, &mk(json!([{ "server": "jira", "tool": "search" }]), "return 1"), &mut cache).await.unwrap_err().to_string();
        assert!(e.contains("non trovato"), "{e}");
        // Servers: a tool on «Chiedi» or «Mai», a stdio server: not on their own (no network needed to say so).
        let srv = |id: &str, kind: &str, perms: Value| -> McpServer { serde_json::from_value(json!({ "id": id, "name": id, "enabled": true, "kind": kind, "target": "x", "perms": perms })).unwrap() };
        state.store.set_setting("mcp_servers", Some(&vec![srv("jira", "http", json!({ "search": "ask", "drop": "deny" })), srv("loc", "stdio", json!({}))])).await.unwrap();
        for (call, want) in [(json!({ "server": "jira", "tool": "search" }), "«Chiedi»"), (json!({ "server": "jira", "tool": "drop" }), "vietato"), (json!({ "server": "loc", "tool": "x" }), "solo server http")] {
            let e = can_run_alone(&state, &mk(json!([call]), "return 1"), &mut cache).await.unwrap_err().to_string();
            assert!(e.contains(want), "{e}");
        }
        // Saved, checked now: the state follows.
        let all = servers::saved_save(&state.store, b).await.unwrap();
        let (st, _) = super::super::board_alerts::check_now(&state, None, &all[0].id).await.unwrap();
        assert!(st.active && st.message == "Risponde" && st.last_error.is_none(), "{st:?}");
        assert_eq!(super::super::board_alerts::states(&state).await.len(), 1);
        servers::saved_delete(&state.store, &all[0].id).await.unwrap();
        assert!(super::super::board_alerts::states(&state).await.is_empty(), "the state goes with the box");
        let _ = std::fs::remove_dir_all(dir);
    }
}
