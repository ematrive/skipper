//! Docker on a server, through the `docker` CLI over SSH (the SSH user is expected in the `docker`
//! group: no sudo). Only Go templates (`--format '{{json .}}'`), which every Docker version knows;
//! `--format json` exists only on recent ones.
use std::collections::HashMap;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use crate::drivers::dump::sh_quote;
use super::runner::Runner;
use crate::store::Store;

/// Seconds the remote side may take for a read (the local timeout adds a margin).
const READ_SECS: u64 = 25;
/// Seconds for an action (`docker stop` waits up to 10 s per container before killing it).
const ACTION_SECS: u64 = 120;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DockerInfo {
    /// Docker is installed (`docker` on the PATH).
    pub installed: bool,
    /// Version of the daemon, when it answered.
    pub version: Option<String>,
    /// `docker compose` plugin version.
    pub compose: Option<String>,
    /// Why the daemon could not be used (permissions, daemon down…).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// created, running, paused, restarting, removing, exited, dead
    pub state: String,
    /// Human text from `docker ps` («Up 3 hours (healthy)», «Exited (2) 9 hours ago»).
    pub status: String,
    /// healthy, unhealthy, starting (None: no healthcheck).
    pub health: Option<String>,
    pub ports: String,
    pub networks: String,
    /// `com.docker.compose.project` (also set by Portainer stacks).
    pub project: Option<String>,
    pub service: Option<String>,
    pub created: String,
    pub restart_count: Option<u32>,
    /// no, always, unless-stopped, on-failure
    pub restart_policy: Option<String>,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    /// RFC 3339 (None when never started).
    pub started_at: Option<String>,
}

/// A row of `docker system df`.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DfRow {
    /// Images, Containers, Local Volumes, Build Cache
    pub kind: String,
    pub total: String,
    pub active: String,
    pub size: String,
    pub reclaimable: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DockerOverview {
    pub containers: Vec<Container>,
    pub df: Vec<DfRow>,
    pub error: Option<String>,
}

/// What the Host overview (and the monitor) learn about Docker, cheaply.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DockerSummary {
    pub total: u32,
    pub running: u32,
    pub unhealthy: u32,
    pub restarting: u32,
    pub exited: u32,
    /// Problems worth an alert (see `problems_of`), one note each.
    pub problems: Vec<String>,
    pub error: Option<String>,
}

/// Turns a failure of the docker CLI into a message for the user.
pub fn explain(text: &str) -> String {
    let t = text.trim();
    if t.contains("permission denied") && t.contains("docker") {
        "l'utente SSH non può usare Docker: aggiungilo al gruppo docker sul server (sudo usermod -aG docker <utente>, poi riconnetti)".into()
    } else if t.contains("Cannot connect to the Docker daemon") || t.contains("Is the docker daemon running") {
        "il demone Docker non risponde sul server (servizio docker fermo?)".into()
    } else if t.is_empty() {
        "nessuna risposta da docker".into()
    } else {
        t.lines().take(6).collect::<Vec<_>>().join("\n")
    }
}

async fn run(ssh: &Runner, script: &str, secs: u64) -> Result<crate::ssh::ExecOutput> {
    let cmd = format!("timeout {secs} sh -c {}", sh_quote(script));
    match tokio::time::timeout(Duration::from_secs(secs + 10), ssh.exec(&cmd)).await {
        Ok(r) => r,
        Err(_) => bail!("docker non ha risposto entro {secs} secondi"),
    }
}

fn sections(out: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let mut cur = String::new();
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("@@") {
            cur = name.trim().to_string();
            map.entry(cur.clone()).or_default();
        } else if !cur.is_empty() {
            map.entry(cur.clone()).or_default().push(line.to_string());
        }
    }
    map
}

// ---------- Detection ----------

const PROBE: &str = "command -v docker >/dev/null 2>&1 || { echo __NO_DOCKER__; exit 0; }
echo @@version; docker version --format '{{.Server.Version}}' 2>&1
echo @@compose; docker compose version --short 2>/dev/null
echo @@end";

