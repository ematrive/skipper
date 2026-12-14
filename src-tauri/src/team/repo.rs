//! The team archive: a directory of small files on a shared server, read and written
//! with plain shell commands over SSH (or locally, for tests).
//!
//! Layout: `team.json` (KDF params + passphrase check) and `srv/<uuid>.json`, one
//! single-line `Envelope` per shared server with its resources (`conn/` held the 1.x per-connection files, no longer read). Writes are compare-and-swap on the
//! sha256 of the current file, under `flock`.
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::crypto::{Meta, Sealed};
use crate::drivers::dump::sh_quote;
use crate::ssh::{self, SshSession};

/// One shared connection as stored on the server: only the envelope is in clear.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    pub v: u32,
    pub id: String,
    pub updated_by: String,
    pub updated_at: String,
    pub payload: Sealed,
}

pub struct RemoteEntry {
    pub rev: String,
    pub envelope: Envelope,
}

/// What the archive must hold when a write lands.
pub enum Expect<'a> {
    /// No file yet (new shared connection).
    Absent,
    /// The file we last synced.
    Rev(&'a str),
    /// Overwrite whatever is there (user confirmed after a conflict).
    Any,
}

pub enum CasResult {
    Done { rev: Option<String> },
    /// The current remote file (None = deleted remotely).
    Conflict(Option<Envelope>),
}

pub enum Transport {
    Ssh(Arc<SshSession>),
    /// Runs on this machine (tests, or an archive on a mounted folder).
    Local,
}

const CONFLICT: u32 = 3;
const EXISTS: u32 = 4;
const MISSING: u32 = 5;

pub fn rev_of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Shell expression for the archive dir: `~/x` follows the remote $HOME.
fn sh_dir(dir: &str) -> String {
    let dir = dir.trim();
    if dir == "~" {
        "\"$HOME\"".into()
    } else if let Some(rest) = dir.strip_prefix("~/") {
        format!("\"$HOME\"/{}", sh_quote(rest))
    } else {
        sh_quote(dir)
    }
}

fn check_id(id: &str) -> Result<()> {
    uuid::Uuid::parse_str(id).map(|_| ()).map_err(|_| anyhow!("id di connessione non valido: {id}"))
}

/// An investigation id goes into paths unquoted: only the plain hyphenated form.
fn check_inv_id(id: &str) -> Result<()> {
    if id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') && uuid::Uuid::parse_str(id).is_ok() {
        Ok(())
    } else {
        bail!("id d'indagine non valido: {id}")
    }
}

pub(super) struct Out {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<u32>,
}

pub struct Repo {
    transport: Transport,
    /// Shell expression (already quoted).
    pub(super) dir: String,
}

impl Repo {
    pub fn new(transport: Transport, dir: &str) -> Self {
        Self { transport, dir: sh_dir(dir) }
    }

    pub(super) async fn run(&self, script: &str, stdin: Vec<u8>) -> Result<Out> {
        let mut stdout = Vec::new();
        let sink = |b: &[u8]| {
            stdout.extend_from_slice(b);
            Ok(())
        };
        let exit = self.exec(script, stdin, sink).await?;
        Ok(Out { stdout: String::from_utf8_lossy(&stdout).into_owned(), stderr: exit.stderr, code: exit.exit_code })
    }

    /// Like `run`, but stdout goes to `sink` (large files).
    pub(super) async fn run_stream(&self, script: &str, sink: impl FnMut(&[u8]) -> Result<()>) -> Result<Out> {
        let exit = self.exec(script, vec![], sink).await?;
        Ok(Out { stdout: String::new(), stderr: exit.stderr, code: exit.exit_code })
    }

    async fn exec(&self, script: &str, stdin: Vec<u8>, sink: impl FnMut(&[u8]) -> Result<()>) -> Result<ssh::StreamExit> {
        let cancel = tokio_util::sync::CancellationToken::new();
        let input = std::io::Cursor::new(stdin);
        match &self.transport {
            Transport::Ssh(s) => s.exec_stream(&format!("sh -c {}", sh_quote(script)), input, sink, &cancel).await,
            Transport::Local => ssh::local_exec_stream(script, input, sink, &cancel).await,
        }
    }

    pub(super) fn fail(what: &str, out: &Out) -> anyhow::Error {
        anyhow!("{what}: {} (exit {:?})", out.stderr.trim(), out.code)
    }

