//! «Modalità brave»: passwordless sudo for the server's SSH user, for a limited time.
//!
//! Switched on by a person with the user's sudo password (never stored): one `sudo -S` call
//! checks the rule with `visudo -cf`, installs `/etc/sudoers.d/90-connector-brave` (0440) and
//! starts a timer on the server that removes it (systemd, else `at`, else a detached sleep),
//! so the rule goes away even if this Mac is off. The expiry is also written in the file
//! (read by the check Skipper runs, which removes a forgotten file after a reboot) and, where
//! sudo knows it, in the rule itself (`NOTAFTER`).
//!
//! In sudoers the last matching rule wins, and many servers have `user ALL=(ALL:ALL) ALL` in
//! /etc/sudoers after `@includedir` (lineinfile appends there), which would ask for the password
//! again. With «tutto» the file also says `Defaults:user !authenticate`, which does not depend on
//! the order (only an explicit `PASSWD:` tag beats it); its expiry is the timer's and Skipper's.
//! «Solo servizi» cannot do that per user: when overridden it is removed at once, with the reason.
//!
//! While the rule exists every process of that user is root: agents started on the server
//! (whose shell bypasses Skipper's approvals) are refused, and ended when it is switched on.
use anyhow::{bail, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use super::launch::sh_quote;
use crate::ssh::SshSession;

pub const FILE: &str = "/etc/sudoers.d/90-connector-brave";
/// Transient systemd unit that removes the file.
const UNIT: &str = "connector-brave-off";
pub const MIN_MINUTES: u32 = 5;
pub const MAX_MINUTES: u32 = 240;
const UNTIL_KEY: &str = "connector-brave-until=";
/// Changes at every activation or extension: a timer removes the file only if it still carries
/// its own generation, so the timers of an earlier expiry (`at`, sleep) cannot cut an extension.
const GEN_KEY: &str = "connector-brave-gen=";
const SCOPE_KEY: &str = "connector-brave-scope=";
const SETTINGS_KEY: &str = "brave.settings";

/// Commands of «solo servizi» (absolute paths, as sudoers wants them).
pub const SERVICES_DEFAULT: &[&str] = &[
    "/usr/bin/systemctl",
    "/bin/systemctl",
    "/usr/bin/journalctl",
    "/bin/journalctl",
    "/usr/sbin/service",
    "/sbin/service",
    "/usr/sbin/nginx",
    "/usr/bin/supervisorctl",
    "/usr/sbin/php-fpm*",
];

/// What sudo allows while the rule is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Any command.
    #[default]
    All,
    /// Only the commands of the settings (services), plus what Skipper needs to read and revoke.
    Services,
}

/// The user's preferences for brave mode (this Mac only).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BraveSettings {
    pub default_minutes: u32,
    /// Longest total time, extensions included.
    pub max_total_minutes: u32,
    /// Longest «approve automatically» window.
    pub max_auto_minutes: u32,
    /// Touch ID (or the Mac's password) for dangerous commands, activations and extensions.
    pub touch_id: bool,
    /// More commands that always ask, with a warning (prefix of the command line or a word).
    pub extra_dangerous: Vec<String>,
    /// More commands that run at once when used plainly (first word).
    pub extra_read: Vec<String>,
    /// Commands of «solo servizi».
    pub services: Vec<String>,
}

impl Default for BraveSettings {
    fn default() -> Self {
        Self { default_minutes: 60, max_total_minutes: MAX_MINUTES, max_auto_minutes: 30, touch_id: true, extra_dangerous: vec![], extra_read: vec![], services: SERVICES_DEFAULT.iter().map(|s| s.to_string()).collect() }
    }
}

impl BraveSettings {
    /// Values brought within their limits; commands not usable in a sudoers rule dropped.
    pub fn checked(mut self) -> Self {
        self.max_total_minutes = self.max_total_minutes.clamp(15, 8 * 60);
        self.default_minutes = self.default_minutes.clamp(15, self.max_total_minutes);
        self.max_auto_minutes = self.max_auto_minutes.clamp(1, 60);
        let tidy = |v: Vec<String>| -> Vec<String> {
            let mut out: Vec<String> = vec![];
            for x in v.iter().map(|x| x.trim()).filter(|x| !x.is_empty()) {
                if !out.iter().any(|o| o == x) {
                    out.push(x.to_string());
                }
            }
            out
        };
        self.extra_dangerous = tidy(self.extra_dangerous);
        self.extra_read = tidy(self.extra_read).into_iter().filter(|w| !w.contains(char::is_whitespace) && !w.contains('/')).collect();
        self.services = tidy(self.services).into_iter().filter(|c| valid_command(c)).collect();
        if self.services.is_empty() {
            self.services = Self::default().services;
        }
        self
    }