pub fn parse_probe(out: &str) -> DockerInfo {
    if out.contains("__NO_DOCKER__") {
        return DockerInfo::default();
    }
    let s = sections(out);
    let version: Vec<&String> = s.get("version").into_iter().flatten().filter(|l| !l.trim().is_empty()).collect();
    let mut info = DockerInfo { installed: true, ..Default::default() };
    match version.as_slice() {
        [v] if v.trim().chars().next().is_some_and(|c| c.is_ascii_digit()) => info.version = Some(v.trim().to_string()),
        other => info.error = Some(explain(&other.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n"))),
    }
    info.compose = s.get("compose").and_then(|v| v.iter().find(|l| !l.trim().is_empty())).map(|l| l.trim().trim_start_matches('v').to_string());
    info
}

pub async fn probe(ssh: &Runner) -> Result<DockerInfo> {
    let out = run(ssh, PROBE, 20).await?;
    if !out.stdout.contains("@@end") && !out.stdout.contains("__NO_DOCKER__") {
        bail!("risposta incompleta dal server: {}", out.stderr.trim());
    }
    Ok(parse_probe(&out.stdout))
}

/// Section of the Host overview script (also the monitor's): bounded by short timeouts, never fails
/// the overview. Per container: name, state, health, restarts, OOM, exit code, restart policy, start.
pub const SUMMARY_SECTION: &str = "echo @@docker; if command -v docker >/dev/null 2>&1; then if ids=$(timeout 5 docker ps -aq 2>&1); then [ -n \"$ids\" ] && timeout 5 docker inspect -f '{{.Name}}\t{{.State.Status}}\t{{with index .State \"Health\"}}{{.Status}}{{end}}\t{{.RestartCount}}\t{{.State.OOMKilled}}\t{{.State.ExitCode}}\t{{.HostConfig.RestartPolicy.Name}}\t{{.State.StartedAt}}' $ids 2>/dev/null; else echo \"$ids\"; echo __DOCKER_FAIL__; fi; else echo __NO_DOCKER__; fi";

/// A restart within this window, with several restarts behind, looks like a crash loop.
const LOOP_WINDOW_SECS: i64 = 300;
const LOOP_MIN_RESTARTS: u32 = 3;

/// The problems the monitor alerts on, from one sample (no history needed). A container stopped
/// on purpose (also with restart always/unless-stopped, also from Skipper) is not one of them.
pub fn problem_of(c: &Container, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let name = &c.name;
    let recent = c.started_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| (now - t.with_timezone(&chrono::Utc)).num_seconds() < LOOP_WINDOW_SECS);
    let restarts = c.restart_count.unwrap_or(0);
    let exit = c.exit_code.unwrap_or(0);
    match c.state.as_str() {
        "running" if c.health.as_deref() == Some("unhealthy") => Some(format!("{name} unhealthy")),
        "restarting" => Some(format!("{name} si riavvia di continuo")),
        "running" if recent && restarts >= LOOP_MIN_RESTARTS => Some(format!("{name} riavviato {restarts} volte (ultimo da poco)")),
        "exited" | "dead" if c.oom_killed => Some(format!("{name} fermato per memoria esaurita (OOM)")),
        "exited" | "dead" if c.restart_policy.as_deref() == Some("on-failure") && exit != 0 => Some(format!("{name} uscito con codice {exit} dopo i tentativi di riavvio")),
        _ => None,
    }
}

/// None: Docker not installed.
pub fn parse_summary(lines: &[String]) -> Option<DockerSummary> {
    parse_summary_at(lines, chrono::Utc::now())
}

pub fn parse_summary_at(lines: &[String], now: chrono::DateTime<chrono::Utc>) -> Option<DockerSummary> {
    if lines.iter().any(|l| l.contains("__NO_DOCKER__")) {
        return None;
    }
    let mut s = DockerSummary::default();
    let mut junk = vec![];
    for l in lines.iter().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 8 {
            if !l.contains("__DOCKER_FAIL__") {
                junk.push(l.as_str());
            }
            continue;
        }
        let (name, state, health) = (f[0].trim_start_matches('/'), f[1].trim(), f[2].trim());
        s.total += 1;
        match state {
            "running" => s.running += 1,
            "restarting" => s.restarting += 1,
            "exited" | "dead" => s.exited += 1,
            _ => {}
        }
        if state == "running" && health == "unhealthy" {
            s.unhealthy += 1;
        }
        let c = Container {
            name: name.to_string(),
            state: state.to_string(),
            health: nonempty(health),
            restart_count: f[3].parse().ok(),
            oom_killed: f[4] == "true",
            exit_code: f[5].parse().ok(),
            restart_policy: nonempty(f[6]),
            started_at: nonempty(f[7]),
            ..Default::default()
        };
        if let Some(p) = problem_of(&c, now) {
            s.problems.push(p);
        }
    }
    if s.total == 0 && (!junk.is_empty() || lines.iter().any(|l| l.contains("__DOCKER_FAIL__"))) {
        s.error = Some(explain(&junk.join("\n")));
    }
    Some(s)
}

/// Settings key: what Skipper knows about Docker on each server (to show the «Docker» tab).
pub const DETECTED_KEY: &str = "docker.detected";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub installed: bool,
    pub version: Option<String>,
    /// Unix seconds of the last check.
    pub at: i64,
}

pub async fn detected(store: &Store) -> HashMap<String, Detected> {
    store.get_setting(DETECTED_KEY).await.ok().flatten().unwrap_or_default()
}

/// Serializes read-modify-write of the shared map (the monitor checks servers concurrently).
static REMEMBER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Remembers whether a server has Docker; skips the write when nothing changed in the last hour.
pub async fn remember(store: &Store, server: &str, installed: bool, version: Option<String>) {
    let _guard = REMEMBER.lock().await;
    let mut all = detected(store).await;
    let now = chrono::Utc::now().timestamp();
    if let Some(d) = all.get(server)
        && d.installed == installed
        && (version.is_none() || d.version == version)
        && now - d.at < 3600
    {
        return;
    }
    let version = version.or_else(|| all.get(server).filter(|d| d.installed && installed).and_then(|d| d.version.clone()));
    all.insert(server.to_string(), Detected { installed, version, at: now });
    let _ = store.set_setting(DETECTED_KEY, Some(&all)).await;
}

// ---------- Containers ----------

const PS_FORMAT: &str = r#"{"c":{{json .}},"project":{{json (.Label "com.docker.compose.project")}},"service":{{json (.Label "com.docker.compose.service")}}}"#;
/// `index` and not `.State.Health`: a container without healthcheck has no such key and the plain
/// field access fails the whole template (verified on Docker 29.8).
const INSPECT_FORMAT: &str = "{{.Id}}\t{{.RestartCount}}\t{{.State.Status}}\t{{.State.OOMKilled}}\t{{.State.ExitCode}}\t{{.HostConfig.RestartPolicy.Name}}\t{{with index .State \"Health\"}}{{.Status}}{{end}}\t{{.State.StartedAt}}";

/// First line of the read scripts: a clear answer where Docker is not installed.
const NEED_DOCKER: &str = "command -v docker >/dev/null 2>&1 || { echo __NO_DOCKER__; exit 0; }";

fn no_docker(out: &str) -> Result<()> {
    if out.trim_start().starts_with("__NO_DOCKER__") {
        bail!("Docker non è installato su questo server (nessun comando docker per l'utente SSH)");
    }
    Ok(())
}

/// `docker system df` takes seconds on big hosts (~1.7 s with 60 images here): only when asked,
/// under its own timeout, and its failure only leaves the space line empty.
fn overview_script(with_df: bool) -> String {
    let df = if with_df { "timeout 10 docker system df --format '{{json .}}' 2>/dev/null" } else { ":" };
    format!(
        "{NEED_DOCKER}
echo @@ps; docker ps -a --no-trunc --format '{PS_FORMAT}' 2>&1
echo @@inspect; ids=$(docker ps -aq --no-trunc 2>/dev/null); [ -n \"$ids\" ] && docker inspect -f '{INSPECT_FORMAT}' $ids 2>/dev/null
echo @@df; {df}
echo @@end"
    )
}

#[derive(Deserialize, Default)]
struct PsLine {
    c: PsRow,
    #[serde(default)]
    project: String,
    #[serde(default)]
    service: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PsRow {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "Names")]
    names: String,
    #[serde(rename = "Image")]
    image: String,
    #[serde(rename = "State")]
    state: String,
    #[serde(rename = "Status")]
    status: String,
    #[serde(rename = "HealthStatus")]
    health: String,
    #[serde(rename = "Ports")]
    ports: String,
    #[serde(rename = "Networks")]
    networks: String,
    #[serde(rename = "CreatedAt")]
    created: String,
}

