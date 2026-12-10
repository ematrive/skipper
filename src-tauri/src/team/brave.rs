//! Brave mode visible to the team: while passwordless sudo is on for a shared server, a small
//! encrypted notice in the archive (`brave/<server id>.json`) tells colleagues who switched it
//! on, why and until when. Best effort: written on activation and extension, deleted on
//! revocation and expiry, ignored by readers once past `until`.
use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::crypto::{self, TeamKey};
use super::repo::{Envelope, Repo};
use crate::manager::AppState;
use crate::mcp::brave::{Grant, Scope};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BraveNotice {
    pub server_id: String,
    pub server_name: String,
    /// The colleague's name in the team.
    pub by: String,
    pub since: String,
    pub until: String,
    pub reason: String,
    pub scope: Scope,
}

fn aad(id: &str) -> Vec<u8> {
    format!("brave:{id}").into_bytes()
}

/// Publishes (`Some`) or withdraws (`None`) the notice of a server, if it is shared.
pub async fn publish(state: &AppState, server_id: &str, grant: Option<&Grant>) -> Result<()> {
    let server = state.store.get_server(server_id).await?;
    if server.share.is_none() || uuid::Uuid::parse_str(server_id).is_err() {
        return Ok(());
    }
    let (repo, key, settings) = super::open(state).await?;
    let envelope = match grant {
        Some(g) => {
            let n = BraveNotice {
                server_id: server_id.to_string(),
                server_name: server.name.clone(),
                by: settings.display_name.clone(),
                since: g.since.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                until: g.until.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                reason: g.reason.clone(),
                scope: g.scope,
            };
            let payload = crypto::seal(&key, &aad(server_id), &serde_json::to_vec(&n)?)?;
            Some(Envelope { v: 1, id: server_id.to_string(), updated_by: settings.display_name, updated_at: Utc::now().to_rfc3339(), payload })
        }
        None => None,
    };
    repo.write_brave(server_id, envelope.as_ref()).await
}

/// The notices still running (a past `until`, or one that does not open, is ignored).
pub async fn list(repo: &Repo, key: &TeamKey) -> Result<Vec<BraveNotice>> {
    let now = Utc::now();
    Ok(repo
        .pull_brave()
        .await?
        .into_iter()
        .filter_map(|e| {
            let plain = crypto::open(key, &aad(&e.id), &e.payload).ok()?;
            let n: BraveNotice = serde_json::from_slice(&plain).ok()?;
            let until = chrono::DateTime::parse_from_rfc3339(&n.until).ok()?;
            (n.server_id == e.id && until > now).then_some(n)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::crypto::{KdfParams, new_meta};
    use crate::team::repo::Transport;

    #[tokio::test]
    async fn notices_in_the_archive() {
        let dir = std::env::temp_dir().join(format!("connector team brave {}", uuid::Uuid::new_v4()));
        let repo = Repo::new(Transport::Local, dir.to_str().unwrap());
        let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        repo.init(&meta).await.unwrap();
        assert!(list(&repo, &key).await.unwrap().is_empty(), "no folder yet");
        let note = |id: &str, mins: i64| {
            let n = BraveNotice { server_id: id.into(), server_name: "Test".into(), by: "Mario".into(), since: Utc::now().to_rfc3339(), until: (Utc::now() + chrono::Duration::minutes(mins)).to_rfc3339(), reason: "disco".into(), scope: Scope::Services };
            let payload = crypto::seal(&key, &aad(id), &serde_json::to_vec(&n).unwrap()).unwrap();
            Envelope { v: 1, id: id.into(), updated_by: "Mario".into(), updated_at: "now".into(), payload }
        };
        let (a, b) = (uuid::Uuid::new_v4().to_string(), uuid::Uuid::new_v4().to_string());
        repo.write_brave(&a, Some(&note(&a, 30))).await.unwrap();
        repo.write_brave(&b, Some(&note(&b, -1))).await.unwrap();
        let l = list(&repo, &key).await.unwrap();
        assert_eq!(l.len(), 1, "the expired one is ignored");
        assert_eq!((l[0].server_id.as_str(), l[0].by.as_str(), l[0].scope), (a.as_str(), "Mario", Scope::Services));
        // A notice moved under another server's name does not open.
        let moved = Envelope { id: b.clone(), ..note(&a, 30) };
        repo.write_brave(&b, Some(&moved)).await.unwrap();
        assert_eq!(list(&repo, &key).await.unwrap().len(), 1);
        repo.write_brave(&a, None).await.unwrap();
        assert!(list(&repo, &key).await.unwrap().is_empty());
        assert!(repo.write_brave("../x", None).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