    /// Creates the archive. Fails if one already exists in that directory.
    pub async fn init(&self, meta: &Meta) -> Result<()> {
        let script = format!(
            "umask 077; D={d}; mkdir -p \"$D/srv\" || exit 1; [ -e \"$D/team.json\" ] && exit {EXISTS}; \
             cat > \"$D/.team.json.tmp\" && mv -f \"$D/.team.json.tmp\" \"$D/team.json\"",
            d = self.dir
        );
        let out = self.run(&script, serde_json::to_vec(meta)?).await?;
        match out.code {
            Some(0) => Ok(()),
            Some(EXISTS) => bail!("in quella cartella esiste già un archivio del team: usa «Collega» con la passphrase del team"),
            _ => Err(Self::fail("creazione dell'archivio del team", &out)),
        }
    }

    pub async fn read_meta(&self) -> Result<Meta> {
        let out = self.run(&format!("cat {}/team.json", self.dir), vec![]).await?;
        if out.code != Some(0) {
            bail!(
                "archivio del team non trovato in quella cartella ({}). Se sei il primo del team usa «Crea archivio team»",
                out.stderr.trim()
            );
        }
        serde_json::from_str(&out.stdout).context("team.json non valido")
    }

    /// Header + every shared connection, in one round trip.
    pub async fn pull(&self) -> Result<(Meta, Vec<RemoteEntry>)> {
        let script = format!(
            "D={d}; [ -r \"$D/team.json\" ] || exit {MISSING}; tr -d '\\n' < \"$D/team.json\"; echo; \
             cd \"$D/srv\" 2>/dev/null || exit 0; for f in *.json; do [ -f \"$f\" ] || continue; \
             printf '%s ' \"$(sha256sum < \"$f\" | cut -c1-64)\"; tr -d '\\n' < \"$f\"; echo; done",
            d = self.dir
        );
        let out = self.run(&script, vec![]).await?;
        match out.code {
            Some(0) => {}
            Some(MISSING) => bail!("archivio del team non trovato sul server"),
            _ => return Err(Self::fail("lettura dell'archivio del team", &out)),
        }
        let mut lines = out.stdout.lines();
        let meta: Meta = serde_json::from_str(lines.next().unwrap_or_default()).context("team.json non valido")?;
        let mut entries = Vec::new();
        for line in lines.filter(|l| !l.trim().is_empty()) {
            let (rev, json) = line.split_once(' ').ok_or_else(|| anyhow!("riga dell'archivio non valida"))?;
            match serde_json::from_str::<Envelope>(json) {
                Ok(envelope) => entries.push(RemoteEntry { rev: rev.to_string(), envelope }),
                Err(e) => log::warn!("file del team ignorato: {e}"),
            }
        }
        Ok((meta, entries))
    }

    /// Writes (`Some`) or deletes (`None`) `srv/<id>.json` if the remote file is still `expect`.
    pub async fn write(&self, id: &str, envelope: Option<&Envelope>, expect: Expect<'_>) -> Result<CasResult> {
        self.cas("srv", id, envelope, expect).await
    }

    /// Writes (`Some`) or deletes (`None`) `<sub>/<id>.json` if the remote file is still `expect`.
    async fn cas(&self, sub: &str, id: &str, envelope: Option<&Envelope>, expect: Expect<'_>) -> Result<CasResult> {
        check_id(id)?;
        let (exp, check) = match expect {
            Expect::Absent => (String::new(), true),
            Expect::Rev(r) => (r.to_string(), true),
            Expect::Any => (String::new(), false),
        };
        let action = if envelope.is_some() { "cat > \".tmp.$F\" && mv -f \".tmp.$F\" \"$F\"" } else { "rm -f \"$F\"" };
        let guard = if check {
            format!(
                "if [ -e \"$F\" ]; then CUR=$(sha256sum < \"$F\" | cut -c1-64); else CUR=; fi; \
                 if [ \"$CUR\" != {exp} ]; then [ -e \"$F\" ] && cat \"$F\"; exit {CONFLICT}; fi; ",
                exp = sh_quote(&exp)
            )
        } else {
            String::new()
        };
        let script = format!(
            "umask 077; D={d}; [ -r \"$D/team.json\" ] || exit {MISSING}; mkdir -p \"$D/{sub}\" && cd \"$D/{sub}\" || exit 1; \
             exec 9>\"$D/.lock\"; flock 9 || exit 1; F={f}; {guard}{action}",
            d = self.dir,
            f = sh_quote(&format!("{id}.json")),
        );
        let body = match envelope {
            Some(e) => {
                let mut b = serde_json::to_vec(e)?;
                b.push(b'\n');
                b
            }
            None => vec![],
        };
        let rev = envelope.map(|_| rev_of(&body));
        let out = self.run(&script, body).await?;
        match out.code {
            Some(0) => Ok(CasResult::Done { rev }),
            Some(CONFLICT) => Ok(CasResult::Conflict(serde_json::from_str(out.stdout.trim()).ok())),
            Some(MISSING) => bail!("archivio del team non trovato sul server"),
            _ => Err(Self::fail("scrittura nell'archivio del team", &out)),
        }
    }
}

