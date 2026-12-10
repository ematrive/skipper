//! «Blocchi» of Questo Mac → Connessioni: rules that block hosts, networks or incoming ports for
//! the whole Mac with pf, in the anchor `com.apple/250.Connector` (evaluated by the `com.apple/*`
//! of macOS's own /etc/pf.conf, which is left alone). pf can't tell apps apart: a rule holds for
//! every app.
//!
//! The rules are typed and checked here; the pf text is generated only from checked values (names
//! are resolved to addresses before, notes never go in it). No rule may touch what keeps the Mac
//! reachable: loopback, NetBird (100.64.0.0/10), the DNS servers. That is enforced by refusing
//! such rules, not with `pass quick` rules, which would end the evaluation for the whole ruleset
//! and get through the rules of VPN clients (GlobalProtect, OpenVPN) after ours.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

pub const ANCHOR: &str = "com.apple/250.Connector";
pub const RULES_KEY: &str = "netblock.rules";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    /// From this Mac to the target.
    Out,
    /// From the target to this Mac.
    In,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Proto {
    Tcp,
    Udp,
    Any,
}

/// Ports `from`–`to` (one port: the same twice).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ports {
    pub from: u16,
    pub to: u16,
}

impl Ports {
    fn contains(&self, p: u16) -> bool {
        (self.from..=self.to).contains(&p)
    }
    fn pf(&self) -> String {
        if self.from == self.to { format!("port {}", self.from) } else { format!("port {}:{}", self.from, self.to) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Target {
    /// A host name, resolved to its addresses when the rules are applied.
    Host { name: String },
    /// An address or a network: `1.2.3.4`, `1.2.3.0/24`, `2001:db8::/32`.
    Net { net: String },
    /// Any address: only for incoming connections on given ports (a service of this Mac).
    Any,
    /// Incoming connections to one app, with macOS's application firewall (not pf): the path of
    /// its `.app` or executable.
    App { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub target: Target,
    pub dir: Dir,
    pub proto: Proto,
    /// The far end's port going out, this Mac's port coming in; None: every port.
    #[serde(default)]
    pub ports: Option<Ports>,
    /// For people; never written in the pf rules.
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created: i64,
    /// Slows the target down instead of blocking it (dummynet).
    #[serde(default)]
    pub limit: Option<Limit>,
}

fn yes() -> bool {
    true
}

/// Bandwidth for a target, in kbit/s, shared by all its addresses; None: no limit that way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    /// From the target to this Mac.
    pub down: Option<u32>,
    /// From this Mac to the target.
    pub up: Option<u32>,
}

/// dummynet pipes of Skipper: two per limit (down, up), from here; others' pipes are left alone.
pub const PIPE_BASE: u32 = 51000;
/// Limits at most (pipes PIPE_BASE … PIPE_BASE + 2·MAX_LIMITS − 1).
pub const MAX_LIMITS: usize = 100;

/// The pipes of each enabled limit, in the order of `rules`: (down, up) numbers.
fn pipe_numbers(rules: &[(Rule, Option<Vec<Net>>)]) -> Vec<(u32, u32)> {
    rules.iter().filter(|(r, _)| r.enabled && r.limit.is_some()).enumerate().map(|(i, _)| (PIPE_BASE + 2 * i as u32, PIPE_BASE + 2 * i as u32 + 1)).collect()
}

/// The pipes to configure: (number, kbit/s).
pub fn pipes(rules: &[(Rule, Option<Vec<Net>>)]) -> Vec<(u32, u32)> {
    let limits = rules.iter().filter(|(r, _)| r.enabled).filter_map(|(r, _)| r.limit);
    limits.zip(pipe_numbers(rules)).flat_map(|(l, (d, u))| [l.down.map(|k| (d, k)), l.up.map(|k| (u, k))]).flatten().collect()
}

/// An address and its prefix length, the address reduced to its network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Net {
    pub addr: IpAddr,
    pub len: u8,
}

impl Net {
    pub fn parse(s: &str) -> Result<Net> {
        let s = s.trim();
        let (a, len) = match s.split_once('/') {
            Some((a, l)) => (a, Some(l.parse::<u8>().map_err(|_| anyhow::anyhow!("lunghezza della rete non valida: {l}"))?)),
            None => (s, None),
        };
        let addr: IpAddr = a.parse().map_err(|_| anyhow::anyhow!("indirizzo non valido: {a}"))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let len = len.unwrap_or(max);
        if len > max {
            bail!("lunghezza della rete oltre {max}: {len}");
        }
        Ok(Net { addr: mask(addr, len), len })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        ip.is_ipv4() == self.addr.is_ipv4() && mask(ip, self.len) == self.addr
    }

    fn overlaps(&self, o: &Net) -> bool {
        let len = self.len.min(o.len);
        self.addr.is_ipv4() == o.addr.is_ipv4() && mask(self.addr, len) == mask(o.addr, len)
    }

    fn pf(&self) -> String {
        let max = if self.addr.is_ipv4() { 32 } else { 128 };
        if self.len == max { self.addr.to_string() } else { format!("{}/{}", self.addr, self.len) }
    }
}

fn mask(ip: IpAddr, len: u8) -> IpAddr {
    match ip {
        IpAddr::V4(a) => {
            let m = if len == 0 { 0 } else { u32::MAX << (32 - len as u32) };
            IpAddr::V4(Ipv4Addr::from(u32::from(a) & m))
        }
        IpAddr::V6(a) => {
            let m = if len == 0 { 0 } else { u128::MAX << (128 - len as u32) };
            IpAddr::V6(Ipv6Addr::from(u128::from(a) & m))
        }
    }
}

/// What a rule may never block: this Mac, NetBird, the unspecified address.
fn protected_nets() -> Vec<Net> {
    ["127.0.0.0/8", "::1/128", "100.64.0.0/10", "0.0.0.0/32", "::/128", "fe80::/10"].iter().map(|s| Net::parse(s).expect("costante")).collect()
}

/// Why this address can't be blocked, if it can't (`dns`: the Mac's DNS servers).
fn protected(ip: IpAddr, dns: &[IpAddr]) -> Option<&'static str> {
    if ip.is_loopback() {
        return Some("è questo Mac");
    }
    if protected_nets().iter().any(|n| n.contains(ip)) {
        return Some(if ip.is_ipv4() && Net::parse("100.64.0.0/10").expect("costante").contains(ip) { "è nella rete di NetBird" } else { "è un indirizzo riservato" });
    }
    if dns.contains(&ip) {
        return Some("è un server DNS del Mac: senza, nessun nome si risolverebbe");
    }
    None
}

/// A host name as DNS allows it: letters, digits, `-` and dots.
pub fn valid_host(name: &str) -> bool {
    let n = name.trim_end_matches('.');
    !n.is_empty()
        && n.len() <= 253
        && n.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

impl Rule {
    /// The rule as it can be saved: names in lowercase, networks reduced, ranges in order.
    pub fn checked(mut self) -> Result<Rule> {
        if let Some(l) = self.limit {
            if l.down.is_none() && l.up.is_none() {
                bail!("un limite di banda vuole almeno un valore, in download o in upload");
            }
            if [l.down, l.up].into_iter().flatten().any(|k| !(8..=10_000_000).contains(&k)) {
                bail!("il limite va da 8 kbit/s a 10 Gbit/s");
            }
            // Both ways, each with its own value.
            self.dir = Dir::Both;
        }
        if let Some(p) = &mut self.ports {
            if p.from == 0 || p.to == 0 {
                bail!("le porte vanno da 1 a 65535");
            }
            if p.from > p.to {
                std::mem::swap(&mut p.from, &mut p.to);
            }
        }
        self.target = match self.target {
            Target::Host { name } => {
                let name = name.trim().to_lowercase();
                if !valid_host(&name) {
                    bail!("nome dell'host non valido: «{name}»");
                }
                if name == "localhost" || name.ends_with(".local") {
                    bail!("«{name}» è questo Mac o la rete locale: non si blocca");
                }
                Target::Host { name: name.trim_end_matches('.').to_string() }
            }
            Target::Net { net } => {
                let n = Net::parse(&net)?;
                // Wider than a /8 (a /16 for IPv6) would cut off a good part of the internet.
                if n.len < if n.addr.is_ipv4() { 8 } else { 16 } {
                    bail!("rete troppo ampia: {}", n.pf());
                }
                if let Some(p) = protected_nets().iter().find(|p| p.overlaps(&n)) {
                    bail!("{} comprende {}, che non si può bloccare (questo Mac, NetBird o indirizzi riservati)", n.pf(), p.pf());
                }
                Target::Net { net: n.pf() }
            }
            Target::App { .. } if self.limit.is_some() => bail!("la banda di una singola app non si può limitare"),
            Target::Any if self.limit.is_some() => bail!("un limite di banda va dato a un host, un indirizzo o una rete"),
            Target::Any => {
                if self.dir != Dir::In || self.ports.is_none() {
                    bail!("senza un host si bloccano solo le connessioni in entrata su porte precise");
                }
                Target::Any
            }
            Target::App { path } => {
                if !path.starts_with('/') || path.contains('\0') || path.len() > 1024 || path.split('/').any(|c| c == "..") {
                    bail!("percorso dell'app non valido: {path}");
                }
                // The application firewall only stops incoming connections, on every port.
                (self.dir, self.proto, self.ports) = (Dir::In, Proto::Any, None);
                Target::App { path }
            }
        };
        Ok(self)
    }

    /// The addresses the rule blocks: the network, or the host's addresses now. None for `Any`.
    pub fn resolve(&self, dns: &[IpAddr]) -> Result<Option<Vec<Net>>> {
        let nets = match &self.target {
            Target::Any | Target::App { .. } => return Ok(None),
            Target::Net { net } => vec![Net::parse(net)?],
            Target::Host { name } => {
                let mut ips: Vec<IpAddr> = (name.as_str(), 0).to_socket_addrs().map_err(|e| anyhow::anyhow!("{name}: nome non risolto ({e})"))?.map(|a| a.ip()).collect();
                ips.sort();
                ips.dedup();
                if ips.is_empty() {
                    bail!("{name}: il nome non ha indirizzi");
                }
                ips.into_iter().map(|ip| Net { addr: ip, len: if ip.is_ipv4() { 32 } else { 128 } }).collect()
            }
        };
        for n in &nets {
            if let Some(why) = protected(n.addr, dns).filter(|_| n.len == if n.addr.is_ipv4() { 32 } else { 128 }) {
                bail!("{} non si può bloccare: {why}", n.pf());
            }
            // A network that holds a DNS server would stop every name.
            if self.ports.is_none_or(|p| p.contains(53))
                && let Some(d) = dns.iter().find(|d| n.contains(**d))
            {
                bail!("{} comprende il server DNS {d}: senza, nessun nome si risolverebbe", n.pf());
            }
        }
        Ok(Some(nets))
    }
}

/// The pf rules, from checked rules and their addresses (the order of `rules`). Outgoing blocks
/// answer at once (`return`), so the apps fail instead of waiting; incoming ones drop.
/// Limits go through dummynet pipes (`pipes`): download from the target, upload toward it, the
/// ports being the target's.
pub fn render(rules: &[(Rule, Option<Vec<Net>>)]) -> String {
    let mut out = String::from("# Skipper: regole generate dall'app (Questo Mac > Connessioni > Blocchi), non modificare\n");
    let mut numbers = pipe_numbers(rules).into_iter();
    for (r, nets) in rules {
        if !r.enabled || matches!(r.target, Target::App { .. }) {
            continue;
        }
        let proto = match (r.proto, r.ports.is_some()) {
            (Proto::Tcp, _) => " proto tcp",
            (Proto::Udp, _) => " proto udp",
            // Ports only exist for TCP and UDP.
            (Proto::Any, true) => " proto { tcp udp }",
            (Proto::Any, false) => "",
        };
        let port = r.ports.map(|p| format!(" {}", p.pf())).unwrap_or_default();
        let addrs = match nets.as_deref() {
            None => "any".to_string(),
            Some([one]) => one.pf(),
            Some(many) => format!("{{ {} }}", many.iter().map(Net::pf).collect::<Vec<_>>().join(" ")),
        };
        if let Some(l) = r.limit {
            let (d, u) = numbers.next().unwrap_or_default();
            if l.down.is_some() {
                out.push_str(&format!("dummynet in quick on ! lo0{proto} from {addrs}{port} to any pipe {d}\n"));
            }
            if l.up.is_some() {
                out.push_str(&format!("dummynet out quick on ! lo0{proto} from any to {addrs}{port} pipe {u}\n"));
            }
            continue;
        }
        if matches!(r.dir, Dir::Out | Dir::Both) && nets.is_some() {
            out.push_str(&format!("block return out quick on ! lo0{proto} from any to {addrs}{port}\n"));
        }
        if matches!(r.dir, Dir::In | Dir::Both) {
            out.push_str(&format!("block drop in quick on ! lo0{proto} from {addrs} to any{port}\n"));
        }
    }
    out
}

/// The DNS servers of the Mac (`/etc/resolv.conf`, kept by macOS).
pub fn dns_servers() -> Vec<IpAddr> {
    std::fs::read_to_string("/etc/resolv.conf").map(|s| parse_resolv(&s)).unwrap_or_default()
}

fn parse_resolv(s: &str) -> Vec<IpAddr> {
    s.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).filter_map(|a| a.trim().split('%').next()?.parse().ok()).collect()
}

// ---------- applying: root scripts run with sudo on this Mac ----------
//
// Each action is one `sudo -S -k` call with the password on stdin (never kept). The scripts are
// built from constants; what comes from the rules (the pf text, the apps' paths) goes in base64,
// never in the shell's own text. Files live in /Library/Application Support/Connector (root).

const DIR: &str = "/Library/Application Support/Connector";
const DAEMON_LABEL: &str = "it.sintattica.connector.pf";
const DAEMON_PLIST: &str = "/Library/LaunchDaemons/it.sintattica.connector.pf.plist";

/// `sysctl -n kern.boottime` (`{ sec = 1794730535, usec = 644264 } Sun Nov 15 …`) → the seconds.
/// Anchored on `{ sec`: a plain `sec = ` would match inside `usec = `.
const BOOT_SED: &str = r"sed 's/.*{ sec = \([0-9]*\).*/\1/'";

/// The start of every script: a known PATH, the folder, and the boot time that tells whether the
/// saved pf token is still valid (a token is per boot).
fn prelude() -> String {
    format!(
        r#"set -u
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
D="{DIR}"
A="{ANCHOR}"
FW=/usr/libexec/ApplicationFirewall/socketfilterfw
BOOT=$(sysctl -n kern.boottime | {BOOT_SED})
# Skipper's dummynet pipes (51000–51199), from `dnctl list` (`51001:   2.000 Mbit/s …`).
drop_pipes() {{
  for N in $(dnctl list 2>/dev/null | sed -n 's/^\(51[01][0-9][0-9]\):.*/\1/p'); do dnctl pipe delete "$N" >/dev/null 2>&1; done
}}
quiet() {{ grep -v -e ALTQ -e 'Use of -f option' -e 'present in the main ruleset' -e 'See /etc/pf.conf' -e '^$' >&2; }}
release() {{
  if [ -f "$D/pf.token" ]; then
    read -r T TB < "$D/pf.token" || T=
    if [ -n "$T" ] && [ "$TB" = "$BOOT" ]; then pfctl -X "$T" >/dev/null 2>&1; fi
    rm -f "$D/pf.token"
  fi
}}
"#
    )
}

fn b64(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(s)
}

/// Kills pf's states toward an address, so connections already open stop at once too. Only
/// addresses rendered by `Net::pf` (digits, hex, dots, colons, slash) get here.
fn kill_states(n: &Net) -> String {
    let p = n.pf();
    debug_assert!(p.bytes().all(|b| b.is_ascii_hexdigit() || b"./:".contains(&b)));
    let any = if n.addr.is_ipv4() { "0.0.0.0/0" } else { "::/0" };
    format!("pfctl -k {any} -k {p} >/dev/null 2>&1\n")
}

/// The script of «Applica»: pf rules in the anchor (pf enabled once per boot with a token, so it
/// can be given back), apps blocked or unblocked in the application firewall, the boot daemon.
/// `alf_off`: no app is blocked any more and the firewall was off before Skipper: off again.
/// Prints `alf=0|1` (the firewall's state before) and `pf=on|off`.
pub fn apply_script(pf_rules: &str, pipes: &[(u32, u32)], kill: &[Net], block_apps: &[String], unblock_apps: &[String], alf_off: bool, daemon: bool) -> String {
    let mut s = prelude();
    // The apps first: a missing one stops everything before pf is touched.
    for p in block_apps {
        s.push_str(&format!("P=$(printf %s '{}' | base64 --decode)\n[ -e \"$P\" ] || {{ echo \"app non trovata: $P\" >&2; exit 26; }}\n", b64(p)));
    }
    s.push_str(
        r#"mkdir -p "$D" && chown root:wheel "$D" && chmod 0755 "$D" || { echo "cartella $D non creata" >&2; exit 20; }
echo "alf=$($FW --getglobalstate | grep -q 'State = [12]' && echo 1 || echo 0)"
"#,
    );
    // Limits: the pipes are set (in place) only once the new rules are valid, before the rules that
    // use them are loaded; the pipes no longer used go last. A failure before leaves everything as
    // it was. Numbers only, from `pipes`.
    let mut set_pipes = String::from(": > \"$D/pipes.new\"\n");
    for (n, k) in pipes {
        set_pipes.push_str(&format!("dnctl pipe {n} config bw {k}Kbit/s >/dev/null || {{ echo \"limite di banda non creato\" >&2; exit 24; }}\necho \"{n} {k}\" >> \"$D/pipes.new\"\n"));
    }
    let keep: String = pipes.iter().map(|(n, _)| format!(" {n}")).collect();
    let prune_pipes = format!(
        r#"mv -f "$D/pipes.new" "$D/pipes"
for N in $(dnctl list 2>/dev/null | sed -n 's/^\(51[01][0-9][0-9]\):.*/\1/p'); do
  case "{keep} " in *" $N "*) ;; *) dnctl pipe delete "$N" >/dev/null 2>&1 ;; esac
done
"#
    );
    let has_rules = pf_rules.lines().any(|l| l.starts_with("block") || l.starts_with("dummynet"));
    if has_rules {
        s.push_str(&format!(
            r#"if ! pfctl -sA 2>/dev/null | grep -q '^ *com.apple$'; then pfctl -f /etc/pf.conf 2>&1 | quiet; fi
printf %s '{}' | base64 --decode > "$D/pf.rules.new" || exit 22
chmod 0644 "$D/pf.rules.new"
pfctl -a "$A" -n -f "$D/pf.rules.new" 2>"$D/pf.err" || {{ quiet < "$D/pf.err"; rm -f "$D/pf.err" "$D/pf.rules.new"; exit 23; }}
rm -f "$D/pf.err"
{set_pipes}mv -f "$D/pf.rules.new" "$D/pf.rules"
pfctl -a "$A" -f "$D/pf.rules" 2>&1 | quiet
{prune_pipes}TB=
[ -f "$D/pf.token" ] && read -r T TB < "$D/pf.token"
# A token per boot; and again if something else (a VPN client) turned pf off meanwhile.
if [ "$TB" != "$BOOT" ] || ! pfctl -s info 2>/dev/null | grep -q 'Status: Enabled'; then
  T=$(pfctl -E 2>&1 | sed -n 's/^Token : //p')
  [ -n "$T" ] || {{ echo "pf non si è acceso" >&2; exit 25; }}
  echo "$T $BOOT" > "$D/pf.token"
  chmod 0600 "$D/pf.token"
fi
echo "pf=on"
"#,
            b64(pf_rules)
        ));
        for n in kill {
            s.push_str(&kill_states(n));
        }
    } else {
        s.push_str(
            r#"pfctl -a "$A" -F all >/dev/null 2>&1
release
drop_pipes
: > "$D/pf.rules"
: > "$D/pipes"
echo "pf=off"
"#,
        );
    }
    // The application firewall after pf: a failure here is told, not fatal (pf is already set).
    for p in block_apps {
        s.push_str(&format!(
            r#"P=$(printf %s '{}' | base64 --decode)
$FW --add "$P" >/dev/null 2>&1
$FW --blockapp "$P" >/dev/null 2>&1 || echo "warn=firewall delle applicazioni: $P non bloccata"
"#,
            b64(p)
        ));
    }
    if !block_apps.is_empty() {
        s.push_str("$FW --getglobalstate | grep -q 'State = [12]' || $FW --setglobalstate on >/dev/null\n");
    }
    for p in unblock_apps {
        s.push_str(&format!("P=$(printf %s '{}' | base64 --decode)\n$FW --unblockapp \"$P\" >/dev/null 2>&1\n", b64(p)));
    }
    if alf_off && block_apps.is_empty() {
        s.push_str("$FW --setglobalstate off >/dev/null\n");
    }
    s.push_str(&if daemon { daemon_install() } else { daemon_remove() });
    s.push_str("exit 0\n");
    s
}