/// Health from `docker ps` alone: the `HealthStatus` field (recent Docker) or «(healthy)» in Status.
fn health_of(r: &PsRow) -> Option<String> {
    match r.health.as_str() {
        "" => ["unhealthy", "healthy", "health: starting"].iter().find(|h| r.status.contains(&format!("({h})"))).map(|h| h.trim_start_matches("health: ").to_string()),
        "none" => None,
        h => Some(h.to_string()),
    }
}

fn nonempty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub fn parse_overview(out: &str) -> DockerOverview {
    let s = sections(out);
    let mut o = DockerOverview::default();
    let mut junk = vec![];
    for l in s.get("ps").into_iter().flatten().filter(|l| !l.trim().is_empty()) {
        match serde_json::from_str::<PsLine>(l) {
            Ok(p) => {
                let health = health_of(&p.c);
                o.containers.push(Container {
                    id: p.c.id,
                    name: p.c.names.trim_start_matches('/').to_string(),
                    image: p.c.image,
                    state: p.c.state,
                    status: p.c.status,
                    health,
                    ports: p.c.ports,
                    networks: p.c.networks,
                    project: nonempty(&p.project),
                    service: nonempty(&p.service),
                    created: p.c.created,
                    ..Default::default()
                })
            }
            Err(_) => junk.push(l.as_str()),
        }
    }
    if o.containers.is_empty() && !junk.is_empty() {
        o.error = Some(explain(&junk.join("\n")));
    }
    for l in s.get("inspect").into_iter().flatten() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        let Some(c) = o.containers.iter_mut().find(|c| !c.id.is_empty() && (f[0].starts_with(&c.id) || c.id.starts_with(f[0]))) else { continue };
        c.restart_count = f[1].parse().ok();
        if !f[2].is_empty() {
            c.state = f[2].to_string();
        }
        c.oom_killed = f[3] == "true";
        c.exit_code = f[4].parse().ok();
        c.restart_policy = nonempty(f[5]);
        if let Some(h) = nonempty(f[6]) {
            c.health = Some(h);
        }
        c.started_at = nonempty(f[7]).filter(|t| !t.starts_with("0001-"));
    }
    for l in s.get("df").into_iter().flatten() {
        let Ok(v) = serde_json::from_str::<HashMap<String, serde_json::Value>>(l) else { continue };
        let g = |k: &str| v.get(k).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).unwrap_or_default();
        o.df.push(DfRow { kind: g("Type"), total: g("TotalCount"), active: g("Active"), size: g("Size"), reclaimable: g("Reclaimable") });
    }
    o.containers.sort_by(|a, b| a.project.is_none().cmp(&b.project.is_none()).then(a.project.cmp(&b.project)).then(a.name.cmp(&b.name)));
    o
}

pub async fn overview(ssh: &Runner, with_df: bool) -> Result<DockerOverview> {
    let out = run(ssh, &overview_script(with_df), READ_SECS).await?;
    no_docker(&out.stdout)?;
    if !out.stdout.contains("@@end") {
        bail!("risposta incompleta da docker: {}", explain(&format!("{}{}", out.stdout, out.stderr)));
    }
    Ok(parse_overview(&out.stdout))
}

/// Container ids and names, image references, volume and network names.
pub fn name_ok(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 256 || name.starts_with('-') || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_.:/@-".contains(c)) {
        bail!("nome non valido: {name}");
    }
    Ok(())
}

/// `docker inspect` of one container, as JSON.
pub async fn inspect(ssh: &Runner, container: &str) -> Result<serde_json::Value> {
    name_ok(container)?;
    let out = run(ssh, &format!("docker inspect --type container {} 2>&1", sh_quote(container)), READ_SECS).await?;
    if out.exit_code != Some(0) {
        bail!("{}", explain(&out.stdout));
    }
    let v: serde_json::Value = serde_json::from_str(&out.stdout).map_err(|e| anyhow!("risposta di docker inspect non leggibile: {e}"))?;
    v.as_array().and_then(|a| a.first()).cloned().ok_or_else(|| anyhow!("container non trovato: {container}"))
}

pub const ACTIONS: &[&str] = &["start", "stop", "restart", "pause", "unpause", "kill", "rm"];

/// Italian label of an action, for the log and the messages.
pub fn label(action: &str) -> &'static str {
    match action {
        "start" => "avviato",
        "stop" => "fermato",
        "restart" => "riavviato",
        "pause" => "in pausa",
        "unpause" => "ripreso",
        "kill" => "terminato (kill)",
        "rm" => "eliminato",
        _ => "?",
    }
}

pub fn action_script(containers: &[String], action: &str) -> Result<String> {
    if !ACTIONS.contains(&action) {
        bail!("azione non prevista: {action}");
    }
    if containers.is_empty() {
        bail!("nessun container indicato");
    }
    for c in containers {
        name_ok(c)?;
    }
    // `rm` without -f: Docker refuses running containers.
    let ids: Vec<String> = containers.iter().map(|c| sh_quote(c)).collect();
    Ok(format!("docker {action} {} 2>&1", ids.join(" ")))
}

/// Runs an action on one or more containers; Ok(output) only when docker succeeded for all of them.
pub async fn action(ssh: &Runner, containers: &[String], action: &str) -> Result<String> {
    let script = action_script(containers, action)?;
    let out = run(ssh, &script, ACTION_SECS).await?;
    if out.exit_code == Some(0) {
        Ok(out.stdout)
    } else if out.exit_code == Some(124) {
        bail!("docker {action} non ha finito entro {ACTION_SECS} secondi (potrebbe essere ancora in corso)")
    } else {
        bail!("{}", explain(&format!("{}{}", out.stdout, out.stderr)))
    }
}

