//! Personal dashboards («Dashboard» → the pills after «Monitoraggio»): named grids of boxes that
//! the Assistente's chat builds (`dashboard::board_call`). A box is a `SavedCall` with `board` set:
//! a recipe whose calls name their source (an MCP server, Skipper, or a GET of the personal API
//! collection, `api::strict`). The list lives in the settings; its order is the pills' order.
use std::collections::BTreeMap;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use super::servers::{self, SavedCall};
use crate::error::CmdResult;
use crate::manager::AppState;
use crate::store::Store;

const SETTING: &str = "boards";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub id: String,
    pub name: String,
    /// Chosen at the top of the dashboard; the recipes use them as `{{var.nome}}` and `vars`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vars: Vec<BoardVar>,
}

/// A variable of a dashboard («Periodo», «Cliente»): one value out of a list, never free text,
/// so what reaches an API request is always one of the values the chat wrote here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BoardVar {
    pub name: String,
    pub label: String,
    pub options: Vec<VarOption>,
    pub default: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VarOption {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The `{{var.nome}}` in a text: (start, end, name).
fn var_refs(s: &str) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = s[from..].find("{{").map(|i| i + from) {
        let Some(j) = s[i + 2..].find("}}").map(|j| j + i + 2) else { break };
        if let Some(name) = s[i + 2..j].trim().strip_prefix("var.") {
            out.push((i, j + 2, name.to_string()));
        }
        from = j + 2;
    }
    out
}

/// Whether a `{{…}}` is a variable of a dashboard (the name well formed).
pub fn is_var_ref(inner: &str) -> bool {
    inner.trim().strip_prefix("var.").is_some_and(slug)
}

fn slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 30 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The variables a recipe's calls use.
pub fn used_vars(r: &servers::Recipe) -> std::collections::BTreeSet<String> {
    var_refs(&serde_json::to_string(&r.calls).unwrap_or_default()).into_iter().map(|(_, _, n)| n).collect()
}

/// `{{var.nome}}` in the strings of `v` replaced by its value; a variable that is not there is an error.
pub fn resolve_vars(v: &Value, vals: &BTreeMap<String, String>) -> Result<Value> {
    Ok(match v {
        Value::String(s) => {
            let mut out = String::new();
            let mut last = 0;
            for (i, j, n) in var_refs(s) {
                let val = vals.get(&n).ok_or_else(|| anyhow!("la variabile «{n}» non c'è nella dashboard"))?;
                out.push_str(&s[last..i]);
                out.push_str(val);
                last = j;
            }
            out.push_str(&s[last..]);
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve_vars(x, vals)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), resolve_vars(x, vals)?))).collect::<Result<_>>()?),
        x => x.clone(),
    })
}

/// The values of a dashboard's variables: the ones chosen, when they are among the options, else the defaults.
pub fn var_values(b: &Board, chosen: Option<&serde_json::Map<String, Value>>) -> BTreeMap<String, String> {
    b.vars
        .iter()
        .map(|v| {
            let pick = chosen.and_then(|c| c.get(&v.name)).and_then(Value::as_str).filter(|x| v.options.iter().any(|o| o.value == *x));
            (v.name.clone(), pick.unwrap_or(&v.default).to_string())
        })
        .collect()
}