/// «Disattiva tutto»: works with nothing known (no store, a token of another boot): flushes the
/// anchor, gives pf's token back, unblocks the apps, puts the application firewall back off if it
/// was off (`alf_off`). The daemon stays, with no rules to load.
pub fn disable_script(apps: &[String], alf_off: bool) -> String {
    let mut s = prelude();
    s.push_str(
        r#"pfctl -a "$A" -F all >/dev/null 2>&1
release
drop_pipes
[ -f "$D/pf.rules" ] && : > "$D/pf.rules"
[ -f "$D/pipes" ] && : > "$D/pipes"
echo "pf=off"
"#,
    );
    for p in apps {
        s.push_str(&format!("P=$(printf %s '{}' | base64 --decode)\n$FW --unblockapp \"$P\" >/dev/null 2>&1\n", b64(p)));
    }
    if alf_off {
        s.push_str("$FW --setglobalstate off >/dev/null\n");
    }
    s.push_str("exit 0\n");
    s
}

/// «Rimuovi tutto»: as «Disattiva tutto», then the daemon and the folder go too.
pub fn remove_script(apps: &[String], alf_off: bool) -> String {
    let mut s = disable_script(apps, alf_off);
    s.truncate(s.len() - "exit 0\n".len());
    s.push_str(&daemon_remove());
    s.push_str("rm -rf \"$D\"\nexit 0\n");
    s
}