impl Repo {
    /// Short-lived notices of passwordless sudo (`brave/<server id>.json`): last writer wins,
    /// `None` deletes. They expire by themselves (readers ignore a past `until`).
    pub async fn write_brave(&self, id: &str, envelope: Option<&Envelope>) -> Result<()> {
        check_id(id)?;
        let action = if envelope.is_some() { "cat > \".tmp.$F\" && mv -f \".tmp.$F\" \"$F\"" } else { "rm -f \"$F\"" };
        let script = format!(
            "umask 077; D={d}; [ -r \"$D/team.json\" ] || exit {MISSING}; mkdir -p \"$D/brave\" && cd \"$D/brave\" || exit 1; F={f}; {action}",
            d = self.dir,
            f = sh_quote(&format!("{id}.json")),
        );
        let body = match envelope {
            Some(e) => serde_json::to_vec(e)?,
            None => vec![],
        };
        let out = self.run(&script, body).await?;
        match out.code {
            Some(0) => Ok(()),
            Some(MISSING) => bail!("archivio del team non trovato sul server"),
            _ => Err(Self::fail("avviso brave nell'archivio del team", &out)),
        }
    }

    pub async fn pull_brave(&self) -> Result<Vec<Envelope>> {
        let script = format!("cd {d}/brave 2>/dev/null || exit 0; for f in *.json; do [ -f \"$f\" ] || continue; tr -d '\\n' < \"$f\"; echo; done", d = self.dir);
        let out = self.run(&script, vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail("lettura degli avvisi brave del team", &out));
        }
        Ok(out.stdout.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect())
    }
}

/// Investigations of the shared servers: `inv/<id>.json` (compare-and-swap like the servers),
/// their screenshots in `inv/<id>/<n>.json`, one envelope each, read only when needed.
impl Repo {
    pub async fn write_inv(&self, id: &str, envelope: Option<&Envelope>, expect: Expect<'_>) -> Result<CasResult> {
        check_inv_id(id)?;
        let r = self.cas("inv", id, envelope, expect).await?;
        if envelope.is_none() && matches!(r, CasResult::Done { .. }) {
            self.write_inv_images(id, &[]).await?;
        }
        Ok(r)
    }

    /// Every investigation (`one` = only that one), with the sha256 of its file; `None` when the
    /// archive has no `inv` folder (nothing was ever published, or it is not readable).
    pub async fn pull_inv(&self, one: Option<&str>) -> Result<Option<Vec<RemoteEntry>>> {
        self.pull_dir("inv", one).await
    }

    /// Helpdesk requests (`req/<id>.json`, see `helpdesk`): compare-and-swap like the servers.
    pub async fn write_req(&self, id: &str, envelope: Option<&Envelope>, expect: Expect<'_>) -> Result<CasResult> {
        check_inv_id(id)?;
        self.cas("req", id, envelope, expect).await
    }

    /// Every helpdesk request (`one` = only that one); `None` when there is no `req` folder yet.
    pub async fn pull_req(&self, one: Option<&str>) -> Result<Option<Vec<RemoteEntry>>> {
        self.pull_dir("req", one).await
    }