/// Variables well formed: at most 6, names a-z0-9_, 2-30 options without `{{`, the default one of them.
pub fn check_vars(vars: &[BoardVar]) -> Result<()> {
    if vars.len() > 6 {
        bail!("al massimo 6 variabili per dashboard");
    }
    for (i, v) in vars.iter().enumerate() {
        if !slug(&v.name) {
            bail!("variabile «{}»: il nome è fatto di minuscole, cifre e _ (per esempio «periodo»)", v.name);
        }
        if vars[..i].iter().any(|x| x.name == v.name) {
            bail!("due variabili si chiamano «{}»", v.name);
        }
        if v.label.trim().is_empty() || v.label.chars().count() > 40 {
            bail!("variabile «{}»: serve un'etichetta di al massimo 40 caratteri", v.name);
        }
        if !(2..=30).contains(&v.options.len()) {
            bail!("variabile «{}»: da 2 a 30 opzioni", v.name);
        }
        for (k, o) in v.options.iter().enumerate() {
            if o.value.trim().is_empty() || o.value.len() > 100 || o.value.contains("{{") || o.value.contains("}}") {
                bail!("variabile «{}»: ogni opzione ha un valore (al massimo 100 caratteri, senza {{{{ }}}})", v.name);
            }
            if v.options[..k].iter().any(|x| x.value == o.value) {
                bail!("variabile «{}»: l'opzione «{}» c'è due volte", v.name, o.value);
            }
        }
        if !v.options.iter().any(|o| o.value == v.default) {
            bail!("variabile «{}»: il valore predefinito «{}» non è tra le opzioni", v.name, v.default);
        }
    }
    Ok(())
}

/// Sets the variables of a dashboard; the boxes must not use one that goes away.
pub async fn set_vars(store: &Store, id: &str, vars: Vec<BoardVar>) -> Result<Board> {
    check_vars(&vars)?;
    let mut all = list(store).await;
    let b = all.iter_mut().find(|b| b.id == id).ok_or_else(|| anyhow!("dashboard inesistente"))?;
    for c in boxes(store, id).await {
        if let Some(r) = &c.recipe
            && let Some(gone) = used_vars(r).into_iter().find(|n| !vars.iter().any(|v| &v.name == n))
        {
            bail!("il box «{}» usa la variabile «{gone}»: cambia prima il box", c.title);
        }
    }
    b.vars = vars;
    let out = b.clone();
    save_list(store, &all).await?;
    Ok(out)
}

pub async fn list(store: &Store) -> Vec<Board> {
    store.get_setting::<Vec<Board>>(SETTING).await.ok().flatten().unwrap_or_default()
}

async fn save_list(store: &Store, v: &[Board]) -> Result<()> {
    store.set_setting(SETTING, Some(&v.to_vec())).await
}

fn clean_name(all: &[Board], name: &str, except: Option<&str>) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        bail!("dai un nome alla dashboard");
    }
    if name.chars().count() > 40 {
        bail!("nome troppo lungo (al massimo 40 caratteri)");
    }
    if name.eq_ignore_ascii_case("monitoraggio") {
        bail!("«Monitoraggio» è la dashboard dei server: scegli un altro nome");
    }
    if all.iter().any(|b| Some(b.id.as_str()) != except && b.name.eq_ignore_ascii_case(&name)) {
        bail!("c'è già una dashboard «{name}»");
    }
    Ok(name)
}

/// A dashboard by id or name; the error lists the ones there are.
pub fn find<'a>(all: &'a [Board], wanted: &str) -> Result<&'a Board> {
    let w = wanted.trim();
    all.iter().find(|b| b.id == w || b.name.eq_ignore_ascii_case(w)).ok_or_else(|| {
        if all.is_empty() {
            anyhow!("dashboard «{w}» inesistente: non ce n'è ancora nessuna (creala con dashboard_create)")
        } else {
            anyhow!("dashboard «{w}» inesistente. Dashboard: {}", all.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "))
        }
    })
}

pub async fn create(store: &Store, name: &str) -> Result<Board> {
    let mut all = list(store).await;
    if all.len() >= 30 {
        bail!("al massimo 30 dashboard");
    }
    let b = Board { id: uuid::Uuid::new_v4().to_string(), name: clean_name(&all, name, None)?, vars: vec![] };
    all.push(b.clone());
    save_list(store, &all).await?;
    Ok(b)
}

pub async fn rename(store: &Store, id: &str, name: &str) -> Result<Vec<Board>> {
    let mut all = list(store).await;
    let name = clean_name(&all, name, Some(id))?;
    all.iter_mut().find(|b| b.id == id).ok_or_else(|| anyhow!("dashboard inesistente"))?.name = name;
    save_list(store, &all).await?;
    Ok(all)
}