    pub async fn load(store: &crate::store::Store) -> Self {
        store.get_setting::<Self>(SETTINGS_KEY).await.ok().flatten().unwrap_or_default().checked()
    }

    pub async fn save(store: &crate::store::Store, s: Self) -> Result<Self> {
        let bad: Vec<&String> = s.services.iter().filter(|c| !c.trim().is_empty() && !valid_command(c.trim())).collect();
        if let Some(b) = bad.first() {
            bail!("«{b}» non va bene in una regola sudo: serve il percorso completo (per esempio /usr/bin/systemctl), senza argomenti");
        }
        let s = s.checked();
        store.set_setting(SETTINGS_KEY, Some(&s)).await?;
        Ok(s)
    }
}

/// What Skipper knows of a server's brave mode.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BraveStatus {
    pub server_id: String,
    pub server_name: Option<String>,
    /// The rule is installed and sudo works without password.
    pub active: bool,
    /// ISO 8601 UTC.
    pub since: Option<String>,
    pub until: Option<String>,
    pub reason: Option<String>,
    pub by: Option<String>,
    /// How the server removes the rule: `systemd` | `at` | `sleep`.
    pub timer: Option<String>,
    pub scope: Scope,
    /// With «solo servizi»: the commands allowed (names).
    pub commands: Vec<String>,
    /// The same as paths, as in the rule (to take over a rule switched on elsewhere).
    #[serde(skip)]
    pub paths: Vec<String>,
    /// The user already had passwordless sudo through other rules of the server.
    pub preexisting: bool,
    /// Something worth telling (rule expired and removed, NOTAFTER not supported…).
    pub note: Option<String>,
}

/// A grant switched on from this Mac (kept in memory, for the red bar and the revocations).
#[derive(Debug, Clone)]
pub struct Grant {
    pub server_name: String,
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub reason: String,
    pub by: String,
    pub timer: String,
    pub scope: Scope,
    /// With «solo servizi»: the commands of the rule (absolute paths).
    pub commands: Vec<String>,
    /// Switched on from this Mac. False for a rule taken over (a colleague's, or one from before
    /// a restart): only an explicit «Revoca ora» removes it, never quitting or ending a session.
    pub own: bool,
}

/// The names of the commands (`/usr/bin/systemctl` and `/bin/systemctl` → `systemctl`).
pub fn command_names(commands: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for c in commands {
        let n = c.rsplit('/').next().unwrap_or(c).trim_end_matches('*').to_string();
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

impl Grant {
    pub fn status(&self, server_id: &str) -> BraveStatus {
        BraveStatus {
            server_id: server_id.to_string(),
            server_name: Some(self.server_name.clone()).filter(|n| !n.is_empty()),
            active: self.until > Utc::now(),
            since: Some(self.since.to_rfc3339_opts(SecondsFormat::Secs, true)),
            until: Some(self.until.to_rfc3339_opts(SecondsFormat::Secs, true)),
            reason: Some(self.reason.clone()),
            by: Some(self.by.clone()),
            timer: Some(self.timer.clone()),
            scope: self.scope,
            commands: if self.scope == Scope::Services { command_names(&self.commands) } else { vec![] },
            paths: self.commands.clone(),
            preexisting: false,
            note: None,
        }
    }

    /// For the agent: «ATTIVO (fino alle 14:35)» or «ATTIVO, limitato a: systemctl… (fino alle 14:35)».
    pub fn describe(&self) -> String {
        let at = self.until.with_timezone(&chrono::Local).format("%H:%M");
        match self.scope {
            Scope::All => format!("ATTIVO (fino alle {at})"),
            Scope::Services => format!("ATTIVO, limitato a: {} (fino alle {at}; gli altri comandi con sudo chiedono la password e falliscono)", command_names(&self.commands).join(", ")),
        }
    }
}

/// A login name that can go in a sudoers rule as it is.
pub fn valid_user(u: &str) -> bool {
    let mut c = u.chars();
    matches!(c.next(), Some(x) if x.is_ascii_lowercase() || x == '_') && u.len() <= 32 && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || matches!(x, '_' | '-' | '.'))
}

/// An absolute path (a trailing `*` allowed) that can go in a sudoers rule as it is.
pub fn valid_command(c: &str) -> bool {
    c.starts_with('/') && c.len() <= 200 && !c.contains("..") && !c.contains("//") && c.chars().all(|x| x.is_ascii_alphanumeric() || matches!(x, '/' | '.' | '_' | '-' | '+' | '*'))
}

/// One line, no control characters, at most 200 characters (it goes in a comment).
fn one_line(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(200).collect()
}

/// Everything that goes in the rule.
pub struct Rule<'a> {
    pub user: &'a str,
    pub scope: Scope,
    pub commands: &'a [String],
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub by: &'a str,
    pub reason: &'a str,
    pub generation: &'a str,
}

