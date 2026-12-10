//! The dashboard tools of the chats. On a server's page in «Servizi MCP» they build that page's
//! dashboard; in the Assistente's general chat they build the personal dashboards (`boards`),
//! with a `board` argument and calls that name their source (an MCP server, Skipper, or a GET of
//! the personal API collection). A box is a recipe (`servers::Recipe`): calls and a JavaScript
//! transformation that Skipper runs again by itself, without Claude, in a sandbox. Every change
//! is told to the interface (`agent-event` of type `assistant`, action `dashboard` or `board-open`).
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use super::servers::{self, Recipe, RecipeCall, SavedCall};
use super::{assistant::AssistantSession, boards, propose, tools, AgentEvent, Host};

pub const NAMES: &[&str] = &["dashboard_boxes", "dashboard_add_box", "dashboard_update_box", "dashboard_remove_box", "dashboard_list", "dashboard_create", "dashboard_rename", "dashboard_delete", "dashboard_set_vars"];
/// The tools of the personal dashboards only (the general chat).
const BOARD_ONLY: &[&str] = &["dashboard_list", "dashboard_create", "dashboard_rename", "dashboard_delete", "dashboard_set_vars"];

const RENDER_HELP: &str = "Shapes the transform returns. `format` (optional) is how numbers are shown: \"hours\" (decimal hours, shown 7:30), \"minutes\" (shown 7:30), \"percent\", \"euro\", \"number\". \
table: array of objects, or {columns, rows}; return raw values (ISO dates, numbers as numbers): Skipper formats them and colours status/priority columns. \
list: [{title, subtitle?, badge? (a status or priority: coloured), meta? (date or short value, on the right), url? (opened on click), group? (items grouped under it), done? (faded)}]. \
kpi: [{label, value (a number when it is one), format?, delta? (percent change, shown ▲/▼), deltaGood? (\"up\" default, \"down\" when lower is better), target? (bar to it, e.g. 8 hours), trend? ([numbers], sparkline), tone? (red|amber|green|blue|gray), hint?}]. \
markdown: a string. \
bar / line: {labels:[…], series:[{name, values:[numbers]}], format?, horizontal? (bar, for long labels such as project or task names; automatic when labels are long), stacked? (bar)} or [{label, value}]. \
donut: [{label, value}] or {items, format}: shares of a whole (hours per project, tasks per status). \
progress: [{label, value, max, format?, tone?}]: e.g. hours logged vs estimated per task. \
timeline: {items:[{label, start, end, group?}]} with times \"HH:MM\" or ISO: blocks of a day, one row per group (e.g. worklog_hours rows: group = project, start/end = from/to). \
status: [{label, status? (UP, DOWN, ok, errore, warning…: coloured like statuses), tone? (red|amber|green|blue|gray, wins over status), value? (short: \"178 ms\", \"99,9%\"), hint?, group?, url?}]: a grid of coloured tiles, best for monitors, servers and services up/down; the user can filter by group and show only the problems. \
Never put coloured emoji (🟢🟠🔴) in values: return raw values and colour them with `table.colors` (table) or `status`/`tone` (status).";

fn recipe_schema(board: bool) -> Value {
    let calls = if board {
        json!({
            "type": "array",
            "description": "1-8 calls, run in order. Each is EITHER an MCP tool: {server: the MCP server's name (as in the chat's MCP servers; only http ones work in boxes) or \"skipper\" for Skipper's `worklog_hours` or `news_read` (the news the user follows, args {category?, sinceHours?, limit?, query?}: \
for a list box return [{title, subtitle: source · time, url, group: category}]), tool, args} \
OR a GET of the user's personal API collection: {api: {request: name or id (see my_api_requests), environment?: name, query?: {param: value}, pathParams?: {name: value}}}. \
In string arguments (and api query/pathParams) {{oggi}}, {{ieri}}, {{lunedi}} (this week's Monday), {{inizio_mese}} become dates YYYY-MM-DD when the box runs, and {{var.name}} the value chosen for a variable of the dashboard (dashboard_set_vars); no other {{…}} in api query/pathParams.",
            "items": { "type": "object", "properties": {
                "server": { "type": "string" }, "tool": { "type": "string" }, "args": { "type": "object" },
                "api": { "type": "object", "properties": { "request": { "type": "string" }, "environment": { "type": "string" }, "query": { "type": "object" }, "pathParams": { "type": "object" } }, "required": ["request"] }
            } }
        })
    } else {
        json!({
            "type": "array",
            "description": "1-8 MCP calls, run in order. `server`: empty for this page's server, \"skipper\" for Skipper's `worklog_hours` (hours worked). In string arguments {{oggi}}, {{ieri}}, {{lunedi}} (this week's Monday), {{inizio_mese}} become dates YYYY-MM-DD when the box runs.",
            "items": { "type": "object", "properties": { "server": { "type": "string" }, "tool": { "type": "string" }, "args": { "type": "object" } }, "required": ["tool"] }
        })
    };
    let actions = if board {
        "Buttons on each row of a table or list box (max 6): [{label (short Italian verb, e.g. \"Fatto\", \"+1h\"), server (the MCP server's name), tool, args: {param: value}, confirm? (default true for tools that change data)}]. In args \"{{campo}}\" takes the value of that column of the row (tables) or field of the item (lists: return the fields you need, they are kept even if not shown), and {{oggi}} etc. become dates. An action whose args have only \"url\" opens that link (no server needed). Replaces the box's actions; [] removes them."
    } else {
        "Buttons on each row of a table or list box (max 6): [{label (short Italian verb, e.g. \"Fatto\", \"+1h\"), tool (of this server), args: {param: value}, confirm? (default true for tools that change data)}]. In args \"{{campo}}\" takes the value of that column of the row (tables) or field of the item (lists: return the fields you need, they are kept even if not shown), and {{oggi}} etc. become dates. An action whose args have only \"url\" opens that link. Example: {label: \"Fatto\", tool: \"update_task\", args: {id: \"{{id}}\", status: \"done\"}}. Replaces the box's actions; [] removes them."
    };
    let mut props = json!({
        "calls": calls,
        "transform": {
            "type": "string",
            "description": "Body of a JavaScript function `(results, vars) => …` (plain JS, no imports, no network, max ~2 s; `vars`: the values chosen for the dashboard's variables, see dashboard_set_vars). `results[i]` is call i's result: for a tool its structuredContent, else its text parsed as JSON, else the text; for an api call the response body parsed as JSON, else its text. Return the data for `render`. Empty: results[0] as is. Be defensive (missing fields, empty lists)."
        },
        "render": { "type": "string", "enum": servers::RENDERS, "description": RENDER_HELP },
        "w": { "type": "integer", "description": "Width 1 small, 2 medium (default), 3 full." },
        "h": { "type": "integer", "description": "Height 1 low, 2 medium (default), 3 tall." },
        "refresh_min": { "type": "integer", "description": "Run again every N minutes while the dashboard is open (0 = by hand). Only for boxes that just read." },
        "actions": { "type": "array", "description": actions, "items": { "type": "object" } },
        "table": {
            "type": "object",
            "description": "For render table (filters also for list and status): how it is shown. zebra (default true), dense (default true), sort {col, dir: 1 ascending | -1 descending}, hidden [column names]. Columns of numbers, dates, booleans, links and status/priority are formatted by Skipper: return raw values. \
Tables, lists and status grids have clickable filters above the rows (the user clicks a value to keep only its rows): filterCols [columns with filter buttons; for list: \"group\", \"badge\"; for status: \"group\"; default: chosen by Skipper among columns with few values], filters {column: [values shown]} to start filtered, noFilters true to hide them. Prefer one table with filterCols over one box per group. \
colors {column: [{op: \"<\"|\"<=\"|\">\"|\">=\"|\"=\"|\"!=\"|\"contains\", value: number or text, tone: red|amber|green|blue|gray}]}: a coloured dot before the value from the first rule that holds; numbers are read also with units (\"99,3%\", \"7 gg\", \"178 ms\"). E.g. uptime: [{op:\"<\",value:98,tone:\"red\"},{op:\"<\",value:99.5,tone:\"amber\"},{op:\">=\",value:99.5,tone:\"green\"}].",
            "properties": {
                "zebra": { "type": "boolean" }, "dense": { "type": "boolean" }, "sort": { "type": "object" }, "hidden": { "type": "array", "items": { "type": "string" } },
                "filterCols": { "type": "array", "items": { "type": "string" } }, "filters": { "type": "object" }, "noFilters": { "type": "boolean" }, "colors": { "type": "object" }
            }
        }
    });
    if board {
        props["alert"] = json!({
            "type": ["object", "null"],
            "description": "«Avvisami se…»: Skipper runs the box every everyMin minutes in the background, also with the dashboard and the window closed (as long as Skipper runs), and tells the user (macOS notification, red dot, ntfy/Google Chat if set) when the condition starts to hold and when it is back to normal. {text: what it watches, Italian, for the user («Avvisa se gli ordini di oggi sono meno di 10»), check: body of a JavaScript function `(value, results) => …` where value is the transform's result: return the Italian message when the user must be told (e.g. `if (value.value < 10) return `Solo ${value.value} ordini oggi``), else nothing; everyMin?: 5-1440 (default 15)}. Only boxes whose MCP tools just read and are allowed «Sempre» can have one (Skipper's hours and API GETs always can). In the background the transform and check run in QuickJS, not a browser: plain JS (no Intl, no DOM; toLocaleString without a locale). null removes it. After saving, Skipper runs it once and tells you the value and whether it holds now.",
            "properties": { "text": { "type": "string" }, "check": { "type": "string" }, "everyMin": { "type": "integer" } }
        });
    }
    props
}