/// Removes a dashboard and its boxes.
pub async fn delete(store: &Store, id: &str) -> Result<Vec<Board>> {
    let mut all = list(store).await;
    all.retain(|b| b.id != id);
    save_list(store, &all).await?;
    let gone: Vec<String> = servers::saved_list(store).await.into_iter().filter(|c| c.board == id).map(|c| c.id).collect();
    for c in &gone {
        servers::saved_delete(store, c).await?;
    }
    super::box_versions::forget_board(store, id, &gone).await?;
    Ok(all)
}

/// A new dashboard named `base` (if `as_is`), else «base (tag)», «base (tag 2)»… the first one free.
pub async fn create_free(store: &Store, base: &str, tag: &str, as_is: bool) -> Result<Board> {
    let all = list(store).await;
    let base: String = base.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(28).collect();
    let base = if base.is_empty() || base.eq_ignore_ascii_case("monitoraggio") { "Dashboard".to_string() } else { base };
    let name = std::iter::once(base.clone())
        .filter(|_| as_is)
        .chain((1..100).map(|n| if n == 1 { format!("{base} ({tag})") } else { format!("{base} ({tag} {n})") }))
        .find(|n| !all.iter().any(|b| b.name.eq_ignore_ascii_case(n)))
        .ok_or_else(|| anyhow!("troppe dashboard «{base}»"))?;
    create(store, &name).await
}

/// A copy of a dashboard, «Nome (copia)», with copies of its boxes; their alerts are suspended
/// (otherwise every alert would come twice).
pub async fn duplicate(store: &Store, id: &str) -> Result<Board> {
    let all = list(store).await;
    let src = all.iter().find(|b| b.id == id).ok_or_else(|| anyhow!("dashboard inesistente"))?;
    let vars = src.vars.clone();
    let mut b = create_free(store, &src.name, "copia", false).await?;
    if !vars.is_empty() {
        b = set_vars(store, &b.id, vars).await?;
    }
    for c in boxes(store, id).await {
        let alert = c.alert.clone().map(|a| servers::BoxAlert { enabled: false, ..a });
        servers::saved_save(store, SavedCall { id: String::new(), board: b.id.clone(), alert, ..c }).await?;
    }
    Ok(b)
}

/// The pills' order: the dashboards in `ids` first, in that order, then the others.
pub async fn reorder(store: &Store, ids: &[String]) -> Result<Vec<Board>> {
    let all = list(store).await;
    let mut out: Vec<Board> = ids.iter().filter_map(|id| all.iter().find(|b| &b.id == id).cloned()).collect();
    out.extend(all.into_iter().filter(|b| !ids.contains(&b.id)));
    save_list(store, &out).await?;
    Ok(out)
}

/// The boxes of a dashboard, in order.
pub async fn boxes(store: &Store, id: &str) -> Vec<SavedCall> {
    servers::saved_list(store).await.into_iter().filter(|c| c.board == id).collect()
}

#[tauri::command]
pub async fn boards_list(state: State<'_, AppState>) -> CmdResult<Vec<Board>> {
    Ok(list(&state.store).await)
}

#[tauri::command]
pub async fn board_create(state: State<'_, AppState>, name: String) -> CmdResult<Board> {
    Ok(create(&state.store, &name).await?)
}

#[tauri::command]
pub async fn board_rename(state: State<'_, AppState>, id: String, name: String) -> CmdResult<Vec<Board>> {
    Ok(rename(&state.store, &id, &name).await?)
}

#[tauri::command]
pub async fn board_delete(state: State<'_, AppState>, id: String) -> CmdResult<Vec<Board>> {
    Ok(delete(&state.store, &id).await?)
}

#[tauri::command]
pub async fn board_duplicate(state: State<'_, AppState>, id: String) -> CmdResult<Board> {
    Ok(duplicate(&state.store, &id).await?)
}

/// Writes a dashboard to a file (`.skipper-dashboard.json`).
#[tauri::command]
pub async fn board_export(app: tauri::AppHandle, id: String, path: String) -> CmdResult<()> {
    let v = super::dashboard::export_board(&app, &id).await?;
    std::fs::write(&path, serde_json::to_string_pretty(&v).map_err(anyhow::Error::from)?).map_err(|e| anyhow!("non riesco a scrivere {path}: {e}"))?;
    Ok(())
}

