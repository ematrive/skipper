//! «Cassaforte»: every secret of Skipper in one encrypted file (`secrets.vault`, AES-256-GCM, next
//! to connector.db), with its key as the only item in the macOS keychain (`vault:key`).
//!
//! Why: macOS ties «Consenti sempre» to the exact build when the app has no Apple Team ID (ad-hoc or
//! self-signed: verified on the Mac, 2026-11-10), so after every update it asked again for every
//! saved password, one per resource. With the vault it asks once per update, for the key.
//!
//! Rules, since one key guards everything:
//! - a new key is created only when there is no vault file yet; a keychain read that fails or is
//!   denied is an error (the session then falls back to the old per-item keychain), never a first run;
//! - every write keeps the previous file as `secrets.vault.bak`;
//! - writes re-read the file under a lock first, so a second instance does not undo the other's work;
//! - accounts already looked up in the old keychain are remembered (`checked`), also when they had
//!   no secret, so the old items are read at most once ever (the migration), not after every update.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::team::crypto::{self, Sealed, TeamKey};

const FILE: &str = "secrets.vault";
const AAD: &[u8] = b"connector-vault-1";
const KEY_ACCOUNT: &str = "vault:key";

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
struct Data {
    secrets: BTreeMap<String, String>,
    /// Looked up in the old keychain (found or not): never read there again.
    checked: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct FileFormat {
    format: u32,
    sealed: Sealed,
}

#[derive(Debug, PartialEq)]
pub enum Lookup {
    Found(String),
    /// Known not to exist.
    Absent,
    /// Never seen: look in the old keychain (then `record`).
    Unknown,
}

pub struct Vault {
    path: PathBuf,
    key: TeamKey,
    data: Mutex<Data>,
}

fn read_file(path: &Path, key: &TeamKey) -> Result<Option<Data>> {
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("lettura di {}", path.display())),
    };
    let f: FileFormat = serde_json::from_slice(&raw).context("cassaforte non leggibile")?;
    if f.format != 1 {
        bail!("formato della cassaforte non supportato: {}", f.format);
    }
    let plain = crypto::open(key, AAD, &f.sealed).map_err(|_| anyhow!("la chiave nel portachiavi non apre la cassaforte delle password"))?;
    Ok(Some(serde_json::from_slice(&plain).context("contenuto della cassaforte non valido")?))
}

fn write_file(path: &Path, key: &TeamKey, data: &Data) -> Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let sealed = crypto::seal(key, AAD, &serde_json::to_vec(data)?)?;
    let body = serde_json::to_vec(&FileFormat { format: 1, sealed })?;
    let tmp = path.with_extension("vault.tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        o.mode(0o600);
        let mut f = o.open(&tmp).with_context(|| format!("scrittura di {}", tmp.display()))?;
        f.write_all(&body)?;
        f.sync_all()?;
    }
    if path.exists() {
        std::fs::copy(path, path.with_extension("vault.bak")).context("copia di sicurezza della cassaforte")?;
    }
    std::fs::rename(&tmp, path).context("sostituzione della cassaforte")?;
    Ok(())
}

/// Exclusive lock beside the file, held while a write re-reads and rewrites it.
struct FileLock(std::fs::File);

impl FileLock {
    fn take(path: &Path) -> Result<Self> {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("vault.lock"))?;
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
                bail!("lock della cassaforte: {}", std::io::Error::last_os_error());
            }
        }
        Ok(Self(f))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

impl Vault {
    /// Opens the vault at `path` (an empty one when the file does not exist yet: written at the first change).
    pub fn open(path: PathBuf, key: TeamKey) -> Result<Self> {
        let data = read_file(&path, &key)?.unwrap_or_default();
        Ok(Self { path, key, data: Mutex::new(data) })
    }

    pub fn lookup(&self, account: &str) -> Lookup {
        let d = self.data.lock().unwrap();
        match d.secrets.get(account) {
            Some(v) => Lookup::Found(v.clone()),
            None if d.checked.contains(account) => Lookup::Absent,
            None => Lookup::Unknown,
        }
    }

    /// Applies a change to the file as it is on disk now (another instance may have written).
    fn update(&self, f: impl FnOnce(&mut Data)) -> Result<()> {
        let _lock = FileLock::take(&self.path)?;
        let mut d = read_file(&self.path, &self.key)?.unwrap_or_default();
        f(&mut d);
        write_file(&self.path, &self.key, &d)?;
        *self.data.lock().unwrap() = d;
        Ok(())
    }

    pub fn set(&self, account: &str, value: &str) -> Result<()> {
        self.update(|d| {
            d.secrets.insert(account.to_string(), value.to_string());
            d.checked.insert(account.to_string());
        })
    }

    pub fn delete(&self, account: &str) -> Result<()> {
        self.update(|d| {
            d.secrets.remove(account);
            d.checked.insert(account.to_string());
        })
    }

    /// Every secret, and the accounts already looked up in the old keychain (backup), as on disk now.
    pub fn export(&self) -> Result<(BTreeMap<String, String>, BTreeSet<String>)> {
        let _lock = FileLock::take(&self.path)?;
        let d = read_file(&self.path, &self.key)?.unwrap_or_default();
        Ok((d.secrets, d.checked))
    }