/// The tools: on a server's page (`board` false) or in the general chat (personal dashboards).
pub fn definitions(board: bool) -> Vec<Value> {
    let ui = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    let board_prop = json!({ "type": "string", "description": "The dashboard: its name or id (dashboard_list)." });
    let with_board = |mut props: Value, mut required: Vec<&'static str>| {
        if board {
            props["board"] = board_prop.clone();
            required.insert(0, "board");
        }
        (props, required)
    };
    let mut add = recipe_schema(board);
    add["title"] = json!({ "type": "string", "description": "Short Italian title of the box." });
    let (add, add_req) = with_board(add, vec!["title", "calls", "render"]);
    let mut upd = recipe_schema(board);
    upd["id"] = json!({ "type": "string" });
    upd["title"] = json!({ "type": "string" });
    let (upd, upd_req) = with_board(upd, vec!["id"]);
    let (boxes, boxes_req) = with_board(json!({}), vec![]);
    let (rm, rm_req) = with_board(json!({ "id": { "type": "string" } }), vec!["id"]);
    let whose = if board { "a personal dashboard" } else { "this page's dashboard" };
    let mut out = vec![
        json!({
            "name": "dashboard_boxes",
            "title": "Box della dashboard",
            "description": format!("The boxes of {whose}, in order: id, title, size, and what they do (a recipe, or a tool with its form values)."),
            "inputSchema": { "type": "object", "properties": boxes, "required": boxes_req, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "dashboard_add_box",
            "title": "Aggiungi un box",
            "description": format!("Adds a box to {whose} (at the end). Call the tools (or my_api_call) yourself first to see the shape of their results, then write the recipe."),
            "inputSchema": { "type": "object", "properties": add, "required": add_req, "additionalProperties": false },
            "annotations": ui,
        }),
        json!({
            "name": "dashboard_update_box",
            "title": "Modifica un box",
            "description": "Changes a box: only the fields given (calls/transform/render make it a recipe box).",
            "inputSchema": { "type": "object", "properties": upd, "required": upd_req, "additionalProperties": false },
            "annotations": ui,
        }),
        json!({
            "name": "dashboard_remove_box",
            "title": "Togli un box",
            "description": "Removes a box from the dashboard (nothing changes on the services it reads).",
            "inputSchema": { "type": "object", "properties": rm, "required": rm_req, "additionalProperties": false },
            "annotations": ui,
        }),
    ];
    if board {
        let name = json!({ "type": "string", "description": "Short Italian name (max 40 characters), e.g. «Vendite», «Supporto clienti»." });
        out.extend([
            json!({
                "name": "dashboard_list",
                "title": "Dashboard personali",
                "description": "The user's personal dashboards (Skipper → Dashboard, after «Monitoraggio», which is fixed): id, name, number of boxes.",
                "inputSchema": { "type": "object", "properties": {}, "required": [], "additionalProperties": false },
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
            }),
            json!({
                "name": "dashboard_create",
                "title": "Crea una dashboard",
                "description": "Creates an empty personal dashboard and shows it to the user; then add boxes with dashboard_add_box.",
                "inputSchema": { "type": "object", "properties": { "name": name }, "required": ["name"], "additionalProperties": false },
                "annotations": ui,
            }),
            json!({
                "name": "dashboard_rename",
                "title": "Rinomina una dashboard",
                "description": "Renames a personal dashboard.",
                "inputSchema": { "type": "object", "properties": { "board": board_prop, "name": name }, "required": ["board", "name"], "additionalProperties": false },
                "annotations": ui,
            }),
            json!({
                "name": "dashboard_set_vars",
                "title": "Variabili di una dashboard",
                "description": "Sets the variables of a personal dashboard (replaces the list; [] removes them): selectors at its top the user switches on the fly («Periodo: oggi / settimana / mese», «Cliente», «Gruppo»), and every box using them runs again. \
In a recipe use {{var.name}} inside string arguments of tools and in api query/pathParams, and `vars.name` in the transform (`vars` is its second parameter, next to `results`). Values come only from the options (never free text). Alerts in the background use the default value. Add the variables first, then the boxes that use them.",
                "inputSchema": { "type": "object", "properties": {
                    "board": board_prop,
                    "vars": { "type": "array", "description": "Up to 6.", "items": { "type": "object", "properties": {
                        "name": { "type": "string", "description": "a-z0-9_, as used in {{var.name}}." },
                        "label": { "type": "string", "description": "Short Italian label shown to the user." },
                        "options": { "type": "array", "description": "2-30 choices: {value (what the recipes get), label? (what the user sees)}.", "items": { "type": "object", "properties": { "value": { "type": "string" }, "label": { "type": "string" } }, "required": ["value"] } },
                        "default": { "type": "string", "description": "One of the values." }
                    }, "required": ["name", "label", "options", "default"] } }
                }, "required": ["board", "vars"], "additionalProperties": false },
                "annotations": ui,
            }),
            json!({
                "name": "dashboard_delete",
                "title": "Elimina una dashboard",
                "description": "Deletes a personal dashboard with all its boxes, after the user confirms in Skipper.",
                "inputSchema": { "type": "object", "properties": { "board": board_prop, "reason": { "type": "string", "description": "Why, in Italian: the user reads it." } }, "required": ["board"], "additionalProperties": false },
                "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false },
            }),
        ]);
    }
    out
}

