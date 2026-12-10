//! Team key: Argon2id from the team passphrase, AES-256-GCM for every file of the archive.
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};

/// Plaintext of `Meta::check`: decrypting it proves the passphrase is the archive's one.
const CHECK_AAD: &[u8] = b"connector-team-check";
const CHECK_PLAIN: &[u8] = b"connector-team-v1";
pub const MIN_PASSPHRASE: usize = 12;
const MAX_KDF_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_KDF_PASSES: u32 = 20;
const MAX_KDF_LANES: u32 = 16;

#[derive(Clone)]
pub struct TeamKey([u8; 32]);

impl TeamKey {
    pub fn to_b64(&self) -> String {
        B64.encode(self.0)
    }

    pub fn from_b64(s: &str) -> Result<Self> {
        let v = B64.decode(s.trim())?;
        Ok(Self(v.try_into().map_err(|_| anyhow!("chiave del team non valida"))?))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KdfParams {
    pub alg: String,
    pub salt: String,
    /// Memory in KiB, iterations, lanes.
    pub m: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    pub fn new(m: u32, t: u32, p: u32) -> Result<Self> {
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|e| anyhow!("generatore casuale: {e}"))?;
        Ok(Self { alg: "argon2id".into(), salt: B64.encode(salt), m, t, p })
    }

    /// Defaults for real archives: 64 MiB, 3 passes (a fraction of a second on a laptop).
    pub fn default_new() -> Result<Self> {
        Self::new(64 * 1024, 3, 1)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sealed {
    pub nonce: String,
    pub ct: String,
}

/// `team.json` at the root of the archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub format: u32,
    pub kdf: KdfParams,
    pub check: Sealed,
}

pub fn derive(passphrase: &str, kdf: &KdfParams) -> Result<TeamKey> {
    if kdf.alg != "argon2id" {
        bail!("algoritmo KDF non supportato: {}", kdf.alg);
    }
    // `team.json` comes from the shared server: values that would take the Mac's memory or
    // minutes of work are refused (the defaults are 64 MiB and 3 passes).
    if kdf.m > MAX_KDF_MEMORY_KIB || kdf.t > MAX_KDF_PASSES || kdf.p > MAX_KDF_LANES {
        bail!("parametri della passphrase del team fuori misura (memoria {} KiB, passaggi {}, corsie {})", kdf.m, kdf.t, kdf.p);
    }
    let salt = B64.decode(&kdf.salt)?;
    let params = argon2::Params::new(kdf.m, kdf.t, kdf.p, Some(32)).map_err(|e| anyhow!("parametri argon2: {e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    argon.hash_password_into(passphrase.as_bytes(), &salt, &mut out).map_err(|e| anyhow!("argon2: {e}"))?;
    Ok(TeamKey(out))
}

pub fn seal(key: &TeamKey, aad: &[u8], plain: &[u8]) -> Result<Sealed> {
    let cipher = Aes256Gcm::new(&key.0.into());
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| anyhow!("generatore casuale: {e}"))?;
    let ct = cipher
        .encrypt(&Nonce::from(nonce), Payload { msg: plain, aad })
        .map_err(|_| anyhow!("cifratura fallita"))?;
    Ok(Sealed { nonce: B64.encode(nonce), ct: B64.encode(ct) })
}

pub fn open(key: &TeamKey, aad: &[u8], sealed: &Sealed) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new(&key.0.into());
    let nonce: [u8; 12] = B64.decode(&sealed.nonce)?.try_into().map_err(|_| anyhow!("nonce non valido"))?;
    let ct = B64.decode(&sealed.ct)?;
    cipher
        .decrypt(&Nonce::from(nonce), Payload { msg: &ct, aad })
        .map_err(|_| anyhow!("decifratura fallita (passphrase del team diversa o file manomesso)"))
}

/// A fresh archive header for `passphrase`, plus the key derived from it.
pub fn new_meta(passphrase: &str, kdf: KdfParams) -> Result<(Meta, TeamKey)> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        bail!("la passphrase del team deve avere almeno {MIN_PASSPHRASE} caratteri");
    }
    let key = derive(passphrase, &kdf)?;
    let check = seal(&key, CHECK_AAD, CHECK_PLAIN)?;
    Ok((Meta { format: 1, kdf, check }, key))
}

pub fn verify(meta: &Meta, key: &TeamKey) -> bool {
    open(key, CHECK_AAD, &meta.check).is_ok_and(|p| p == CHECK_PLAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast() -> KdfParams {
        KdfParams::new(256, 1, 1).unwrap()
    }

    #[test]
    fn oversized_kdf_refused() {
        for (m, t, p) in [(4 * 1024 * 1024, 3, 1), (65536, 1000, 1), (65536, 3, 255)] {
            let e = derive("passphrase lunga", &KdfParams::new(m, t, p).unwrap()).err().unwrap().to_string();
            assert!(e.contains("fuori misura"), "{e}");
        }
    }

    #[test]
    fn roundtrip_and_wrong_key() {
        let (meta, key) = new_meta("correct horse battery", fast()).unwrap();
        assert!(verify(&meta, &key));
        assert!(verify(&meta, &derive("correct horse battery", &meta.kdf).unwrap()));
        assert!(!verify(&meta, &derive("wrong horse battery", &meta.kdf).unwrap()));
        assert!(new_meta("short", fast()).is_err());

        let s = seal(&key, b"id-1", b"segreto").unwrap();
        assert_eq!(open(&key, b"id-1", &s).unwrap(), b"segreto");
        // A file copied under another id does not decrypt.
        assert!(open(&key, b"id-2", &s).is_err());
        // Tampered ciphertext does not decrypt.
        let mut ct = B64.decode(&s.ct).unwrap();
        ct[0] ^= 1;
        assert!(open(&key, b"id-1", &Sealed { ct: B64.encode(ct), ..s.clone() }).is_err());
        // Nonces are random.
        assert_ne!(seal(&key, b"id-1", b"segreto").unwrap().nonce, s.nonce);
        assert_eq!(TeamKey::from_b64(&key.to_b64()).unwrap().0, key.0);
    }
}