/// The last lines of a container's log (for the agents): `since` like «30m», «2h» or an RFC 3339
/// instant, `grep` a case-insensitive text kept among them.
pub async fn logs_snapshot(ssh: &Runner, container: &str, lines: u32, since: Option<&str>, grep: Option<&str>) -> Result<String> {
    name_ok(container)?;
    let lines = lines.clamp(1, 2000);
    let mut cmd = "docker logs --timestamps".to_string();
    if let Some(s) = since {
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || ":.+-".contains(c)) {
            bail!("«since» non valido: {s} (es. 30m, 2h, 2026-11-10T08:00:00)");
        }
        cmd.push_str(&format!(" --since {}", sh_quote(s)));
    }
    match grep {
        // Without grep the tail is Docker's; with grep, the last matching lines of a larger window.
        None => cmd.push_str(&format!(" --tail {lines} {} 2>&1", sh_quote(container))),
        Some(g) => cmd.push_str(&format!(" --tail 50000 {} 2>&1 | grep -i -F -- {} | tail -n {lines}", sh_quote(container), sh_quote(g))),
    }
    let out = run(ssh, &format!("{NEED_DOCKER}\n{cmd}"), READ_SECS).await?;
    no_docker(&out.stdout)?;
    if out.stdout.starts_with("Error") || out.stdout.contains("No such container") {
        bail!("{}", explain(&out.stdout));
    }
    Ok(out.stdout)
}

/// Command streaming a container's log (see `host::log_command`).
pub fn log_script(container: &str, lines: u32) -> Result<String> {
    name_ok(container)?;
    // Bounded like the stream (30 min): a follower of a silent container would not notice the
    // closed channel until it writes again.
    Ok(format!("exec timeout 1800 docker logs -f --tail {lines} --timestamps {} 2>&1", sh_quote(container)))
}

// ---------- Images, volumes, networks ----------

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// `sha256:…`
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
    /// `<none>:<none>`: no tag left (replaced by a newer build or pull).
    pub dangling: bool,
    /// Containers (also stopped) created from it.
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub project: Option<String>,
    /// Created for a container without a name (`docker volume prune` removes these when unused).
    pub anonymous: bool,
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub internal: bool,
    /// bridge, host, none: Docker's own, never removable.
    pub builtin: bool,
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DockerResources {
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    pub networks: Vec<Network>,
    pub df: Vec<DfRow>,
    pub error: Option<String>,
}

const USES_FORMAT: &str = "{{.Name}}\t{{.Image}}\t{{range .Mounts}}{{if eq .Type \"volume\"}}{{.Name}},{{end}}{{end}}\t{{range $k, $v := .NetworkSettings.Networks}}{{$k}},{{end}}";
const VOLUME_FORMAT: &str = r#"{"v":{{json .}},"project":{{json (.Label "com.docker.compose.project")}}}"#;

fn resources_script() -> String {
    format!(
        "{NEED_DOCKER}
echo @@images; docker images --no-trunc --format '{{{{json .}}}}' 2>&1
echo @@volumes; docker volume ls --format '{VOLUME_FORMAT}' 2>/dev/null
echo @@networks; docker network ls --no-trunc --format '{{{{json .}}}}' 2>/dev/null
echo @@uses; ids=$(docker ps -aq --no-trunc 2>/dev/null); [ -n \"$ids\" ] && docker inspect -f '{USES_FORMAT}' $ids 2>/dev/null
echo @@df; timeout 10 docker system df --format '{{{{json .}}}}' 2>/dev/null
echo @@end"
    )
}

fn json_map(line: &str) -> Option<HashMap<String, serde_json::Value>> {
    serde_json::from_str(line.trim()).ok()
}

fn field(v: &HashMap<String, serde_json::Value>, k: &str) -> String {
    v.get(k).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).unwrap_or_default()
}

pub fn parse_resources(out: &str) -> DockerResources {
    let s = sections(out);
    let mut r = DockerResources::default();
    // Who uses what: image id, volumes and networks of every container.
    let mut image_users: HashMap<String, Vec<String>> = HashMap::new();
    let mut volume_users: HashMap<String, Vec<String>> = HashMap::new();
    let mut network_users: HashMap<String, Vec<String>> = HashMap::new();
    for l in s.get("uses").into_iter().flatten() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 4 {
            continue;
        }
        let name = f[0].trim_start_matches('/').to_string();
        image_users.entry(f[1].to_string()).or_default().push(name.clone());
        for v in f[2].split(',').filter(|v| !v.is_empty()) {
            volume_users.entry(v.to_string()).or_default().push(name.clone());
        }
        for n in f[3].split(',').filter(|n| !n.is_empty()) {
            network_users.entry(n.to_string()).or_default().push(name.clone());
        }
    }
    let mut junk = vec![];
    for l in s.get("images").into_iter().flatten().filter(|l| !l.trim().is_empty()) {
        let Some(v) = json_map(l) else {
            junk.push(l.as_str());
            continue;
        };
        let id = field(&v, "ID");
        let (repository, tag) = (field(&v, "Repository"), field(&v, "Tag"));
        r.images.push(Image {
            used_by: image_users.get(&id).cloned().unwrap_or_default(),
            dangling: repository == "<none>" && tag == "<none>",
            id,
            repository,
            tag,
            size: field(&v, "Size"),
            created: field(&v, "CreatedSince"),
        });
    }
    if r.images.is_empty() && !junk.is_empty() {
        r.error = Some(explain(&junk.join("\n")));
    }
    for l in s.get("volumes").into_iter().flatten() {
        let Ok(p) = serde_json::from_str::<serde_json::Value>(l.trim()) else { continue };
        let v = &p["v"];
        let g = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let name = g("Name");
        r.volumes.push(Volume {
            used_by: volume_users.get(&name).cloned().unwrap_or_default(),
            anonymous: g("Labels").contains("com.docker.volume.anonymous"),
            project: p["project"].as_str().and_then(nonempty),
            driver: g("Driver"),
            mountpoint: g("Mountpoint"),
            name,
        });
    }
    for l in s.get("networks").into_iter().flatten() {
        let Some(v) = json_map(l) else { continue };
        let name = field(&v, "Name");
        r.networks.push(Network {
            id: field(&v, "ID"),
            builtin: ["bridge", "host", "none"].contains(&name.as_str()),
            used_by: network_users.get(&name).cloned().unwrap_or_default(),
            driver: field(&v, "Driver"),
            scope: field(&v, "Scope"),
            internal: field(&v, "Internal") == "true",
            name,
        });
    }
    for l in s.get("df").into_iter().flatten() {
        let Some(v) = json_map(l) else { continue };
        r.df.push(DfRow { kind: field(&v, "Type"), total: field(&v, "TotalCount"), active: field(&v, "Active"), size: field(&v, "Size"), reclaimable: field(&v, "Reclaimable") });
    }
    r.images.sort_by(|a, b| a.dangling.cmp(&b.dangling).then(a.repository.cmp(&b.repository)).then(a.tag.cmp(&b.tag)));
    r.volumes.sort_by(|a, b| a.anonymous.cmp(&b.anonymous).then(a.name.cmp(&b.name)));
    r.networks.sort_by(|a, b| a.builtin.cmp(&b.builtin).then(a.name.cmp(&b.name)));
    r
}