pub fn instructions(server: &str) -> String {
    format!(
        " This chat is on the page of the MCP server «{server}» in Skipper («Servizi MCP»), next to its dashboard. Answer questions about that service with its tools. \
When the user wants something to keep or see every day (\"mettilo in dashboard\", \"crea un box / una tabella / un grafico / un elenco\", \"fammi vedere sempre…\"), \
build a box with `dashboard_add_box`: first call the tools yourself to see their results, then write a recipe whose `transform` turns them into the `render` shape; \
the box is then refreshed by Skipper without you. To change or remove boxes use `dashboard_boxes`, `dashboard_update_box`, `dashboard_remove_box`. \
For hours worked use Skipper's `worklog_hours` (in a recipe: server \"skipper\"). If the user reports a broken box, read it with `dashboard_boxes` and fix its recipe."
    )
}

/// The general chat's part about the personal dashboards and the personal API collection.
pub fn board_instructions() -> &'static str {
    "\n     - Personal dashboards: the user can keep several dashboards in Skipper (Dashboard → pills after «Monitoraggio»), built only by you. When they ask for one («fammi una dashboard…», «aggiungi un grafico di…», «tienimi sotto controllo…»): dashboard_list / dashboard_create, then dashboard_add_box with `board`. \
First call the sources yourself to see their data: the user's MCP servers (only http ones can feed a box; stdio/SSE servers work only in this chat), Skipper's `worklog_hours` and `news_read` (the news of the categories the user follows in Notizie), and the personal API collection (my_api_requests, my_api_call). \
Then write a recipe whose `transform` shapes the results for `render`; Skipper re-runs it without you (only reads run on their own). One box may mix sources. Fix a broken box by reading it with dashboard_boxes. \
Boxes are interactive: tables, lists and status grids have clickable filters on their rows (`table.filterCols`, `table.filters`), table cells can be coloured by rules (`table.colors`), and the user can ask you about one row (the message then carries the row). For many items that are up or down (monitors, servers, services) use render `status`. \
When the user wants to switch something on the fly for the whole dashboard (period, customer, group, environment), add variables with dashboard_set_vars and use them in the boxes as {{var.name}} / vars.name instead of one box per value. \
When the user wants to be told («avvisami se…», «fammi sapere quando…», «tienimi d'occhio…»), put an `alert` on the box (dashboard_add_box / dashboard_update_box): it runs in the background even with the dashboard closed; a box made just for an alert can be small (w 1, h 1, render kpi).\n\
     - Personal API collection («Questo Mac → API»): to read a web service or portal, save a GET with my_api_save (URL with {{base_url}}-style variables of an environment, auth with {{variables}}), the environment with my_api_env_save, then test it with my_api_call. \
NEVER ask for, accept or write tokens, passwords or API keys in the chat: declare the variable as secret and call my_api_secret_ask, the user types it in Skipper and binds it to the host it may be sent to. For a portal with an OAuth login set `oauth` on the environment (my_api_env_save), use {{oauth_token}} in the request and call my_api_secret_ask with oauth: true. The first call to a new host asks the user's permission. If the user pastes a secret in the chat, tell them to revoke it and use the dialog. Only GET requests: anything that changes data goes through the service's own MCP tools or propose_api."
}

fn emit<H: Host>(host: &H, a: &AssistantSession, board: Option<&str>, open: bool) {
    let action = match board {
        Some(b) => json!({ "kind": if open { "board-open" } else { "dashboard" }, "board": b }),
        None => json!({ "kind": "dashboard" }),
    };
    host.emit(&AgentEvent::Assistant { chat: a.id.clone(), action });
}

fn recipe_from(args: &Value, old: Option<&Recipe>) -> Result<Option<Recipe>> {
    if args.get("calls").is_none() && args.get("transform").is_none() && args.get("render").is_none() {
        return Ok(None);
    }
    let calls: Vec<RecipeCall> = match args.get("calls") {
        Some(c) => serde_json::from_value(c.clone()).context("«calls» non valide")?,
        None => old.map(|r| r.calls.clone()).ok_or_else(|| anyhow!("servono le chiamate («calls»)"))?,
    };
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(Some(Recipe {
        calls,
        transform: s("transform").or_else(|| old.map(|r| r.transform.clone())).unwrap_or_default(),
        render: s("render").or_else(|| old.map(|r| r.render.clone())).ok_or_else(|| anyhow!("serve «render»"))?,
    }))
}

/// `alert` of the arguments: absent (None), null (remove it) or a new alert.
fn alert_from(args: &Value) -> Result<Option<Option<servers::BoxAlert>>> {
    match args.get("alert") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => {
            let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let mut al = servers::BoxAlert { text: s("text"), check: s("check"), every_min: v.get("everyMin").and_then(Value::as_u64).unwrap_or(15) as u32, enabled: true };
            al.check()?;
            Ok(Some(Some(al)))
        }
    }
}

/// A box with an alert must run without the user; once saved, it runs once and Claude is told how it went.
async fn alert_ready<H: Host>(host: &H, c: &SavedCall) -> Result<()> {
    if c.alert.is_some() {
        super::board_run::can_run_alone(host.state(), c, &mut Default::default()).await.map_err(|e| anyhow!("avviso non possibile: {e:#}"))?;
    }
    Ok(())
}

async fn alert_tried<H: Host>(host: &H, id: &str) -> String {
    // A new alert starts from nothing (no «tornato a posto» of the old one).
    super::board_alerts::forget(host.state(), id).await;
    match super::board_alerts::check_now(host.state(), host.app_handle().as_ref(), id).await {
        Ok((st, value)) if st.last_error.is_none() => {
            let v: String = value.to_string().chars().take(600).collect();
            if st.active {
                format!(" Avviso provato: la condizione è VERA adesso («{}»), l'utente è stato avvisato. Valore: {v}", st.message)
            } else {
                format!(" Avviso provato: adesso la condizione è falsa (nessun avviso). Valore: {v}")
            }
        }
        Ok((st, _)) => format!(" ATTENZIONE: la prova dell'avviso è fallita: {}. Correggi il box o l'avviso.", st.last_error.unwrap_or_default()),
        Err(e) => format!(" ATTENZIONE: la prova dell'avviso è fallita: {e:#}."),
    }
}

fn size(v: Option<&Value>, def: u8) -> u8 {
    v.and_then(Value::as_u64).map(|n| n.clamp(1, 3) as u8).unwrap_or(def)
}