/// «Verifica»: what pf and the application firewall hold now.
pub fn verify_script() -> String {
    let mut s = prelude();
    s.push_str(
        r#"echo "== pf"
pfctl -s info 2>/dev/null | grep Status
echo "== regole di Skipper"
pfctl -a "$A" -v -s rules 2>/dev/null
pfctl -a "$A" -v -s dummynet 2>/dev/null
echo "== limiti di banda"
dnctl list 2>/dev/null | grep '^51[01][0-9][0-9]:'
echo "== firewall delle applicazioni"
$FW --getglobalstate
$FW --listapps 2>/dev/null | grep -B1 -i block | grep -v -- '--'
echo "== avvio"
[ -f /Library/LaunchDaemons/it.sintattica.connector.pf.plist ] && echo "ricarica dopo il riavvio: sì" || echo "ricarica dopo il riavvio: no"
exit 0
"#,
    );
    s
}

/// The boot script and its LaunchDaemon: they wait for macOS to load /etc/pf.conf (or load it),
/// then load the saved rules and enable pf with a token for this boot. Constants only.
fn daemon_install() -> String {
    format!(
        r#"cat > "$D/pf-boot.sh" <<'CONNECTOR_EOF'
#!/bin/sh
PATH=/usr/bin:/bin:/usr/sbin:/sbin
D="{DIR}"
A="{ANCHOR}"
[ -s "$D/pf.rules" ] || exit 0
i=0
while ! pfctl -sA 2>/dev/null | grep -q '^ *com.apple$'; do
  i=$((i+1))
  if [ $i -ge 30 ]; then pfctl -f /etc/pf.conf >/dev/null 2>&1; break; fi
  sleep 1
done
[ -f "$D/pipes" ] && while read -r N K; do dnctl pipe "$N" config bw "${{K}}Kbit/s" >/dev/null 2>&1; done < "$D/pipes"
pfctl -a "$A" -f "$D/pf.rules" >/dev/null 2>&1 || exit 1
BOOT=$(sysctl -n kern.boottime | {BOOT_SED})
T=$(pfctl -E 2>&1 | sed -n 's/^Token : //p')
[ -n "$T" ] && echo "$T $BOOT" > "$D/pf.token" && chmod 0600 "$D/pf.token"
CONNECTOR_EOF
chown root:wheel "$D/pf-boot.sh" && chmod 0755 "$D/pf-boot.sh"
cat > "{DAEMON_PLIST}.new" <<'CONNECTOR_EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{DAEMON_LABEL}</string>
  <key>ProgramArguments</key><array><string>/bin/sh</string><string>{DIR}/pf-boot.sh</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
CONNECTOR_EOF
chown root:wheel "{DAEMON_PLIST}.new" && chmod 0644 "{DAEMON_PLIST}.new" && mv -f "{DAEMON_PLIST}.new" "{DAEMON_PLIST}"
echo "daemon=1"
"#
    )
}