pub async fn resources(ssh: &Runner) -> Result<DockerResources> {
    let out = run(ssh, &resources_script(), READ_SECS).await?;
    no_docker(&out.stdout)?;
    if !out.stdout.contains("@@end") {
        bail!("risposta incompleta da docker: {}", explain(&format!("{}{}", out.stdout, out.stderr)));
    }
    Ok(parse_resources(&out.stdout))
}

/// Size of each volume (`docker system df -v`: it walks the volumes, it can take a while).
pub async fn volume_sizes(ssh: &Runner) -> Result<HashMap<String, String>> {
    let out = run(ssh, "docker system df -v --format '{{json .}}' 2>&1", 90).await?;
    if out.exit_code != Some(0) {
        bail!("{}", explain(&out.stdout));
    }
    let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).map_err(|e| anyhow!("risposta di docker system df non leggibile: {e}"))?;
    Ok(v["Volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| Some((x["Name"].as_str()?.to_string(), x["Size"].as_str().unwrap_or_default().to_string())))
        .collect())
}

/// `docker image|volume|network rm`, without force: Docker refuses what is in use.
pub fn remove_script(kind: &str, names: &[String]) -> Result<String> {
    if !["image", "volume", "network"].contains(&kind) {
        bail!("tipo non previsto: {kind}");
    }
    if names.is_empty() {
        bail!("niente da eliminare");
    }
    for n in names {
        name_ok(n)?;
        if kind == "network" && ["bridge", "host", "none"].contains(&n.as_str()) {
            bail!("la rete {n} è di Docker e non si elimina");
        }
    }
    Ok(format!("docker {kind} rm {} 2>&1", names.iter().map(|n| sh_quote(n)).collect::<Vec<_>>().join(" ")))
}

pub async fn remove(ssh: &Runner, kind: &str, names: &[String]) -> Result<String> {
    let out = run(ssh, &remove_script(kind, names)?, ACTION_SECS).await?;
    if out.exit_code == Some(0) {
        Ok(out.stdout)
    } else {
        bail!("{}", explain(&format!("{}{}", out.stdout, out.stderr)))
    }
}

pub const PRUNE: &[&str] = &["container", "image", "volume", "network", "builder"];

/// `docker <what> prune -f`. `all` only for images (unused, not just untagged). Volumes never get
/// `-a`: Docker 23+ prunes only anonymous volumes, named ones (databases…) are kept.
pub fn prune_script(what: &str, all: bool) -> Result<String> {
    if !PRUNE.contains(&what) {
        bail!("pulizia non prevista: {what}");
    }
    if all && what != "image" {
        bail!("«anche quelli in uso da nessuno» vale solo per le immagini");
    }
    Ok(format!("docker {what} prune -f{} 2>&1", if all { " -a" } else { "" }))
}

/// Docker 23 (API 1.42) made `volume prune` remove only anonymous volumes; older daemons remove
/// every unused volume, named ones (databases…) included.
pub const VOLUME_PRUNE_MIN_MAJOR: u32 = 23;

pub fn major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

pub async fn prune(ssh: &Runner, what: &str, all: bool) -> Result<String> {
    let script = prune_script(what, all)?;
    if what == "volume" {
        let v = probe(ssh).await?.version.unwrap_or_default();
        if major(&v).is_none_or(|m| m < VOLUME_PRUNE_MIN_MAJOR) {
            bail!("su Docker {} «volume prune» eliminerebbe anche i volumi con nome (database…): Skipper lo permette solo da Docker {VOLUME_PRUNE_MIN_MAJOR}. Elimina i volumi anonimi uno per uno dalla scheda Volumi.", if v.is_empty() { "?" } else { &v });
        }
    }
    let out = run(ssh, &script, 300).await?;
    if out.exit_code == Some(0) {
        Ok(out.stdout)
    } else {
        bail!("{}", explain(&format!("{}{}", out.stdout, out.stderr)))
    }
}

/// «Total reclaimed space: 1.2GB» from the prune output.
pub fn reclaimed(out: &str) -> Option<String> {
    out.lines().find_map(|l| l.trim().strip_prefix("Total reclaimed space:").map(|v| v.trim().to_string()))
}

// ---------- Live stats ----------

/// One container in a `docker stats` frame, numbers parsed.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatRow {
    /// Short id (12 characters).
    pub id: String,
    pub name: String,
    /// Percent of one CPU (can exceed 100 on several cores).
    pub cpu: f64,
    pub mem: u64,
    pub mem_limit: u64,
    pub mem_pct: f64,
    /// Cumulative bytes since the container started.
    pub net_rx: u64,
    pub net_tx: u64,
    pub block_read: u64,
    pub block_write: u64,
    pub pids: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatFrame {
    /// Unix milliseconds.
    pub at: i64,
    pub rows: Vec<StatRow>,
}

