//! The npm registry: the latest version of a package (agents on the servers, Node-RED modules).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Latest version of a package (cached for an hour; None offline or for a package the public
/// registry does not have).
pub async fn latest(pkg: &str) -> Option<String> {
    static CACHE: LazyLock<Mutex<HashMap<String, (Instant, String)>>> = LazyLock::new(Default::default);
    if let Some((at, v)) = CACHE.lock().unwrap().get(pkg)
        && at.elapsed() < Duration::from_secs(3600)
    {
        return Some(v.clone());
    }
    let url = format!("https://registry.npmjs.org/{}/latest", pkg.replace('/', "%2F"));
    let body = crate::http::client().get(url).timeout(Duration::from_secs(5)).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    let v: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let latest = v.get("version")?.as_str()?.to_string();
    CACHE.lock().unwrap().insert(pkg.to_string(), (Instant::now(), latest.clone()));
    Some(latest)
}

/// "opencode 2.2.5" / "2.1.319 (Claude Code)" / "codex-cli 0.46.0" → [2, 2, 5].
pub fn semver(v: &str) -> Option<Vec<u64>> {
    let w = v.split(|c: char| !c.is_ascii_digit() && c != '.').find(|w| w.split('.').filter(|p| !p.is_empty()).count() >= 2)?;
    w.split('.').filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect()
}

/// `latest` is newer than `have` (both readable).
pub fn newer(have: &str, latest: &str) -> bool {
    matches!((semver(have), semver(latest)), (Some(h), Some(l)) if h < l)
}