fn daemon_remove() -> String {
    format!(
        r#"if [ -f "{DAEMON_PLIST}" ]; then launchctl bootout system/{DAEMON_LABEL} >/dev/null 2>&1; rm -f "{DAEMON_PLIST}"; fi
rm -f "$D/pf-boot.sh"
echo "daemon=0"
"#
    )
}

/// Runs a script as root on this Mac with the password on stdin. Returns its output.
#[cfg(target_os = "macos")]
async fn sudo(script: &str, password: &str) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("/usr/bin/sudo")
        .args(["-S", "-k", "-p", "", "/bin/sh", "-c", script])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(format!("{password}\n").as_bytes()).await?;
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(90), child.wait_with_output()).await.map_err(|_| anyhow::anyhow!("il comando non ha risposto in 90 secondi"))??;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        return Ok(stdout);
    }
    if stderr.contains("incorrect password") || stderr.contains("Sorry, try again") || stderr.contains("no password was provided") {
        bail!("password errata");
    }
    if stderr.contains("not in the sudoers") || stderr.contains("is not allowed") || stderr.contains("may not run sudo") {
        bail!("questo utente del Mac non è amministratore: i blocchi richiedono un amministratore");
    }
    bail!("{}", if stderr.is_empty() { format!("non riuscito (codice {:?})", out.status.code()) } else { stderr })
}

