//! Saved requests used as health checks by the monitor: status expected, maximum time and
//! text the body must contain. The setting is personal (not shared with the team).
use std::collections::HashMap;
use std::time::Instant;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{all_items, effective, env_vars, resolve, send, ApiItem, ApiRequest, ApiResponse};
use crate::manager::AppState;
use crate::sinlog::health::{classify, Level};
use crate::sinlog::multi::DashboardCheck;
use crate::store::Store;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HealthConfig {
    pub enabled: bool,
    /// `2xx` (also when empty), `200`, `200,204`, `2xx,301`…
    pub expect: String,
    /// Slower than this: «attenzione».
    pub max_ms: Option<u64>,
    /// Text the body must contain.
    pub contains: String,
    /// Environment for the variables (the API tool's selection is per window).
    pub env_id: Option<String>,
}

/// A request checked by the monitor.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthTarget {
    pub id: String,
    pub server_id: String,
    pub server_name: String,
    pub group: String,
    pub production: bool,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(skip)]
    pub health: HealthConfig,
    #[serde(skip)]
    pub request: Option<ApiRequest>,
}

impl HealthTarget {
    /// «Server / API nome» for notifications and the menu bar.
    pub fn full_name(&self) -> String {
        format!("{} / API {}", self.server_name, self.name)
    }
}

/// Requests with the health check on, with their server (requests of removed servers are skipped).
pub async fn targets(store: &Store) -> Result<Vec<HealthTarget>> {
    let items = all_items(store).await?;
    if !items.iter().any(|i| i.data["health"]["enabled"].as_bool() == Some(true)) {
        return Ok(vec![]);
    }
    let mut servers: HashMap<String, crate::model::ServerConfig> = store.list_servers().await?.into_iter().map(|s| (s.id.clone(), s)).collect();
    // The requests of Questo Mac (API tab of the Mac) are checked too.
    if items.iter().any(|i| crate::localenv::is_local(&i.server_id)) {
        let local = crate::model::ServerConfig { id: crate::localenv::LOCAL_ID.into(), name: "Questo Mac".into(), ..Default::default() };
        servers.insert(local.id.clone(), local);
    }
    let mut by_server: HashMap<&str, Vec<&ApiItem>> = HashMap::new();
    for it in &items {
        by_server.entry(it.server_id.as_str()).or_default().push(it);
    }
    let mut out = Vec::new();
    // Only methods that do not change data: a check runs every few minutes, unattended.
    for it in items.iter().filter(|i| i.kind == "request" && i.data["health"]["enabled"].as_bool() == Some(true) && super::is_safe(i.data["method"].as_str().unwrap_or("GET"))) {
        let Some(server) = servers.get(&it.server_id) else { continue };
        let health: HealthConfig = serde_json::from_value(it.data["health"].clone()).unwrap_or_default();
        let siblings: Vec<ApiItem> = by_server.get(it.server_id.as_str()).map(|v| v.iter().map(|i| (*i).clone()).collect()).unwrap_or_default();
        out.push(HealthTarget {
            id: it.id.clone(),
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            group: server.group.clone(),
            production: server.production,
            name: it.data["name"].as_str().unwrap_or("").to_string(),
            method: it.data["method"].as_str().unwrap_or("GET").to_ascii_uppercase(),
            url: it.data["url"].as_str().unwrap_or("").to_string(),
            health,
            request: effective(&siblings, it).ok(),
        });
    }
    Ok(out)
}

/// `2xx`, `200`, `200,204`, `2xx,301`: empty means 2xx.
pub fn status_ok(expect: &str, status: u16) -> bool {
    let parts: Vec<&str> = expect.split([',', ' ', ';']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return (200..300).contains(&status);
    }
    parts.iter().any(|p| {
        let p = p.to_ascii_lowercase();
        match p.strip_suffix("xx") {
            Some(d) => d.parse::<u16>().is_ok_and(|d| status / 100 == d),
            None => p.parse::<u16>() == Ok(status),
        }
    })
}

/// The outcome of a check, in the monitor's terms.
pub fn judge(h: &HealthConfig, r: &Result<ApiResponse>, ms: u128) -> DashboardCheck {
    match r {
        Err(e) => {
            let msg = format!("{e:#}");
            DashboardCheck { ok: false, latency_ms: ms, level: Level::Bad, notes: vec![msg.clone()], error_kind: Some(classify(&msg)), error: Some(msg), ..Default::default() }
        }
        Ok(resp) => {
            let mut notes = Vec::new();
            let mut level = Level::Ok;
            if !status_ok(&h.expect, resp.status) {
                level = Level::Bad;
                notes.push(format!("risposta {} {} (attesa {})", resp.status, resp.status_text, if h.expect.trim().is_empty() { "2xx" } else { h.expect.trim() }));
            }
            let needle = h.contains.trim();
            if !needle.is_empty() && (resp.body_base64 || !resp.body.contains(needle)) {
                level = Level::Bad;
                notes.push(format!("la risposta non contiene «{needle}»"));
            }
            if let Some(max) = h.max_ms.filter(|m| *m > 0)
                && resp.elapsed_ms > max
            {
                if level == Level::Ok {
                    level = Level::Warn;
                }
                notes.push(format!("lenta: {} ms (massimo {max} ms)", resp.elapsed_ms));
            }
            DashboardCheck { ok: true, latency_ms: resp.elapsed_ms as u128, version: format!("HTTP {}", resp.status), level, notes, ..Default::default() }
        }
    }
}

/// Runs a health check (variables from its environment).
pub async fn check(state: &AppState, t: &HealthTarget) -> DashboardCheck {
    let start = Instant::now();
    let r = async {
        let req = t.request.clone().ok_or_else(|| anyhow::anyhow!("richiesta salvata non valida"))?;
        let (vars, keep) = env_vars(&state.store, t.health.env_id.as_deref(), false).await?;
        let resolved = resolve(&req, &vars, &keep)?;
        send(state, &t.server_id, &resolved).await
    }
    .await;
    judge(&t.health, &r, start.elapsed().as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_status() {
        assert!(status_ok("", 204));
        assert!(!status_ok("", 302));
        assert!(status_ok("200, 204", 204));
        assert!(!status_ok("200", 201));
        assert!(status_ok("2xx,301", 301));
        assert!(status_ok("4XX", 404));
    }

    fn resp(status: u16, body: &str, ms: u64) -> ApiResponse {
        ApiResponse { status, status_text: String::new(), http_version: String::new(), headers: vec![], body: body.into(), body_base64: false, size: 0, truncated: false, elapsed_ms: ms, ttfb_ms: ms, url: String::new(), redirects: vec![], via: "direct".into(), at: String::new() }
    }

    #[test]
    fn levels() {
        let h = HealthConfig { enabled: true, expect: String::new(), max_ms: Some(500), contains: "\"ok\"".into(), env_id: None };
        assert_eq!(judge(&h, &Ok(resp(200, r#"{"status":"ok"}"#, 100)), 100).level, Level::Ok);
        let slow = judge(&h, &Ok(resp(200, r#"{"status":"ok"}"#, 900)), 900);
        assert_eq!(slow.level, Level::Warn);
        assert!(slow.notes[0].contains("900 ms"));
        assert_eq!(judge(&h, &Ok(resp(200, r#"{"status":"ko"}"#, 100)), 100).level, Level::Bad);
        assert_eq!(judge(&h, &Ok(resp(503, "", 100)), 100).level, Level::Bad);
        let down = judge(&h, &Err(anyhow::anyhow!("x non raggiungibile: connection refused")), 5);
        assert!(!down.ok && down.level == Level::Bad && down.error_kind.is_some());
    }
}