/// The first call's tool (or request), the box's `tool` as ⌘K shows it.
fn first_tool(r: &Recipe) -> String {
    r.calls.first().map(|c| c.api.as_ref().map(|a| format!("api:{}", a.request)).unwrap_or_else(|| c.tool.clone())).unwrap_or_default()
}

/// The `table` options the chat sends: filters and colour rules well formed (the rest is free).
fn table_check(args: &Value) -> Result<()> {
    let Some(t) = args.get("table").filter(|t| !t.is_null()) else { return Ok(()) };
    let t = t.as_object().ok_or_else(|| anyhow!("«table» è un oggetto"))?;
    for k in ["filterCols", "hidden"] {
        if let Some(v) = t.get(k).filter(|v| !v.is_null())
            && !v.as_array().is_some_and(|a| a.iter().all(Value::is_string))
        {
            bail!("table.{k}: serve un elenco di nomi di colonna");
        }
    }
    if let Some(f) = t.get("filters").filter(|v| !v.is_null()) {
        let ok = f.as_object().is_some_and(|o| o.values().all(|v| v.as_array().is_some_and(|a| a.iter().all(Value::is_string))));
        if !ok {
            bail!("table.filters: serve {{colonna: [valori come testo]}}");
        }
    }
    if let Some(c) = t.get("colors").filter(|v| !v.is_null()) {
        let c = c.as_object().ok_or_else(|| anyhow!("table.colors: serve {{colonna: [regole]}}"))?;
        for (col, rules) in c {
            let rules = rules.as_array().ok_or_else(|| anyhow!("table.colors.{col}: serve un elenco di regole"))?;
            for r in rules {
                let op = r.get("op").and_then(Value::as_str).unwrap_or("");
                if !["<", "<=", ">", ">=", "=", "!=", "contains"].contains(&op) {
                    bail!("table.colors.{col}: op «{op}» non previsto (<, <=, >, >=, =, !=, contains)");
                }
                if !r.get("value").is_some_and(|v| v.is_number() || v.is_string()) {
                    bail!("table.colors.{col}: ogni regola vuole «value» (numero o testo)");
                }
                let tone = r.get("tone").and_then(Value::as_str).unwrap_or("");
                if !["red", "amber", "green", "blue", "gray"].contains(&tone) {
                    bail!("table.colors.{col}: tone «{tone}» non previsto (red, amber, green, blue, gray)");
                }
            }
        }
    }
    Ok(())
}

/// Changes of `dashboard_update_box` that do not depend on the page or dashboard.
fn apply_update(c: &mut SavedCall, args: &Value, recipe: Option<Recipe>) -> Result<()> {
    table_check(args)?;
    if let Some(t) = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
        c.title = t.to_string();
    }
    if let Some(r) = recipe {
        c.view = r.render.clone();
        c.tool = first_tool(&r);
        c.recipe = Some(r);
    }
    c.w = size(args.get("w"), c.w);
    c.h = size(args.get("h"), c.h);
    // A size from the chat takes the place of one dragged by the user.
    if args.get("w").is_some() {
        c.gw = None;
    }
    if args.get("h").is_some() {
        c.gh = None;
    }
    if let Some(m) = args.get("refresh_min").and_then(Value::as_u64) {
        c.refresh_min = m as u32;
    }
    if let Some(a) = args.get("actions") {
        c.actions = if a.as_array().is_some_and(|x| x.is_empty()) { Value::Null } else { a.clone() };
    }
    if let Ok(Some(al)) = alert_from(args) {
        c.alert = al;
    }
    // Table options: merged, so «nascondi la colonna id» keeps the order chosen.
    if let Some(t) = args.get("table").and_then(Value::as_object) {
        let mut cur = c.table.as_object().cloned().unwrap_or_default();
        cur.extend(t.clone());
        c.table = Value::Object(cur);
    }
    Ok(())
}

fn new_box(args: &Value, recipe: Recipe, server_id: String, board: String) -> Result<SavedCall> {
    let title = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| anyhow!("manca il titolo"))?;
    table_check(args)?;
    Ok(SavedCall {
        id: String::new(),
        server_id,
        board,
        title: title.to_string(),
        tool: first_tool(&recipe),
        values: Default::default(),
        view: recipe.render.clone(),
        w: size(args.get("w"), 2),
        h: size(args.get("h"), 2),
        gw: None,
        gh: None,
        refresh_min: args.get("refresh_min").and_then(Value::as_u64).unwrap_or(0) as u32,
        recipe: Some(recipe),
        table: args.get("table").filter(|t| t.is_object()).cloned().unwrap_or(Value::Null),
        actions: args.get("actions").cloned().unwrap_or(Value::Null),
        alert: alert_from(args)?.flatten(),
    })
}

