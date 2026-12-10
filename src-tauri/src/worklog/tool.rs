//! «Ore lavorate» as MCP tools of Skipper, for the Claude Code of this Mac («Accesso da Claude
//! Code») and the Assistente's chat: `worklog_hours` gives the hours computed as in the view,
//! `worklog_mark_registered` records the rows Claude registered on the task tracker (another MCP
//! server of the user, e.g. Tracker), so the view does not propose them again and remembers
//! the task of the project. Claude matches the tasks and registers; Skipper only counts.
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

pub const HOURS: &str = "worklog_hours";
pub const MARK: &str = "worklog_mark_registered";
pub const EXCLUDE: &str = "worklog_exclude";
/// All the tools of «Ore lavorate».
pub const NAMES: [&str; 3] = [HOURS, MARK, EXCLUDE];

pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": HOURS,
            "title": "Ore lavorate",
            "description": "Hours the user worked per day and project, reconstructed from their Claude Code sessions (on their development servers and this Mac): \
only working hours (from Skipper's settings), parallel work split, at most the daily maximum, rounded. Each row: project folder, git branch, session titles and last prompts \
(to recognize the task), hours, time range, `rememberedTask` (the task chosen for this project last time) and `key`. `unassignedMinutes`: what is missing to the daily maximum \
(meetings, work without Claude Code): mention it and offer to spread it proportionally. `registered`: rows already registered, do not propose them again. \
To propose time entries for the user's task tracker (another MCP server, e.g. Tracker): find the user's tasks there, match each row (prefer `rememberedTask`), \
show a table (day, task, hours, one-line Italian description) and register ONLY after the user confirms; then call `worklog_mark_registered`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "First day, YYYY-MM-DD (default: today)." },
                    "to": { "type": "string", "description": "Last day, YYYY-MM-DD (default: `from`). At most two months." }
                },
                "required": [],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": MARK,
            "title": "Ore registrate",
            "description": "After registering rows of `worklog_hours` on the task tracker, records them in Skipper: they are not proposed again and the task is remembered for that project. \
Pass the `date` and `key` of each row as given by `worklog_hours`, with the task and the minutes registered.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entries": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "date": { "type": "string" },
                                "key": { "type": "string" },
                                "taskId": { "type": "string" },
                                "taskName": { "type": "string" },
                                "minutes": { "type": "integer" },
                                "description": { "type": "string" }
                            },
                            "required": ["date", "key", "taskId", "minutes"]
                        }
                    }
                },
                "required": ["entries"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
        }),
        json!({
            "name": EXCLUDE,
            "title": "Progetti esclusi dalle ore",
            "description": "The projects never counted in the hours worked (e.g. the user's personal projects): a Skipper setting (Impostazioni → Assistente → Ore lavorate), \
so `worklog_hours`, the dashboard boxes and every later chat leave them out. Use it whenever the user says not to count, consider or propose a project's hours, \
instead of a note or of just remembering it in this chat. Each project is a folder name as in `cwd` of `worklog_hours` (any folder of the path matches, ignoring case) \
or a full path. Returns the whole list; without `add` and `remove` it only reads it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "add": { "type": "array", "items": { "type": "string" }, "description": "Projects to leave out from now on." },
                    "remove": { "type": "array", "items": { "type": "string" }, "description": "Projects to count again." }
                },
                "required": [],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub async fn call(state: &crate::manager::AppState, name: &str, args: &Value) -> Result<String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    match name {
        HOURS => {
            let from = s("from").unwrap_or_else(today);
            let to = s("to").unwrap_or_else(|| from.clone());
            let c = super::collect(state, &from, &to).await?;
            let settings = super::settings(&state.store).await;
            let days: Vec<Value> = c
                .days
                .iter()
                .map(|d| {
                    let rows: Vec<Value> = d
                        .rows
                        .iter()
                        .filter(|r| r.minutes > 0)
                        .map(|r| {
                            let remembered = [format!("{}#{}", r.cwd, r.branch), r.cwd.clone()].iter().find_map(|k| settings.mappings.get(k)).cloned();
                            json!({
                                "key": r.key, "source": r.source, "cwd": r.cwd, "branch": r.branch,
                                "titles": r.titles, "prompts": r.prompts,
                                "minutes": r.minutes, "hours": (r.minutes as f64 / 60.0 * 100.0).round() / 100.0,
                                "from": r.from, "to": r.to,
                                "rememberedTask": remembered,
                                "registered": c.done.iter().any(|x| x.date == d.date && x.key == r.key),
                            })
                        })
                        .collect();
                    json!({ "date": d.date, "rows": rows, "unassignedMinutes": d.unassigned })
                })
                .collect();
            Ok(json!({
                "from": from, "to": to,
                "schedule": settings.schedule,
                "days": days,
                "registered": c.done,
                "sourceErrors": c.errors,
            })
            .to_string())
        }
        MARK => {
            let entries = args.get("entries").and_then(Value::as_array).context("manca «entries»")?;
            let mut done = vec![];
            for e in entries {
                let g = |k: &str| match e.get(k) {
                    Some(Value::String(v)) => v.trim().to_string(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let minutes = e.get("minutes").and_then(Value::as_i64).unwrap_or(0);
                if g("date").is_empty() || g("key").is_empty() || g("taskId").is_empty() || minutes <= 0 {
                    bail!("ogni voce vuole date, key (da worklog_hours), taskId e minutes > 0");
                }
                done.push(super::Done { date: g("date"), key: g("key"), task_id: g("taskId"), task_name: g("taskName"), minutes, description: g("description"), at: chrono::Utc::now().to_rfc3339() });
            }
            // The task is remembered for folder + branch (from the key: source, folder, branch).
            let mut settings = super::settings(&state.store).await;
            for d in &done {
                let parts: Vec<&str> = d.key.split('\u{1f}').collect();
                if let [_, cwd, branch] = parts[..] {
                    settings.mappings.insert(format!("{cwd}#{branch}"), super::TaskRef { id: d.task_id.clone(), name: d.task_name.clone() });
                }
            }
            let n = done.len();
            super::done_add(&state.store, done).await?;
            super::save_settings(&state.store, &settings).await?;
            Ok(format!("{n} righe segnate come registrate in Skipper."))
        }
        EXCLUDE => {
            let list = |k: &str| -> Vec<String> { args.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect()).unwrap_or_default() };
            let (add, remove) = (list("add"), list("remove"));
            let mut settings = super::settings(&state.store).await;
            if !add.is_empty() || !remove.is_empty() {
                settings.excluded.retain(|e| !remove.iter().any(|r| r.eq_ignore_ascii_case(e)));
                for a in add {
                    if !settings.excluded.iter().any(|e| e.eq_ignore_ascii_case(&a)) {
                        settings.excluded.push(a);
                    }
                }
                super::save_settings(&state.store, &settings).await?;
            }
            Ok(json!({ "excluded": settings.excluded, "where": "Impostazioni → Assistente → Ore lavorate" }).to_string())
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mark_remembers_the_task() {
        let dir = std::env::temp_dir().join(format!("connector-worklog-tool-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let state = crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask));
        let key = crate::worklog::compute::key("initech", "/p/shop", "main");
        let out = call(&state, MARK, &json!({ "entries": [{ "date": "2026-11-23", "key": key, "taskId": 42, "taskName": "Carrello", "minutes": 90 }] })).await.unwrap();
        assert!(out.starts_with("1 righe"));
        assert_eq!(crate::worklog::done_list(&state.store).await[0].task_id, "42");
        assert_eq!(crate::worklog::settings(&state.store).await.mappings["/p/shop#main"].name, "Carrello");
        assert!(call(&state, MARK, &json!({ "entries": [{ "date": "2026-11-23", "key": key, "taskId": "", "minutes": 90 }] })).await.is_err());
        // This machine's sessions (none is fine): a valid answer for one day.
        // Projects left out: added once (ignoring case), removed, read.
        call(&state, EXCLUDE, &json!({ "add": ["progetto-x", "blog", "Progetto-X"] })).await.unwrap();
        let v: Value = serde_json::from_str(&call(&state, EXCLUDE, &json!({ "remove": ["BLOG"] })).await.unwrap()).unwrap();
        assert_eq!(v["excluded"], json!(["progetto-x"]));
        assert_eq!(crate::worklog::settings(&state.store).await.excluded, vec!["progetto-x"]);
        let v: Value = serde_json::from_str(&call(&state, HOURS, &json!({ "from": "2026-11-23" })).await.unwrap()).unwrap();
        assert_eq!(v["to"], "2026-11-23");
        assert!(v["days"].is_array());
        let _ = std::fs::remove_dir_all(dir);
    }
}