#[cfg(not(target_os = "macos"))]
async fn sudo(_script: &str, _password: &str) -> Result<String> {
    bail!("I blocchi si applicano solo su macOS")
}

// ---------- state ----------

/// What was applied last (store `netblock.applied`): pf and the firewall can't be read without
/// root, so the state shown is this plus the boot time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub at: i64,
    /// `kern.boottime` then: another one means the Mac restarted.
    pub boot: i64,
    /// The rules as they were applied (enabled ones), to tell «da applicare».
    pub rules: Vec<Rule>,
    /// The addresses each rule blocked (rule id, pf addresses).
    pub addrs: Vec<(String, Vec<String>)>,
    /// Apps blocked in the application firewall.
    pub apps: Vec<String>,
    /// The application firewall was off before Skipper turned it on.
    #[serde(default)]
    pub alf_was_off: bool,
    /// The rules come back after a restart (LaunchDaemon).
    pub daemon: bool,
}

pub const APPLIED_KEY: &str = "netblock.applied";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Nothing blocked.
    Off,
    Active,
    /// Rules changed since «Applica».
    Pending,
    /// The Mac restarted without the daemon: pf forgot the rules.
    Rebooted,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockState {
    pub rules: Vec<Rule>,
    /// What «Applica» couldn't do without failing (an app the firewall didn't take).
    #[serde(default)]
    pub warnings: Vec<String>,
    pub applied: Option<Applied>,
    pub status: Status,
    pub available: bool,
}

/// The time of the last start of the Mac (unix seconds).
pub fn boot_time() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        let mut tv = libc::timeval { tv_sec: 0, tv_usec: 0 };
        let mut len = std::mem::size_of::<libc::timeval>();
        // SAFETY: `tv` is as large as `len` says; the name is a NUL-terminated literal.
        let rc = unsafe { libc::sysctlbyname(c"kern.boottime".as_ptr(), &mut tv as *mut _ as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
        if rc == 0 {
            return Some(tv.tv_sec);
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())
    }
}

fn enabled(rules: &[Rule]) -> Vec<Rule> {
    rules.iter().filter(|r| r.enabled).cloned().collect()
}

/// The state from the rules, the last application and the boot time now. The boot time moves
/// by a few seconds when the clock is adjusted: only a minute or more is a restart.
pub fn status(rules: &[Rule], applied: Option<&Applied>, boot: Option<i64>) -> Status {
    let Some(a) = applied.filter(|a| !a.rules.is_empty()) else {
        return if enabled(rules).is_empty() { Status::Off } else { Status::Pending };
    };
    if !a.daemon && boot.is_some_and(|b| (b - a.boot).abs() > 60) {
        return Status::Rebooted;
    }
    if enabled(rules) != a.rules { Status::Pending } else { Status::Active }
}

/// The rules of the store, checked again (an old or edited value is dropped, not trusted).
pub async fn load(store: &crate::store::Store) -> (Vec<Rule>, Option<Applied>) {
    let rules: Vec<Rule> = store.get_setting(RULES_KEY).await.ok().flatten().unwrap_or_default();
    let rules = rules.into_iter().filter_map(|r| r.checked().ok()).collect();
    let applied: Option<Applied> = store.get_setting(APPLIED_KEY).await.ok().flatten();
    (rules, applied)
}

pub async fn state(store: &crate::store::Store) -> BlockState {
    let (rules, applied) = load(store).await;
    let status = status(&rules, applied.as_ref(), boot_time());
    BlockState { rules, applied, status, available: cfg!(target_os = "macos"), warnings: vec![] }
}

/// Saves the rules (checked), without applying them.
pub async fn save_rules(store: &crate::store::Store, rules: Vec<Rule>) -> Result<BlockState> {
    let rules = rules.into_iter().map(Rule::checked).collect::<Result<Vec<_>>>()?;
    store.set_setting(RULES_KEY, Some(&rules)).await?;
    Ok(state(store).await)
}

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// `key=value` lines of a script's output.
fn out_value<'a>(out: &'a str, key: &str) -> Option<&'a str> {
    out.lines().rev().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