/// «22.32MiB», «13.14GiB», «24MB», «205kB», «0B» → bytes (docker uses decimal kB/MB/GB for
/// network and block I/O, binary KiB/MiB/GiB for memory).
pub fn parse_size(s: &str) -> u64 {
    let s = s.trim();
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let Ok(n) = s[..i].parse::<f64>() else { return 0 };
    let mult: f64 = match s[i..].trim() {
        "" | "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0f64.powi(4),
        _ => 1.0,
    };
    (n * mult) as u64
}

fn pair(s: &str) -> (u64, u64) {
    let (a, b) = s.split_once('/').unwrap_or((s, ""));
    (parse_size(a), parse_size(b))
}

fn pct(s: &str) -> f64 {
    s.trim().trim_end_matches('%').parse().unwrap_or(0.0)
}

pub fn parse_stat(line: &str) -> Option<StatRow> {
    let v: HashMap<String, serde_json::Value> = serde_json::from_str(line.trim()).ok()?;
    let g = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let (mem, mem_limit) = pair(&g("MemUsage"));
    let (net_rx, net_tx) = pair(&g("NetIO"));
    let (block_read, block_write) = pair(&g("BlockIO"));
    let id = g("ID");
    if id.is_empty() {
        return None;
    }
    Some(StatRow {
        id: id.chars().take(12).collect(),
        name: g("Name").trim_start_matches('/').to_string(),
        cpu: pct(&g("CPUPerc")),
        mem,
        mem_limit,
        mem_pct: pct(&g("MemPerc")),
        net_rx,
        net_tx,
        block_read,
        block_write,
        pids: g("PIDs").parse().unwrap_or(0),
    })
}

/// Splits the `docker stats` output in frames. Through a pipe Docker 29 writes
/// `ESC[H` row`ESC[K`\n … `ESC[K`\n `ESC[J` per redraw: a frame ends at ESC[J, or at the next ESC[H
/// (older versions), or when a container is seen again (no escapes at all). SSH chunks can split a
/// frame anywhere, so nothing is assumed from where a chunk ends.
#[derive(Default)]
pub struct StatParser {
    buf: String,
    cur: Vec<StatRow>,
}