    /// Replaces every secret with a backup's (restore). The accounts known before stay «checked»,
    /// so a password deleted since is never read again from an old keychain item of this Mac.
    pub fn replace_all(&self, secrets: BTreeMap<String, String>, checked: BTreeSet<String>) -> Result<()> {
        self.update(|d| {
            let old: Vec<String> = d.secrets.keys().cloned().collect();
            d.checked.extend(old);
            d.checked.extend(checked);
            d.checked.extend(secrets.keys().cloned());
            d.secrets = secrets;
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the old keychain had for an account (migration).
    pub fn record(&self, account: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.set(account, v),
            None => self.update(|d| {
                d.checked.insert(account.to_string());
            }),
        }
    }
}

// ---------- The process-wide vault ----------

static DIR: OnceLock<PathBuf> = OnceLock::new();
static VAULT: tokio::sync::OnceCell<Option<Arc<Vault>>> = tokio::sync::OnceCell::const_new();

/// Where the vault lives (the app's data folder). Without it (tests) secrets use the keychain directly.
pub fn init(dir: &Path) {
    let _ = DIR.set(dir.to_path_buf());
}

/// The vault, opened at the first use (reading its key may show the keychain dialog, once per
/// update). None: not initialized, or the key could not be read (then the old per-item keychain).
pub async fn get() -> Option<Arc<Vault>> {
    let dir = DIR.get()?.clone();
    VAULT
        .get_or_init(|| async move {
            match tokio::task::spawn_blocking(move || open_with_keychain(&dir)).await {
                Ok(Ok(v)) => Some(Arc::new(v)),
                Ok(Err(e)) => {
                    log::error!("cassaforte delle password non aperta, uso il portachiavi elemento per elemento: {e:#}");
                    None
                }
                Err(e) => {
                    log::error!("cassaforte delle password: {e}");
                    None
                }
            }
        })
        .await
        .clone()
}

fn open_with_keychain(dir: &Path) -> Result<Vault> {
    let path = dir.join(FILE);
    let entry = keyring::Entry::new(crate::secrets::SERVICE, KEY_ACCOUNT).context("keychain non disponibile")?;
    let key = match entry.get_password() {
        Ok(k) => TeamKey::from_b64(&k)?,
        Err(keyring::Error::NoEntry) => {
            if path.exists() {
                bail!("{} esiste ma la sua chiave non è nel portachiavi: non la sovrascrivo", path.display());
            }
            let mut raw = [0u8; 32];
            getrandom::fill(&mut raw).map_err(|e| anyhow!("generatore casuale: {e}"))?;
            let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, raw);
            entry.set_password(&b64).context("scrittura della chiave della cassaforte nel portachiavi")?;
            TeamKey::from_b64(&b64)?
        }
        Err(e) => return Err(anyhow::Error::new(e).context("lettura della chiave della cassaforte dal portachiavi")),
    };
    Vault::open(path, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> TeamKey {
        TeamKey::from_b64(&base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [b; 32])).unwrap()
    }

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("vault-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip_backup_and_wrong_key() {
        let d = dir();
        let path = d.join(FILE);
        let v = Vault::open(path.clone(), key(1)).unwrap();
        assert_eq!(v.lookup("s1:ssh"), Lookup::Unknown);
        assert!(!path.exists(), "nothing written before the first change");
        v.set("s1:ssh", "segreto").unwrap();
        assert!(!path.with_extension("vault.bak").exists());
        v.record("s2:ssh", None).unwrap();
        assert!(path.with_extension("vault.bak").exists(), "previous version kept");
        assert!(!std::fs::read_to_string(&path).unwrap().contains("segreto"), "encrypted");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let v = Vault::open(path.clone(), key(1)).unwrap();
        assert_eq!(v.lookup("s1:ssh"), Lookup::Found("segreto".into()));
        assert_eq!(v.lookup("s2:ssh"), Lookup::Absent);
        v.delete("s1:ssh").unwrap();
        assert_eq!(Vault::open(path.clone(), key(1)).unwrap().lookup("s1:ssh"), Lookup::Absent);
        assert!(Vault::open(path, key(2)).is_err(), "another key never opens (nor overwrites) it");
    }

    #[test]
    fn export_and_replace_all() {
        let path = dir().join(FILE);
        let v = Vault::open(path.clone(), key(4)).unwrap();
        v.set("old:db", "vecchia").unwrap();
        v.record("gone:ssh", None).unwrap();
        let (secrets, checked) = v.export().unwrap();
        assert_eq!(secrets.get("old:db").map(String::as_str), Some("vecchia"));
        assert!(checked.contains("gone:ssh"));
        let mut new = BTreeMap::new();
        new.insert("new:db".to_string(), "nuova".to_string());
        v.replace_all(new, BTreeSet::from(["other:ssh".to_string()])).unwrap();
        let v = Vault::open(path, key(4)).unwrap();
        assert_eq!(v.lookup("new:db"), Lookup::Found("nuova".into()));
        // Replaced, and never read again from the old keychain.
        assert_eq!(v.lookup("old:db"), Lookup::Absent);
        assert_eq!(v.lookup("gone:ssh"), Lookup::Absent);
        assert_eq!(v.lookup("other:ssh"), Lookup::Absent);
        assert_eq!(v.lookup("never:db"), Lookup::Unknown);
    }

    #[test]
    fn two_instances_do_not_undo_each_other() {
        let path = dir().join(FILE);
        let a = Vault::open(path.clone(), key(3)).unwrap();
        let b = Vault::open(path.clone(), key(3)).unwrap();
        a.set("a:db", "1").unwrap();
        b.set("b:db", "2").unwrap();
        let c = Vault::open(path, key(3)).unwrap();
        assert_eq!((c.lookup("a:db"), c.lookup("b:db")), (Lookup::Found("1".into()), Lookup::Found("2".into())));
    }
}