/// A dashboard from a file written by `board_export`.
#[tauri::command]
pub async fn board_import(app: tauri::AppHandle, path: String) -> CmdResult<super::dashboard::ImportReport> {
    let text = std::fs::read_to_string(&path).map_err(|e| anyhow!("non riesco a leggere {path}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| anyhow!("il file non è JSON valido: {e}"))?;
    Ok(super::dashboard::import_board(&app, &v).await?)
}

#[tauri::command]
pub async fn board_reorder(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<Vec<Board>> {
    Ok(reorder(&state.store, &ids).await?)
}

/// The query and path parameters of an API call with the dashboard's variables in place.
pub fn api_with_vars(a: &servers::ApiSource, vals: &BTreeMap<String, String>) -> Result<(serde_json::Map<String, Value>, serde_json::Map<String, Value>)> {
    let obj = |m: &serde_json::Map<String, Value>| -> Result<serde_json::Map<String, Value>> {
        match resolve_vars(&Value::Object(m.clone()), vals)? {
            Value::Object(o) => Ok(o),
            _ => unreachable!(),
        }
    };
    Ok((obj(&a.query)?, obj(&a.path_params)?))
}

#[tauri::command]
pub async fn board_set_vars(state: State<'_, AppState>, id: String, vars: Vec<BoardVar>) -> CmdResult<Board> {
    Ok(set_vars(&state.store, &id, vars).await?)
}

/// Call `index` of a saved box's recipe when it is a request of the personal API collection: the
/// box is read again here, so the page cannot send a request of its own.
#[tauri::command]
pub async fn board_api_call(state: State<'_, AppState>, box_id: String, index: usize, vars: Option<serde_json::Map<String, Value>>) -> CmdResult<Value> {
    let c = servers::saved_list(&state.store).await.into_iter().find(|c| c.id == box_id).ok_or_else(|| anyhow!("box non trovato"))?;
    let call = c.recipe.as_ref().and_then(|r| r.calls.get(index)).ok_or_else(|| anyhow!("chiamata non trovata nella ricetta"))?;
    let a = call.api.as_ref().ok_or_else(|| anyhow!("la chiamata non è una richiesta API"))?;
    // The variables chosen on the page count only if they are among the options written here.
    let vals = list(&state.store).await.iter().find(|b| b.id == c.board).map(|b| var_values(b, vars.as_ref())).unwrap_or_default();
    let (query, path_params) = api_with_vars(a, &vals)?;
    let sent = crate::api::strict::run(&state, &a.request, a.environment.as_deref(), &query, &path_params).await?;
    Ok(crate::api::strict::box_value(&sent)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn boards_and_their_boxes() {
        let dir = std::env::temp_dir().join(format!("connector-boards-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store::open(&dir.join("t.db")).await.unwrap();
        let a = create(&st, "  Vendite   mensili ").await.unwrap();
        assert_eq!(a.name, "Vendite mensili");
        assert!(create(&st, "vendite MENSILI").await.is_err(), "same name");
        assert!(create(&st, "Monitoraggio").await.is_err());
        let b = create(&st, "Supporto").await.unwrap();
        assert_eq!(find(&list(&st).await, "supporto").unwrap().id, b.id);
        assert!(find(&list(&st).await, "nessuna").unwrap_err().to_string().contains("Vendite mensili"));
        rename(&st, &b.id, "Assistenza").await.unwrap();
        assert!(rename(&st, &b.id, "vendite mensili").await.is_err());
        assert_eq!(reorder(&st, std::slice::from_ref(&b.id)).await.unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["Assistenza", "Vendite mensili"]);

        // A box of a dashboard: a recipe whose calls name their source.
        let recipe = |calls: Value| serde_json::from_value::<servers::Recipe>(json!({ "calls": calls, "render": "table" })).unwrap();
        let mk = |board: &str, calls: Value| SavedCall { id: String::new(), server_id: "x".into(), board: board.into(), title: "t".into(), tool: String::new(), values: Default::default(), view: "table".into(), w: 2, h: 2, gw: None, gh: None, refresh_min: 0, recipe: Some(recipe(calls)), table: Value::Null, actions: Value::Null, alert: None };
        assert!(servers::saved_save(&st, mk(&a.id, json!([{ "tool": "list" }]))).await.unwrap_err().to_string().contains("indica il suo server"));
        assert!(servers::saved_save(&st, mk(&a.id, json!([{ "server": "nessuno", "tool": "list" }]))).await.is_err());
        assert!(servers::saved_save(&st, mk(&a.id, json!([{ "server": "skipper", "tool": "worklog_hours", "api": { "request": "r" } }]))).await.is_err(), "tool and api");
        let all = servers::saved_save(&st, mk(&a.id, json!([{ "server": "skipper", "tool": "worklog_hours" }, { "api": { "request": "r", "query": { "dal": "{{lunedi}}" } } }]))).await.unwrap();
        assert_eq!(all[0].server_id, "", "no page server");
        // Skipper's tools in a box: only those that read (SKIPPER_BOX_TOOLS).
        let n = create(&st, "Notizie").await.unwrap();
        servers::saved_save(&st, mk(&n.id, json!([{ "server": "skipper", "tool": "news_read", "args": { "category": "Finanza e mercati" } }]))).await.unwrap();
        assert!(servers::saved_save(&st, mk(&n.id, json!([{ "server": "skipper", "tool": "worklog_mark_registered" }]))).await.unwrap_err().to_string().contains("news_read"));
        delete(&st, &n.id).await.unwrap();
        assert!(servers::saved_save(&st, mk(&a.id, json!([{ "api": { "request": "r", "query": { "k": "{{token}}" } } }]))).await.is_err());
        // Alerts: only on a dashboard's box, with a text and a condition, every 5-1440 minutes.
        let al = |v: Value| -> Option<servers::BoxAlert> { Some(serde_json::from_value(v).unwrap()) };
        let wk = json!([{ "server": "skipper", "tool": "worklog_hours" }]);
        let ok = servers::saved_save(&st, SavedCall { alert: al(json!({ "text": " Avvisa  se troppe ore ", "check": "return value > 8" })), ..mk(&a.id, wk.clone()) }).await.unwrap();
        let saved = ok.iter().find(|c| c.alert.is_some()).unwrap();
        assert_eq!((saved.alert.as_ref().unwrap().text.as_str(), saved.alert.as_ref().unwrap().every_min, saved.alert.as_ref().unwrap().enabled), ("Avvisa se troppe ore", 15, true));
        servers::saved_delete(&st, &saved.id).await.unwrap();
        assert!(servers::saved_save(&st, SavedCall { alert: al(json!({ "text": "x", "check": "return 1", "everyMin": 1 })), ..mk(&a.id, wk.clone()) }).await.is_err());
        assert!(servers::saved_save(&st, SavedCall { alert: al(json!({ "text": "x", "check": " " })), ..mk(&a.id, wk.clone()) }).await.is_err());
        assert!(servers::saved_save(&st, SavedCall { alert: al(json!({ "text": "x", "check": "return 1" })), ..mk("", json!([{ "tool": "t" }])) }).await.is_err(), "not on a server's page");
        // An api call on a server's page is not allowed.
        assert!(servers::saved_save(&st, mk("", json!([{ "api": { "request": "r" } }]))).await.is_err());
        servers::saved_save(&st, mk(&b.id, json!([{ "server": "skipper", "tool": "worklog_hours" }]))).await.unwrap();
        assert_eq!(boxes(&st, &a.id).await.len(), 1);
        // Variables: well formed, used by the boxes as {{var.nome}}, values only among the options.
        let per = |d: &str| BoardVar { name: "periodo".into(), label: "Periodo".into(), options: vec![VarOption { value: "oggi".into(), label: None }, VarOption { value: "settimana".into(), label: Some("Questa settimana".into()) }], default: d.into() };
        assert!(set_vars(&st, &a.id, vec![per("mese")]).await.is_err(), "default not an option");
        assert!(set_vars(&st, &a.id, vec![BoardVar { name: "Periodo!".into(), ..per("oggi") }]).await.is_err());
        assert!(set_vars(&st, &a.id, vec![BoardVar { options: vec![VarOption { value: "{{x}}".into(), label: None }, VarOption { value: "b".into(), label: None }], default: "b".into(), ..per("oggi") }]).await.is_err());
        let api_box = |q: &str| mk(&a.id, json!([{ "api": { "request": "r1", "query": { "dal": q } } }]));
        assert!(servers::saved_save(&st, api_box("{{var.periodo}}")).await.is_err(), "the variable is not there yet");
        set_vars(&st, &a.id, vec![per("oggi")]).await.unwrap();
        let with_var = servers::saved_save(&st, api_box("{{var.periodo}}")).await.unwrap().pop().unwrap();
        assert!(servers::saved_save(&st, api_box("{{token}}")).await.is_err(), "still no variables of the environment");
        assert!(set_vars(&st, &a.id, vec![]).await.is_err(), "a box uses it");
        let board = list(&st).await.into_iter().find(|x| x.id == a.id).unwrap();
        let chosen = json!({ "periodo": "settimana" });
        let bad = json!({ "periodo": "tutto&token=1" });
        assert_eq!(var_values(&board, chosen.as_object())["periodo"], "settimana");
        assert_eq!(var_values(&board, bad.as_object())["periodo"], "oggi", "not an option: the default");
        let src = with_var.recipe.as_ref().unwrap().calls[0].api.clone().unwrap();
        let (q, _) = api_with_vars(&src, &var_values(&board, chosen.as_object())).unwrap();
        assert_eq!(q["dal"], "settimana");
        assert!(resolve_vars(&json!("{{var.manca}}"), &var_values(&board, None)).is_err());
        assert_eq!(resolve_vars(&json!({ "x": ["a {{ var.periodo }} b {{oggi}}"] }), &var_values(&board, None)).unwrap(), json!({ "x": ["a oggi b {{oggi}}"] }));
        servers::saved_delete(&st, &with_var.id).await.unwrap();
        // A dragged size is kept within the grid.
        let sized = servers::saved_save(&st, SavedCall { gw: Some(9), gh: Some(1), ..mk(&a.id, wk.clone()) }).await.unwrap();
        assert_eq!((sized.last().unwrap().gw, sized.last().unwrap().gh), (Some(6), Some(2)));
        // A copy: its boxes copied with new ids, alerts suspended; a second copy gets another name.
        servers::saved_save(&st, SavedCall { alert: al(json!({ "text": "Avvisa", "check": "return value > 8" })), ..mk(&a.id, wk.clone()) }).await.unwrap();
        let copy = duplicate(&st, &a.id).await.unwrap();
        assert_eq!(copy.name, format!("{} (copia)", list(&st).await.iter().find(|x| x.id == a.id).unwrap().name));
        let theirs = boxes(&st, &copy.id).await;
        let mine = boxes(&st, &a.id).await;
        assert_eq!(theirs.len(), mine.len());
        assert!(theirs.iter().all(|c| !mine.iter().any(|o| o.id == c.id)));
        assert!(theirs.iter().all(|c| c.alert.as_ref().is_none_or(|al| !al.enabled)));
        assert!(duplicate(&st, &a.id).await.unwrap().name.ends_with("(copia 2)"));
        for b2 in list(&st).await.into_iter().filter(|x| x.name.contains("(copia")) {
            delete(&st, &b2.id).await.unwrap();
        }
        // Removing a dashboard removes its boxes only.
        delete(&st, &a.id).await.unwrap();
        assert_eq!(servers::saved_list(&st).await.len(), 1);
        assert_eq!(list(&st).await.len(), 1);
        // An old box (no board) still reads.
        let old: SavedCall = serde_json::from_value(json!({ "id": "1", "serverId": "s", "title": "t", "tool": "x" })).unwrap();
        assert!(old.board.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