/// What Skipper itself runs with sudo under «solo servizi» (read the rule, revoke it).
fn own_commands() -> Vec<String> {
    let mut v = vec![];
    for dir in ["/usr/bin", "/bin"] {
        v.push(format!("{dir}/cat {FILE}"));
        v.push(format!("{dir}/rm -f {FILE}"));
        v.push(format!("{dir}/systemctl stop {UNIT}.timer"));
    }
    v
}

/// The rule's text. `notafter`: the expiry also in the rule (sudo ≥ 1.8.20 with the option);
/// `iolog`: sudo records the output of each command under /var/log/sudo-io.
pub fn sudoers(r: &Rule, notafter: bool, iolog: bool) -> String {
    let user = r.user;
    let mut s = String::new();
    s.push_str("# Skipper: modalità brave (sudo senza password a tempo). Non modificare a mano:\n");
    s.push_str("# il file viene rimosso alla scadenza o con «Revoca ora» in Skipper.\n");
    s.push_str(&format!("# {UNTIL_KEY}{}\n", r.until.to_rfc3339_opts(SecondsFormat::Secs, true)));
    s.push_str(&format!("# {GEN_KEY}{}\n", r.generation));
    s.push_str(&format!("# {SCOPE_KEY}{}\n", if r.scope == Scope::Services { "services" } else { "all" }));
    s.push_str(&format!("# acceso da: {} il {}\n", one_line(r.by), r.since.to_rfc3339_opts(SecondsFormat::Secs, true)));
    s.push_str(&format!("# motivo: {}\n", one_line(r.reason)));
    s.push_str(&format!("Defaults:{user} !requiretty\n"));
    if r.scope == Scope::All {
        // Beats a later `user ALL=(ALL:ALL) ALL` (e.g. in /etc/sudoers after @includedir).
        s.push_str(&format!("Defaults:{user} !authenticate\n"));
    }
    if iolog {
        s.push_str(&format!("Defaults:{user} log_output\n"));
    }
    let date = if notafter { format!("NOTAFTER={} ", r.until.format("%Y%m%d%H%M%SZ")) } else { String::new() };
    match r.scope {
        Scope::All => s.push_str(&format!("{user} ALL=(ALL:ALL) {date}NOPASSWD: ALL\n")),
        Scope::Services => {
            let mut cmds: Vec<String> = r.commands.iter().filter(|c| valid_command(c)).cloned().collect();
            cmds.extend(own_commands());
            s.push_str(&format!("{user} ALL=(root) {date}NOPASSWD: {}\n", cmds.join(", ")));
        }
    }
    s
}

/// What the comment lines (and the rule line) say.
#[derive(Debug, Default, PartialEq)]
struct Parsed {
    until: Option<DateTime<Utc>>,
    since: Option<DateTime<Utc>>,
    by: Option<String>,
    reason: Option<String>,
    scope: Scope,
    commands: Vec<String>,
}