/// «Applica»: the enabled rules now (names resolved now), the apps, the daemon.
pub async fn apply(store: &crate::store::Store, password: &str, daemon: bool) -> Result<BlockState> {
    let (rules, prev) = load(store).await;
    let on = enabled(&rules);
    let dns = dns_servers();
    let mut resolved = vec![];
    for r in &on {
        resolved.push((r.clone(), r.resolve(&dns)?));
    }
    if on.iter().filter(|r| r.limit.is_some()).count() > MAX_LIMITS {
        bail!("al massimo {MAX_LIMITS} limiti di banda");
    }
    let pf = render(&resolved);
    let pipes = pipes(&resolved);
    // Blocks close what is already open; limits don't.
    let kill: Vec<Net> = resolved.iter().filter(|(r, _)| r.dir != Dir::In && r.limit.is_none()).flat_map(|(_, n)| n.clone().unwrap_or_default()).collect();
    let apps: Vec<String> = on.iter().filter_map(|r| if let Target::App { path } = &r.target { Some(path.clone()) } else { None }).collect();
    let before = prev.clone().unwrap_or_default();
    let unblock: Vec<String> = before.apps.iter().filter(|a| !apps.contains(a)).cloned().collect();
    let out = sudo(&apply_script(&pf, &pipes, &kill, &apps, &unblock, apps.is_empty() && before.alf_was_off, daemon), password).await?;
    // Turned on by us now, or still by us from before.
    let alf_was_off = if apps.is_empty() { false } else if before.apps.is_empty() { out_value(&out, "alf") == Some("0") } else { before.alf_was_off };
    let applied = Applied {
        at: now_s(),
        boot: boot_time().unwrap_or(0),
        addrs: resolved.iter().filter_map(|(r, n)| n.as_ref().map(|n| (r.id.clone(), n.iter().map(Net::pf).collect()))).collect(),
        rules: on,
        apps,
        alf_was_off,
        daemon,
    };
    store.set_setting(APPLIED_KEY, Some(&applied)).await?;
    let mut st = state(store).await;
    st.warnings = out.lines().filter_map(|l| l.strip_prefix("warn=")).map(str::to_string).collect();
    Ok(st)
}

/// Rule id → the addresses it blocks now, or why it can't.
pub type Preview = Vec<(String, Result<Vec<String>, String>)>;

/// The addresses each enabled rule would block now (names resolved now), or why it can't: shown
/// before «Applica», to warn about connections it would cut.
pub async fn preview(store: &crate::store::Store) -> Preview {
    let (rules, _) = load(store).await;
    tokio::task::spawn_blocking(move || {
        let dns = dns_servers();
        enabled(&rules).iter().map(|r| (r.id.clone(), r.resolve(&dns).map(|n| n.unwrap_or_default().iter().map(Net::pf).collect()).map_err(|e| e.to_string()))).collect()
    })
    .await
    .unwrap_or_default()
}

/// «Disattiva tutto» (the rules stay, off): the emergency switch.
pub async fn disable(store: &crate::store::Store, password: &str) -> Result<BlockState> {
    let (rules, applied) = load(store).await;
    let a = applied.unwrap_or_default();
    sudo(&disable_script(&a.apps, a.alf_was_off), password).await?;
    let rules: Vec<Rule> = rules.into_iter().map(|r| Rule { enabled: false, ..r }).collect();
    store.set_setting(RULES_KEY, Some(&rules)).await?;
    store.set_setting(APPLIED_KEY, Some(&Applied { at: now_s(), boot: boot_time().unwrap_or(0), daemon: a.daemon, ..Default::default() })).await?;
    Ok(state(store).await)
}

/// «Rimuovi tutto»: rules, daemon and files.
pub async fn remove_all(store: &crate::store::Store, password: &str) -> Result<BlockState> {
    let (_, applied) = load(store).await;
    let a = applied.unwrap_or_default();
    sudo(&remove_script(&a.apps, a.alf_was_off), password).await?;
    store.set_setting::<Vec<Rule>>(RULES_KEY, None).await?;
    store.set_setting::<Applied>(APPLIED_KEY, None).await?;
    Ok(state(store).await)
}

pub async fn verify(password: &str) -> Result<String> {
    sudo(&verify_script(), password).await
}

