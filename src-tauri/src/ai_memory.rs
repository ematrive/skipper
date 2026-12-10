//! «Memoria dell'Assistente»: the rules and preferences the user asked the chats to remember
//! («non contare mai…», «le descrizioni in inglese»). A general part and one per MCP server
//! («Servizi MCP»), Markdown; every chat gets them in its brief at the start (`ai::chat_start`)
//! and changes them with the `memory_update` tool. Kept with the settings (so in the backups);
//! seen and corrected in Impostazioni → Assistente → Memoria.
use std::collections::BTreeMap;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

const SETTING: &str = "assistant_memory";
/// Characters of each part: the memory goes in every chat's prompt.
pub const MAX: usize = 4000;
/// The general part, as `scope` of `memory_update`.
pub const GENERAL: &str = "general";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Memory {
    pub general: String,
    /// MCP server id → its part.
    pub servers: BTreeMap<String, String>,
}

pub async fn get(store: &crate::store::Store) -> Memory {
    store.get_setting::<Memory>(SETTING).await.ok().flatten().unwrap_or_default()
}

pub async fn save(store: &crate::store::Store, m: &Memory) -> Result<()> {
    let mut m = m.clone();
    m.general = m.general.trim().to_string();
    m.servers = m.servers.into_iter().map(|(k, v)| (k, v.trim().to_string())).filter(|(_, v)| !v.is_empty()).collect();
    for part in std::iter::once(&m.general).chain(m.servers.values()) {
        if part.chars().count() > MAX {
            bail!("la memoria è piena (al massimo {MAX} caratteri per parte): togli qualcosa");
        }
    }
    store.set_setting(SETTING, Some(&m)).await
}

/// `text` with each of `add` as a `- …` line (once, ignoring case) and without the lines that
/// contain one of `remove` (ignoring case).
pub fn edit(text: &str, add: &[String], remove: &[String]) -> String {
    let norm = |l: &str| l.trim().trim_start_matches(['-', '*']).trim().to_lowercase();
    let mut lines: Vec<String> = text.lines().map(str::to_string).filter(|l| {
        let n = norm(l);
        !remove.iter().map(|r| r.trim().to_lowercase()).any(|r| !r.is_empty() && n.contains(&r))
    }).collect();
    for a in add.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        if !lines.iter().any(|l| norm(l) == norm(a)) {
            lines.push(format!("- {}", a.trim_start_matches(['-', '*']).trim()));
        }
    }
    lines.join("\n").trim().to_string()
}

/// The memory for a chat's brief: the general part and those of `servers` (id, name), or "".
pub fn brief(m: &Memory, servers: &[(String, String)]) -> String {
    let mut parts = vec![];
    if !m.general.trim().is_empty() {
        parts.push(format!("In generale:\n{}", m.general.trim()));
    }
    for (id, name) in servers {
        if let Some(t) = m.servers.get(id).filter(|t| !t.trim().is_empty()) {
            parts.push(format!("Per «{name}»:\n{}", t.trim()));
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    format!(
        "\n\n<memoria>\nRegole e preferenze che l'utente ti ha chiesto di ricordare (le cambi con `memory_update`): seguile.\n{}\n</memoria>",
        parts.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_adds_once_and_removes() {
        let t = edit("", &["Descrizioni in inglese".into()], &[]);
        assert_eq!(t, "- Descrizioni in inglese");
        let t = edit(&t, &["descrizioni in inglese".into(), "- Mai progetto-x".into()], &[]);
        assert_eq!(t, "- Descrizioni in inglese\n- Mai progetto-x");
        assert_eq!(edit(&t, &[], &["PROGETTO".into(), "".into()]), "- Descrizioni in inglese");
    }

    #[test]
    fn brief_only_the_chat_servers() {
        let m = Memory { general: "- Rispondi breve".into(), servers: [("t1".to_string(), "- Ore in inglese".to_string()), ("x".into(), "- Altro".into())].into() };
        let b = brief(&m, &[("t1".into(), "tracker".into())]);
        assert!(b.contains("Rispondi breve") && b.contains("Per «tracker»") && b.contains("Ore in inglese"));
        assert!(!b.contains("Altro"));
        assert_eq!(brief(&Memory::default(), &[("t1".into(), "tracker".into())]), "");
    }

    #[tokio::test]
    async fn save_limits_and_trims() {
        let dir = std::env::temp_dir().join(format!("connector-memory-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::Store::open(&dir.join("t.db")).await.unwrap();
        save(&store, &Memory { general: " - a \n".into(), servers: [("s".to_string(), "  ".to_string())].into() }).await.unwrap();
        assert_eq!(get(&store).await, Memory { general: "- a".into(), servers: Default::default() });
        assert!(save(&store, &Memory { general: "x".repeat(MAX + 1), ..Default::default() }).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