fn parse(text: &str) -> Parsed {
    let mut p = Parsed::default();
    let own = own_commands();
    for raw in text.lines() {
        if !raw.starts_with('#') {
            if let Some((_, cmds)) = raw.split_once("NOPASSWD: ") {
                p.commands = cmds.split(", ").map(str::trim).filter(|c| *c != "ALL" && !own.iter().any(|o| o == c)).map(String::from).collect();
            }
            continue;
        }
        let l = raw.trim_start_matches('#').trim();
        if let Some(v) = l.strip_prefix(UNTIL_KEY) {
            p.until = DateTime::parse_from_rfc3339(v.trim()).ok().map(|d| d.with_timezone(&Utc));
        } else if let Some(v) = l.strip_prefix(SCOPE_KEY) {
            p.scope = if v.trim() == "services" { Scope::Services } else { Scope::All };
        } else if let Some(v) = l.strip_prefix("acceso da: ") {
            let (who, when) = v.rsplit_once(" il ").unwrap_or((v, ""));
            p.by = Some(who.to_string());
            p.since = DateTime::parse_from_rfc3339(when.trim()).ok().map(|d| d.with_timezone(&Utc));
        } else if let Some(v) = l.strip_prefix("motivo: ") {
            p.reason = Some(v.to_string());
        }
    }
    p
}

/// Who switched it on, for the comment in the file.
pub fn who() -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "?".into());
    let host = std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).or_else(|| std::env::var("HOSTNAME").ok());
    match host {
        Some(h) => format!("{user} (Skipper su {h})"),
        None => format!("{user} (Skipper)"),
    }
}

fn b64(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(s.as_bytes())
}

fn generation() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

/// The root script: first candidate accepted by visudo installed, then the timer, which
/// removes the file only if it still has this generation.
fn enable_script(candidates: &[String], secs: i64, generation: &str) -> String {
    let list = candidates.iter().map(|c| b64(c)).collect::<Vec<_>>().join(" ");
    let minutes = (secs + 59) / 60;
    format!(
        r#"set -u
F={FILE}
OFF="grep -qs '^# {GEN_KEY}{generation}' $F && rm -f $F"
D=$(mktemp -d) || exit 10
trap 'rm -rf "$D"' EXIT
i=0; ok=
for v in {list}; do
  i=$((i+1))
  printf %s "$v" | base64 -d > "$D/candidate" || continue
  if visudo -cf "$D/candidate" >/dev/null 2>&1; then ok=$i; break; fi
done
if [ -z "$ok" ]; then echo "visudo ha rifiutato la regola: $(visudo -cf "$D/candidate" 2>&1 | head -n 3)" >&2; exit 11; fi
install -m 0440 -o root -g root "$D/candidate" "$F.new" && mv -f "$F.new" "$F" || exit 12
echo "variant=$ok"
if command -v systemd-run >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  systemctl stop {UNIT}.timer {UNIT}.service >/dev/null 2>&1
  systemctl reset-failed {UNIT}.timer {UNIT}.service >/dev/null 2>&1
  if systemd-run --quiet --unit={UNIT} --on-active={secs}s --timer-property=AccuracySec=1s /bin/sh -c "$OFF" >/dev/null 2>&1; then echo timer=systemd; exit 0; fi
fi
if command -v at >/dev/null 2>&1 && echo "$OFF" | at now + {minutes} minutes >/dev/null 2>&1; then echo timer=at; exit 0; fi
nohup setsid sh -c "sleep {secs}; $OFF" >/dev/null 2>&1 &
echo timer=sleep
"#
    )
}

/// The root script run when the rule turned out useless: removes it (only if it still has this
/// generation) with its timer, and prints the rules of /etc/sudoers after `@includedir` that
/// name the user, which are read after ours and win.
fn cleanup_script(user: &str, generation: &str) -> String {
    format!(
        r#"F={FILE}
if grep -qs '^# {GEN_KEY}{generation}' $F; then
  rm -f $F && echo removed=1
  systemctl stop {UNIT}.timer {UNIT}.service >/dev/null 2>&1
fi
awk -v u={user} 'after && $1 == u && !/NOPASSWD/ {{ print "after=" $0 }} /^[@#]includedir/ {{ after = 1 }}' /etc/sudoers 2>/dev/null
true
"#
    )
}

