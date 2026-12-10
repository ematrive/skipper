//! Version helpers. Skipper updates itself from the GitHub releases through Tauri's updater
//! (`plugins.updater` in tauri.conf.json, src/features/update/update.ts); until 1.46 the new
//! versions were read from the team archive, where `scripts/publish-team.sh` still puts them
//! for the apps not yet moved.

/// `1.10.0` > `1.9.2`; a pre-release suffix sorts before the plain version.
pub fn newer(candidate: &str, current: &str) -> bool {
    fn parse(v: &str) -> (Vec<u64>, bool) {
        let v = v.trim().trim_start_matches('v');
        let (core, pre) = match v.split_once('-') {
            Some((c, _)) => (c, true),
            None => (v, false),
        };
        (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre)
    }
    let ((mut a, a_pre), (mut b, b_pre)) = (parse(candidate), parse(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    match a.cmp(&b) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => !a_pre && b_pre,
    }
}

/// The app was called Connector: true while /Applications/Connector.app is still there next to
/// this one (Skipper), to remind the user to trash it.
#[tauri::command]
pub fn old_app_present() -> bool {
    let old = std::path::Path::new("/Applications/Connector.app");
    let running_it = std::env::current_exe().is_ok_and(|p| p.starts_with(old));
    cfg!(target_os = "macos") && old.exists() && !running_it
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(newer("1.3.0", "1.2.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("2.0", "1.99.99"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.1.9", "1.2.0"));
        assert!(newer("1.2.0", "1.2.0-beta.1"));
        assert!(!newer("1.3.0-beta.1", "1.3.0"));
    }
}