/// The rule an open outgoing connection should have been stopped by: then the block is not
/// working (pf turned off by something else, a rule flushed).
pub fn leak(applied: &Applied, ip: &str, port: Option<u16>) -> Option<String> {
    let ip: IpAddr = ip.split('%').next()?.parse().ok()?;
    applied.addrs.iter().find_map(|(id, nets)| {
        let r = applied.rules.iter().find(|r| &r.id == id && r.dir != Dir::In && r.limit.is_none())?;
        let port_ok = r.ports.is_none_or(|p| port.is_some_and(|q| p.contains(q)));
        (port_ok && nets.iter().filter_map(|n| Net::parse(n).ok()).any(|n| n.contains(ip))).then(|| id.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(target: Target, dir: Dir, proto: Proto, ports: Option<(u16, u16)>) -> Rule {
        Rule { id: "r".into(), enabled: true, target, dir, proto, ports: ports.map(|(from, to)| Ports { from, to }), note: "nota; con caratteri\nstrani".into(), created: 0, limit: None }
    }

    fn net(s: &str) -> Target {
        Target::Net { net: s.into() }
    }

    #[test]
    fn nets() {
        assert_eq!(Net::parse("10.1.2.3/8").unwrap().pf(), "10.0.0.0/8");
        assert_eq!(Net::parse("2001:db8::1/32").unwrap().pf(), "2001:db8::/32");
        assert_eq!(Net::parse("1.2.3.4").unwrap().pf(), "1.2.3.4");
        for bad in ["1.2.3.4/33", "1.2.3", "1.2.3.4/x", "pippo", "1.2.3.4; pass all", ""] {
            assert!(Net::parse(bad).is_err(), "{bad}");
        }
        assert!(Net::parse("100.0.0.0/8").unwrap().overlaps(&Net::parse("100.64.0.0/10").unwrap()));
        assert!(!Net::parse("100.0.0.0/10").unwrap().overlaps(&Net::parse("100.64.0.0/10").unwrap()));
    }

    #[test]
    fn checks() {
        let ok = rule(Target::Host { name: " Ads.Example.COM. ".into() }, Dir::Out, Proto::Any, Some((444, 443))).checked().unwrap();
        assert_eq!(ok.target, Target::Host { name: "ads.example.com".into() });
        assert_eq!(ok.ports, Some(Ports { from: 443, to: 444 }));
        // Nothing but a host name: no way to slip pf syntax in.
        for bad in ["evil.com; pass all", "a b.com", "evil.com\nblock", "-x.com", "", "x..com", "ünicode.com"] {
            assert!(rule(Target::Host { name: bad.into() }, Dir::Out, Proto::Tcp, None).checked().is_err(), "{bad:?}");
        }
        for bad in ["localhost", "stampante.local"] {
            assert!(rule(Target::Host { name: bad.into() }, Dir::Out, Proto::Tcp, None).checked().is_err(), "{bad}");
        }
        // This Mac, NetBird, the whole internet: refused.
        for bad in ["127.0.0.1", "100.100.1.4", "100.64.0.0/12", "100.0.0.0/8", "0.0.0.0/0", "1.0.0.0/4", "::1", "fe80::1"] {
            assert!(rule(net(bad), Dir::Out, Proto::Any, None).checked().is_err(), "{bad}");
        }
        assert!(rule(Target::Any, Dir::Out, Proto::Tcp, Some((22, 22))).checked().is_err());
        assert!(rule(Target::Any, Dir::In, Proto::Tcp, None).checked().is_err());
        assert!(rule(Target::Any, Dir::In, Proto::Tcp, Some((22, 22))).checked().is_ok());
        assert!(rule(net("1.2.3.4"), Dir::Out, Proto::Tcp, Some((0, 80))).checked().is_err());
    }

    #[test]
    fn dns_and_resolution() {
        let dns: Vec<IpAddr> = parse_resolv("# x\nnameserver 192.168.1.1\nnameserver fe80::1%en0\nsearch lan\n");
        assert_eq!(dns.len(), 2);
        // The DNS server, or a network holding it: refused unless the ports leave 53 out.
        assert!(rule(net("192.168.1.1"), Dir::Out, Proto::Any, None).checked().unwrap().resolve(&dns).is_err());
        assert!(rule(net("192.168.1.0/24"), Dir::Out, Proto::Any, None).checked().unwrap().resolve(&dns).is_err());
        assert!(rule(net("192.168.1.0/24"), Dir::Out, Proto::Tcp, Some((80, 80))).checked().unwrap().resolve(&dns).is_ok());
        // A name that is this Mac once resolved.
        let r = Rule { target: Target::Host { name: "localhost".into() }, ..rule(Target::Any, Dir::Out, Proto::Tcp, None) };
        assert!(r.resolve(&[]).is_err());
        assert!(rule(Target::Host { name: "nonesiste.invalid".into() }, Dir::Out, Proto::Tcp, None).resolve(&[]).is_err());
    }

    /// Every shape, as pf gets it (the same text is in scripts/mac/pf-probe.sh, checked on the Mac).
    pub(super) fn sample() -> String {
        let n = |s: &str| Some(vec![Net::parse(s).unwrap()]);
        render(&[
            (rule(net("203.0.113.7"), Dir::Out, Proto::Any, None), n("203.0.113.7")),
            (rule(Target::Host { name: "ads.example.com".into() }, Dir::Out, Proto::Tcp, Some((443, 443))), Some(vec![Net::parse("203.0.113.8").unwrap(), Net::parse("2001:db8::8").unwrap()])),
            (rule(net("198.51.100.0/24"), Dir::Both, Proto::Udp, Some((5000, 5100))), n("198.51.100.0/24")),
            (rule(Target::Any, Dir::In, Proto::Any, Some((8080, 8080))), None),
            (rule(net("2001:db8:1::/48"), Dir::In, Proto::Any, None), n("2001:db8:1::/48")),
            (Rule { enabled: false, ..rule(net("203.0.113.9"), Dir::Out, Proto::Any, None) }, n("203.0.113.9")),
        ])
    }

    fn sh_ok(script: &str) {
        let out = std::process::Command::new("sh").args(["-n", "-c", script]).output().unwrap();
        assert!(out.status.success(), "{}\n{script}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn scripts() {
        let evil_path = "/Applications/Ev'il $(rm -rf /) `x`.app";
        let pf = sample();
        let kill = [Net::parse("203.0.113.7").unwrap(), Net::parse("2001:db8::8").unwrap()];
        let s = apply_script(&pf, &[(51000, 2000), (51001, 1000)], &kill, &[evil_path.into()], &["/Applications/Old.app".into()], false, true);
        sh_ok(&s);
        // What comes from the rules is only in base64.
        assert!(!s.contains("rm -rf /)") && !s.contains("Ev'il") && !s.contains("203.0.113.8"));
        assert!(s.contains(&b64(&pf)) && s.contains(&b64(evil_path)));
        assert!(s.contains("pfctl -k 0.0.0.0/0 -k 203.0.113.7") && s.contains("pfctl -k ::/0 -k 2001:db8::8"));
        assert!(s.contains("pfctl -E") && s.contains("LaunchDaemons") && s.contains("setglobalstate on"));
        // No rule left: pf flushed and given back, no -E.
        let off = apply_script("# vuoto\n", &[], &[], &[], &[], true, false);
        sh_ok(&off);
        assert!(!off.contains("pfctl -E") && off.contains("-F all") && off.contains("setglobalstate off") && off.contains("bootout"));
        for s in [disable_script(&[evil_path.into()], true), remove_script(&[], false), verify_script()] {
            sh_ok(&s);
            assert!(!s.contains("pfctl -E"));
        }
        assert!(remove_script(&[], false).contains("rm -rf \"$D\""));
        // Every script ends well once its work is done (the last command's status doesn't count).
        for s in [apply_script(&pf, &[], &[], &[], &[], false, false), disable_script(&[], false), remove_script(&[], false), verify_script()] {
            assert!(s.ends_with("exit 0\n"));
        }
        // A missing app stops before pf is touched; apps are never removed from the firewall list.
        let s = apply_script(&pf, &[], &[], &["/Applications/X.app".into()], &["/Applications/Y.app".into()], false, false);
        assert!(s.find("exit 26").unwrap() < s.find("pfctl -a").unwrap());
        assert!(!s.contains("--remove") && s.contains("--unblockapp"));
    }

    #[test]
    fn limits() {
        let lim = |down, up| Some(Limit { down, up });
        let r = Rule { limit: lim(Some(2000), None), ..rule(Target::Host { name: "backup.example.com".into() }, Dir::Out, Proto::Any, None) }.checked().unwrap();
        assert_eq!(r.dir, Dir::Both);
        for bad in [lim(None, None), lim(Some(4), None), lim(None, Some(20_000_000))] {
            assert!(Rule { limit: bad, ..rule(net("203.0.113.7"), Dir::Out, Proto::Any, None) }.checked().is_err());
        }
        assert!(Rule { limit: lim(Some(100), None), ..rule(Target::Any, Dir::In, Proto::Tcp, Some((22, 22))) }.checked().is_err());
        assert!(Rule { limit: lim(Some(100), None), ..rule(Target::App { path: "/Applications/X.app".into() }, Dir::In, Proto::Any, None) }.checked().is_err());
        let n = |s: &str| Some(vec![Net::parse(s).unwrap()]);
        let rules = [
            (Rule { limit: lim(Some(2000), Some(1000)), ..rule(net("203.0.113.7"), Dir::Both, Proto::Tcp, None) }, n("203.0.113.7")),
            (rule(net("203.0.113.9"), Dir::Out, Proto::Any, None), n("203.0.113.9")),
            (Rule { enabled: false, limit: lim(Some(1), None), ..rule(net("203.0.113.10"), Dir::Both, Proto::Any, None) }, n("203.0.113.10")),
            (Rule { limit: lim(None, Some(500)), ..rule(net("198.51.100.0/24"), Dir::Both, Proto::Any, Some((443, 443))) }, n("198.51.100.0/24")),
        ];
        // The same shapes the probe on the Mac accepted (scripts/mac/dummynet-probe.sh).
        assert_eq!(
            render(&rules),
            "# Skipper: regole generate dall'app (Questo Mac > Connessioni > Blocchi), non modificare\n\
             dummynet in quick on ! lo0 proto tcp from 203.0.113.7 to any pipe 51000\n\
             dummynet out quick on ! lo0 proto tcp from any to 203.0.113.7 pipe 51001\n\
             block return out quick on ! lo0 from any to 203.0.113.9\n\
             dummynet out quick on ! lo0 proto { tcp udp } from any to 198.51.100.0/24 port 443 pipe 51003\n"
        );
        assert_eq!(pipes(&rules), [(51000, 2000), (51001, 1000), (51003, 500)]);
        let s = apply_script(&render(&rules), &pipes(&rules), &[], &[], &[], false, true);
        sh_ok(&s);
        assert!(s.contains("dnctl pipe 51000 config bw 2000Kbit/s") && s.contains("$D/pipes"));
        // Validate, set the pipes, load the rules, then drop the old pipes: a failure on the way
        // leaves the rules loaded with their pipes.
        let at = |x: &str| s.find(x).unwrap_or_else(|| panic!("{x}"));
        assert!(at("-n -f") < at("dnctl pipe 51000 config") && at("dnctl pipe 51000 config") < at("pfctl -a \"$A\" -f \"$D/pf.rules\"") && at("pfctl -a \"$A\" -f \"$D/pf.rules\"") < at("*) dnctl pipe delete"));
        assert!(s.contains("case \" 51000 51001 51003 \" in"));
        // No rule left: every pipe of Skipper goes.
        assert!(apply_script("# vuoto\n", &[], &[], &[], &[], false, false).contains("drop_pipes\n"));
        assert!(disable_script(&[], false).contains("drop_pipes"));
        // A limited connection is not a leaking block.
        let applied = Applied { rules: vec![rules[0].0.clone()], addrs: vec![("r".into(), vec!["203.0.113.7".into()])], ..Default::default() };
        assert_eq!(leak(&applied, "203.0.113.7", Some(443)), None);
    }

    #[test]
    fn boot_time_sed() {
        let sed = BOOT_SED.strip_prefix("sed ").unwrap().trim_matches('\'');
        let out = std::process::Command::new("sed").arg(sed).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().and_then(|mut c| {
            use std::io::Write;
            c.stdin.take().unwrap().write_all(b"{ sec = 1794730535, usec = 644264 } Sun Nov 15 09:15:35 2026\n")?;
            c.wait_with_output()
        });
        assert_eq!(String::from_utf8_lossy(&out.unwrap().stdout).trim(), "1794730535");
        assert!(prelude().contains(BOOT_SED) && daemon_install().contains(BOOT_SED));
    }

    #[test]
    fn states() {
        let r = rule(net("203.0.113.7"), Dir::Out, Proto::Tcp, Some((443, 443)));
        let applied = Applied { at: 1, boot: 1000, rules: vec![r.clone()], addrs: vec![("r".into(), vec!["203.0.113.7".into()])], ..Default::default() };
        assert_eq!(status(&[], None, Some(1000)), Status::Off);
        assert_eq!(status(std::slice::from_ref(&r), None, Some(1000)), Status::Pending);
        assert_eq!(status(std::slice::from_ref(&r), Some(&applied), Some(1000)), Status::Active);
        // The clock adjusted by a few seconds is not a restart; an hour is.
        assert_eq!(status(std::slice::from_ref(&r), Some(&applied), Some(1004)), Status::Active);
        assert_eq!(status(std::slice::from_ref(&r), Some(&applied), Some(4600)), Status::Rebooted);
        assert_eq!(status(std::slice::from_ref(&r), Some(&Applied { daemon: true, ..applied.clone() }), Some(4600)), Status::Active);
        let changed = Rule { ports: None, ..r.clone() };
        assert_eq!(status(&[changed], Some(&applied), Some(1000)), Status::Pending);
        // A connection open toward a blocked address: the block isn't working.
        assert_eq!(leak(&applied, "203.0.113.7", Some(443)).as_deref(), Some("r"));
        assert_eq!(leak(&applied, "203.0.113.7", Some(80)), None);
        assert_eq!(leak(&applied, "203.0.113.8", Some(443)), None);
    }

    #[test]
    fn apps() {
        let r = rule(Target::App { path: "/Applications/Foo.app".into() }, Dir::Out, Proto::Tcp, Some((1, 2))).checked().unwrap();
        assert_eq!((r.dir, r.proto, r.ports), (Dir::In, Proto::Any, None));
        for bad in ["Foo.app", "/Applications/../etc", "/a\0b"] {
            assert!(rule(Target::App { path: bad.into() }, Dir::In, Proto::Any, None).checked().is_err(), "{bad}");
        }
        // Not a pf rule.
        assert_eq!(render(&[(r, None)]).lines().count(), 1);
    }

    #[test]
    fn rendering() {
        let s = sample();
        assert_eq!(
            s,
            "# Skipper: regole generate dall'app (Questo Mac > Connessioni > Blocchi), non modificare\n\
             block return out quick on ! lo0 from any to 203.0.113.7\n\
             block return out quick on ! lo0 proto tcp from any to { 203.0.113.8 2001:db8::8 } port 443\n\
             block return out quick on ! lo0 proto udp from any to 198.51.100.0/24 port 5000:5100\n\
             block drop in quick on ! lo0 proto udp from 198.51.100.0/24 to any port 5000:5100\n\
             block drop in quick on ! lo0 proto { tcp udp } from any to any port 8080\n\
             block drop in quick on ! lo0 from 2001:db8:1::/48 to any\n"
        );
        // The notes never get in.
        assert!(!s.contains("nota") && !s.contains("pass"));
    }
}