/// The error for a rule installed but beaten by other rules (`removed`: taken away again).
fn overridden(user: &str, scope: Scope, stderr: &str, diag: &str, removed: bool, timer: &str) -> String {
    let after: Vec<&str> = diag.lines().filter_map(|l| l.strip_prefix("after=")).map(str::trim).collect();
    let mut m = String::from("la regola è installata ma sudo chiede ancora la password: ");
    if after.is_empty() {
        m.push_str("un'altra regola di sudoers, letta dopo, la annulla");
    } else {
        m.push_str(&format!("in /etc/sudoers, dopo @includedir, {} «{}» e in sudoers vince l'ultima regola", if after.len() == 1 { "c'è" } else { "ci sono" }, after.join("», «")));
    }
    let err = stderr.trim();
    if !err.is_empty() && !err.contains("password is required") {
        m.push_str(&format!(" (sudo: {})", cut(err, 300)));
    }
    if removed {
        m.push_str(". La regola è stata tolta subito");
    } else {
        m.push_str(&format!(". Verrà rimossa alla scadenza dal timer «{timer}»"));
    }
    if scope == Scope::Services {
        m.push_str(&format!(". «Solo servizi» non può scavalcarla: usa «Tutto», o sposta le righe di {user} prima di @includedir"));
    }
    m
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

/// Installs the rule (sudo with `password`, or passwordless when it is already on) and starts
/// its timer. Returns the timer kind and the notes worth telling. `fresh`: a new activation,
/// whose rule is taken away again if sudo still asks for the password.
async fn install(ssh: &SshSession, rule: &Rule<'_>, password: Option<&str>, fresh: bool) -> Result<(String, Option<String>)> {
    let user = rule.user;
    let candidates = [sudoers(rule, true, true), sudoers(rule, false, true), sudoers(rule, false, false)];
    let secs = (rule.until - Utc::now()).num_seconds().max(60);
    let script = enable_script(&candidates, secs, rule.generation);
    let out = match password {
        Some(pw) => ssh.exec_input(&format!("LC_ALL=C sudo -S -k -p '' sh -c {}", sh_quote(&script)), Some(format!("{pw}\n").as_bytes())).await?,
        None => ssh.exec(&format!("LC_ALL=C sudo -n sh -c {}", sh_quote(&script))).await?,
    };
    if out.exit_code != Some(0) {
        let err = out.stderr.trim();
        if password.is_none() && (err.contains("password is required") || err.contains("a terminal is required")) {
            bail!("sudo senza password non è più attivo (o è limitato ai servizi): serve la password sudo di {user}");
        }
        if err.contains("incorrect password") || err.contains("Sorry, try again") || err.contains("no password was provided") {
            bail!("password sudo errata per {user}");
        }
        if err.contains("not in the sudoers") || err.contains("is not allowed") || err.contains("may not run sudo") {
            bail!("{user} non può usare sudo su questo server: serve un amministratore");
        }
        if err.contains("must have a tty") {
            bail!("questo server vuole un terminale per sudo (Defaults requiretty in /etc/sudoers): togli requiretty, o attiva la regola a mano da un terminale");
        }
        if err.contains("command not found") && err.contains("sudo") {
            bail!("sudo non è installato sul server");
        }
        bail!("attivazione non riuscita (codice {:?}): {}", out.exit_code, if err.is_empty() { out.stdout.trim() } else { err });
    }
    let field = |k: &str| out.stdout.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    let timer = field("timer=").unwrap_or_else(|| "?".into());
    let mut notes = vec![];
    match field("variant=").as_deref() {
        Some("2") => notes.push("questo sudo non conosce NOTAFTER: la scadenza dipende dal timer sul server"),
        Some("3") => notes.push("questo sudo non conosce NOTAFTER né la registrazione dell'output (log_output): la scadenza dipende dal timer sul server"),
        _ => {}
    }
    if timer == "sleep" {
        notes.push("sul server non ci sono systemd né at: la rimozione è affidata a un processo in attesa, che non sopravvive a un riavvio");
    }
    // The last matching rule wins: a later file of sudoers.d may still ask for the password.
    let check = ssh.exec(&format!("LC_ALL=C sudo -n cat {FILE} >/dev/null")).await?;
    if check.exit_code != Some(0) {
        let (mut diag, mut removed) = (String::new(), false);
        if let (Some(pw), true) = (password, fresh) {
            let script = cleanup_script(user, rule.generation);
            if let Ok(o) = ssh.exec_input(&format!("LC_ALL=C sudo -S -k -p '' sh -c {}", sh_quote(&script)), Some(format!("{pw}\n").as_bytes())).await {
                removed = o.stdout.lines().any(|l| l.trim() == "removed=1");
                diag = o.stdout;
            }
        }
        bail!("{}", overridden(user, rule.scope, &check.stderr, &diag, removed, &timer));
    }
    Ok((timer, if notes.is_empty() { None } else { Some(notes.join("; ")) }))
}

/// Switches passwordless sudo on for `minutes`; `password` is the user's sudo password.
pub async fn enable(ssh: &SshSession, user: &str, password: &str, minutes: u32, reason: &str, scope: Scope, services: &[String]) -> Result<(Grant, Option<String>)> {
    if !valid_user(user) {
        bail!("l'utente SSH «{user}» non si può usare in una regola sudo");
    }
    let reason = one_line(reason);
    if reason.chars().count() < 3 {
        bail!("scrivi il motivo: resta nel file sul server e nel registro");
    }
    if password.is_empty() {
        bail!("serve la password sudo di {user}");
    }
    let minutes = minutes.clamp(MIN_MINUTES, MAX_MINUTES);
    let since = Utc::now();
    let until = since + chrono::Duration::minutes(minutes as i64);
    let by = who();
    let commands: Vec<String> = if scope == Scope::Services { services.iter().filter(|c| valid_command(c)).cloned().collect() } else { vec![] };
    if scope == Scope::Services && commands.is_empty() {
        bail!("l'elenco dei comandi di «solo servizi» è vuoto: controllalo nelle impostazioni");
    }
    let generation = generation();
    let rule = Rule { user, scope, commands: &commands, since, until, by: &by, reason: &reason, generation: &generation };
    let (timer, note) = install(ssh, &rule, Some(password), true).await?;
    Ok((Grant { server_name: String::new(), since, until, reason, by, timer, scope, commands, own: true }, note))
}

/// The new expiry of an extension by `minutes`, within `max_total` minutes from the start.
pub fn extended(g: &Grant, minutes: u32, max_total: u32, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let limit = g.since + chrono::Duration::minutes(max_total as i64);
    let want = g.until.max(now) + chrono::Duration::minutes(minutes.clamp(1, MAX_MINUTES) as i64);
    let until = want.min(limit);
    if until <= g.until + chrono::Duration::seconds(30) {
        bail!("già al massimo: {max_total} minuti in tutto (si cambia nelle impostazioni); revoca e riattiva se serve davvero");
    }
    Ok(until)
}

/// Moves the expiry of a running grant: passwordless with «tutto», with the password under
/// «solo servizi» (sudo cannot run the script then).
pub async fn extend(ssh: &SshSession, user: &str, g: &Grant, minutes: u32, max_total: u32, password: Option<&str>) -> Result<(Grant, Option<String>)> {
    if !valid_user(user) {
        bail!("l'utente SSH «{user}» non si può usare in una regola sudo");
    }
    let until = extended(g, minutes, max_total, Utc::now())?;
    let password = password.filter(|p| !p.is_empty());
    if g.scope == Scope::Services && password.is_none() {
        bail!("con «solo servizi» per prolungare serve la password sudo di {user}");
    }
    let generation = generation();
    let rule = Rule { user, scope: g.scope, commands: &g.commands, since: g.since, until, by: &g.by, reason: &g.reason, generation: &generation };
    let (timer, note) = install(ssh, &rule, password, false).await?;
    Ok((Grant { until, timer, ..g.clone() }, note))
}

/// Removes the rule (and the timer). Ok(false): it was not active anymore.
/// Two plain commands (not `sh -c`), which «solo servizi» allows too; the timer first, while
/// the rule still lets sudo stop it.
pub async fn disable(ssh: &SshSession) -> Result<bool> {
    let script = format!("sudo -n systemctl stop {UNIT}.timer >/dev/null 2>&1; sudo -n rm -f {FILE}");
    let out = ssh.exec(&format!("LC_ALL=C sh -c {}", sh_quote(&script))).await?;
    if out.exit_code == Some(0) {
        return Ok(true);
    }
    let err = out.stderr.trim();
    if err.contains("password is required") || err.contains("a terminal is required") {
        // Already expired (or removed by someone else): nothing left to remove with sudo -n.
        return Ok(false);
    }
    bail!("revoca non riuscita: {err}")
}

/// Whether the rule file exists, without sudo when /etc/sudoers.d can be searched (Debian,
/// Ubuntu); elsewhere with `sudo -n` (fails quietly for a sudoer who needs a password).
pub async fn present(ssh: &SshSession) -> Result<bool> {
    let script = format!("if [ -x /etc/sudoers.d ]; then [ -e {FILE} ] && echo present; else sudo -n cat {FILE} >/dev/null 2>&1 && echo present; fi; true");
    let out = ssh.exec(&format!("LC_ALL=C sh -c {}", sh_quote(&script))).await?;
    Ok(out.stdout.contains("present"))
}

/// What the server says now; an expired rule still there (reboot, timer lost) is removed.
pub async fn status(ssh: &SshSession, server_id: &str) -> Result<BraveStatus> {
    // `cat` of the rule is allowed under «solo servizi» too; `true` only with other rules.
    let script = format!("if out=$(sudo -n cat {FILE} 2>/dev/null); then echo state=on; printf '%s\\n' \"$out\"; elif sudo -n true 2>/dev/null; then echo state=nopasswd; else echo state=off; fi");
    let out = ssh.exec(&format!("LC_ALL=C sh -c {}", sh_quote(&script))).await.context("controllo della modalità brave")?;
    let mut st = BraveStatus { server_id: server_id.to_string(), ..Default::default() };
    let state = out.stdout.lines().find_map(|l| l.strip_prefix("state=")).unwrap_or("off").trim().to_string();
    match state.as_str() {
        "on" => {
            let p = parse(&out.stdout);
            let until = p.until;
            st.by = p.by;
            st.reason = p.reason;
            st.since = p.since.map(|u| u.to_rfc3339_opts(SecondsFormat::Secs, true));
            st.until = until.map(|u| u.to_rfc3339_opts(SecondsFormat::Secs, true));
            st.scope = p.scope;
            st.commands = command_names(&p.commands);
            st.paths = p.commands;
            if until.is_none_or(|u| u <= Utc::now()) {
                let removed = disable(ssh).await.unwrap_or(false);
                st.note = Some(if removed { "la regola era scaduta ma ancora presente (timer perso, forse un riavvio): rimossa ora".into() } else { "la regola è scaduta ma non è stato possibile rimuoverla".into() });
                st.active = !removed;
            } else {
                st.active = true;
            }
        }
        "nopasswd" => st.preexisting = true,
        _ => {}
    }
    Ok(st)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn rule_text() {
        assert!(valid_user("dev") && valid_user("deploy_1") && valid_user("app.user"));
        assert!(!valid_user("Root") && !valid_user("a b") && !valid_user("x,ALL") && !valid_user("") && !valid_user("1x") && !valid_user("%admin"));
        let (since, until) = (at("2026-11-09T10:00:00Z"), at("2026-11-09T11:00:00Z"));
        let rule = Rule { user: "dev", scope: Scope::All, commands: &[], since, until, by: "mario (Skipper)", reason: "disco pieno\n# dev ALL=(ALL) ALL", generation: "abc123" };
        let s = sudoers(&rule, true, true);
        assert!(s.contains("dev ALL=(ALL:ALL) NOTAFTER=20261109110000Z NOPASSWD: ALL\n"));
        assert!(s.contains("Defaults:dev log_output\n") && s.contains("Defaults:dev !requiretty\n"));
        // Not beaten by a later `dev ALL=(ALL:ALL) ALL`.
        assert!(s.contains("Defaults:dev !authenticate\n"));
        // The reason stays inside one comment line.
        assert_eq!(s.lines().filter(|l| !l.starts_with('#')).count(), 4);
        assert!(s.contains("# motivo: disco pieno # dev ALL=(ALL) ALL\n") && s.contains("# connector-brave-gen=abc123\n"));
        let plain = sudoers(&rule, false, false);
        assert!(plain.ends_with("dev ALL=(ALL:ALL) NOPASSWD: ALL\n") && !plain.contains("log_output"));
        let p = parse(&s);
        assert_eq!((p.until, p.since, p.scope), (Some(until), Some(since), Scope::All));
        assert_eq!(p.by.as_deref(), Some("mario (Skipper)"));
        assert_eq!(p.reason.as_deref(), Some("disco pieno # dev ALL=(ALL) ALL"));
        assert!(p.commands.is_empty());
        let script = enable_script(std::slice::from_ref(&s), 3600, "abc123");
        assert!(script.contains("--on-active=3600s") && script.contains("at now + 60 minutes") && !script.contains("NOPASSWD"));
        // Every timer removes the file only while it carries its generation.
        assert!(script.contains("OFF=\"grep -qs '^# connector-brave-gen=abc123' $F && rm -f $F\"") && script.contains("/bin/sh -c \"$OFF\"") && !script.contains("/bin/rm -f"));
    }

    #[test]
    fn services_rule() {
        let cmds: Vec<String> = vec!["/usr/bin/systemctl".into(), "/usr/sbin/php-fpm*".into(), "rm".into()];
        let rule = Rule { user: "dev", scope: Scope::Services, commands: &cmds, since: at("2026-11-09T10:00:00Z"), until: at("2026-11-09T11:00:00Z"), by: "x", reason: "riavvio", generation: "g" };
        let s = sudoers(&rule, true, false);
        assert!(!s.contains("!authenticate"), "per user only, so never with «solo servizi»");
        let line = s.lines().last().unwrap();
        assert!(line.starts_with("dev ALL=(root) NOTAFTER=20261109110000Z NOPASSWD: /usr/bin/systemctl, /usr/sbin/php-fpm*, /usr/bin/cat /etc/sudoers.d/90-connector-brave, "), "{line}");
        assert!(line.contains("/bin/rm -f /etc/sudoers.d/90-connector-brave") && line.contains("/usr/bin/systemctl stop connector-brave-off.timer") && !line.contains(" rm,") && !line.contains("ALL\n"));
        let p = parse(&s);
        assert_eq!(p.scope, Scope::Services);
        assert_eq!(p.commands, vec!["/usr/bin/systemctl".to_string(), "/usr/sbin/php-fpm*".to_string()]);
        assert_eq!(command_names(&[String::from("/usr/bin/systemctl"), "/bin/systemctl".into(), "/usr/sbin/php-fpm*".into()]), vec!["systemctl", "php-fpm"]);
        assert!(valid_command("/usr/sbin/php-fpm8.2") && !valid_command("systemctl") && !valid_command("/usr/bin/systemctl restart") && !valid_command("/bin/sh,ALL") && !valid_command("/a/../b"));
        let st = BraveSettings { services: vec!["/usr/bin/x".into(), "bad".into(), "/usr/bin/x".into()], max_total_minutes: 10_000, default_minutes: 1, ..Default::default() }.checked();
        assert_eq!((st.services, st.max_total_minutes, st.default_minutes), (vec!["/usr/bin/x".to_string()], 480, 15));
    }

    #[test]
    fn overridden_rule() {
        let script = cleanup_script("dev", "abc123");
        assert!(script.contains("if grep -qs '^# connector-brave-gen=abc123' $F; then\n  rm -f $F") && script.contains("awk -v u=dev"));
        let diag = "removed=1\nafter=dev ALL=(ALL:ALL) ALL\n";
        let m = overridden("dev", Scope::All, "sudo: a password is required\n", diag, true, "systemd");
        assert!(m.contains("dopo @includedir, c'è «dev ALL=(ALL:ALL) ALL»") && m.contains("tolta subito") && !m.contains("sudo:") && !m.contains("Solo servizi"), "{m}");
        let m = overridden("dev", Scope::Services, "sudo: something else", "", false, "at");
        assert!(m.contains("un'altra regola") && m.contains("(sudo: sudo: something else)") && m.contains("timer «at»") && m.contains("«Solo servizi» non può"), "{m}");
    }

    #[test]
    fn extension_limits() {
        let g = Grant { server_name: "s".into(), since: at("2026-11-09T10:00:00Z"), until: at("2026-11-09T11:00:00Z"), reason: "r".into(), by: "b".into(), timer: "systemd".into(), scope: Scope::All, commands: vec![], own: true };
        assert_eq!(extended(&g, 30, 240, at("2026-11-09T10:50:00Z")).unwrap(), at("2026-11-09T11:30:00Z"));
        // Capped at the total; already at the cap → refused.
        assert_eq!(extended(&g, 30, 75, at("2026-11-09T10:50:00Z")).unwrap(), at("2026-11-09T11:15:00Z"));
        assert!(extended(&g, 30, 60, at("2026-11-09T10:50:00Z")).is_err());
    }
}
