//! Secrets of Skipper. On the Mac they live in the «cassaforte» (`vault.rs`): one encrypted file
//! whose key is the only keychain item, so macOS asks once per update instead of once per saved
//! password (without an Apple Team ID it forgets «Consenti sempre» at every build). Items of the old
//! keychain (one per secret) move into the vault the first time they are needed. Without the vault
//! (tests, or its key could not be read) the keychain is used item by item, as before.
//! Everything is also cached in memory for the life of the app; read errors are not cached.
use anyhow::{Context, Result};
use keyring::Entry;

use crate::vault::{self, Lookup};

pub const SERVICE: &str = "it.sintattica.connector";

pub const DB_PASSWORD: &str = "db";
pub const SSH_SECRET: &str = "ssh";

/// Team archive entries: `team:key` (derived key, never the passphrase) and `team:ssh`.
pub const TEAM: &str = "team";
pub const TEAM_KEY: &str = "key";

/// Unit tests use an in-memory keychain (integration tests still hit the real one).
#[cfg(test)]
static MEM: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

/// Account → value known in this run; None = not there.
static CACHE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Option<String>>>> = std::sync::LazyLock::new(Default::default);

fn cached(account: &str) -> Option<Option<String>> {
    CACHE.lock().unwrap().get(account).cloned()
}

fn remember(account: &str, v: Option<String>) {
    CACHE.lock().unwrap().insert(account.to_string(), v);
}

fn entry(account: &str) -> Result<Entry> {
    Entry::new(SERVICE, account).context("keychain non disponibile")
}

/// The old way: one keychain item per secret.
async fn keychain_get(account: &str) -> Result<Option<String>> {
    let account = account.to_string();
    tokio::task::spawn_blocking(move || match entry(&account)?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(anyhow::Error::new(e).context("lettura dal keychain")),
    })
    .await?
}

pub async fn get(conn_id: &str, kind: &str) -> Result<Option<String>> {
    #[cfg(test)]
    return Ok(MEM.lock().unwrap().get(&format!("{conn_id}:{kind}")).cloned());
    #[allow(unreachable_code)]
    {
        let account = format!("{conn_id}:{kind}");
        if let Some(v) = cached(&account) {
            return Ok(v);
        }
        let v = match vault::get().await {
            Some(vt) => match vt.lookup(&account) {
                Lookup::Found(v) => Some(v),
                Lookup::Absent => None,
                // Not migrated yet: read the old item once and keep it in the vault (the old item
                // stays where it is, for a downgrade).
                Lookup::Unknown => {
                    let v = keychain_get(&account).await?;
                    let (vt, a, val) = (vt.clone(), account.clone(), v.clone());
                    tokio::task::spawn_blocking(move || vt.record(&a, val.as_deref())).await??;
                    v
                }
            },
            None => keychain_get(&account).await?,
        };
        remember(&account, v.clone());
        Ok(v)
    }
}

pub async fn set(conn_id: &str, kind: &str, value: &str) -> Result<()> {
    #[cfg(test)]
    {
        MEM.lock().unwrap().insert(format!("{conn_id}:{kind}"), value.to_string());
        return Ok(());
    }
    #[allow(unreachable_code)]
    let account = format!("{conn_id}:{kind}");
    let (a, v) = (account.clone(), value.to_string());
    match vault::get().await {
        Some(vt) => tokio::task::spawn_blocking(move || vt.set(&a, &v).context("scrittura nella cassaforte delle password")).await??,
        None => tokio::task::spawn_blocking(move || entry(&a)?.set_password(&v).context("scrittura nel keychain")).await??,
    }
    remember(&account, Some(value.to_string()));
    Ok(())
}

pub async fn delete(conn_id: &str, kind: &str) -> Result<()> {
    #[cfg(test)]
    {
        MEM.lock().unwrap().remove(&format!("{conn_id}:{kind}"));
        return Ok(());
    }
    #[allow(unreachable_code)]
    let account = format!("{conn_id}:{kind}");
    let a = account.clone();
    match vault::get().await {
        // The old item (if any) is left alone: touching it would show the keychain dialog again;
        // the vault remembers the account as deleted, so it is never read.
        Some(vt) => tokio::task::spawn_blocking(move || vt.delete(&a).context("scrittura nella cassaforte delle password")).await??,
        None => tokio::task::spawn_blocking(move || match entry(&a)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(anyhow::Error::new(e).context("cancellazione dal keychain")),
        })
        .await??,
    }
    remember(&account, None);
    Ok(())
}

/// Forgets what was read in this run (the secrets were replaced by a restore).
pub fn forget_cache() {
    CACHE.lock().unwrap().clear();
}

/// Applies the form semantics: None = keep, Some("") = delete, Some(v) = set.
pub async fn apply(conn_id: &str, kind: &str, value: &Option<String>) -> Result<()> {
    match value {
        None => Ok(()),
        Some(v) if v.is_empty() => delete(conn_id, kind).await,
        Some(v) => set(conn_id, kind, v).await,
    }
}