pub async fn call<H: Host>(host: &H, a: &AssistantSession, name: &str, args: &Value) -> Result<tools::Output> {
    let Some(server) = a.dashboard() else { return board_call(host, a, name, args).await };
    if BOARD_ONLY.contains(&name) {
        bail!("le dashboard personali si gestiscono dalla chat dell'Assistente, non da quella di un servizio MCP");
    }
    let store = &host.state().store;
    let mine = |all: Vec<SavedCall>| all.into_iter().filter(|c| c.server_id == server && c.board.is_empty()).collect::<Vec<_>>();
    let out = |t: String| tools::Output { text: t, rows: None };
    match name {
        "dashboard_boxes" => {
            let v: Vec<Value> = mine(servers::saved_list(store).await)
                .into_iter()
                .map(|c| json!({ "id": c.id, "title": c.title, "w": c.w, "h": c.h, "refreshMin": c.refresh_min, "recipe": c.recipe, "table": c.table, "actions": c.actions, "tool": if c.recipe.is_some() { Value::Null } else { json!(c.tool) }, "values": if c.recipe.is_some() { Value::Null } else { json!(c.values) } }))
                .collect();
            Ok(out(json!({ "boxes": v }).to_string()))
        }
        "dashboard_add_box" => {
            let recipe = recipe_from(args, None)?.ok_or_else(|| anyhow!("servono calls e render"))?;
            let c = new_box(args, recipe, server.clone(), String::new())?;
            let title = c.title.clone();
            let all = servers::saved_save(store, c).await?;
            emit(host, a, None, false);
            let id = all.last().map(|c| c.id.clone()).unwrap_or_default();
            Ok(out(format!("Box «{title}» aggiunto alla dashboard (id {id}). Skipper lo esegue subito: se la trasformazione sbaglia, l'utente vedrà l'errore nel box.")))
        }
        "dashboard_update_box" => {
            let id = args.get("id").and_then(Value::as_str).ok_or_else(|| anyhow!("manca l'id"))?;
            let mut c = mine(servers::saved_list(store).await).into_iter().find(|c| c.id == id).ok_or_else(|| anyhow!("box inesistente: vedi dashboard_boxes"))?;
            let r = recipe_from(args, c.recipe.as_ref())?;
            let old = c.clone();
            apply_update(&mut c, args, r)?;
            let title = c.title.clone();
            servers::saved_save(store, c).await?;
            super::box_versions::remember(store, &old, "chat", &super::box_versions::note_of(args)).await?;
            emit(host, a, None, false);
            Ok(out(format!("Box «{title}» aggiornato.")))
        }
        "dashboard_remove_box" => {
            let id = args.get("id").and_then(Value::as_str).ok_or_else(|| anyhow!("manca l'id"))?;
            if !mine(servers::saved_list(store).await).iter().any(|c| c.id == id) {
                bail!("box inesistente: vedi dashboard_boxes");
            }
            servers::saved_delete(store, id).await?;
            super::box_versions::forget_box(store, id).await?;
            emit(host, a, None, false);
            Ok(out("Box tolto.".into()))
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

/// Names written by Claude (MCP servers, API requests and environments) → ids, as saved.
async fn to_ids<H: Host>(host: &H, r: &mut Recipe, actions: &mut Value) -> Result<()> {
    let state = host.state();
    let mcp = servers::list(&state.store).await;
    let server_id = |name: &str| -> Result<String> {
        let n = name.trim();
        if n.is_empty() || n == "skipper" {
            return Ok(n.to_string());
        }
        mcp.iter()
            .find(|s| s.id == n || s.name.eq_ignore_ascii_case(n))
            .map(|s| s.id.clone())
            .ok_or_else(|| anyhow!("server MCP «{n}» inesistente. Server: {}", mcp.iter().filter(|s| s.enabled).map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))
    };
    let items = if r.calls.iter().any(|c| c.api.is_some()) { crate::api::strict::items(state).await? } else { vec![] };
    for c in r.calls.iter_mut() {
        if let Some(api) = c.api.as_mut() {
            let item = crate::mcp::api::find_request(&items, &api.request)?;
            api.request = item.id.clone();
            let req = crate::api::effective(&items, item)?;
            api.environment = crate::mcp::api::find_env(&items, api.environment.as_deref(), &req)?.map(|e| e.id.clone());
            c.server.clear();
        } else {
            c.server = server_id(&c.server)?;
        }
    }
    if let Some(list) = actions.as_array_mut() {
        for x in list {
            if let Some(s) = x.get("server").and_then(Value::as_str).map(str::to_string) {
                x["server"] = json!(server_id(&s)?);
            }
        }
    }
    Ok(())
}

/// A recipe for Claude to read: ids → names.
async fn readable<H: Host>(host: &H, c: &SavedCall) -> Value {
    let state = host.state();
    let mcp = servers::list(&state.store).await;
    let items = crate::api::strict::items(state).await.unwrap_or_default();
    let mut v = json!({ "id": c.id, "title": c.title, "w": c.w, "h": c.h, "refreshMin": c.refresh_min, "table": c.table, "actions": c.actions });
    if let Some(al) = &c.alert {
        let st = super::board_alerts::states(state).await.remove(&c.id).unwrap_or_default();
        v["alert"] = json!({ "text": al.text, "check": al.check, "everyMin": al.every_min, "enabled": al.enabled, "holdsNow": st.active, "message": st.message, "lastError": st.last_error });
    }
    if let Some(r) = &c.recipe {
        let calls: Vec<Value> = r
            .calls
            .iter()
            .map(|x| match &x.api {
                Some(a) => {
                    let req = items.iter().find(|i| i.id == a.request).map(|i| crate::mcp::api::label(&items, i)).unwrap_or_else(|| format!("{} (eliminata)", a.request));
                    let env = a.environment.as_ref().map(|e| items.iter().find(|i| &i.id == e).and_then(|i| i.data["name"].as_str().map(str::to_string)).unwrap_or_else(|| e.clone()));
                    json!({ "api": { "request": req, "environment": env, "query": a.query, "pathParams": a.path_params } })
                }
                None => json!({ "server": mcp.iter().find(|s| s.id == x.server).map(|s| s.name.clone()).unwrap_or_else(|| x.server.clone()), "tool": x.tool, "args": x.args }),
            })
            .collect();
        v["recipe"] = json!({ "calls": calls, "transform": r.transform, "render": r.render });
    }
    if let Some(list) = v["actions"].as_array_mut() {
        for x in list {
            if let Some(id) = x.get("server").and_then(Value::as_str).map(str::to_string) {
                x["server"] = json!(mcp.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or(id));
            }
        }
    }
    v
}

/// The personal dashboards, from the general chat.
async fn board_call<H: Host>(host: &H, a: &AssistantSession, name: &str, args: &Value) -> Result<tools::Output> {
    let store = &host.state().store;
    let out = |t: String| tools::Output { text: t, rows: None };
    let all = boards::list(store).await;
    let board = || -> Result<boards::Board> { boards::find(&all, args.get("board").and_then(Value::as_str).ok_or_else(|| anyhow!("manca «board»: il nome della dashboard (dashboard_list)"))?).cloned() };
    match name {
        "dashboard_list" => {
            let saved = servers::saved_list(store).await;
            let v: Vec<Value> = all.iter().map(|b| json!({ "id": b.id, "name": b.name, "boxes": saved.iter().filter(|c| c.board == b.id).count(), "vars": b.vars })).collect();
            Ok(tools::Output { rows: Some(v.len()), text: json!({ "dashboards": v, "note": "«Monitoraggio» (the servers' health) is always first and is not one of these." }).to_string() })
        }
        "dashboard_create" => {
            let n = args.get("name").and_then(Value::as_str).unwrap_or("");
            let b = boards::create(store, n).await?;
            emit(host, a, Some(&b.id), true);
            Ok(out(format!("Dashboard «{}» creata (id {}) e mostrata all'utente: ora aggiungi i box con dashboard_add_box.", b.name, b.id)))
        }
        "dashboard_set_vars" => {
            let b = board()?;
            let vars: Vec<boards::BoardVar> = serde_json::from_value(args.get("vars").cloned().unwrap_or(json!([]))).context("«vars»: [{name, label, options: [{value, label?}], default}]")?;
            let n = vars.len();
            boards::set_vars(store, &b.id, vars).await?;
            emit(host, a, Some(&b.id), false);
            Ok(out(if n == 0 { "Variabili tolte.".into() } else { format!("{n} variabili in «{}»: ora l'utente le vede in cima alla dashboard. Usale nei box con {{{{var.nome}}}} e vars.nome.", b.name) }))
        }
        "dashboard_rename" => {
            let b = board()?;
            boards::rename(store, &b.id, args.get("name").and_then(Value::as_str).unwrap_or("")).await?;
            emit(host, a, Some(&b.id), false);
            Ok(out("Dashboard rinominata.".into()))
        }
        "dashboard_delete" => {
            let b = board()?;
            let n = boards::boxes(store, &b.id).await.len();
            let proposal = propose::Proposal {
                id: uuid::Uuid::new_v4().to_string(),
                session: format!("{}{}", super::assistant::CHILD_PREFIX, a.id),
                server_id: String::new(),
                server_name: "Dashboard".into(),
                production: false,
                agent: super::assistant::AGENT.into(),
                resource: b.name.clone(),
                resource_id: b.id.clone(),
                db_kind: None,
                kind: "confirm".into(),
                reason: args.get("reason").and_then(Value::as_str).unwrap_or("").to_string(),
                schema: None,
                db: None,
                items: vec![propose::PreviewItem { text: format!("Eliminare la dashboard «{}» con i suoi {n} box?", b.name), count: None, before: None, note: None }],
                created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            };
            match propose::wait(host, &proposal).await {
                Err(t) => Ok(out(t.replace("la modifica NON è stata applicata", "la dashboard NON è stata eliminata"))),
                Ok(d) if !d.approve => Ok(out(format!("L'utente NON ha voluto eliminare «{}».", b.name))),
                Ok(_) => {
                    boards::delete(store, &b.id).await?;
                    emit(host, a, Some(&b.id), false);
                    Ok(out(format!("Dashboard «{}» eliminata con i suoi box.", b.name)))
                }
            }
        }
        "dashboard_boxes" => {
            let b = board()?;
            let mut v = vec![];
            for c in boards::boxes(store, &b.id).await {
                v.push(readable(host, &c).await);
            }
            Ok(tools::Output { rows: Some(v.len()), text: json!({ "dashboard": b.name, "vars": b.vars, "boxes": v }).to_string() })
        }
        "dashboard_add_box" => {
            let b = board()?;
            let mut recipe = recipe_from(args, None)?.ok_or_else(|| anyhow!("servono calls e render"))?;
            let mut actions = args.get("actions").cloned().unwrap_or(Value::Null);
            to_ids(host, &mut recipe, &mut actions).await?;
            let mut a2 = args.clone();
            a2["actions"] = actions;
            let c = new_box(&a2, recipe, String::new(), b.id.clone())?;
            alert_ready(host, &c).await?;
            let title = c.title.clone();
            let alert = c.alert.is_some();
            let saved = servers::saved_save(store, c).await?;
            emit(host, a, Some(&b.id), true);
            let id = saved.last().map(|c| c.id.clone()).unwrap_or_default();
            let tried = if alert { alert_tried(host, &id).await } else { String::new() };
            Ok(out(format!("Box «{title}» aggiunto alla dashboard «{}» (id {id}), che l'utente ora vede. Skipper lo esegue subito: se la trasformazione sbaglia, l'utente vedrà l'errore nel box.{tried}", b.name)))
        }
        "dashboard_update_box" => {
            let b = board()?;
            let id = args.get("id").and_then(Value::as_str).ok_or_else(|| anyhow!("manca l'id"))?;
            let mut c = boards::boxes(store, &b.id).await.into_iter().find(|c| c.id == id).ok_or_else(|| anyhow!("box inesistente in «{}»: vedi dashboard_boxes", b.name))?;
            let mut r = recipe_from(args, c.recipe.as_ref())?;
            let mut a2 = args.clone();
            // Calls given: their names become ids (the ones kept are ids already).
            if let Some(x) = r.as_mut().filter(|_| args.get("calls").is_some()) {
                to_ids(host, x, &mut Value::Null).await?;
            }
            if let Some(mut acts) = args.get("actions").cloned() {
                let mut dummy = Recipe { calls: vec![], transform: String::new(), render: String::new() };
                to_ids(host, &mut dummy, &mut acts).await?;
                a2["actions"] = acts;
            }
            alert_from(args)?;
            let old = c.clone();
            apply_update(&mut c, &a2, r)?;
            alert_ready(host, &c).await?;
            let title = c.title.clone();
            let alert = c.alert.is_some() && (args.get("alert").is_some_and(|x| !x.is_null()) || args.get("calls").is_some() || args.get("transform").is_some());
            if args.get("alert").is_some_and(|x| x.is_null()) {
                super::board_alerts::forget(host.state(), &c.id).await;
            }
            let id = c.id.clone();
            servers::saved_save(store, c).await?;
            super::box_versions::remember(store, &old, "chat", &super::box_versions::note_of(args)).await?;
            emit(host, a, Some(&b.id), false);
            let tried = if alert { alert_tried(host, &id).await } else { String::new() };
            Ok(out(format!("Box «{title}» aggiornato.{tried}")))
        }
        "dashboard_remove_box" => {
            let b = board()?;
            let id = args.get("id").and_then(Value::as_str).ok_or_else(|| anyhow!("manca l'id"))?;
            let Some(old) = boards::boxes(store, &b.id).await.into_iter().find(|c| c.id == id) else {
                bail!("box inesistente in «{}»: vedi dashboard_boxes", b.name);
            };
            super::box_versions::removed(store, &old, "chat").await?;
            servers::saved_delete(store, id).await?;
            emit(host, a, Some(&b.id), false);
            Ok(out("Box tolto.".into()))
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}

/// What a dashboard file is (`board_export`, `board_import`).
const FILE_KIND: &str = "dashboard";
const FILE_VERSION: u64 = 1;

/// A personal dashboard as a file to keep or pass on: its boxes with MCP servers, API requests
/// and environments by name (the ids are of this Mac), never a secret (recipes hold none, and API
/// arguments cannot name the environment's variables). The alerts' state stays here.
pub async fn export_board<H: Host>(host: &H, id: &str) -> Result<Value> {
    let store = &host.state().store;
    let b = boards::list(store).await.into_iter().find(|b| b.id == id).ok_or_else(|| anyhow!("dashboard inesistente"))?;
    let mut out = vec![];
    for c in boards::boxes(store, &b.id).await {
        let mut v = readable(host, &c).await;
        if let Some(o) = v.as_object_mut() {
            o.remove("id");
            if let Some(al) = o.get_mut("alert").and_then(Value::as_object_mut) {
                for k in ["holdsNow", "message", "lastError"] {
                    al.remove(k);
                }
            }
        }
        v["gw"] = json!(c.gw);
        v["gh"] = json!(c.gh);
        out.push(v);
    }
    Ok(json!({ "skipper": FILE_KIND, "version": FILE_VERSION, "name": b.name, "vars": b.vars, "exported": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), "boxes": out }))
}

/// How an import went: the new dashboard, the boxes made, the ones left out and why.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub board: boards::Board,
    pub imported: usize,
    pub skipped: Vec<Skipped>,
    /// Boxes with an alert: imported suspended.
    pub alerts: usize,
}

#[derive(Debug, serde::Serialize)]
pub struct Skipped {
    pub title: String,
    pub why: String,
}

/// A dashboard from a file of `export_board`: a new dashboard (its name made unique); each box's
/// servers and requests found here by name, else the box is left out and said why. Alerts come
/// suspended: the user turns them on.
pub async fn import_board<H: Host>(host: &H, file: &Value) -> Result<ImportReport> {
    if file.get("skipper").and_then(Value::as_str) != Some(FILE_KIND) {
        bail!("non è un file di una dashboard di Skipper");
    }
    if file.get("version").and_then(Value::as_u64) != Some(FILE_VERSION) {
        bail!("versione del file non prevista: aggiorna Skipper");
    }
    let store = &host.state().store;
    let name = file.get("name").and_then(Value::as_str).unwrap_or("Dashboard importata");
    let vars: Vec<boards::BoardVar> = serde_json::from_value(file.get("vars").cloned().unwrap_or(json!([]))).context("variabili della dashboard non valide")?;
    boards::check_vars(&vars)?;
    let mut board = boards::create_free(store, name, "importata", true).await?;
    if !vars.is_empty() {
        board = boards::set_vars(store, &board.id, vars).await?;
    }
    let (mut imported, mut alerts, mut skipped) = (0, 0, vec![]);
    for b in file.get("boxes").and_then(Value::as_array).cloned().unwrap_or_default() {
        let title = b.get("title").and_then(Value::as_str).unwrap_or("(senza nome)").to_string();
        let made = async {
            let mut recipe: Recipe = serde_json::from_value(b.get("recipe").cloned().ok_or_else(|| anyhow!("manca la ricetta"))?).context("ricetta non valida")?;
            let mut actions = b.get("actions").cloned().unwrap_or(Value::Null);
            to_ids(host, &mut recipe, &mut actions).await?;
            let alert = b.get("alert").filter(|a| a.is_object()).map(|a| {
                let mut a = a.clone();
                a["enabled"] = json!(false);
                a
            });
            let c: SavedCall = serde_json::from_value(json!({
                "id": "", "board": board.id, "title": title, "tool": first_tool(&recipe), "view": recipe.render,
                "w": b.get("w").cloned().unwrap_or(json!(2)), "h": b.get("h").cloned().unwrap_or(json!(2)), "gw": b.get("gw").cloned().unwrap_or(Value::Null), "gh": b.get("gh").cloned().unwrap_or(Value::Null),
                "refreshMin": b.get("refreshMin").cloned().unwrap_or(json!(0)), "recipe": recipe, "table": b.get("table").cloned().unwrap_or(Value::Null), "actions": actions, "alert": alert,
            }))
            .context("box non valido")?;
            let has_alert = c.alert.is_some();
            servers::saved_save(store, c).await?;
            anyhow::Ok(has_alert)
        }
        .await;
        match made {
            Ok(a) => {
                imported += 1;
                alerts += usize::from(a);
            }
            Err(e) => skipped.push(Skipped { title, why: format!("{e:#}") }),
        }
    }
    Ok(ImportReport { board, imported, skipped, alerts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn exports_and_imports_a_dashboard() {
        let dir = std::env::temp_dir().join(format!("connector-dashboard-io-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let host = Arc::new(crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask)));
        let b = boards::create(&host.store, "Ore").await.unwrap();
        let c: SavedCall = serde_json::from_value(json!({ "id": "", "board": b.id, "title": "Ore oggi", "tool": "worklog_hours", "gw": 3, "table": { "zebra": false },
            "recipe": { "calls": [{ "server": "skipper", "tool": "worklog_hours", "args": { "from": "{{oggi}}" } }], "transform": "return results[0]", "render": "kpi" },
            "alert": { "text": "Avvisa se più di 8 ore", "check": "return value > 8" } }))
        .unwrap();
        servers::saved_save(&host.store, c).await.unwrap();
        let mut file = export_board(&host, &b.id).await.unwrap();
        let bx = &file["boxes"][0];
        assert_eq!((file["skipper"].as_str(), bx["recipe"]["calls"][0]["server"].as_str(), bx["gw"].as_u64()), (Some("dashboard"), Some("skipper"), Some(3)));
        assert!(bx.get("id").is_none() && bx["alert"].get("holdsNow").is_none());
        // A box whose MCP server is not on this Mac is left out, with why.
        file["boxes"].as_array_mut().unwrap().push(json!({ "title": "Ticket", "recipe": { "calls": [{ "server": "Jira", "tool": "search" }], "render": "table" } }));
        let r = import_board(&host, &file).await.unwrap();
        assert_eq!((r.board.name.as_str(), r.imported, r.alerts, r.skipped.len()), ("Ore (importata)", 1, 1, 1));
        assert!(r.skipped[0].title == "Ticket" && r.skipped[0].why.contains("Jira"), "{:?}", r.skipped);
        let got = boards::boxes(&host.store, &r.board.id).await;
        assert_eq!((got[0].gw, got[0].table["zebra"].as_bool(), got[0].alert.as_ref().map(|a| a.enabled)), (Some(3), Some(false), Some(false)));
        assert_eq!(got[0].recipe.as_ref().unwrap().calls[0].args["from"], "{{oggi}}");
        assert!(import_board(&host, &json!({ "skipper": "altro" })).await.is_err());
        assert!(import_board(&host, &json!({ "skipper": "dashboard", "version": 9 })).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn builds_the_dashboard() {
        let dir = std::env::temp_dir().join(format!("connector-dashboard-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let host = Arc::new(crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask)));
        let (a, _) = host.agents.assistant_start(host.clone()).await.unwrap();
        assert!(call(&host, &a, "dashboard_boxes", &json!({})).await.is_err(), "not on a page");
        a.set_dashboard(Some("m1".into()));
        let r = call(&host, &a, "dashboard_add_box", &json!({ "title": "Task per priorità", "calls": [{ "tool": "my_tasks", "args": { "since": "{{lunedi}}" } }], "transform": "return results[0].tasks", "render": "table", "w": 9 })).await.unwrap();
        assert!(r.text.contains("aggiunto"), "{}", r.text);
        let all = servers::saved_list(&host.store).await;
        assert_eq!((all[0].w, all[0].server_id.as_str(), all[0].recipe.as_ref().unwrap().render.as_str()), (3, "m1", "table"));
        let id = all[0].id.clone();
        assert!(call(&host, &a, "dashboard_add_box", &json!({ "title": "x", "calls": [{ "tool": "t" }], "render": "pie" })).await.is_err());
        // Status grids, filters and colour rules of tables.
        call(&host, &a, "dashboard_add_box", &json!({ "title": "Monitor", "calls": [{ "tool": "my_tasks" }], "render": "status" })).await.unwrap();
        let ok = json!({ "filterCols": ["gruppo"], "filters": { "gruppo": ["Portale"] }, "colors": { "uptime": [{ "op": "<", "value": 99.5, "tone": "amber" }, { "op": "contains", "value": "down", "tone": "red" }] } });
        call(&host, &a, "dashboard_add_box", &json!({ "title": "Uptime", "calls": [{ "tool": "my_tasks" }], "render": "table", "table": ok })).await.unwrap();
        for bad in [json!({ "colors": { "uptime": [{ "op": "~", "value": 1, "tone": "red" }] } }), json!({ "colors": { "uptime": [{ "op": "<", "value": 1, "tone": "viola" }] } }), json!({ "colors": { "uptime": [{ "op": "<", "tone": "red" }] } }), json!({ "filters": { "gruppo": "Portale" } }), json!({ "filterCols": "gruppo" })] {
            let Err(e) = call(&host, &a, "dashboard_add_box", &json!({ "title": "x", "calls": [{ "tool": "my_tasks" }], "render": "table", "table": bad })).await else { panic!("accettato: {bad}") };
            assert!(e.to_string().starts_with("table."), "{e}");
        }
        assert!(call(&host, &a, "dashboard_add_box", &json!({ "title": "x", "calls": [{ "server": "skipper", "tool": "db_query" }], "render": "table" })).await.is_err());
        call(&host, &a, "dashboard_update_box", &json!({ "id": id, "table": { "sort": { "col": "prio", "dir": -1 } } })).await.unwrap();
        call(&host, &a, "dashboard_update_box", &json!({ "id": id, "table": { "hidden": ["id"] } })).await.unwrap();
        // A size from the chat takes the place of a dragged one.
        let dragged = SavedCall { gw: Some(4), gh: Some(7), ..servers::saved_list(&host.store).await[0].clone() };
        servers::saved_save(&host.store, dragged).await.unwrap();
        call(&host, &a, "dashboard_update_box", &json!({ "id": id, "w": 1 })).await.unwrap();
        let c0 = &servers::saved_list(&host.store).await[0];
        assert_eq!((c0.w, c0.gw, c0.gh), (1, None, Some(7)));
        let t = &servers::saved_list(&host.store).await[0].table;
        assert_eq!((t["sort"]["col"].as_str(), t["hidden"][0].as_str()), (Some("prio"), Some("id")), "merged");
        call(&host, &a, "dashboard_update_box", &json!({ "id": id, "render": "list", "transform": "return []" })).await.unwrap();
        let c = &servers::saved_list(&host.store).await[0];
        assert_eq!((c.view.as_str(), c.recipe.as_ref().unwrap().calls[0].tool.as_str()), ("list", "my_tasks"), "calls kept");
        // Another server's box is not this chat's.
        servers::saved_save(&host.store, SavedCall { server_id: "m2".into(), id: String::new(), ..c.clone() }).await.unwrap();
        assert!(!call(&host, &a, "dashboard_boxes", &json!({})).await.unwrap().text.contains("m2"));
        let other = servers::saved_list(&host.store).await.into_iter().find(|x| x.server_id == "m2").unwrap().id;
        assert!(call(&host, &a, "dashboard_remove_box", &json!({ "id": other })).await.is_err());
        call(&host, &a, "dashboard_remove_box", &json!({ "id": id })).await.unwrap();
        assert_eq!(servers::saved_list(&host.store).await.len(), 3, "Monitor, Uptime and the other server's");
        host.agents.assistant_end(&a.id);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn builds_personal_dashboards() {
        let dir = std::env::temp_dir().join(format!("connector-boards-chat-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        let host = Arc::new(crate::manager::AppState::new(store, crate::ssh::SshPool::new(None, crate::ssh::HostKeyPolicy::Ask)));
        let (a, _) = host.agents.assistant_start(host.clone()).await.unwrap();
        // A request of the personal collection, by name.
        crate::api::save_items(&host.store, vec![crate::api::ApiItem { id: String::new(), server_id: "local".into(), kind: "request".into(), data: json!({ "name": "Ordini", "method": "GET", "url": "https://shop.example/api/ordini" }), updated_at: String::new() }]).await.unwrap();
        let req_id = crate::api::list_items(&host.store, "local").await.unwrap()[0].id.clone();
        assert!(call(&host, &a, "dashboard_add_box", &json!({ "board": "Vendite", "title": "x", "calls": [{ "server": "skipper", "tool": "worklog_hours" }], "render": "table" })).await.err().unwrap().to_string().contains("dashboard_create"));
        let r = call(&host, &a, "dashboard_create", &json!({ "name": "Vendite" })).await.unwrap();
        assert!(r.text.contains("creata"), "{}", r.text);
        let add = json!({ "board": "vendite", "title": "Ordini e ore", "calls": [{ "server": "skipper", "tool": "worklog_hours", "args": { "from": "{{lunedi}}" } }, { "api": { "request": "Ordini", "query": { "dal": "{{oggi}}" } } }], "transform": "return results[1]", "render": "table" });
        call(&host, &a, "dashboard_add_box", &add).await.unwrap();
        let b = boards::list(&host.store).await[0].clone();
        let saved = boards::boxes(&host.store, &b.id).await;
        let rc = saved[0].recipe.as_ref().unwrap();
        assert_eq!(rc.calls[1].api.as_ref().unwrap().request, req_id, "names become ids");
        assert_eq!((saved[0].server_id.as_str(), saved[0].board.as_str()), ("", b.id.as_str()));
        // Read back with names.
        let t = call(&host, &a, "dashboard_boxes", &json!({ "board": "Vendite" })).await.unwrap().text;
        assert!(t.contains("\"Ordini\"") && !t.contains(&req_id), "{t}");
        // An unknown MCP server, or one without a server: refused.
        assert!(call(&host, &a, "dashboard_add_box", &json!({ "board": "Vendite", "title": "x", "calls": [{ "server": "jira", "tool": "t" }], "render": "table" })).await.is_err());
        assert!(call(&host, &a, "dashboard_add_box", &json!({ "board": "Vendite", "title": "x", "calls": [{ "tool": "t" }], "render": "table" })).await.is_err());
        // Update: the transform only, calls kept.
        call(&host, &a, "dashboard_update_box", &json!({ "board": "Vendite", "id": saved[0].id, "transform": "return []", "render": "list" })).await.unwrap();
        let c = &boards::boxes(&host.store, &b.id).await[0];
        assert_eq!((c.view.as_str(), c.recipe.as_ref().unwrap().calls.len()), ("list", 2));
        // An alert: tried at once (here the portal is not reachable: Claude is told to fix it); null removes it.
        assert!(call(&host, &a, "dashboard_update_box", &json!({ "board": "Vendite", "id": c.id, "alert": { "text": "Avvisa se ci sono ordini", "check": "if (value.length) return `${value.length} ordini`", "everyMin": 2 } })).await.is_err(), "every 2 minutes: too often");
        let t = call(&host, &a, "dashboard_update_box", &json!({ "board": "Vendite", "id": c.id, "alert": { "text": "Avvisa se ci sono ordini", "check": "if (value.length) return `${value.length} ordini`" } })).await.unwrap().text;
        assert!(t.contains("prova dell'avviso è fallita"), "{t}");
        assert!(call(&host, &a, "dashboard_boxes", &json!({ "board": "Vendite" })).await.unwrap().text.contains("Avvisa se ci sono ordini"));
        call(&host, &a, "dashboard_update_box", &json!({ "board": "Vendite", "id": c.id, "alert": null })).await.unwrap();
        assert!(boards::boxes(&host.store, &b.id).await[0].alert.is_none());
        // The page chats do not see personal dashboards, nor manage them.
        a.set_dashboard(Some("m1".into()));
        assert!(call(&host, &a, "dashboard_list", &json!({})).await.is_err());
        assert!(!call(&host, &a, "dashboard_boxes", &json!({})).await.unwrap().text.contains("Ordini"));
        a.set_dashboard(None);
        call(&host, &a, "dashboard_remove_box", &json!({ "board": "Vendite", "id": c.id })).await.unwrap();
        assert!(boards::boxes(&host.store, &b.id).await.is_empty());
        // No duplicate names among the tools of either chat.
        for board in [false, true] {
            let mut n: Vec<String> = definitions(board).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
            let len = n.len();
            n.sort();
            n.dedup();
            assert_eq!(n.len(), len);
        }
        host.agents.assistant_end(&a.id);
        let _ = std::fs::remove_dir_all(dir);
    }
}