    /// Requests older than a month (`reqold/`, see `helpdesk::history`): out of the look every
    /// 2 minutes, read only when asked. Moves `req/<id>.json` there (nothing when it is gone).
    pub async fn archive_req(&self, id: &str) -> Result<()> {
        check_inv_id(id)?;
        let script = format!("D={d}; [ -f \"$D/req/{id}.json\" ] || exit 0; umask 077; mkdir -p \"$D/reqold\" && mv -f \"$D/req/{id}.json\" \"$D/reqold/{id}.json\"", d = self.dir);
        let out = self.run(&script, vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail("richiesta spostata nello storico del team", &out));
        }
        Ok(())
    }

    /// The old requests: id → sha256 of the file, without their content; `None` without `reqold/`.
    pub async fn list_reqold(&self) -> Result<Option<Vec<(String, String)>>> {
        let script = format!(
            "cd {d}/reqold 2>/dev/null || {{ echo NODIR; exit 0; }}; for f in *.json; do [ -f \"$f\" ] || continue; printf '%s %s\\n' \"${{f%.json}}\" \"$(sha256sum < \"$f\" | cut -c1-64)\"; done",
            d = self.dir
        );
        let out = self.run(&script, vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail("lettura dello storico delle richieste del team", &out));
        }
        if out.stdout.trim() == "NODIR" {
            return Ok(None);
        }
        Ok(Some(out.stdout.lines().filter_map(|l| l.split_once(' ')).filter(|(id, _)| check_inv_id(id).is_ok()).map(|(a, b)| (a.to_string(), b.trim().to_string())).collect()))
    }

    /// The old requests named (their content, with the sha256).
    pub async fn pull_reqold(&self, ids: &[String]) -> Result<Vec<RemoteEntry>> {
        let mut all = vec![];
        for chunk in ids.chunks(200) {
            all.extend(self.pull_names("reqold", chunk).await?.unwrap_or_default());
        }
        Ok(all)
    }

    /// Removes an old request from the history (older than a year).
    pub async fn delete_reqold(&self, id: &str) -> Result<()> {
        check_inv_id(id)?;
        let out = self.run(&format!("rm -f {d}/reqold/{id}.json", d = self.dir), vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail("richiesta tolta dallo storico del team", &out));
        }
        Ok(())
    }

    async fn pull_names(&self, sub: &str, ids: &[String]) -> Result<Option<Vec<RemoteEntry>>> {
        for id in ids {
            check_inv_id(id)?;
        }
        if ids.is_empty() {
            return Ok(Some(vec![]));
        }
        self.pull_pattern(sub, &ids.iter().map(|i| format!("{i}.json")).collect::<Vec<_>>().join(" ")).await
    }

    async fn pull_dir(&self, sub: &str, one: Option<&str>) -> Result<Option<Vec<RemoteEntry>>> {
        let pattern = match one {
            Some(id) => {
                check_inv_id(id)?;
                format!("{id}.json")
            }
            None => "*.json".into(),
        };
        self.pull_pattern(sub, &pattern).await
    }

    /// The files of `sub` matching `pattern` (ids already checked, or `*.json`).
    async fn pull_pattern(&self, sub: &str, pattern: &str) -> Result<Option<Vec<RemoteEntry>>> {
        let script = format!(
            "cd {d}/{sub} 2>/dev/null || {{ echo NODIR; exit 0; }}; for f in {pattern}; do [ -f \"$f\" ] || continue; \
             printf '%s ' \"$(sha256sum < \"$f\" | cut -c1-64)\"; tr -d '\\n' < \"$f\"; echo; done",
            d = self.dir
        );
        let out = self.run(&script, vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail(&format!("lettura di {sub}/ nell'archivio del team"), &out));
        }
        if out.stdout.trim() == "NODIR" {
            return Ok(None);
        }
        let mut entries = Vec::new();
        for line in out.stdout.lines().filter(|l| !l.trim().is_empty()) {
            let Some((rev, json)) = line.split_once(' ') else { continue };
            match serde_json::from_str::<Envelope>(json) {
                Ok(envelope) => entries.push(RemoteEntry { rev: rev.to_string(), envelope }),
                Err(e) => log::warn!("file {sub}/ del team ignorato: {e}"),
            }
        }
        Ok(Some(entries))
    }

    /// Replaces the screenshots of an investigation (`[]` removes them).
    pub async fn write_inv_images(&self, id: &str, images: &[Envelope]) -> Result<()> {
        check_inv_id(id)?;
        for (n, e) in images.iter().enumerate() {
            let script = format!(
                "umask 077; D={d}; [ -r \"$D/team.json\" ] || exit {MISSING}; mkdir -p \"$D/inv/{id}\" && cd \"$D/inv/{id}\" || exit 1; \
                 cat > .tmp.{n}.json && mv -f .tmp.{n}.json {n}.json",
                d = self.dir
            );
            let out = self.run(&script, serde_json::to_vec(e)?).await?;
            match out.code {
                Some(0) => {}
                Some(MISSING) => bail!("archivio del team non trovato sul server"),
                _ => return Err(Self::fail("screenshot dell'indagine nell'archivio del team", &out)),
            }
        }
        // The ones beyond the new count (or all of them).
        let script = format!(
            "cd {d}/inv/{id} 2>/dev/null || exit 0; for f in *.json; do [ -f \"$f\" ] || continue; n=${{f%.json}}; \
             case \"$n\" in *[!0-9]*|'') continue;; esac; [ \"$n\" -ge {count} ] && rm -f \"$f\"; done; cd .. && rmdir {id} 2>/dev/null; exit 0",
            d = self.dir,
            count = images.len()
        );
        let out = self.run(&script, vec![]).await?;
        if out.code != Some(0) {
            return Err(Self::fail("screenshot dell'indagine nell'archivio del team", &out));
        }
        Ok(())
    }

    /// Screenshot `n` (from 0) of an investigation, if it is in the archive.
    pub async fn read_inv_image(&self, id: &str, n: usize) -> Result<Option<Envelope>> {
        check_inv_id(id)?;
        let mut body = Vec::new();
        let out = self
            .run_stream(&format!("f={d}/inv/{id}/{n}.json; [ -f \"$f\" ] || exit 0; cat \"$f\"", d = self.dir), |b| {
                body.extend_from_slice(b);
                Ok(())
            })
            .await?;
        if out.code != Some(0) {
            return Err(Self::fail("lettura di uno screenshot dell'indagine", &out));
        }
        if body.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&body).context("screenshot dell'indagine non valido")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::crypto::{KdfParams, new_meta};

    fn env(id: &str, by: &str) -> Envelope {
        Envelope { v: 1, id: id.into(), updated_by: by.into(), updated_at: "now".into(), payload: Sealed { nonce: "n".into(), ct: by.into() } }
    }

    #[tokio::test]
    async fn local_archive_cas() {
        let dir = std::env::temp_dir().join(format!("connector team {}", uuid::Uuid::new_v4()));
        let repo = Repo::new(Transport::Local, dir.to_str().unwrap());
        assert!(repo.pull().await.is_err(), "no archive yet");
        let (meta, _) = new_meta("passphrase lunga", KdfParams::new(256, 1, 1).unwrap()).unwrap();
        repo.init(&meta).await.unwrap();
        assert!(repo.init(&meta).await.is_err(), "init twice");
        assert_eq!(repo.read_meta().await.unwrap().kdf, meta.kdf);

        let id = uuid::Uuid::new_v4().to_string();
        assert!(repo.write("../x", Some(&env(&id, "a")), Expect::Absent).await.is_err());
        let CasResult::Done { rev: Some(r1) } = repo.write(&id, Some(&env(&id, "a")), Expect::Absent).await.unwrap() else { panic!() };
        let (_, entries) = repo.pull().await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].rev, r1, "local and remote sha256 agree");
        assert_eq!(entries[0].envelope.updated_by, "a");

        // Second writer still thinks the file is new: conflict, and it sees who wrote it.
        match repo.write(&id, Some(&env(&id, "b")), Expect::Absent).await.unwrap() {
            CasResult::Conflict(Some(e)) => assert_eq!(e.updated_by, "a"),
            _ => panic!("expected conflict"),
        }
        let CasResult::Done { rev: Some(r2) } = repo.write(&id, Some(&env(&id, "b")), Expect::Rev(&r1)).await.unwrap() else { panic!() };
        assert!(matches!(repo.write(&id, None, Expect::Rev(&r1)).await.unwrap(), CasResult::Conflict(Some(_))));
        repo.write(&id, None, Expect::Rev(&r2)).await.unwrap();
        assert!(repo.pull().await.unwrap().1.is_empty());
        // Updating something deleted meanwhile is a conflict without a current file.
        assert!(matches!(repo.write(&id, Some(&env(&id, "c")), Expect::Rev(&r2)).await.unwrap(), CasResult::Conflict(None)));
        assert!(matches!(repo.write(&id, Some(&env(&id, "c")), Expect::Any).await.unwrap(), CasResult::Done { .. }));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dir_quoting() {
        assert_eq!(sh_dir("~/skipper-shared"), "\"$HOME\"/'skipper-shared'");
        assert_eq!(sh_dir("/srv/a b"), "'/srv/a b'");
    }
}