impl StatParser {
    pub fn push(&mut self, chunk: &str) -> Vec<Vec<StatRow>> {
        let mut frames = vec![];
        self.buf.push_str(chunk);
        while let Some(i) = self.buf.find('\n') {
            let raw: String = self.buf.drain(..=i).collect();
            if raw.contains("\x1b[H") && !self.cur.is_empty() {
                frames.push(std::mem::take(&mut self.cur));
            }
            let line = strip_ansi(&raw);
            if let Some(r) = parse_stat(&line) {
                if self.cur.iter().any(|c| c.id == r.id) {
                    frames.push(std::mem::take(&mut self.cur));
                }
                self.cur.push(r);
            }
        }
        // Recent Docker ends each frame with «clear to end of screen» (ESC[J), right before the
        // ESC[H of the next one: no newline after it, so it is looked for in the pending text.
        if self.buf.contains("\x1b[J") && !self.cur.is_empty() {
            frames.push(std::mem::take(&mut self.cur));
        }
        frames
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Streams `docker stats` frames until cancelled, the UI is gone or 30 minutes have passed.
pub async fn stream_stats<F>(ssh: Runner, cancel: tokio_util::sync::CancellationToken, sink: F) -> Result<()>
where
    F: Fn(StatFrame) -> bool + Send + Sync + 'static,
{
    let parser: std::sync::Arc<std::sync::Mutex<StatParser>> = Default::default();
    let c2 = cancel.clone();
    let cmd = format!("timeout 1800 sh -c {}", sh_quote("exec docker stats --format '{{json .}}' 2>&1"));
    let errors: std::sync::Arc<std::sync::Mutex<String>> = Default::default();
    let e2 = errors.clone();
    let r = ssh
        .exec_stream(
            &cmd,
            tokio::io::empty(),
            move |chunk| {
                let text = String::from_utf8_lossy(chunk);
                let frames = parser.lock().unwrap().push(&text);
                if frames.is_empty() && !text.contains('{') {
                    let mut e = e2.lock().unwrap();
                    if e.len() < 2000 {
                        e.push_str(&text);
                    }
                }
                for rows in frames {
                    if !sink(StatFrame { at: chrono::Utc::now().timestamp_millis(), rows }) {
                        c2.cancel();
                    }
                }
                Ok(())
            },
            &cancel,
        )
        .await;
    match r {
        Ok(exit) if exit.exit_code.is_some_and(|c| c != 0 && c != 124) => bail!("{}", explain(&errors.lock().unwrap())),
        Ok(_) => Ok(()),
        Err(e) if format!("{e}").contains("annullat") => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured from Docker 29.8 (`docker ps -a --no-trunc --format PS_FORMAT`), shortened.
    const PS_NEW: &str = r#"{"c":{"Command":"\"/usr/sbin/sshd -D -e\"","CreatedAt":"2026-11-10 09:22:06 +0100 CET","HealthStatus":"none","ID":"d0732e34930bd924ad5bc4d26643b7e8afbedf6f9f20d53a92e6015cf0792114","Image":"connector-dev-sshd","Labels":"com.docker.compose.project.config_files=/a/compose.yaml,/a/extra.yaml,com.docker.compose.project=connector-dev,com.docker.compose.service=sshd","LocalVolumes":"0","Mounts":"/home/utente…","Names":"connector-dev-sshd-1","Networks":"connector-dev_backend","Platform":{"architecture":"amd64","os":"linux"},"Ports":"127.0.0.1:2222->22/tcp","RunningFor":"40 minutes ago","Size":"213kB (virtual 89.2MB)","State":"running","Status":"Up 40 minutes"},"project":"connector-dev","service":"sshd"}
{"c":{"CreatedAt":"2026-11-08 18:01:48 +0100 CET","HealthStatus":"unhealthy","ID":"a2dd97ec27b8f00","Image":"influxdb:2.7","Names":"connector-dev-influx-1","Networks":"connector-dev_backend","Ports":"","State":"exited","Status":"Exited (2) 9 hours ago"},"project":"connector-dev","service":"influx"}"#;

    #[test]
    fn overview_new_docker() {
        let out = format!(
            "@@ps\n{PS_NEW}\n@@inspect\nd0732e34930bd924ad5bc4d26643b7e8afbedf6f9f20d53a92e6015cf0792114\t0\trunning\tfalse\t0\tno\t\t2026-11-10T08:22:06.952360289Z\na2dd97ec27b8f00\t3\texited\ttrue\t137\tunless-stopped\tunhealthy\t2026-11-10T00:19:10.043583123Z\n@@df\n{}\n@@end\n",
            r#"{"Active":"34","Reclaimable":"13.16GB (35%)","Size":"37.55GB","TotalCount":"63","Type":"Images"}"#
        );
        let o = parse_overview(&out);
        assert_eq!(o.error, None);
        assert_eq!(o.containers.len(), 2);
        let influx = &o.containers[0];
        assert_eq!(influx.name, "connector-dev-influx-1");
        assert_eq!(influx.project.as_deref(), Some("connector-dev"));
        assert_eq!(influx.health.as_deref(), Some("unhealthy"));
        assert_eq!(influx.restart_count, Some(3));
        assert!(influx.oom_killed);
        assert_eq!(influx.exit_code, Some(137));
        assert_eq!(influx.restart_policy.as_deref(), Some("unless-stopped"));
        let sshd = &o.containers[1];
        assert_eq!(sshd.health, None);
        assert_eq!(sshd.service.as_deref(), Some("sshd"));
        assert_eq!(sshd.ports, "127.0.0.1:2222->22/tcp");
        assert_eq!(sshd.started_at.as_deref(), Some("2026-11-10T08:22:06.952360289Z"));
        assert_eq!(o.df, vec![DfRow { kind: "Images".into(), total: "63".into(), active: "34".into(), size: "37.55GB".into(), reclaimable: "13.16GB (35%)".into() }]);
    }

    #[test]
    fn overview_old_docker_and_errors() {
        // Older Docker: no HealthStatus/State fields, health only in Status; no project label.
        let out = "@@ps\n{\"c\":{\"ID\":\"abc\",\"Names\":\"web\",\"Image\":\"nginx\",\"Status\":\"Up 2 hours (healthy)\"},\"project\":\"\",\"service\":\"\"}\n@@inspect\nabc\t0\trunning\tfalse\t0\talways\thealthy\t0001-01-01T00:00:00Z\n@@df\n@@end\n";
        let o = parse_overview(out);
        let c = &o.containers[0];
        assert_eq!((c.state.as_str(), c.health.as_deref(), c.project.as_deref(), c.started_at.as_deref()), ("running", Some("healthy"), None, None));
        // No containers at all: the inspect guard prints nothing.
        let o = parse_overview("@@ps\n@@inspect\n@@df\n@@end\n");
        assert!(o.containers.is_empty() && o.error.is_none());
        let o = parse_overview("@@ps\npermission denied while trying to connect to the docker API at unix:///var/run/docker.sock\n@@inspect\n@@df\n@@end\n");
        assert!(o.error.unwrap().contains("gruppo docker"));
    }

    #[test]
    fn probe_and_summary() {
        assert_eq!(parse_probe("__NO_DOCKER__\n"), DockerInfo::default());
        let i = parse_probe("@@version\n29.8.2\n@@compose\nv2.40.0\n@@end\n");
        assert_eq!((i.installed, i.version.as_deref(), i.compose.as_deref(), i.error), (true, Some("29.8.2"), Some("2.40.0"), None));
        let i = parse_probe("@@version\nCannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?\n@@compose\n@@end\n");
        assert!(i.installed && i.version.is_none() && i.error.unwrap().contains("non risponde"));

        assert_eq!(parse_summary(&["__NO_DOCKER__".into()]), None);
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-10T12:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let l = |s: &str| s.replace('|', "\t");
        let lines: Vec<String> = [
            "/web|running|unhealthy|0|false|0|unless-stopped|2026-11-10T08:00:00Z",
            "/api|running||0|false|0|always|2026-11-10T08:00:00Z",
            "/stopped-on-purpose|exited||0|false|0|unless-stopped|2026-11-09T08:00:00Z",
            "/killed|exited||0|false|137|always|2026-11-09T08:00:00Z",
            "/loop|restarting||12|false|1|always|2026-11-10T11:59:00Z",
            "/flappy|running||5|false|0|always|2026-11-10T11:58:30.123456789Z",
            "/old-restarts|running||5|false|0|always|2026-11-10T08:00:00Z",
            "/oom|exited||0|true|137|no|2026-11-10T08:00:00Z",
            "/job|exited||2|false|1|on-failure|2026-11-10T08:00:00Z",
            "/sick-but-stopped|exited|unhealthy|0|false|0|no|2026-11-10T08:00:00Z",
        ]
        .map(l)
        .into();
        let s = parse_summary_at(&lines, now).unwrap();
        assert_eq!((s.total, s.running, s.unhealthy, s.exited, s.restarting, s.error.clone()), (10, 4, 1, 5, 1, None));
        assert_eq!(
            s.problems,
            ["web unhealthy", "loop si riavvia di continuo", "flappy riavviato 5 volte (ultimo da poco)", "oom fermato per memoria esaurita (OOM)", "job uscito con codice 1 dopo i tentativi di riavvio"]
        );
        let s = parse_summary(&["permission denied while trying to connect to the docker API".into(), "__DOCKER_FAIL__".into()]).unwrap();
        assert!(s.error.unwrap().contains("gruppo docker"));
        assert_eq!(parse_summary(&[]), Some(DockerSummary::default()));
    }

    #[test]
    fn stats_frames() {
        assert_eq!(parse_size("22.32MiB"), 23404216);
        assert_eq!(parse_size("13.14GiB"), 14108967567);
        assert_eq!(parse_size("205kB"), 205000);
        assert_eq!((parse_size("0B"), parse_size("--"), parse_size("1.28GB")), (0, 0, 1280000000));
        // Captured from Docker 29.8 through a pipe: ESC[H before each frame, ESC[K after each line.
        let a = "{\"BlockIO\":\"22.9MB / 205kB\",\"CPUPerc\":\"1.50%\",\"Container\":\"d0732e34930bd924\",\"ID\":\"d0732e34930b\",\"MemPerc\":\"0.17%\",\"MemUsage\":\"22.32MiB / 13.14GiB\",\"Name\":\"connector-dev-sshd-1\",\"NetIO\":\"24MB / 21.9MB\",\"PIDs\":\"1\"}";
        let b = "{\"BlockIO\":\"11.9MB / 8.19kB\",\"CPUPerc\":\"0.00%\",\"ID\":\"f0a17d1e283c\",\"MemPerc\":\"0.01%\",\"MemUsage\":\"1.379MiB / 13.14GiB\",\"Name\":\"connector-dev-mqtt-1\",\"NetIO\":\"113kB / 68.5kB\",\"PIDs\":\"1\"}";
        let mut p = StatParser::default();
        // One line per chunk, as over SSH: the frame only ends at ESC[J.
        assert!(p.push(&format!("\x1b[H{a}\x1b[K\n")).is_empty());
        assert!(p.push(&format!("{b}\x1b[K\n\x1b[K\n")).is_empty());
        let f = p.push("\x1b[J");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].len(), 2);
        let r = &f[0][0];
        assert_eq!((r.id.as_str(), r.name.as_str(), r.cpu, r.mem, r.net_rx, r.block_write, r.pids), ("d0732e34930b", "connector-dev-sshd-1", 1.5, 23404216, 24000000, 205000, 1));
        // Split inside a line; the next frame's ESC[H closes it (older Docker, no ESC[J).
        assert!(p.push(&format!("\x1b[H{}", &a[..40])).is_empty());
        assert!(p.push(&format!("{}\x1b[K\n", &a[40..])).is_empty());
        assert_eq!(p.push(&format!("\x1b[H{b}\n")).len(), 1);
        // Old Docker, no escapes: a repeated container closes the frame.
        let mut p = StatParser::default();
        let f = p.push(&format!("{a}\n{b}\n{a}\n"));
        assert_eq!(f.iter().map(Vec::len).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn resources() {
        let out = concat!(
            "@@images\n",
            r#"{"Containers":"1","CreatedSince":"6 minutes ago","ID":"sha256:da20","Repository":"connector-dev-sshd","Size":"118MB","Tag":"latest"}"#, "\n",
            r#"{"CreatedSince":"4 days ago","ID":"sha256:1b1e","Repository":"<none>","Size":"118MB","Tag":"<none>"}"#, "\n",
            "@@volumes\n",
            r#"{"v":{"Driver":"local","Labels":"com.docker.volume.anonymous=","Mountpoint":"/var/lib/docker/volumes/8bf8/_data","Name":"8bf8"},"project":""}"#, "\n",
            r#"{"v":{"Driver":"local","Labels":"com.docker.compose.project=shop,com.docker.compose.volume=data","Name":"shop_data"},"project":"shop"}"#, "\n",
            "@@networks\n",
            r#"{"Driver":"bridge","ID":"0079","Internal":"false","Name":"bridge","Scope":"local"}"#, "\n",
            r#"{"Driver":"bridge","ID":"94d6","Internal":"false","Name":"shop_default","Scope":"local"}"#, "\n",
            "@@uses\n/shop-db-1\tsha256:da20\tshop_data,\tshop_default,\n/shop-web-1\tsha256:da20\t\tshop_default,bridge,\n",
            "@@df\n@@end\n"
        );
        let r = parse_resources(out);
        assert_eq!(r.error, None);
        assert_eq!((r.images[0].repository.as_str(), r.images[0].used_by.len(), r.images[1].dangling), ("connector-dev-sshd", 2, true));
        assert_eq!((r.volumes[0].name.as_str(), r.volumes[0].project.as_deref(), r.volumes[0].used_by.clone()), ("shop_data", Some("shop"), vec!["shop-db-1".to_string()]));
        assert!(r.volumes[1].anonymous && r.volumes[1].used_by.is_empty());
        assert_eq!((r.networks[0].name.as_str(), r.networks[0].used_by.len(), r.networks[1].builtin), ("shop_default", 2, true));

        assert_eq!(prune_script("image", true).unwrap(), "docker image prune -f -a 2>&1");
        assert_eq!(prune_script("volume", false).unwrap(), "docker volume prune -f 2>&1");
        assert!(prune_script("volume", true).is_err(), "never -a on volumes");
        assert!(prune_script("system", false).is_err());
        assert_eq!(remove_script("volume", &["shop_data".into()]).unwrap(), "docker volume rm 'shop_data' 2>&1");
        assert!(remove_script("network", &["bridge".into()]).is_err());
        assert!(remove_script("container", &["x".into()]).is_err());
        assert_eq!((major("29.8.2"), major("20.10.24"), major("x")), (Some(29), Some(20), None));
        assert!(no_docker("__NO_DOCKER__\n").unwrap_err().to_string().contains("non è installato"));
        assert!(!overview_script(false).contains("system df") && overview_script(true).contains("timeout 10 docker system df"));
        assert_eq!(reclaimed("Deleted Images:\nuntagged: x\n\nTotal reclaimed space: 1.2GB\n").as_deref(), Some("1.2GB"));
    }

    #[test]
    fn actions_are_validated() {
        assert_eq!(action_script(&["web".into(), "a2dd97ec27b8".into()], "restart").unwrap(), "docker restart 'web' 'a2dd97ec27b8' 2>&1");
        assert!(action_script(&["web".into()], "exec").is_err());
        assert!(action_script(&[], "stop").is_err());
        assert!(action_script(&["-f".into()], "rm").is_err());
        assert!(action_script(&["x; rm -rf /".into()], "stop").is_err());
        assert!(log_script("web", 300).unwrap().contains("docker logs -f --tail 300"));
    }
}
