//! Investigations of the servers shared with the team: in the archive as `inv/<id>.json` (one
//! encrypted envelope each) and their screenshots as `inv/<id>/<n>.json`, read only when someone
//! opens them. The original text of the report and the Gmail thread stay on the Mac that has
//! them; colleagues get what the agent gets (masked when chosen). Between two copies the newer
//! one wins for title, report, guide, status and outcome; the histories are merged.
use std::collections::HashSet;

use anyhow::{Context, Result, anyhow};
use base64::Engine;

use super::crypto::{self, TeamKey};
use super::repo::{CasResult, Envelope, Expect, Repo};
use crate::manager::AppState;
use crate::mcp::investigate::{self, Investigation};
use crate::store::Store;

const FORMAT: u32 = 1;

fn aad(id: &str) -> Vec<u8> {
    format!("inv:{id}").into_bytes()
}

fn image_aad(id: &str, n: usize) -> Vec<u8> {
    format!("invimg:{id}:{n}").into_bytes()
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// What goes to the archive: no original text, no Gmail thread, none of this Mac's marks.
pub fn shared_copy(inv: &Investigation) -> Investigation {
    Investigation { text: String::new(), gmail_thread: None, team_dirty: false, images_dirty: false, published: false, remote: false, ..inv.clone() }
}

/// The local copy (if any) with the archive's merged in.
pub fn merge(local: Option<&Investigation>, remote: Investigation) -> Investigation {
    let Some(l) = local else {
        // A colleague's: what the agent gets stands for the original text.
        return Investigation { text: remote.sent_text.clone(), remote: true, published: true, ..remote };
    };
    let mut m = if remote.updated_at > l.updated_at {
        let text = if l.remote { remote.sent_text.clone() } else { l.text.clone() };
        Investigation {
            text,
            gmail_thread: l.gmail_thread.clone(),
            remote: l.remote,
            team_dirty: l.team_dirty,
            images_dirty: l.images_dirty,
            events: l.events.clone(),
            ..remote.clone()
        }
    } else {
        l.clone()
    };
    m.published = true;
    for e in remote.events {
        if !m.events.iter().any(|x| x.at == e.at && x.text == e.text) {
            m.events.push(e);
        }
    }
    m.events.sort_by(|a, b| a.at.cmp(&b.at));
    if m.by.is_empty() {
        m.by = if remote.by.is_empty() { l.by.clone() } else { remote.by };
    }
    m
}

fn seal(key: &TeamKey, by: &str, inv: &Investigation) -> Result<Envelope> {
    Ok(Envelope { v: FORMAT, id: inv.id.clone(), updated_by: by.to_string(), updated_at: now(), payload: crypto::seal(key, &aad(&inv.id), &serde_json::to_vec(&shared_copy(inv))?)? })
}

fn open(key: &TeamKey, env: &Envelope) -> Result<Investigation> {
    if env.v != FORMAT {
        anyhow::bail!("formato {} non supportato da questa versione", env.v);
    }
    let plain = crypto::open(key, &aad(&env.id), &env.payload)?;
    let inv: Investigation = serde_json::from_slice(&plain).context("indagine non valida")?;
    if inv.id != env.id {
        anyhow::bail!("indagine con un id diverso dal file");
    }
    Ok(inv)
}

/// Is the investigation's server shared with the team (and still on this Mac)?
async fn shared_server(store: &Store, server_id: &str) -> bool {
    store.find_server(server_id).await.ok().flatten().is_some_and(|s| s.share.is_some())
}

/// After a change from an agent: in the archive at once if the server is shared. The answer
/// to the agent says how it went (it is never an error: it stays to publish at the next sync).
pub async fn publish(state: &AppState, id: &str) -> String {
    match publish_now(state, id).await {
        Ok(false) => String::new(),
        Ok(true) => " Il team la vede aggiornata.".into(),
        Err(e) => {
            log::warn!("indagine {id} non pubblicata nel team: {e:#}");
            " Non è ancora nell'archivio del team (non raggiungibile): Skipper la pubblica alla prossima sincronizzazione.".into()
        }
    }
}

/// Writes an investigation of a shared server to the archive; `false` for the other servers.
pub async fn publish_now(state: &AppState, id: &str) -> Result<bool> {
    let inv = investigate::get(state, id).await?;
    if !shared_server(&state.store, &inv.server_id).await {
        return Ok(false);
    }
    let (repo, key, settings) = super::open(state).await?;
    publish_with(state, &repo, &key, &settings.display_name, id).await?;
    Ok(true)
}

/// Read, merge, compare-and-swap (a colleague may be writing the same one), then the screenshots.
async fn publish_with(state: &AppState, repo: &Repo, key: &TeamKey, me: &str, id: &str) -> Result<()> {
    for _ in 0..4 {
        let mut inv = investigate::get(state, id).await?;
        if inv.by.is_empty() && !inv.remote {
            inv.by = me.to_string();
        }
        let current = repo.pull_inv(Some(id)).await?.unwrap_or_default().into_iter().next();
        let merged = match &current {
            Some(e) => merge(Some(&inv), open(key, &e.envelope)?),
            None => inv.clone(),
        };
        let env = seal(key, me, &merged)?;
        let expect = match &current {
            Some(e) => Expect::Rev(&e.rev),
            None => Expect::Absent,
        };
        if let CasResult::Conflict(_) = repo.write_inv(id, Some(&env), expect).await? {
            continue;
        }
        // The first time (one from before the team, too) the screenshots go with it.
        if inv.images_dirty || (!inv.published && !inv.remote) {
            let mut sealed = vec![];
            for (n, (name, mime, bytes)) in state.store.investigation_images(id).await?.into_iter().enumerate() {
                let plain = serde_json::to_vec(&serde_json::json!({ "name": name, "mime": mime, "data": base64::engine::general_purpose::STANDARD.encode(&bytes) }))?;
                sealed.push(Envelope { v: FORMAT, id: id.to_string(), updated_by: me.to_string(), updated_at: now(), payload: crypto::seal(key, &image_aad(id, n), &plain)? });
            }
            repo.write_inv_images(id, &sealed).await?;
        }
        // What changed here meanwhile (a note from the agent) stays to publish.
        let after = investigate::get(state, id).await?;
        let changed = after.updated_at != inv.updated_at || after.events.len() != inv.events.len();
        let images_changed = after.images.len() != inv.images.len() || after.images.iter().zip(&inv.images).any(|(a, b)| a.name != b.name || a.size != b.size);
        let mut fin = merge(Some(&after), shared_copy(&merged));
        fin.team_dirty = changed;
        fin.images_dirty = images_changed && after.images_dirty;
        fin.published = true;
        investigate::put(state, &fin).await?;
        return Ok(());
    }
    Err(anyhow!("l'indagine cambia di continuo nell'archivio del team: riprova"))
}

/// Removes an investigation from the archive (deleted here on a shared server). Before the
/// local delete: if the archive cannot be reached nothing is deleted, or it would come back.
pub async fn unpublish(state: &AppState, inv: &Investigation) -> Result<()> {
    if !inv.published || !shared_server(&state.store, &inv.server_id).await {
        return Ok(());
    }
    let (repo, _, _) = super::open(state).await?;
    repo.write_inv(&inv.id, None, Expect::Any).await?;
    Ok(())
}

/// A server no longer shared (or deleted): its investigations leave the archive and stay here
/// as never published (shared again, they go back instead of looking deleted by a colleague).
pub async fn unpublish_server(state: &AppState, repo: &Repo, server_id: &str) -> Result<()> {
    for mut inv in investigate::list(state, Some(server_id)).await? {
        repo.write_inv(&inv.id, None, Expect::Any).await?;
        inv.published = false;
        inv.team_dirty = true;
        inv.images_dirty = false;
        investigate::put(state, &inv).await?;
    }
    Ok(())
}

/// A server that left the team (removed by a colleague): its colleagues' investigations go;
/// this Mac's stay as never published (if the server is shared again they go back, instead of
/// looking deleted by a colleague).
pub async fn forget_server(store: &Store, server_id: &str) -> Result<()> {
    for v in store.list_investigations(Some(server_id)).await? {
        let Ok(mut inv) = serde_json::from_value::<Investigation>(v) else { continue };
        if inv.remote {
            store.delete_investigation(&inv.id).await?;
        } else if inv.published {
            inv.published = false;
            inv.team_dirty = true;
            store.put_investigation(&inv.id, &inv.server_id, &serde_json::to_value(&inv)?).await?;
        }
    }
    Ok(())
}

/// The screenshots of a colleague's investigation, from the archive the first time they are needed.
pub async fn fetch_images(state: &AppState, inv: &Investigation) -> Result<()> {
    if inv.images.is_empty() || !inv.published || state.store.investigation_images(&inv.id).await?.len() >= inv.images.len() {
        return Ok(());
    }
    let (repo, key, _) = super::open(state).await.context("screenshot dell'indagine nell'archivio del team")?;
    let mut stored = vec![];
    for n in 0..inv.images.len() {
        let env = repo.read_inv_image(&inv.id, n).await?.ok_or_else(|| anyhow!("screenshot {} non ancora nell'archivio del team", n + 1))?;
        let plain = crypto::open(&key, &image_aad(&inv.id, n), &env.payload)?;
        let v: serde_json::Value = serde_json::from_slice(&plain)?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let bytes = base64::engine::general_purpose::STANDARD.decode(s("data")).context("screenshot non valido")?;
        stored.push((s("name"), s("mime"), bytes));
    }
    state.store.set_investigation_images(&inv.id, &stored).await
}

/// At each team sync: what is still to publish goes, then the archive comes in. Returns how
/// many investigations changed on this Mac.
pub async fn sync(state: &AppState, repo: &Repo, key: &TeamKey, me: &str) -> Result<usize> {
    let shared: HashSet<String> = state.store.list_servers().await?.into_iter().filter(|s| s.share.is_some()).map(|s| s.id).collect();
    for inv in investigate::list(state, None).await? {
        if shared.contains(&inv.server_id)
            && (inv.team_dirty || inv.images_dirty || !inv.published)
            && let Err(e) = publish_with(state, repo, key, me, &inv.id).await
        {
            log::warn!("indagine {} non pubblicata nel team: {e:#}", inv.id);
        }
    }
    let mut changed = 0;
    let mut seen = HashSet::new();
    // No `inv` folder at all is not «everything deleted»: nothing is removed here then.
    let Some(entries) = repo.pull_inv(None).await? else { return Ok(0) };
    for e in entries {
        seen.insert(e.envelope.id.clone());
        let remote = match open(key, &e.envelope) {
            Ok(r) => r,
            Err(err) => {
                log::warn!("indagine del team {} non leggibile: {err:#}", e.envelope.id);
                continue;
            }
        };
        if !shared.contains(&remote.server_id) {
            continue;
        }
        let local = investigate::get(state, &remote.id).await.ok();
        let merged = merge(local.as_ref(), remote);
        if local.as_ref().is_some_and(|l| serde_json::to_value(l).ok() == serde_json::to_value(&merged).ok()) {
            continue;
        }
        // Other screenshots in the newer copy: the old ones go, the new ones come when opened.
        if let Some(l) = &local
            && (l.images.len() != merged.images.len() || l.images.iter().zip(&merged.images).any(|(a, b)| a.name != b.name || a.size != b.size))
        {
            state.store.set_investigation_images(&merged.id, &[]).await?;
        }
        investigate::put(state, &merged).await?;
        changed += 1;
    }
    // Published, unchanged here and gone from the archive: a colleague deleted it.
    for inv in investigate::list(state, None).await? {
        if shared.contains(&inv.server_id) && inv.published && !inv.team_dirty && !seen.contains(&inv.id) {
            state.store.delete_investigation(&inv.id).await?;
            changed += 1;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::investigate::Event;
    use crate::team::crypto::{KdfParams, new_meta};
    use crate::team::repo::Transport;

    fn inv(id: &str, at: &str) -> Investigation {
        Investigation {
            id: id.into(),
            server_id: "s".into(),
            title: "Ordine bloccato".into(),
            text: "mario@example.com scrive: l'ordine 42 è fermo".into(),
            sent_text: "••• scrive: l'ordine 42 è fermo".into(),
            status: "aperta".into(),
            gmail_thread: Some("thread".into()),
            by: "Mario".into(),
            updated_at: at.into(),
            events: vec![Event { at: "2026-12-01T10:00:00Z".into(), text: "avviato".into() }],
            ..Default::default()
        }
    }

    #[test]
    fn the_original_text_stays_here() {
        let c = shared_copy(&inv("a", "1"));
        assert!(c.text.is_empty() && c.gmail_thread.is_none());
        let got = merge(None, c);
        assert!(got.remote && got.published);
        assert_eq!(got.text, got.sent_text, "a colleague sees what the agent got");
    }

    #[test]
    fn newer_wins_and_histories_merge() {
        let mut mine = inv("a", "2026-12-01T10:00:00Z");
        mine.events.push(Event { at: "2026-12-01T10:05:00Z".into(), text: "nota mia".into() });
        let mut theirs = shared_copy(&inv("a", "2026-12-01T11:00:00Z"));
        theirs.status = "chiusa".into();
        theirs.outcome = "lock rimasto appeso".into();
        theirs.reply = "Gentile Mario, abbiamo risolto.".into();
        theirs.tone = "lei".into();
        theirs.events.push(Event { at: "2026-12-01T10:30:00Z".into(), text: "Chiusa da Claude Code".into() });
        let m = merge(Some(&mine), theirs.clone());
        assert_eq!(m.status, "chiusa");
        assert_eq!((m.reply.as_str(), m.tone.as_str()), ("Gentile Mario, abbiamo risolto.", "lei"));
        assert_eq!(m.text, mine.text, "the original text is kept");
        assert_eq!(m.gmail_thread.as_deref(), Some("thread"));
        assert_eq!(m.events.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["avviato", "nota mia", "Chiusa da Claude Code"]);
        // Older copy: the scalars stay, the history is merged all the same.
        let mut old = theirs;
        old.updated_at = "2026-11-30T00:00:00Z".into();
        let m = merge(Some(&mine), old);
        assert_eq!(m.status, "aperta");
        assert_eq!(m.events.len(), 3);
    }

    #[tokio::test]
    async fn through_the_archive() {
        let dir = std::env::temp_dir().join(format!("connector team inv {}", uuid::Uuid::new_v4()));
        let repo = Repo::new(Transport::Local, dir.to_str().unwrap());
        let (meta, key) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        repo.init(&meta).await.unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let i = inv(&id, "1");
        let env = seal(&key, "Mario", &i).unwrap();
        assert!(!serde_json::to_string(&env).unwrap().contains("mario@example.com"));
        assert!(matches!(repo.write_inv(&id, Some(&env), Expect::Absent).await.unwrap(), CasResult::Done { .. }));
        let got = repo.pull_inv(None).await.unwrap().unwrap();
        assert_eq!(got.len(), 1);
        let back = open(&key, &got[0].envelope).unwrap();
        assert_eq!(back.sent_text, i.sent_text);
        assert!(back.text.is_empty());
        assert_eq!(repo.pull_inv(Some(&id)).await.unwrap().unwrap()[0].rev, got[0].rev);
        // Screenshots: written, read one at a time, then removed with the investigation.
        let img = Envelope { v: FORMAT, id: id.clone(), updated_by: "Mario".into(), updated_at: now(), payload: crypto::seal(&key, &image_aad(&id, 0), b"png").unwrap() };
        repo.write_inv_images(&id, &[img.clone(), img]).await.unwrap();
        assert!(repo.read_inv_image(&id, 1).await.unwrap().is_some());
        repo.write_inv_images(&id, &[]).await.unwrap();
        assert!(repo.read_inv_image(&id, 0).await.unwrap().is_none());
        repo.write_inv(&id, None, Expect::Any).await.unwrap();
        assert!(repo.pull_inv(None).await.unwrap().unwrap().is_empty());
        assert!(repo.write_inv("../x", None, Expect::Any).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
